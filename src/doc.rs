//! A drawing: the persisted shape of a canvas.
//!
//! Vector-only by design: every stroke is a sequence of quantised
//! [`InkPoint`](crate::brush::InkPoint)s referencing a [`BrushPreset`]
//! in the shared registry. Strokes live inside [`Layer`]s — paint
//! order is bottom-to-top by layer, then insertion order within each
//! layer.
//!
//! The plain fields are the materialised state the renderer reads
//! every frame. Behind them a [`store::DocStore`] keeps the same state
//! as a mergeable history: every mutation goes through [`Doc::emit`],
//! which records the change in the store and mirrors it into the
//! fields, and changes made elsewhere arrive through
//! [`Doc::import_updates`], after which the fields are rebuilt from
//! the store.

mod store;
mod tips;

use std::collections::BTreeMap;
use std::fmt;

use crate::bookmark::Bookmark;
use crate::brush::{BrushId, BrushPreset, HighlighterTip, Stroke};
use crate::doc_op::DocOp;
use crate::ids::{BookmarkId, StrokeId};
use crate::image_box::{ImageBox, ImageBoxId};
use crate::place::{Trace, Zone};
use crate::text_box::{TextBox, TextBoxId};

use self::store::DocStore;
use self::tips::Tips;

/// One editable layer.
///
/// Strokes belong to exactly one layer; [`Layer::opacity`] multiplies
/// every stroke's opacity at paint time, `visible = false` skips the
/// layer entirely, and `locked = true` blocks new strokes / erases
/// from touching it.
#[istmo::message]
#[derive(Clone, PartialEq, Debug)]
pub struct Layer {
    pub id: u32,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub opacity: f32,
    pub strokes: Vec<Stroke>,
    /// Text boxes painted above this layer's strokes, in insertion order.
    pub texts: Vec<TextBox>,
    /// Images painted between this layer's strokes and its text boxes, in
    /// insertion order.
    pub images: Vec<ImageBox>,
}

impl Layer {
    #[must_use]
    pub fn new(id: u32, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            visible: true,
            locked: false,
            opacity: 1.0,
            strokes: Vec::new(),
            texts: Vec::new(),
            images: Vec::new(),
        }
    }
}

/// The text body as one reader saw it, with the version it was read at:
/// the base [`Doc::edit_body`] records that reader's next edit against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BodyView {
    pub text: String,
    version: Vec<u8>,
}

/// Failure inside the document store.
#[derive(Debug)]
pub enum DocError {
    /// The underlying store rejected the operation.
    Store(String),
    /// A domain payload could not be encoded or decoded.
    Codec(String),
    /// The store holds a container shape this build does not read.
    Shape(&'static str),
}

impl fmt::Display for DocError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(msg) => write!(f, "doc store error: {msg}"),
            Self::Codec(msg) => write!(f, "doc codec error: {msg}"),
            Self::Shape(what) => write!(f, "doc store has an unexpected shape at {what}"),
        }
    }
}

impl std::error::Error for DocError {}

impl notin_plugin::UserMessage for DocError {
    fn user_message(&self) -> String {
        match self {
            Self::Store(_) | Self::Codec(_) | Self::Shape(_) => {
                notin_i18n::tr!("errors-doc-damaged")
            }
        }
    }
}

/// What a drawing keeps of its places besides the bookmarks themselves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Places {
    /// Names of the points that have one.
    pub names: BTreeMap<BookmarkId, String>,
    /// Oldest first.
    pub zones: Vec<Zone>,
    /// Of deleted points and zones.
    pub traces: BTreeMap<BookmarkId, Trace>,
}

/// What a drawing can be searched by.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Words {
    pub places: Places,
    /// Markdown of the text boxes on its visible layers.
    pub texts: Vec<(TextBoxId, String)>,
}

impl Words {
    #[must_use]
    #[sismo::function("doc::words")]
    pub fn of(doc: &Doc) -> Self {
        Self {
            places: doc.places.clone(),
            texts: doc
                .layers
                .iter()
                .filter(|layer| layer.visible)
                .flat_map(|layer| &layer.texts)
                .filter(|text| !text.is_blank())
                .map(|text| (text.id, text.markdown.clone()))
                .collect(),
        }
    }

    /// The words in a saved document, without reading its ink.
    ///
    /// # Errors
    /// Corrupt bytes.
    #[sismo::function("doc::read_words")]
    pub fn read(snapshot: &[u8]) -> Result<Self, DocError> {
        let store = DocStore::from_snapshot(snapshot)?;
        Ok(Self {
            places: store.places(),
            texts: store.texts()?,
        })
    }
}

/// A drawing. Brush presets are interned into `brushes`; strokes carry
/// only a [`BrushId`] into that table and their own colour override.
#[derive(Debug)]
pub struct Doc {
    pub brushes: Vec<BrushPreset>,
    /// Bottom-to-top paint order. `layers[0]` renders first (below);
    /// `layers[last]` renders last (on top).
    pub layers: Vec<Layer>,
    /// Id of the layer new strokes commit into.
    pub active_layer: u32,
    pub next_layer_id: u32,
    /// Bookmarks pinned to this canvas. Flat list, order is insertion
    /// order (not z-sorted) — the pin overlay sorts by position / age
    /// at paint time. UUID ids mean cross-device merges never collide.
    pub bookmarks: Vec<Bookmark>,
    places: Places,
    tips: Tips,
    store: DocStore,
}

impl Default for Doc {
    fn default() -> Self {
        let store = match DocStore::seeded() {
            Ok(store) => store,
            Err(err) => {
                // The seed only touches containers this build created;
                // failure would mean the store itself is broken.
                tracing::error!("seed doc store: {err}");
                DocStore::unseeded()
            }
        };
        Self {
            brushes: Vec::new(),
            layers: vec![Layer::new(0, "Layer 1")],
            active_layer: 0,
            next_layer_id: 1,
            bookmarks: Vec::new(),
            places: Places::default(),
            tips: Tips::default(),
            store,
        }
    }
}

impl Clone for Doc {
    /// Deep copy: the clone owns an independent history.
    #[sismo::function("doc::clone")]
    fn clone(&self) -> Self {
        Self {
            brushes: self.brushes.clone(),
            layers: self.layers.clone(),
            active_layer: self.active_layer,
            next_layer_id: self.next_layer_id,
            bookmarks: self.bookmarks.clone(),
            places: self.places.clone(),
            tips: self.tips.clone(),
            store: self.store.fork(),
        }
    }
}

impl PartialEq for Doc {
    /// Compares the materialised state only; two docs with the same
    /// content but different histories are equal.
    #[sismo::function("doc::eq")]
    fn eq(&self, other: &Self) -> bool {
        self.brushes == other.brushes
            && self.layers == other.layers
            && self.active_layer == other.active_layer
            && self.next_layer_id == other.next_layer_id
            && self.bookmarks == other.bookmarks
            && self.places == other.places
            && self.tips == other.tips
    }
}

impl Doc {
    /// Rebuild a doc from bytes produced by [`Self::snapshot_bytes`].
    ///
    /// # Errors
    /// Corrupt bytes or a container shape this build does not read.
    #[sismo::function("doc::from_snapshot")]
    pub fn from_snapshot(bytes: &[u8]) -> Result<Self, DocError> {
        let store = DocStore::from_snapshot(bytes)?;
        let mut doc = Self {
            brushes: Vec::new(),
            layers: Vec::new(),
            active_layer: 0,
            next_layer_id: 0,
            bookmarks: Vec::new(),
            places: Places::default(),
            tips: Tips::default(),
            store,
        };
        doc.refresh()?;
        Ok(doc)
    }

    /// Full history + state, ready for [`Self::from_snapshot`].
    ///
    /// # Errors
    /// Store export failure.
    /// The snapshot to store, with the references it holds for the index.
    #[sismo::function("doc::saved_state")]
    pub fn saved_state(&self) -> Result<(Vec<u8>, crate::library::refs::Captured), DocError> {
        self.snapshot_bytes()
            .map(|bytes| (bytes, crate::library::refs::capture(self)))
    }

    #[sismo::function("doc::snapshot_bytes")]
    pub fn snapshot_bytes(&self) -> Result<Vec<u8>, DocError> {
        self.store.snapshot()
    }

    /// Opaque marker of everything this doc has seen. Hand it to
    /// another replica's [`Self::updates_since`] to get what is
    /// missing here.
    #[must_use]
    #[sismo::function("doc::version")]
    pub fn version(&self) -> Vec<u8> {
        self.store.version()
    }

