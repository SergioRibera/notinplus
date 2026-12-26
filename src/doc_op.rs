//! Mutations of a stroke-canvas [`Doc`](crate::doc::Doc).
//!
//! Every edit the canvas makes is one of these values. The doc mirrors
//! it into its materialised state and its store, and the undo stack
//! keeps the inverse list computed before the op landed.

use crate::bookmark::{Bookmark, Rgba, SourceRef, StrokeAnchor, TimestampMs};
use crate::brush::{BrushPreset, HighlighterTip, Stroke};
use crate::ids::{BookmarkId, StrokeId};
use crate::image_box::{ImageBox, ImageBoxId};
use crate::place::{Trace, Zone};
use crate::text_box::{TextBox, TextBoxId, TextFrame};
use notin_beautify::{StrokeFix, StrokeShape};

/// Mutation the stroke canvas plugin understands.
///
/// Every variant round-trips through the wire codec and carries enough state
/// for a receiving replica to apply it deterministically. Layer ids
/// stay `u32` (library-scoped monotonic) until workspaces land in
/// Phase 4; stroke ids are UUIDs so cross-device merges never collide.
#[istmo::message]
#[derive(Clone, PartialEq, Debug)]
pub enum DocOp {
    RegisterBrush {
        preset: BrushPreset,
    },
    PushStroke {
        layer_id: u32,
        stroke: Stroke,
    },
    RemoveStroke {
        id: StrokeId,
    },
    Clear,
    AddLayer {
        id: u32,
        name: String,
    },
    RemoveLayer {
        id: u32,
    },
    SetActiveLayer {
        id: u32,
    },
    SetLayerVisible {
        id: u32,
        visible: bool,
    },
    SetLayerLocked {
        id: u32,
        locked: bool,
    },
    SetLayerOpacity {
        id: u32,
        opacity: f32,
    },
    /// Last writer wins.
    RenameLayer {
        id: u32,
        name: String,
    },
    /// Move layer `id` to paint-order position `to` (`0` = bottom); past
    /// the end means the top.
    MoveLayer {
        id: u32,
        to: u32,
    },
    /// Insert a bookmark. Full struct carried so a replay from the
    /// log is deterministic — no out-of-band state needed.
    AddBookmark {
        bookmark: Bookmark,
    },
    /// LWW on the mutable text + chip fields. `updated_at` travels
    /// alongside for display; merge order still falls back to the
    /// op's lamport stamp.
    UpdateBookmark {
        id: BookmarkId,
        body: String,
        refs: Vec<SourceRef>,
        color: Option<Rgba>,
        updated_at: TimestampMs,
    },
    DeleteBookmark {
        id: BookmarkId,
    },
    /// Set / clear the sticky stroke link. `None` promotes the pin to
    /// free world-coord mode; `Some(anchor)` repegs it to a stroke.
    StickBookmark {
        id: BookmarkId,
        to: Option<StrokeAnchor>,
    },
    /// Insert a text box on top of `layer_id`'s other texts.
    AddText {
        layer_id: u32,
        text: TextBox,
    },
    /// LWW on the body and its base colour.
    UpdateText {
        id: TextBoxId,
        markdown: String,
        color: [u8; 4],
    },
    /// Move, resize or rotate a text box.
    SetTextFrame {
        id: TextBoxId,
        frame: TextFrame,
    },
    DeleteText {
        id: TextBoxId,
    },
    /// Insert an image on top of `layer_id`'s other images.
    AddImage {
        layer_id: u32,
        image: ImageBox,
    },
    /// Move, resize or rotate an image.
    SetImageFrame {
        id: ImageBoxId,
        frame: TextFrame,
        height: f32,
    },
    DeleteImage {
        id: ImageBoxId,
    },
    /// Show stroke `id` as beautified handwriting, or raw with `None`.
    /// Last writer wins.
    SetStrokeFix {
        id: StrokeId,
        fix: Option<StrokeFix>,
    },
    /// Show stroke `id` as a figure, or as its ink with `None`. Last
    /// writer wins.
    SetStrokeShape {
        id: StrokeId,
        shape: Option<StrokeShape>,
    },
    /// Move stroke `id` by `(dx, dy)`: its ink and its correction together.
    MoveStroke {
        id: StrokeId,
        dx: f32,
        dy: f32,
    },
    /// Put `stroke` where the one with its id is, keeping its place in the
    /// layer.
    SetStroke {
        stroke: Stroke,
    },
    /// Call point `id` `name`; an empty one takes its name away.
    NamePoint {
        id: BookmarkId,
        name: String,
    },
    /// Put a zone where the one with its id is, or a new one.
    PutZone {
        zone: Zone,
    },
    DeleteZone {
        id: BookmarkId,
    },
    /// What a deleted place leaves behind; `None` when it is back.
    SetTrace {
        id: BookmarkId,
        trace: Option<Trace>,
    },
    /// Draw highlight `id` with `tip` wherever it is seen; `None` leaves it
    /// to the brushes of who looks. Goes before the stroke itself, and
    /// goes away with it.
    SetStrokeTip {
        id: StrokeId,
        tip: Option<HighlighterTip>,
    },
}

impl DocOp {
    /// Put `stroke` on `layer_id`, with the tip it is drawn with if it has
    /// one of its own.
    pub fn push_stroke(
        layer_id: u32,
        stroke: Stroke,
        tip: Option<HighlighterTip>,
    ) -> impl Iterator<Item = Self> {
        tip.map(|tip| Self::SetStrokeTip {
            id: stroke.id,
            tip: Some(tip),
        })
        .into_iter()
        .chain(std::iter::once(Self::PushStroke { layer_id, stroke }))
    }
}