    /// Whether two results of [`Self::version`] hold the same changes:
    /// compare them with this, not byte by byte.
    #[must_use]
    pub fn same_version(a: &[u8], b: &[u8]) -> bool {
        DocStore::same_version(a, b)
    }

    /// Changes this doc knows that a replica at `version` does not.
    ///
    /// # Errors
    /// Malformed `version` or store export failure.
    #[sismo::function("doc::updates_since")]
    pub fn updates_since(&self, version: &[u8]) -> Result<Vec<u8>, DocError> {
        self.store.updates_since(version)
    }

    /// Merge changes made on another replica and rebuild the
    /// materialised state.
    ///
    /// # Errors
    /// Corrupt bytes or a container shape this build does not read.
    #[sismo::function("doc::import_updates")]
    pub fn import_updates(&mut self, bytes: &[u8]) -> Result<(), DocError> {
        self.store.import(bytes)?;
        self.refresh()
    }

    #[sismo::function("doc::refresh")]
    fn refresh(&mut self) -> Result<(), DocError> {
        let state = self.store.materialize()?;
        self.brushes = state.brushes;
        self.layers = state.layers;
        self.active_layer = state.active_layer;
        self.next_layer_id = state.next_layer_id;
        self.bookmarks = state.bookmarks;
        self.places = state.places;
        self.tips = state.tips;
        Ok(())
    }

    /// The markdown body, for documents that are text. Empty for a
    /// drawing.
    #[must_use]
    #[sismo::function("doc::body")]
    pub fn body(&self) -> String {
        self.store.body()
    }

    /// Replace the markdown body; returns whether it changed. The store
    /// records the smallest edit, so two people typing merge per
    /// character.
    #[sismo::function("doc::set_body")]
    pub fn set_body(&mut self, text: &str) -> bool {
        match self.store.set_body(text) {
            Ok(changed) => changed,
            Err(err) => {
                tracing::error!("doc body update: {err}");
                false
            }
        }
    }

    /// The markdown body and the version it was read at.
    #[must_use]
    #[sismo::function("doc::body_view")]
    pub fn body_view(&self) -> BodyView {
        self.store.body_view()
    }

    /// Turn the body a reader saw as `base` into `text`, keeping what
    /// other devices typed since then. Returns the reader's new base,
    /// `None` when nothing changed.
    #[sismo::function("doc::edit_body")]
    pub fn edit_body(&mut self, base: &BodyView, text: &str) -> Option<BodyView> {
        match self.store.edit_body(base, text) {
            Ok(view) => view,
            Err(err) => {
                tracing::error!("doc body edit, replacing it whole: {err}");
                self.set_body(text).then(|| self.body_view())
            }
        }
    }

    /// Keep the body edits made on this device for [`Self::undo_body`].
    pub fn track_body_undo(&mut self) {
        self.store.track_body_undo();
    }

    /// Undo the last body edit made on this device, leaving what other
    /// devices typed. Returns whether there was one.
    #[sismo::function("doc::undo_body")]
    pub fn undo_body(&mut self) -> bool {
        self.store.undo_body().unwrap_or_else(|err| {
            tracing::error!("doc body undo: {err}");
            false
        })
    }

    /// Make again the last body edit undone on this device. Returns
    /// whether there was one.
    #[sismo::function("doc::redo_body")]
    pub fn redo_body(&mut self) -> bool {
        self.store.redo_body().unwrap_or_else(|err| {
            tracing::error!("doc body redo: {err}");
            false
        })
    }

    #[must_use]
    pub fn can_undo_body(&self) -> bool {
        self.store.can_undo_body()
    }

    #[must_use]
    pub fn can_redo_body(&self) -> bool {
        self.store.can_redo_body()
    }

    /// Records a plugin keeps here, merged per key with other devices.
    #[must_use]
    #[sismo::function("doc::records")]
    pub fn records(&self) -> Vec<(String, Vec<u8>)> {
        self.store.records()
    }

    /// Set the record `key`; returns whether it changed.
    #[sismo::function("doc::set_record")]
    pub fn set_record(&mut self, key: &str, bytes: &[u8]) -> bool {
        self.store.set_record(key, bytes).unwrap_or_else(|err| {
            tracing::error!("doc record update: {err}");
            false
        })
    }

    /// Remove the record `key`; returns whether it was there.
    #[sismo::function("doc::remove_record")]
    pub fn remove_record(&mut self, key: &str) -> bool {
        self.store.remove_record(key).unwrap_or_else(|err| {
            tracing::error!("doc record removal: {err}");
            false
        })
    }

    /// Record `op` in the store and mirror it into the materialised
    /// state. A store failure is logged and the materialised state
    /// still moves, so the user never loses the edit on screen.
    #[allow(clippy::needless_pass_by_value)] // callers hand the op over; it has landed once this returns
    #[sismo::function("doc::emit")]
    pub fn emit(&mut self, op: DocOp) {
        // Named here: the store and the fields go by the same entry.
        let entry = match &op {
            DocOp::SetStrokeTip { id, tip: Some(_) } => tips::new_entry(*id),
            _ => String::new(),
        };
        if let Err(err) = self.store.apply(&op, self, &entry) {
            tracing::error!("doc store apply: {err}");
        }
        if let DocOp::SetStrokeTip { id, tip } = op {
            match tip {
                Some(tip) => self.tips.set(id, tip, entry),
                None => self.tips.remove(id),
            }
            return;
        }
        self.apply(&op);
    }

    /// Apply a single op to the materialised state. Idempotent on the
    /// shapes that matter (duplicate `PushStroke`, duplicate
    /// `RegisterBrush`, repeated `SetActiveLayer` on the same id).
    #[allow(clippy::too_many_lines)]
    #[sismo::function("doc::apply")]
    fn apply(&mut self, op: &DocOp) {
        match op {
            DocOp::RegisterBrush { preset } => {
                if !self.brushes.iter().any(|b| b == preset) {
                    self.brushes.push(*preset);
                }
            }
            DocOp::PushStroke { layer_id, stroke } => {
                if self.find_stroke(stroke.id).is_none()
                    && let Some(layer) = self.layers.iter_mut().find(|l| l.id == *layer_id)
                {
                    layer.strokes.push(stroke.clone());
                }
            }
            DocOp::RemoveStroke { id } => {
                self.tips.remove(*id);
                for layer in &mut self.layers {
                    if let Some(pos) = layer.strokes.iter().position(|s| s.id == *id) {
                        layer.strokes.remove(pos);
                        return;
                    }
                }
            }
            DocOp::Clear => {
                self.tips.clear();
                self.layers.clear();
                self.layers.push(Layer::new(0, "Layer 1"));
                self.active_layer = 0;
                self.next_layer_id = 1;
            }
            DocOp::AddLayer { id, name } => {
                if !self.layers.iter().any(|l| l.id == *id) {
                    self.layers.push(Layer::new(*id, name.clone()));
                }
                self.next_layer_id = self.next_layer_id.max(id.saturating_add(1));
            }
            DocOp::RemoveLayer { id } => {
                if self.layers.len() <= 1 {
                    return;
                }
                let Some(idx) = self.layers.iter().position(|l| l.id == *id) else {
                    return;
                };
                for stroke in self.layers.remove(idx).strokes {
                    self.tips.remove(stroke.id);
                }
                if self.active_layer == *id {
                    let fallback = idx.min(self.layers.len().saturating_sub(1));
                    self.active_layer = self.layers[fallback].id;
                }
            }
            DocOp::SetActiveLayer { id } => {
                if self.layers.iter().any(|l| l.id == *id) {
                    self.active_layer = *id;
                }
            }
            DocOp::SetLayerVisible { id, visible } => {
                if let Some(l) = self.layers.iter_mut().find(|l| l.id == *id) {
                    l.visible = *visible;
                }
            }
            DocOp::SetLayerLocked { id, locked } => {
                if let Some(l) = self.layers.iter_mut().find(|l| l.id == *id) {
                    l.locked = *locked;
                }
            }
            DocOp::SetLayerOpacity { id, opacity } => {
                if let Some(l) = self.layers.iter_mut().find(|l| l.id == *id) {
                    l.opacity = opacity.clamp(0.0, 1.0);
                }
            }
            DocOp::RenameLayer { id, name } => {
                if let Some(l) = self.layers.iter_mut().find(|l| l.id == *id) {
                    l.name.clone_from(name);
                }
            }
            DocOp::MoveLayer { id, to } => {
                if let Some((from, to)) = self.layer_move(*id, *to) {
                    let layer = self.layers.remove(from);
                    self.layers.insert(to, layer);
                }
            }
            DocOp::AddBookmark { bookmark } => {
                if !self.bookmarks.iter().any(|b| b.id == bookmark.id) {
                    self.bookmarks.push(bookmark.clone());
                }
            }
            DocOp::UpdateBookmark {
                id,
                body,
                refs,
                color,
                updated_at,
            } => {
                if let Some(bm) = self.bookmarks.iter_mut().find(|b| b.id == *id) {
                    bm.body.clone_from(body);
                    bm.refs.clone_from(refs);
                    bm.color = *color;
                    bm.updated_at = *updated_at;
                }
            }
            DocOp::DeleteBookmark { id } => {
                if let Some(pos) = self.bookmarks.iter().position(|b| b.id == *id) {
                    self.bookmarks.remove(pos);
                }
            }
            DocOp::StickBookmark { id, to } => {
                if let Some(bm) = self.bookmarks.iter_mut().find(|b| b.id == *id) {
                    bm.stuck_to = *to;
                }
            }
            DocOp::AddText { layer_id, text } => {
                if self.text(text.id).is_none()
                    && let Some(layer) = self.layers.iter_mut().find(|l| l.id == *layer_id)
                {
                    layer.texts.push(text.clone());
                }
            }
            DocOp::UpdateText {
                id,
                markdown,
                color,
            } => {
                if let Some(text) = self.text_mut(*id) {
                    text.markdown.clone_from(markdown);
                    text.color = *color;
                }
            }
            DocOp::SetTextFrame { id, frame } => {
                if let Some(text) = self.text_mut(*id) {
                    text.frame = *frame;
                }
            }
            DocOp::DeleteText { id } => {
                for layer in &mut self.layers {
                    if let Some(pos) = layer.texts.iter().position(|t| t.id == *id) {
                        layer.texts.remove(pos);
                        return;
                    }
                }
            }
            DocOp::AddImage { layer_id, image } => {
                if self.image(image.id).is_none()
                    && let Some(layer) = self.layers.iter_mut().find(|l| l.id == *layer_id)
                {
                    layer.images.push(image.clone());
                }
            }
            DocOp::SetImageFrame { id, frame, height } => {
                if let Some(image) = self.image_mut(*id) {
                    image.frame = *frame;
                    image.height = *height;
                }
            }
            DocOp::DeleteImage { id } => {
                for layer in &mut self.layers {
                    if let Some(pos) = layer.images.iter().position(|i| i.id == *id) {
                        layer.images.remove(pos);
                        return;
                    }
                }
            }
            DocOp::SetStrokeFix { id, fix } => {
                if let Some(stroke) = self.stroke_mut(*id) {
                    stroke.fix = *fix;
                }
            }
            DocOp::SetStrokeShape { id, shape } => {
                if let Some(stroke) = self.stroke_mut(*id) {
                    stroke.shape.clone_from(shape);
                }
            }
            DocOp::MoveStroke { id, dx, dy } => {
                if let Some(stroke) = self.stroke_mut(*id) {
                    stroke.translate(*dx, *dy);
                }
            }
            DocOp::SetStroke { stroke: next } => {
                if let Some(stroke) = self.stroke_mut(next.id) {
                    stroke.clone_from(next);
                }
            }
            DocOp::NamePoint { id, name } => {
                if name.is_empty() {
                    self.places.names.remove(id);
                } else {
                    self.places.names.insert(*id, name.clone());
                }
            }
            DocOp::PutZone { zone } => {
                match self.places.zones.iter_mut().find(|z| z.id == zone.id) {
                    Some(held) => held.clone_from(zone),
                    None => self.places.zones.push(zone.clone()),
                }
            }
            DocOp::DeleteZone { id } => self.places.zones.retain(|z| z.id != *id),
            DocOp::SetTrace { id, trace } => match trace {
                Some(trace) => {
                    self.places.traces.insert(*id, trace.clone());
                }
                None => {
                    self.places.traces.remove(id);
                }
            },
            // Lands in `emit`, which names its entry.
            DocOp::SetStrokeTip { .. } => {}
        }
    }

    /// Produce the op list that undoes `op` when applied in order.
    /// Must be called *before* `op` lands in [`Self::emit`] — LWW
    /// variants read the previous value from the current state.
    ///
    /// Empty vec = non-invertible in isolation. `RegisterBrush` is the
    /// canonical case: `BrushId` is positional and removing an entry
    /// would renumber every later stroke's brush pointer, so palette
    /// registrations are additive forever.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    #[sismo::function("doc::inverse_before_apply")]
    pub fn inverse_before_apply(&self, op: &DocOp) -> Vec<DocOp> {
        match op {
            DocOp::RegisterBrush { .. } => Vec::new(),
            DocOp::PushStroke { stroke, .. } => vec![DocOp::RemoveStroke { id: stroke.id }],
            DocOp::RemoveStroke { id } => self
                .locate_stroke(*id)
                .map(|(layer_id, stroke)| {
                    DocOp::push_stroke(layer_id, stroke, self.tip(*id)).collect()
                })
                .unwrap_or_default(),
            DocOp::Clear => {
                let mut ops: Vec<DocOp> = Vec::new();
                let had_zero = self.layers.iter().any(|l| l.id == 0);
                for layer in &self.layers {
                    // Clear re-seeds a lone `Layer { id: 0, "Layer 1" }`.
                    // Skip adding id==0 when the prior state also had
                    // it — the apply arm is a no-op on duplicate ids
                    // but, more importantly, we must not rely on
                    // AddLayer resetting the name back to the prior
                    // value (no rename op exists yet).
                    if layer.id != 0 {
                        ops.push(DocOp::AddLayer {
                            id: layer.id,
                            name: layer.name.clone(),
                        });
                    }
                    ops.push(DocOp::SetLayerVisible {
                        id: layer.id,
                        visible: layer.visible,
                    });
                    ops.push(DocOp::SetLayerLocked {
                        id: layer.id,
                        locked: layer.locked,
                    });
                    ops.push(DocOp::SetLayerOpacity {
                        id: layer.id,
                        opacity: layer.opacity,
                    });
                    for stroke in &layer.strokes {
                        ops.extend(DocOp::push_stroke(
                            layer.id,
                            stroke.clone(),
                            self.tip(stroke.id),
                        ));
                    }
                    for text in &layer.texts {
                        ops.push(DocOp::AddText {
                            layer_id: layer.id,
                            text: text.clone(),
                        });
                    }
                    for image in &layer.images {
                        ops.push(DocOp::AddImage {
                            layer_id: layer.id,
                            image: image.clone(),
                        });
                    }
                }
                if !had_zero {
                    // The clear-seeded default layer was not in the
                    // prior state — strip it after rebuilding so the
                    // post-undo layer list matches exactly.
                    ops.push(DocOp::RemoveLayer { id: 0 });
                }
                ops.push(DocOp::SetActiveLayer {
                    id: self.active_layer,
                });
                // `next_layer_id` cannot be fully restored — no op
                // targets it directly. Future AddLayer calls will
                // reuse higher ids than before, which is harmless
                // because layer ids are not user-visible identifiers.
                ops
            }
            DocOp::AddLayer { id, .. } => vec![DocOp::RemoveLayer { id: *id }],
            DocOp::RemoveLayer { id } => {
                let Some(layer) = self.layer(*id) else {
                    return Vec::new();
                };
                let mut ops = vec![
                    DocOp::AddLayer {
                        id: *id,
                        name: layer.name.clone(),
                    },
                    DocOp::SetLayerVisible {
                        id: *id,
                        visible: layer.visible,
                    },
                    DocOp::SetLayerLocked {
                        id: *id,
                        locked: layer.locked,
                    },
                    DocOp::SetLayerOpacity {
                        id: *id,
                        opacity: layer.opacity,
                    },
                ];
                for stroke in &layer.strokes {
                    ops.extend(DocOp::push_stroke(*id, stroke.clone(), self.tip(stroke.id)));
                }
                for text in &layer.texts {
                    ops.push(DocOp::AddText {
                        layer_id: *id,
                        text: text.clone(),
                    });
                }
                for image in &layer.images {
                    ops.push(DocOp::AddImage {
                        layer_id: *id,
                        image: image.clone(),
                    });
                }
                // AddLayer puts it on top; back to where it was.
                if let Some(index) = self.layer_index(*id) {
                    ops.push(DocOp::MoveLayer {
                        id: *id,
                        to: u32::try_from(index).unwrap_or(u32::MAX),
                    });
                }
                if self.active_layer == *id {
                    // RemoveLayer's apply arm moves `active_layer` to
                    // a neighbour. Restoring the removed layer must
                    // also restore the active pointer.
                    ops.push(DocOp::SetActiveLayer { id: *id });
                }
                ops
            }
            DocOp::SetActiveLayer { .. } => vec![DocOp::SetActiveLayer {
                id: self.active_layer,
            }],
            DocOp::SetLayerVisible { id, .. } => self
                .layer(*id)
                .map(|l| {
                    vec![DocOp::SetLayerVisible {
                        id: *id,
                        visible: l.visible,
                    }]
                })
                .unwrap_or_default(),
            DocOp::SetLayerLocked { id, .. } => self
                .layer(*id)
                .map(|l| {
                    vec![DocOp::SetLayerLocked {
                        id: *id,
                        locked: l.locked,
                    }]
                })
                .unwrap_or_default(),
            DocOp::SetLayerOpacity { id, .. } => self
                .layer(*id)
                .map(|l| {
                    vec![DocOp::SetLayerOpacity {
                        id: *id,
                        opacity: l.opacity,
                    }]
                })
                .unwrap_or_default(),
            DocOp::RenameLayer { id, .. } => self
                .layer(*id)
                .map(|l| {
                    vec![DocOp::RenameLayer {
                        id: *id,
                        name: l.name.clone(),
                    }]
                })
                .unwrap_or_default(),
            DocOp::MoveLayer { id, .. } => self
                .layer_index(*id)
                .map(|from| {
                    vec![DocOp::MoveLayer {
                        id: *id,
                        to: u32::try_from(from).unwrap_or(u32::MAX),
                    }]
                })
                .unwrap_or_default(),
            DocOp::AddBookmark { bookmark } => {
                vec![DocOp::DeleteBookmark { id: bookmark.id }]
            }
            DocOp::DeleteBookmark { id } => self
                .bookmark(*id)
                .map(|bm| {
                    vec![DocOp::AddBookmark {
                        bookmark: bm.clone(),
                    }]
                })
                .unwrap_or_default(),
            DocOp::UpdateBookmark { id, .. } => self
                .bookmark(*id)
                .map(|bm| {
                    vec![DocOp::UpdateBookmark {
                        id: *id,
                        body: bm.body.clone(),
                        refs: bm.refs.clone(),
                        color: bm.color,
                        updated_at: bm.updated_at,
                    }]
                })
                .unwrap_or_default(),
            DocOp::StickBookmark { id, .. } => self
                .bookmark(*id)
                .map(|bm| {
                    vec![DocOp::StickBookmark {
                        id: *id,
                        to: bm.stuck_to,
                    }]
                })
                .unwrap_or_default(),
            DocOp::AddText { text, .. } => vec![DocOp::DeleteText { id: text.id }],
            DocOp::UpdateText { id, .. } => self
                .text(*id)
                .map(|text| {
                    vec![DocOp::UpdateText {
                        id: *id,
                        markdown: text.markdown.clone(),
                        color: text.color,
                    }]
                })
                .unwrap_or_default(),
            DocOp::SetTextFrame { id, .. } => self
                .text(*id)
                .map(|text| {
                    vec![DocOp::SetTextFrame {
                        id: *id,
                        frame: text.frame,
                    }]
                })
                .unwrap_or_default(),
            DocOp::DeleteText { id } => self
                .locate_text(*id)
                .map(|(layer_id, text)| {
                    vec![DocOp::AddText {
                        layer_id,
                        text: text.clone(),
                    }]
                })
                .unwrap_or_default(),
            DocOp::AddImage { image, .. } => vec![DocOp::DeleteImage { id: image.id }],
            DocOp::SetImageFrame { id, .. } => self
                .image(*id)
                .map(|image| {
                    vec![DocOp::SetImageFrame {
                        id: *id,
                        frame: image.frame,
                        height: image.height,
                    }]
                })
                .unwrap_or_default(),
            DocOp::DeleteImage { id } => self
                .locate_image(*id)
                .map(|(layer_id, image)| {
                    vec![DocOp::AddImage {
                        layer_id,
                        image: image.clone(),
                    }]
                })
                .unwrap_or_default(),
            DocOp::SetStrokeFix { id, .. } => self
                .find_stroke(*id)
                .map(|stroke| {
                    vec![DocOp::SetStrokeFix {
                        id: *id,
                        fix: stroke.fix,
                    }]
                })
                .unwrap_or_default(),
            DocOp::SetStrokeShape { id, .. } => self
                .find_stroke(*id)
                .map(|stroke| {
                    vec![DocOp::SetStrokeShape {
                        id: *id,
                        shape: stroke.shape.clone(),
                    }]
                })
                .unwrap_or_default(),
            DocOp::MoveStroke { id, dx, dy } => vec![DocOp::MoveStroke {
                id: *id,
                dx: -dx,
                dy: -dy,
            }],
            DocOp::SetStroke { stroke } => self
                .find_stroke(stroke.id)
                .map(|stroke| {
                    vec![DocOp::SetStroke {
                        stroke: stroke.clone(),
                    }]
                })
                .unwrap_or_default(),
            DocOp::NamePoint { id, .. } => vec![DocOp::NamePoint {
                id: *id,
                name: self.point_name(*id).unwrap_or_default().to_owned(),
            }],
            DocOp::PutZone { zone } => vec![
                self.zone(zone.id)
                    .map_or(DocOp::DeleteZone { id: zone.id }, |zone| DocOp::PutZone {
                        zone: zone.clone(),
                    }),
            ],
            DocOp::DeleteZone { id } => self
                .zone(*id)
                .map(|zone| vec![DocOp::PutZone { zone: zone.clone() }])
                .unwrap_or_default(),
            DocOp::SetTrace { id, .. } => vec![DocOp::SetTrace {
                id: *id,
                trace: self.trace(*id).cloned(),
            }],
            DocOp::SetStrokeTip { id, .. } => vec![DocOp::SetStrokeTip {
                id: *id,
                tip: self.tip(*id),
            }],
        }
    }

    /// `(layer_id, text)` for the text box carrying `id`.
    #[must_use]
    pub fn locate_text(&self, id: TextBoxId) -> Option<(u32, &TextBox)> {
        self.layers.iter().find_map(|layer| {
            layer
                .texts
                .iter()
                .find(|t| t.id == id)
                .map(|text| (layer.id, text))
        })
    }

    #[must_use]
    pub fn text(&self, id: TextBoxId) -> Option<&TextBox> {
        self.locate_text(id).map(|(_, text)| text)
    }

    fn text_mut(&mut self, id: TextBoxId) -> Option<&mut TextBox> {
        self.layers
            .iter_mut()
            .find_map(|layer| layer.texts.iter_mut().find(|t| t.id == id))
    }

    /// `(layer_id, image)` for the image carrying `id`.
    #[must_use]
    pub fn locate_image(&self, id: ImageBoxId) -> Option<(u32, &ImageBox)> {
        self.layers.iter().find_map(|layer| {
            layer
                .images
                .iter()
                .find(|i| i.id == id)
                .map(|image| (layer.id, image))
        })
    }

    #[must_use]
    pub fn image(&self, id: ImageBoxId) -> Option<&ImageBox> {
        self.locate_image(id).map(|(_, image)| image)
    }

    fn image_mut(&mut self, id: ImageBoxId) -> Option<&mut ImageBox> {
        self.layers
            .iter_mut()
            .find_map(|layer| layer.images.iter_mut().find(|i| i.id == id))
    }

    /// Immutable lookup of a bookmark by id.
    #[must_use]
    pub fn bookmark(&self, id: BookmarkId) -> Option<&Bookmark> {
        self.bookmarks.iter().find(|b| b.id == id)
    }

    /// Bookmarks pinned to this doc, flat list in insertion order.
    #[must_use]
    pub fn bookmarks(&self) -> &[Bookmark] {
        &self.bookmarks
    }

    /// Names of points, zones, and what deleted ones left.
    #[must_use]
    pub const fn places(&self) -> &Places {
        &self.places
    }

    /// Where the tip of `point` is: with the stroke it is stuck to, if any.
    #[must_use]
    #[sismo::function("doc::point_position")]
    pub fn point_position(&self, point: &Bookmark) -> crate::bookmark::WorldPoint {
        let Some(anchor) = point.stuck_to else {
            return point.anchor;
        };
        let Some(stroke) = self.find_stroke(anchor.stroke) else {
            return point.anchor;
        };
        let points = stroke.display_points();
        let Some(first) = points.first() else {
            return point.anchor;
        };
        let (min_x, min_y) = points
            .iter()
            .fold((first.x, first.y), |(ax, ay), p| (ax.min(p.x), ay.min(p.y)));
        crate::bookmark::WorldPoint::new(
            min_x + anchor.offset_in_bbox.0,
            min_y + anchor.offset_in_bbox.1,
        )
    }

    /// The tip highlight `id` was drawn with. `None` for other ink, and for
    /// highlights from before it was kept.
    #[must_use]
    pub fn tip(&self, id: StrokeId) -> Option<HighlighterTip> {
        self.tips.get(id)
    }

    /// What point `id` is called, when it has a name.
    #[must_use]
    pub fn point_name(&self, id: BookmarkId) -> Option<&str> {
        self.places.names.get(&id).map(String::as_str)
    }

    /// Zones, oldest first.
    #[must_use]
    pub fn zones(&self) -> &[Zone] {
        &self.places.zones
    }

    #[must_use]
    pub fn zone(&self, id: BookmarkId) -> Option<&Zone> {
        self.places.zones.iter().find(|zone| zone.id == id)
    }

    /// Every point, then every zone.
    pub fn place_ids(&self) -> impl Iterator<Item = BookmarkId> {
        self.bookmarks
            .iter()
            .map(|bookmark| bookmark.id)
            .chain(self.places.zones.iter().map(|zone| zone.id))
    }

    /// What the deleted point or zone `id` left behind.
    #[must_use]
    pub fn trace(&self, id: BookmarkId) -> Option<&Trace> {
        self.places.traces.get(&id)
    }

    /// Everything deleted places left behind.
    pub fn traces(&self) -> impl Iterator<Item = (BookmarkId, &Trace)> {
        self.places.traces.iter().map(|(id, trace)| (*id, trace))
    }

    /// Remove every point and zone, without leaving a trace of them.
    #[sismo::function("doc::forget_places")]
    pub fn forget_places(&mut self) {
        let mut ops: Vec<DocOp> = Vec::new();
        ops.extend(
            self.bookmarks
                .iter()
                .map(|b| DocOp::DeleteBookmark { id: b.id }),
        );
        ops.extend(self.places.names.keys().map(|id| DocOp::NamePoint {
            id: *id,
            name: String::new(),
        }));
        ops.extend(
            self.places
                .zones
                .iter()
                .map(|z| DocOp::DeleteZone { id: z.id }),
        );
        ops.extend(self.places.traces.keys().map(|id| DocOp::SetTrace {
            id: *id,
            trace: None,
        }));
        for op in ops {
            self.emit(op);
        }
    }

    /// `(layer_id, cloned_stroke)` for the stroke carrying `id`.
    #[must_use]
    #[sismo::function("doc::locate_stroke")]
    pub fn locate_stroke(&self, id: StrokeId) -> Option<(u32, Stroke)> {
        for layer in &self.layers {
            if let Some(stroke) = layer.strokes.iter().find(|s| s.id == id) {
                return Some((layer.id, stroke.clone()));
            }
        }
        None
    }

    /// Insert `preset` if not already registered and return its
    /// [`BrushId`]. Deduping by structural equality keeps identical
    /// palette entries from bloating the registry when a doc is loaded
    /// and edited across sessions.
    /// `None` once the registry holds `u16::MAX` presets, which no real
    /// document reaches.
    #[sismo::function("doc::register_brush")]
    pub fn register_brush(&mut self, preset: BrushPreset) -> Option<BrushId> {
        if let Some(idx) = self.brushes.iter().position(|b| *b == preset) {
            return u16::try_from(idx).ok().map(BrushId);
        }
        let id = BrushId(u16::try_from(self.brushes.len()).ok()?);
        self.emit(DocOp::RegisterBrush { preset });
        Some(id)
    }

    #[must_use]
    pub fn preset(&self, id: BrushId) -> Option<&BrushPreset> {
        self.brushes.get(id.0 as usize)
    }

    /// Append a fully-formed stroke into the active layer, assigning
    /// it a fresh UUID. Returns the assigned id so callers can update
    /// the spatial index.
    /// # Panics
    /// If `active_layer` doesn't refer to an existing layer — invariant
    /// upheld by [`Self::set_active_layer`] and [`Self::remove_layer`].
    pub fn push_stroke(
        &mut self,
        brush: BrushId,
        color: [u8; 4],
        points: Vec<crate::brush::InkPoint>,
    ) -> StrokeId {
        let id = StrokeId::new_v4();
        let layer_id = self.active_layer;
        assert!(
            self.layer(layer_id).is_some(),
            "active_layer must refer to an existing layer"
        );
        let stroke = Stroke {
            id,
            brush,
            color,
            cap_start: crate::brush::CapStyle::Round,
            cap_end: crate::brush::CapStyle::Round,
            points,
            fix: None,
            shape: None,
        };
        self.emit(DocOp::PushStroke { layer_id, stroke });
        id
    }

    /// Re-insert a pre-built stroke into `layer_id`, respecting its
    /// `id`. Returns `false` if the layer is missing.
    pub fn insert_stroke_into(&mut self, layer_id: u32, stroke: Stroke) -> bool {
        if self.layer(layer_id).is_none() {
            return false;
        }
        self.emit(DocOp::PushStroke { layer_id, stroke });
        true
    }

    /// Mint a fresh stroke id without pushing anything.
    #[must_use]
    #[allow(clippy::unused_self)]
    pub fn allocate_stroke_id(&self) -> StrokeId {
        StrokeId::new_v4()
    }

    #[must_use]
    pub fn find_stroke(&self, id: StrokeId) -> Option<&Stroke> {
        self.layers
            .iter()
            .find_map(|layer| layer.strokes.iter().find(|s| s.id == id))
    }

    fn stroke_mut(&mut self, id: StrokeId) -> Option<&mut Stroke> {
        self.layers
            .iter_mut()
            .find_map(|layer| layer.strokes.iter_mut().find(|s| s.id == id))
    }

    /// Remove the stroke with `id` from whichever layer holds it.
    /// Preserves within-layer ordering.
    pub fn remove_stroke(&mut self, id: StrokeId) -> Option<Stroke> {
        let snapshot = self.find_stroke(id)?.clone();
        self.emit(DocOp::RemoveStroke { id });
        Some(snapshot)
    }

    /// Reset to a single empty layer.
    pub fn clear(&mut self) {
        self.emit(DocOp::Clear);
    }

    /// Add a new empty layer at the top of the paint order (topmost)
    /// and return its id.
    pub fn add_layer(&mut self, name: impl Into<String>) -> u32 {
        let id = self.next_layer_id;
        self.emit(DocOp::AddLayer {
            id,
            name: name.into(),
        });
        id
    }

    /// Remove the layer with `id`, unless it is the only layer.
    /// Reassigns `active_layer` to a neighbour if the removed layer
    /// was active. Returns the removed layer (with its strokes) so
    /// the caller can purge derived state.
    pub fn remove_layer(&mut self, id: u32) -> Option<Layer> {
        if self.layers.len() <= 1 {
            return None;
        }
        let snapshot = self.layer(id)?.clone();
        self.emit(DocOp::RemoveLayer { id });
        Some(snapshot)
    }

    #[must_use]
    pub fn layer(&self, id: u32) -> Option<&Layer> {
        self.layers.iter().find(|l| l.id == id)
    }

    /// Paint-order position of layer `id` (`0` = bottom).
    #[must_use]
    pub fn layer_index(&self, id: u32) -> Option<usize> {
        self.layers.iter().position(|l| l.id == id)
    }

    /// `(from, to)` positions of a [`DocOp::MoveLayer`] of layer `id` to
    /// `to`, `None` when it does not move.
    fn layer_move(&self, id: u32, to: u32) -> Option<(usize, usize)> {
        let from = self.layer_index(id)?;
        let last = self.layers.len() - 1;
        let to = usize::try_from(to).map_or(last, |to| to.min(last));
        (from != to).then_some((from, to))
    }

    pub fn layer_mut(&mut self, id: u32) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|l| l.id == id)
    }

    /// Set the active layer if `id` refers to an existing layer.
    /// Returns `true` on success.
    pub fn set_active_layer(&mut self, id: u32) -> bool {
        if self.layer(id).is_none() {
            return false;
        }
        self.emit(DocOp::SetActiveLayer { id });
        true
    }

    /// Toggle layer visibility. Returns `false` if `id` is unknown.
    pub fn set_layer_visible(&mut self, id: u32, visible: bool) -> bool {
        if self.layer(id).is_none() {
            return false;
        }
        self.emit(DocOp::SetLayerVisible { id, visible });
        true
    }

    /// Toggle layer edit lock. Returns `false` if `id` is unknown.
    pub fn set_layer_locked(&mut self, id: u32, locked: bool) -> bool {
        if self.layer(id).is_none() {
            return false;
        }
        self.emit(DocOp::SetLayerLocked { id, locked });
        true
    }

    /// Set layer paint-time opacity (clamped `[0.0, 1.0]`). Returns
    /// `false` if `id` is unknown.
    pub fn set_layer_opacity(&mut self, id: u32, opacity: f32) -> bool {
        if self.layer(id).is_none() {
            return false;
        }
        self.emit(DocOp::SetLayerOpacity { id, opacity });
        true
    }

    /// Flat iterator over every committed stroke across all layers in
    /// paint order (bottom layer first, then insertion order within).
    pub fn strokes(&self) -> impl Iterator<Item = &Stroke> {
        self.layers.iter().flat_map(|l| l.strokes.iter())
    }

    /// Count of committed strokes across every layer.
    #[must_use]
    pub fn stroke_count(&self) -> usize {
        self.layers.iter().map(|l| l.strokes.len()).sum()
    }

    /// Nothing written on it: no strokes, text, images, points or zones.
    #[must_use]
    #[sismo::function("doc::is_blank")]
    pub fn is_blank(&self) -> bool {
        self.bookmarks.is_empty()
            && self.places.zones.is_empty()
            && self
                .layers
                .iter()
                .all(|l| l.strokes.is_empty() && l.texts.is_empty() && l.images.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bookmark::{SourceRef, StrokeAnchor, WorldPoint};
    use crate::brush::InkPoint;
    use crate::place::Frame;

    /// `to` receives what `from` has that it lacks.
    fn sync(from: &Doc, to: &mut Doc) {
        let updates = from.updates_since(&to.version()).expect("updates");
        to.import_updates(&updates).expect("import");
    }

    #[test]
    fn body_undo_takes_back_only_what_was_typed_here() {
        let mut here = Doc::default();
        here.track_body_undo();
        let mut there =
            Doc::from_snapshot(&here.snapshot_bytes().expect("snapshot")).expect("open");
        assert!(here.set_body("hola"));
        sync(&here, &mut there);
        assert!(there.set_body("hola mundo"));
        sync(&there, &mut here);
        assert_eq!(here.body(), "hola mundo");

        assert!(here.undo_body());
        assert_eq!(here.body(), " mundo");
        assert!(!here.can_undo_body());
        assert!(here.redo_body());
        assert_eq!(here.body(), "hola mundo");
    }

    #[test]
    fn body_undo_leaves_records_alone() {
        let mut doc = Doc::default();
        doc.track_body_undo();
        doc.set_body("texto");
        doc.set_record("key", &[1]);
        assert!(doc.undo_body());
        assert_eq!(doc.body(), "");
        assert_eq!(doc.records(), vec![("key".to_owned(), vec![1])]);
    }

    #[test]
    fn nothing_to_undo_without_tracking() {
        let mut doc = Doc::default();
        doc.set_body("texto");
        assert!(!doc.can_undo_body());
        assert!(!doc.undo_body());
        assert_eq!(doc.body(), "texto");
    }

    /// A canvas written before points had names and there were zones.
    const BEFORE_PLACES: &[u8] = include_bytes!("doc/fixtures/canvas_v1.bin");

    fn zone(name: &str) -> Zone {
        Zone {
            id: BookmarkId::new_v4(),
            frame: (1.0, 2.0, 30.0, 40.0).into(),
            name: name.to_owned(),
            note: String::new(),
            color: None,
            created_at: 5,
            updated_at: 5,
        }
    }

    #[test]
    fn a_canvas_from_before_places_opens_identical() {
        let doc = Doc::from_snapshot(BEFORE_PLACES).expect("open");
        let read = format!(
            "{:#?}\n{:#?}\n{:#?}\n{} {}\n",
            doc.brushes, doc.layers, doc.bookmarks, doc.active_layer, doc.next_layer_id
        );
        assert_eq!(read, include_str!("doc/fixtures/canvas_v1.txt"));
        assert_eq!(doc.places, Places::default());
    }

    /// [`BEFORE_PLACES`] with a named point, a zone and a trace, after a
    /// version that knows none of them drew a stroke on it, deleted its
    /// other point and saved.
    const EDITED_BEFORE_PLACES: &[u8] =
        include_bytes!("doc/fixtures/canvas_places_edited_by_v1.bin");

    #[test]
    fn a_version_without_places_keeps_them() {
        let before = Doc::from_snapshot(BEFORE_PLACES).expect("open");
        let doc = Doc::from_snapshot(EDITED_BEFORE_PLACES).expect("open");
        assert_eq!(doc.stroke_count(), before.stroke_count() + 1);
        assert_eq!(doc.bookmarks, before.bookmarks[..1]);
        assert_eq!(doc.point_name(doc.bookmarks[0].id), Some("Cae la presión"));
        let zone = doc.zone(BookmarkId([7; 16])).expect("zone");
        assert_eq!(
            (zone.name.as_str(), zone.note.as_str(), zone.color),
            ("Ciclo del agua", "nota", Some([46, 138, 87, 255]))
        );
        assert_eq!(zone.frame, (1.0, 2.0, 30.0, 40.0).into());
        assert_eq!(doc.trace(BookmarkId([9; 16])).expect("trace").name, "Nube");
        let read = Words::read(EDITED_BEFORE_PLACES).expect("read");
        assert_eq!(read, Words::of(&doc));
    }

    #[test]
    fn places_survive_saving_and_syncing_both_ways() {
        let mut here = Doc::from_snapshot(BEFORE_PLACES).expect("open");
        let mut there = here.clone();
        let point = here.bookmarks[0].id;
        let marks = here.bookmarks.clone();
        here.emit(DocOp::NamePoint {
            id: point,
            name: "Cae la presión".into(),
        });
        let made = zone("Ciclo del agua");
        here.emit(DocOp::PutZone { zone: made.clone() });
        let gone = BookmarkId::new_v4();
        here.emit(DocOp::SetTrace {
            id: gone,
            trace: Some(Trace {
                name: "Nube".into(),
                frame: (3.0, 4.0, 3.0, 4.0).into(),
            }),
        });
        assert_eq!(
            here.bookmarks, marks,
            "what older versions read is untouched"
        );
        let saved = Doc::from_snapshot(&here.snapshot_bytes().expect("save")).expect("open");
        assert_eq!(saved, here);
        sync(&here, &mut there);
        assert_eq!(there, here);
        // Different things of one zone changed on two devices both stay.
        here.emit(DocOp::PutZone {
            zone: Zone {
                name: "Ciclo".into(),
                ..made.clone()
            },
        });
        there.emit(DocOp::PutZone {
            zone: Zone {
                color: Some([1, 2, 3, 255]),
                ..made.clone()
            },
        });
        sync(&here, &mut there);
        sync(&there, &mut here);
        assert_eq!(here, there);
        let zone = here.zone(made.id).expect("zone");
        assert_eq!(
            (zone.name.as_str(), zone.color),
            ("Ciclo", Some([1, 2, 3, 255]))
        );
    }

    #[test]
    fn every_change_of_a_place_can_be_taken_back() {
        let mut doc = Doc::from_snapshot(BEFORE_PLACES).expect("open");
        let made = zone("Ciclo");
        let point = doc.bookmarks[0].id;
        let trace = Trace {
            name: "x".into(),
            frame: Frame::default(),
        };
        let ops = [
            DocOp::PutZone { zone: made.clone() },
            DocOp::PutZone {
                zone: Zone {
                    color: Some([9; 4]),
                    note: "nota".into(),
                    ..made.clone()
                },
            },
            DocOp::DeleteZone { id: made.id },
            DocOp::NamePoint {
                id: point,
                name: "Uno".into(),
            },
            DocOp::SetTrace {
                id: point,
                trace: Some(trace),
            },
        ];
        for op in ops {
            let before = doc.clone();
            let inverse = doc.inverse_before_apply(&op);
            doc.emit(op);
            let after = doc.clone();
            assert_ne!(after, before);
            for op in inverse {
                doc.emit(op);
            }
            assert_eq!(doc, before);
            let stored = Doc::from_snapshot(&doc.snapshot_bytes().expect("save")).expect("open");
            assert_eq!(stored, before, "the store went back too");
            doc = after;
        }
    }

    #[test]
    fn places_a_newer_version_wrote_do_not_keep_a_canvas_closed() {
        let mut doc = Doc::from_snapshot(BEFORE_PLACES).expect("open");
        doc.store.scramble_places();
        doc.refresh().expect("opens");
        assert_eq!(doc.places, Places::default());
        doc.emit(DocOp::PutZone { zone: zone("a") });
        let back = Doc::from_snapshot(&doc.snapshot_bytes().expect("save")).expect("open");
        assert_eq!(back.zones().len(), 1);
    }

    fn point(x: f32, y: f32) -> InkPoint {
        InkPoint::new(x, y, 0, 0, 0)
    }

    #[test]
    fn snapshot_round_trips_every_kind_of_content() {
        let mut d = Doc::default();
        let bid = d.register_brush(BrushPreset::pen()).expect("brush slot");
        let sid = d.push_stroke(bid, [1, 2, 3, 4], vec![point(0.0, 0.0)]);
        let l2 = d.add_layer("L2");
        d.set_active_layer(l2);
        d.set_layer_visible(l2, false);
        d.set_layer_locked(l2, true);
        d.set_layer_opacity(l2, 0.5);
        d.push_stroke(bid, [9; 4], vec![point(1.0, 2.0)]);
        let bm = BookmarkId::new_v4();
        d.emit(DocOp::AddBookmark {
            bookmark: Bookmark::new(bm, WorldPoint::new(3.0, 4.0), 10),
        });
        d.emit(DocOp::AddText {
            layer_id: 0,
            text: TextBox {
                id: TextBoxId::new_v4(),
                frame: crate::text_box::TextFrame::at(1.0, 1.0),
                markdown: "hola".into(),
                color: [0, 0, 0, 255],
            },
        });
        d.emit(DocOp::AddImage {
            layer_id: 0,
            image: ImageBox {
                id: ImageBoxId::new_v4(),
                frame: crate::text_box::TextFrame::at(2.0, 2.0),
                height: 50.0,
                asset: "a.png".into(),
                source: None,
            },
        });

        let bytes = d.snapshot_bytes().unwrap();
        let back = Doc::from_snapshot(&bytes).unwrap();
        assert_eq!(back, d);
        assert!(back.find_stroke(sid).is_some());
        assert_eq!(back.active_layer, l2);
        assert_eq!(back.next_layer_id, d.next_layer_id);
        assert_eq!(back.bookmark(bm).unwrap().anchor, WorldPoint::new(3.0, 4.0));
    }

    #[test]
    fn concurrent_edits_converge_in_either_order() {
        let mut a = Doc::default();
        let base = a.snapshot_bytes().unwrap();
        let mut b = Doc::from_snapshot(&base).unwrap();
        let va = a.version();
        let vb = b.version();

        let brush_a = a.register_brush(BrushPreset::pen()).expect("brush slot");
        let sa = a.push_stroke(brush_a, [1; 4], vec![point(0.0, 0.0)]);
        let brush_b = b.register_brush(BrushPreset::marker()).expect("brush slot");
        let sb = b.push_stroke(brush_b, [2; 4], vec![point(5.0, 5.0)]);
        let lb = b.add_layer("from b");

        let from_a = a.updates_since(&vb).unwrap();
        let from_b = b.updates_since(&va).unwrap();
        a.import_updates(&from_b).unwrap();
        b.import_updates(&from_a).unwrap();

        assert_eq!(a, b);
        assert!(a.find_stroke(sa).is_some());
        assert!(a.find_stroke(sb).is_some());
        assert!(a.layer(lb).is_some());
        assert_eq!(a.brushes.len(), 2);
    }

    /// The same changes that arrived in another order.
    #[test]
    fn the_order_changes_arrive_in_does_not_make_another_version() {
        let base = Doc::default();
        let updates: Vec<Vec<u8>> = (0..24)
            .map(|n| {
                let mut other = base.clone();
                other.add_layer(format!("from {n}"));
                other.updates_since(&base.version()).unwrap()
            })
            .collect();
        let (mut a, mut b) = (base.clone(), base);
        for update in &updates {
            a.import_updates(update).unwrap();
        }
        for update in updates.iter().rev() {
            b.import_updates(update).unwrap();
        }
        assert_ne!(a.version(), b.version(), "the bytes follow the order");
        assert!(Doc::same_version(&a.version(), &b.version()));

        b.add_layer("one more");
        assert!(!Doc::same_version(&a.version(), &b.version()));
    }

    #[test]
    fn remote_removal_drops_the_stroke_here() {
        let mut a = Doc::default();
        let bid = a.register_brush(BrushPreset::pen()).expect("brush slot");
        let sid = a.push_stroke(bid, [1; 4], vec![point(0.0, 0.0)]);
        let mut b = Doc::from_snapshot(&a.snapshot_bytes().unwrap()).unwrap();
        let before = a.version();
        b.remove_stroke(sid);
        a.import_updates(&b.updates_since(&before).unwrap())
            .unwrap();
        assert!(a.find_stroke(sid).is_none());
        assert_eq!(a, b);
    }

    #[test]
    fn clone_is_an_independent_replica() {
        let mut a = Doc::default();
        let bid = a.register_brush(BrushPreset::pen()).expect("brush slot");
        let mut c = a.clone();
        let only_in_clone = c.push_stroke(bid, [1; 4], vec![point(0.0, 0.0)]);
        assert!(a.find_stroke(only_in_clone).is_none());
        let before = a.version();
        a.import_updates(&c.updates_since(&before).unwrap())
            .unwrap();
        assert!(a.find_stroke(only_in_clone).is_some());
    }

    #[test]
    fn register_dedupes() {
        let mut d = Doc::default();
        let a = d.register_brush(BrushPreset::pen()).expect("brush slot");
        let b = d.register_brush(BrushPreset::pen()).expect("brush slot");
        assert_eq!(a, b);
        assert_eq!(d.brushes.len(), 1);
    }

    #[test]
    fn strokes_iterator_flattens_layers() {
        let mut d = Doc::default();
        let bid = d.register_brush(BrushPreset::pen()).expect("brush slot");
        d.push_stroke(bid, [0; 4], vec![point(0.0, 0.0)]);
        let l2 = d.add_layer("Layer 2");
        d.set_active_layer(l2);
        d.push_stroke(bid, [0; 4], vec![point(1.0, 1.0)]);
        assert_eq!(d.strokes().count(), 2);
        assert_eq!(d.stroke_count(), 2);
    }

    #[test]
    fn add_and_switch_layer() {
        let mut d = Doc::default();
        let l2 = d.add_layer("Layer 2");
        assert!(d.set_active_layer(l2));
        assert_eq!(d.active_layer, l2);
        let bid = d.register_brush(BrushPreset::pen()).expect("brush slot");
        let sid = d.push_stroke(bid, [0, 0, 0, 255], vec![point(0.0, 0.0)]);
        assert!(d.layer(l2).unwrap().strokes.iter().any(|s| s.id == sid));
        assert!(d.layer(0).unwrap().strokes.is_empty());
    }

    #[test]
    fn remove_layer_keeps_at_least_one() {
        let mut d = Doc::default();
        assert!(d.remove_layer(0).is_none(), "cannot remove sole layer");
        let l2 = d.add_layer("Layer 2");
        assert!(d.remove_layer(l2).is_some());
        assert_eq!(d.layers.len(), 1);
        let back = Doc::from_snapshot(&d.snapshot_bytes().unwrap()).unwrap();
        assert_eq!(back, d);
    }

    fn layer_ids(d: &Doc) -> Vec<u32> {
        d.layers.iter().map(|l| l.id).collect()
    }

    #[test]
    fn layers_move_and_rename_in_store_and_state_alike() {
        let mut d = Doc::default();
        let l1 = d.add_layer("Layer 2");
        let l2 = d.add_layer("Layer 3");
        let mut replica = Doc::from_snapshot(&d.snapshot_bytes().unwrap()).unwrap();
        let since = replica.version();

        let ops = [
            DocOp::MoveLayer { id: l2, to: 0 },
            DocOp::RenameLayer {
                id: 0,
                name: "Fondo".into(),
            },
            DocOp::MoveLayer { id: l1, to: 99 },
        ];
        let mut undo = Vec::new();
        for op in ops {
            undo.push(d.inverse_before_apply(&op));
            d.emit(op);
        }
        assert_eq!(layer_ids(&d), vec![l2, 0, l1]);
        assert_eq!(d.layer(0).unwrap().name, "Fondo");

        let back = Doc::from_snapshot(&d.snapshot_bytes().unwrap()).unwrap();
        assert_eq!(back, d);
        replica
            .import_updates(&d.updates_since(&since).unwrap())
            .unwrap();
        assert_eq!(replica, d);

        for inverse in undo.into_iter().rev() {
            for op in inverse {
                d.emit(op);
            }
        }
        assert_eq!(layer_ids(&d), vec![0, l1, l2]);
        assert_eq!(d.layer(0).unwrap().name, "Layer 1");
    }

    #[test]
    fn removing_a_middle_layer_undoes_in_place() {
        let mut d = Doc::default();
        let l1 = d.add_layer("Layer 2");
        let l2 = d.add_layer("Layer 3");
        let op = DocOp::RemoveLayer { id: l1 };
        let inverse = d.inverse_before_apply(&op);
        d.emit(op);
        for op in inverse {
            d.emit(op);
        }
        assert_eq!(layer_ids(&d), vec![0, l1, l2]);
        let back = Doc::from_snapshot(&d.snapshot_bytes().unwrap()).unwrap();
        assert_eq!(layer_ids(&back), vec![0, l1, l2]);
    }

    #[test]
    fn clear_resets_store_and_state_alike() {
        let mut d = Doc::default();
        let bid = d.register_brush(BrushPreset::pen()).expect("brush slot");
        d.push_stroke(bid, [0; 4], vec![point(0.0, 0.0)]);
        d.add_layer("Layer 2");
        d.clear();
        assert_eq!(d.layers.len(), 1);
        assert_eq!(d.stroke_count(), 0);
        let back = Doc::from_snapshot(&d.snapshot_bytes().unwrap()).unwrap();
        assert_eq!(back, d);
    }

    #[test]
    fn bookmark_add_update_delete_roundtrip() {
        let mut d = Doc::default();
        let bid = BookmarkId::new_v4();
        d.emit(DocOp::AddBookmark {
            bookmark: Bookmark::new(bid, WorldPoint::new(10.0, 20.0), 1000),
        });
        assert_eq!(d.bookmarks().len(), 1);
        assert_eq!(d.bookmark(bid).unwrap().anchor, WorldPoint::new(10.0, 20.0));

        d.emit(DocOp::UpdateBookmark {
            id: bid,
            body: "hola".into(),
            refs: vec![SourceRef::External {
                url: "https://e.x".into(),
            }],
            color: Some([255, 0, 0, 255]),
            updated_at: 2000,
        });
        let after = d.bookmark(bid).unwrap();
        assert_eq!(after.body, "hola");
        assert_eq!(after.refs.len(), 1);
        assert_eq!(after.updated_at, 2000);
        let back = Doc::from_snapshot(&d.snapshot_bytes().unwrap()).unwrap();
        assert_eq!(back.bookmark(bid).unwrap().body, "hola");

        d.emit(DocOp::DeleteBookmark { id: bid });
        assert!(d.bookmark(bid).is_none());
        let back = Doc::from_snapshot(&d.snapshot_bytes().unwrap()).unwrap();
        assert!(back.bookmark(bid).is_none());
    }

    #[test]
    fn bookmark_add_delete_inverses_roundtrip() {
        let mut d = Doc::default();
        let bid = BookmarkId::new_v4();
        let add = DocOp::AddBookmark {
            bookmark: Bookmark::new(bid, WorldPoint::new(1.0, 2.0), 0),
        };
        let inv_add = d.inverse_before_apply(&add);
        d.emit(add);
        assert_eq!(inv_add, vec![DocOp::DeleteBookmark { id: bid }]);

        let del = DocOp::DeleteBookmark { id: bid };
        let inv_del = d.inverse_before_apply(&del);
        assert_eq!(
            inv_del,
            vec![DocOp::AddBookmark {
                bookmark: d.bookmark(bid).unwrap().clone()
            }]
        );
        d.emit(del);
        for op in inv_del {
            d.emit(op);
        }
        assert_eq!(d.bookmark(bid).unwrap().id, bid);
    }

    #[test]
    fn stick_bookmark_inverse_restores_previous_target() {
        let mut d = Doc::default();
        let bid = BookmarkId::new_v4();
        d.emit(DocOp::AddBookmark {
            bookmark: Bookmark::new(bid, WorldPoint::new(0.0, 0.0), 0),
        });
        let anchor = StrokeAnchor {
            stroke: StrokeId::new_v4(),
            offset_in_bbox: (3.0, 4.0),
        };
        let stick = DocOp::StickBookmark {
            id: bid,
            to: Some(anchor),
        };
        let inv = d.inverse_before_apply(&stick);
        d.emit(stick);
        assert_eq!(d.bookmark(bid).unwrap().stuck_to, Some(anchor));
        for op in inv {
            d.emit(op);
        }
        assert!(d.bookmark(bid).unwrap().stuck_to.is_none());
    }
    /// Two people typing in different places of the same note both keep
    /// their words after the exchange.
    #[test]
    fn body_edits_from_two_replicas_merge_per_character() {
        let mut a = Doc::default();
        assert!(a.set_body("hola mundo"));
        let mut b = Doc::from_snapshot(&a.snapshot_bytes().unwrap()).unwrap();
        assert_eq!(b.body(), "hola mundo");

        assert!(a.set_body("hola querido mundo"));
        assert!(b.set_body("hola mundo cruel"));
        let from_a = a.updates_since(&b.version()).unwrap();
        let from_b = b.updates_since(&a.version()).unwrap();
        a.import_updates(&from_b).unwrap();
        b.import_updates(&from_a).unwrap();
        assert_eq!(a.body(), "hola querido mundo cruel");
        assert_eq!(b.body(), a.body());
        assert!(!a.set_body(&a.body()), "same text is not an edit");
    }

    /// `a` with `b`'s edit of the same start imported.
    fn with_remote(start: &str, remote: &str) -> (Doc, BodyView) {
        let mut a = Doc::default();
        assert!(a.set_body(start));
        let mut b = Doc::from_snapshot(&a.snapshot_bytes().unwrap()).unwrap();
        let seen = a.body_view();
        assert!(b.set_body(remote));
        a.import_updates(&b.updates_since(&a.version()).unwrap())
            .unwrap();
        (a, seen)
    }

    /// Typing against a body another device changed since it was read
    /// keeps both edits instead of reverting the other one.
    #[test]
    fn an_edit_of_a_stale_body_keeps_what_arrived_meanwhile() {
        let (mut a, seen) = with_remote("hola mundo", "hola querido mundo");
        let view = a.edit_body(&seen, "hola mundo cruel").unwrap();
        assert_eq!(a.body(), "hola querido mundo cruel");
        assert_eq!(
            view.text, "hola mundo cruel",
            "the editor still holds its own text"
        );

        let view = a.edit_body(&view, "hola mundo cruel!").unwrap();
        assert_eq!(a.body(), "hola querido mundo cruel!");
        assert!(a.edit_body(&view, "hola mundo cruel!").is_none());
    }

    #[test]
    fn a_remote_deletion_and_a_local_insertion_both_stay() {
        let (mut a, seen) = with_remote("uno dos tres", "uno tres");
        a.edit_body(&seen, "cero uno dos tres").unwrap();
        assert_eq!(a.body(), "cero uno tres");
    }

    #[test]
    fn an_edit_of_the_current_body_is_a_plain_update() {
        let mut a = Doc::default();
        assert!(a.set_body("hola"));
        let seen = a.body_view();
        let view = a.edit_body(&seen, "hola mundo").unwrap();
        assert_eq!(a.body(), "hola mundo");
        assert_eq!(view, a.body_view());
        assert!(a.edit_body(&view, "hola mundo").is_none());
    }
}
