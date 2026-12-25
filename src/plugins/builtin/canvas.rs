//! The canvas kind: infinite ink canvases, scratch canvases and
//! notebooks beside another document.

use std::sync::{PoisonError, RwLock, RwLockReadGuard};

use freya::icons::lucide;
use notin_i18n::tr;
use notin_plugin::config::{ConfigEnumOption, ConfigField, ConfigValue};
use notin_plugin::create::{Created, CreationEntry, CreationError, CreationFlow, CreationRequest};
use notin_plugin::doc::{DocId, DocMeta};
use notin_plugin::kind::{
    ChipView, DocumentKind, ExportError, ExportFile, ExportValues, Hit, IndexReport, KindColor,
    KindInfo, Mark, OutlineIcon, OutlineNode, SearchQuery, SelectionSupport, Snapshot,
};
use wincode::{SchemaRead, SchemaWrite};

use crate::doc::Words;

mod places;

pub use places::{CanvasPlaces, Found, Place, first_line};

/// Kind id stored with every canvas.
pub const KIND: &str = "io.notein.canvas";
/// Create entry of a canvas.
pub const ENTRY_CANVAS: &str = "canvas";
/// Create entry of a scratch canvas (discarded unless saved).
pub const ENTRY_SCRATCH: &str = "scratch";
/// Create entry of a notebook beside another document.
pub const ENTRY_NOTEBOOK: &str = "notebook";
/// Paper of covers and exports of a canvas the user did not tint.
pub(crate) const UNTINTED_PAPER: [u8; 4] = [247, 245, 240, 255];

/// One layer, as the panel lists it.
#[derive(Clone, Debug, PartialEq, Eq, SchemaWrite, SchemaRead)]
pub struct LayerSummary {
    pub name: String,
    pub visible: bool,
}

/// A point or a zone of the canvas. `body` is its name over its note.
#[derive(Clone, Debug, PartialEq, Eq, SchemaWrite, SchemaRead)]
pub struct CanvasMark {
    pub bookmark: [u8; 16],
    pub body: String,
    pub color: Option<[u8; 3]>,
    pub updated_at: u64,
}

impl CanvasMark {
    /// First line of the body, or a generic title.
    #[must_use]
    pub fn title(&self) -> String {
        places::first_line(&self.body).unwrap_or_else(|| tr!("plugins-canvas-bookmark"))
    }
}

/// What the shell stores for a canvas: a summary of its ink document,
/// refreshed on every save.
#[derive(Clone, Debug, PartialEq, Eq, Default, SchemaWrite, SchemaRead)]
pub struct CanvasContent {
    pub layers: Vec<LayerSummary>,
    pub marks: Vec<CanvasMark>,
}

/// A place on a canvas.
#[derive(Clone, Debug, PartialEq, Eq, Default, SchemaWrite, SchemaRead)]
pub struct CanvasAnchor {
    pub bookmark: Option<[u8; 16]>,
    pub layer: Option<u32>,
}

/// The canvas kind. Indexes points and zones so search finds them.
#[derive(Debug, Default)]
pub struct CanvasKind {
    index: RwLock<Vec<CanvasPlaces>>,
}

/// Points and zones matching a query, read straight from the locked index.
pub struct MarkHits<'a> {
    index: RwLockReadGuard<'a, Vec<CanvasPlaces>>,
    needle: String,
    doc: usize,
    place: usize,
}

impl std::fmt::Debug for MarkHits<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MarkHits")
            .field("needle", &self.needle)
            .finish_non_exhaustive()
    }
}

impl Iterator for MarkHits<'_> {
    type Item = Hit<CanvasAnchor>;

    #[sismo::function("canvas_kind::mark_hits_next")]
    fn next(&mut self) -> Option<Self::Item> {
        while let Some(canvas) = self.index.get(self.doc) {
            let snippet = || tr!("plugins-canvas-hit-snippet", "name" => canvas.name.as_str());
            // The places, then the texts.
            while let Some(place) = canvas.places.get(self.place) {
                self.place += 1;
                if notin_plugin::fold(&place.text()).contains(&self.needle) {
                    return Some(Hit {
                        doc: Some(canvas.doc),
                        anchor: CanvasAnchor::place(place.id),
                        title: place.title(),
                        snippet: snippet(),
                        score: 1.0,
                    });
                }
            }
            while let Some(text) = canvas
                .texts
                .get(self.place.saturating_sub(canvas.places.len()))
            {
                self.place += 1;
                if text.folded.contains(&self.needle) {
                    return Some(Hit {
                        doc: Some(canvas.doc),
                        anchor: CanvasAnchor::place(text.id),
                        title: text.line_with(&self.needle),
                        snippet: snippet(),
                        score: 1.0,
                    });
                }
            }
            self.doc += 1;
            self.place = 0;
        }
        None
    }
}

impl CanvasAnchor {
    /// The point or zone `id`.
    #[must_use]
    pub const fn place(id: [u8; 16]) -> Self {
        Self {
            bookmark: Some(id),
            layer: None,
        }
    }
}

impl CanvasKind {
    fn read(&self) -> RwLockReadGuard<'_, Vec<CanvasPlaces>> {
        self.index.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// The canvas holding point or zone `id`, or that held it, if indexed.
    #[must_use]
    #[sismo::function("canvas_kind::doc_of_bookmark")]
    pub fn doc_of_bookmark(&self, id: [u8; 16]) -> Option<DocId> {
        self.read()
            .iter()
            .find(|canvas| canvas.find(id).is_some())
            .map(|canvas| canvas.doc)
    }

    /// What is known of point or zone `id`.
    #[must_use]
    #[sismo::function("canvas_kind::find_place")]
    pub fn find_place(&self, id: [u8; 16]) -> Option<Found> {
        self.read().iter().find_map(|canvas| canvas.find(id))
    }

    /// Points and zones of canvas `doc`.
    #[must_use]
    pub fn places_of(&self, doc: DocId) -> Vec<Place> {
        self.read()
            .iter()
            .find(|canvas| canvas.doc == doc)
            .map(|canvas| canvas.places.clone())
            .unwrap_or_default()
    }

    /// Index `content` with the names and zones the ink document keeps.
    #[sismo::function("canvas_kind::index_places")]
    pub fn index_places(&self, doc: DocMeta<'_>, content: &CanvasContent, stored: &Words) {
        let canvas = CanvasPlaces::new(doc.id, doc.name, content, stored);
        let mut index = self.index.write().unwrap_or_else(PoisonError::into_inner);
        index.retain(|held| held.doc != doc.id);
        if !canvas.is_empty() {
            index.push(canvas);
        }
    }
}

/// Half the width and height pictured around a point.
const AROUND_POINT: (f32, f32) = (220.0, 130.0);

/// Point or zone `id` of the canvas `item` as it is saved.
#[sismo::function("canvas_kind::picture_of")]
fn picture_of(
    item: crate::library::ItemId,
    id: crate::ids::BookmarkId,
    paper: ([u8; 4], notin_plugin::create::Paper),
) -> Option<Snapshot> {
    let doc = crate::library::bodies::read_doc(item)
        .inspect_err(|err| tracing::warn!("picture of {item}: {err}"))
        .ok()?;
    let (area, name) = if let Some(zone) = doc.zone(id) {
        (zone.frame.bounds(), zone.name.clone())
    } else {
        let at = doc.point_position(doc.bookmark(id)?);
        let (w, h) = AROUND_POINT;
        let name = doc.point_name(id).unwrap_or_default().to_owned();
        ((at.x - w, at.y - h, at.x + w, at.y + h), name)
    };
    let page = crate::readable::canvas_crop(doc, item, area, paper)?;
    Some(Snapshot {
        png: crate::readable::encode_page(&page, crate::readable::ImageFormat::Png)?,
        width: page.width_px,
        height: page.height_px,
        source: name,
    })
}

/// Names, zones, traces and texts the saved ink of `item` keeps.
fn stored_words(item: crate::library::ItemId) -> Words {
    crate::library::bodies::read_doc_bytes(item)
        .and_then(|bytes| {
            Words::read(&bytes)
                .inspect_err(|err| tracing::warn!("words of {item}: {err}"))
                .ok()
        })
        .unwrap_or_default()
}

impl DocumentKind for CanvasKind {
    type Anchor = CanvasAnchor;
    type Content = CanvasContent;
    type Hits<'a> = MarkHits<'a>;

    fn info(&self) -> KindInfo {
        KindInfo {
            id: KIND.into(),
            label: tr!("plugins-canvas-label").into(),
            plural: tr!("plugins-canvas-plural").into(),
            search_group: tr!("plugins-canvas-search-group").into(),
            icon: lucide::pen_line(),
            color: KindColor::Canvas,
            supports_ink: true,
            has_paper: true,
            attachment: None,
            shared_refs: false,
            tint: true,
            notebook: true,
            body: true,
            records: false,
        }
    }

    #[sismo::function("canvas_kind::search")]
    fn search<'a>(&'a self, query: &'a SearchQuery) -> MarkHits<'a> {
        MarkHits {
            index: self.read(),
            needle: query.folded(),
            doc: 0,
            place: 0,
        }
    }

    #[sismo::function("canvas_kind::index")]
    fn index(
        &self,
        doc: DocMeta<'_>,
        content: &CanvasContent,
        _attachment: Option<&[u8]>,
    ) -> IndexReport {
        let stored = stored_words(crate::library::ItemId(doc.id.0));
        self.index_places(doc, content, &stored);
        IndexReport::complete(1)
    }

    #[sismo::function("canvas_kind::forget")]
    fn forget(&self, doc: DocId) {
        self.index
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|canvas| canvas.doc != doc);
    }

    #[sismo::function("canvas_kind::outline")]
    fn outline(&self, content: &CanvasContent) -> Vec<OutlineNode<CanvasAnchor>> {
        let layers = content
            .layers
            .iter()
            .enumerate()
            .rev()
            .map(|(index, layer)| {
                let anchor = CanvasAnchor {
                    bookmark: None,
                    layer: u32::try_from(index).ok(),
                };
                OutlineNode::new(layer.name.clone(), Some(anchor))
                    .icon(OutlineIcon::Layer)
                    .meta(if layer.visible {
                        String::new()
                    } else {
                        tr!("plugins-canvas-layer-hidden")
                    })
            })
            .collect();
        vec![
            OutlineNode::new(tr!("plugins-canvas-outline-layers"), None)
                .icon(OutlineIcon::Section)
                .children(layers),
        ]
    }

    #[sismo::function("canvas_kind::marks")]
    fn marks(&self, content: &CanvasContent) -> Vec<Mark<CanvasAnchor>> {
        content
            .marks
            .iter()
            .map(|mark| Mark {
                anchor: CanvasAnchor::place(mark.bookmark),
                title: mark.title(),
                snippet: mark
                    .body
                    .lines()
                    .skip(1)
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .collect::<Vec<_>>()
                    .join(" "),
                color: mark.color,
                updated_at: mark.updated_at,
            })
            .collect()
    }

    #[sismo::function("canvas_kind::summary")]
    fn summary(&self, content: &CanvasContent) -> Option<String> {
        match content.marks.len() {
            0 => None,
            n => Some(tr!("plugins-canvas-summary", "count" => n)),
        }
    }

    #[sismo::function("canvas_kind::chip")]
    fn chip(&self, doc: DocMeta<'_>, anchor: &CanvasAnchor) -> ChipView {
        let Some(id) = anchor.bookmark else {
            return ChipView::new(doc.name);
        };
        match self.find_place(id) {
            Some(Found::Here(place)) => ChipView::new(
                place
                    .name
                    .or_else(|| places::first_line(&place.note))
                    .unwrap_or_else(|| {
                        if place.zone.is_some() {
                            tr!("plugins-canvas-chip-zone", "name" => doc.name)
                        } else {
                            tr!("plugins-canvas-chip-bookmark", "name" => doc.name)
                        }
                    }),
            ),
            Some(Found::Gone(trace)) if trace.name.is_empty() => {
                ChipView::broken(tr!("plugins-canvas-chip-gone", "name" => doc.name))
            }
            Some(Found::Gone(trace)) => {
                ChipView::broken(tr!("plugins-canvas-chip-gone", "name" => trace.name))
            }
            // Not indexed yet, or written by a version that left no trace.
            None => ChipView::new(tr!("plugins-canvas-chip-bookmark", "name" => doc.name)),
        }
    }

    fn selection(&self) -> SelectionSupport {
        SelectionSupport::NONE
    }

    fn snapshots(&self) -> bool {
        true
    }

    /// The part a zone covers, or what surrounds a point, on its paper.
    #[sismo::function("canvas_kind::snapshot")]
    fn snapshot(
        &self,
        doc: DocMeta<'_>,
        _content: &CanvasContent,
        _attachment: Option<&[u8]>,
        anchor: &CanvasAnchor,
    ) -> Vec<Snapshot> {
        let item = crate::library::ItemId(doc.id.0);
        let paper = (doc.tint.unwrap_or(UNTINTED_PAPER), doc.paper);
        anchor
            .bookmark
            .and_then(|id| picture_of(item, crate::ids::BookmarkId(id), paper))
            .into_iter()
            .collect()
    }

    fn creation_entries(&self) -> Vec<CreationEntry> {
        vec![
            CreationEntry::new(
                ENTRY_CANVAS,
                tr!("plugins-canvas-label"),
                lucide::pen_line(),
                KindColor::Canvas,
            )
            .subtitle(tr!("plugins-canvas-entry-canvas"))
            .starter(0)
            .named(),
            CreationEntry::new(
                ENTRY_SCRATCH,
                tr!("plugins-canvas-scratch"),
                lucide::pencil(),
                KindColor::Scratch,
            )
            .subtitle(tr!("plugins-canvas-entry-scratch"))
            .flow(CreationFlow::Launch),
            CreationEntry::new(
                ENTRY_NOTEBOOK,
                tr!("plugins-canvas-notebook"),
                lucide::notebook_pen(),
                KindColor::Canvas,
            )
            .subtitle(tr!("plugins-canvas-entry-notebook"))
            .flow(CreationFlow::Launch),
        ]
    }

    #[sismo::function("canvas_kind::create")]
    fn create(
        &self,
        entry: &str,
        request: CreationRequest<'_>,
    ) -> Result<Created<CanvasContent>, CreationError> {
        if entry != ENTRY_CANVAS {
            return Err(CreationError::UnknownEntry(entry.to_owned()));
        }
        let name = if request.name.trim().is_empty() {
            tr!("plugins-canvas-label")
        } else {
            request.name.trim().to_owned()
        };
        Ok(Created {
            name,
            content: CanvasContent {
                layers: vec![LayerSummary {
                    name: tr!("plugins-canvas-ink-layer"),
                    visible: true,
                }],
                marks: Vec::new(),
            },
            attachment: None,
        })
    }

    #[sismo::function("canvas_kind::launch")]
    fn launch(&self, entry: &str) {
        match entry {
            ENTRY_SCRATCH => {
                crate::space::open(
                    crate::library::TabTarget::Scratch(crate::library::ScratchId::fresh()),
                    crate::space::OpenHint::Focused,
                );
            }
            ENTRY_NOTEBOOK => {
                crate::flows::pickers::document_picker(crate::flows::pickers::Purpose::NotebookFor);
            }
            _ => {}
        }
    }

    #[sismo::function("canvas_kind::without_marks")]
    fn without_marks(&self, content: &mut CanvasContent) {
        content.marks.clear();
    }

    #[sismo::function("canvas_kind::export")]
    fn exports(&self) -> bool {
        true
    }

    #[sismo::function("canvas_kind::export_fields")]
    fn export_fields(
        &self,
        _doc: DocMeta<'_>,
        _content: &CanvasContent,
        _attachment: Option<&[u8]>,
    ) -> Vec<ConfigField> {
        let images = || {
            [
                ConfigValue::String(export::PNG.into()),
                ConfigValue::String(export::JPG.into()),
            ]
        };
        vec![
            ConfigField::choice(
                export::FORMAT,
                &tr!("export-format"),
                [
                    ConfigEnumOption::new(export::PDF, tr!("export-format-pdf")),
                    ConfigEnumOption::new(export::PNG, tr!("export-format-png")),
                    ConfigEnumOption::new(export::JPG, tr!("export-format-jpg")),
                ],
                export::PDF,
            )
            .help(&tr!("export-canvas-text-hint")),
            ConfigField::choice(
                export::BACKGROUND,
                &tr!("export-background"),
                [
                    ConfigEnumOption::new(export::PAPER, tr!("export-background-paper")),
                    ConfigEnumOption::new(export::NONE, tr!("export-background-none")),
                ],
                export::PAPER,
            )
            .only_when(export::FORMAT, [ConfigValue::String(export::PNG.into())]),
            ConfigField::choice(
                export::SCALE,
                &tr!("export-scale"),
                [
                    ConfigEnumOption::new("1", tr!("export-scale-1")),
                    ConfigEnumOption::new("2", tr!("export-scale-2")),
                    ConfigEnumOption::new("3", tr!("export-scale-3")),
                ],
                "2",
            )
            .only_when(export::FORMAT, images()),
        ]
    }

    #[sismo::function("canvas_kind::export_with")]
    fn export_with(
        &self,
        doc: DocMeta<'_>,
        _content: &CanvasContent,
        _attachment: Option<&[u8]>,
        values: &ExportValues,
    ) -> Result<Vec<ExportFile>, ExportError> {
        use crate::readable::{CanvasRender, ImageFormat, canvas_pdf, canvas_pixels, encode_page};
        let item = crate::library::ItemId(doc.id.0);
        let paper = doc.tint.unwrap_or(UNTINTED_PAPER);
        let nothing = || ExportError::Failed(tr!("export-nothing"));
        let format = match values.str_or(export::FORMAT, export::PDF) {
            export::PNG => ImageFormat::Png,
            export::JPG => ImageFormat::Jpg,
            _ => {
                let bytes = canvas_pdf(item, paper, doc.paper).ok_or_else(nothing)?;
                return Ok(vec![ExportFile::new("pdf", "application/pdf", bytes)]);
            }
        };
        // JPEG has no transparency: it always gets the paper.
        let transparent = format == ImageFormat::Png
            && values.str_or(export::BACKGROUND, export::PAPER) == export::NONE;
        let scale: f32 =
            values
                .str_or(export::SCALE, "2")
                .parse()
                .map_err(|_| ExportError::BadOption {
                    key: export::SCALE.into(),
                    reason: tr!("export-failed"),
                })?;
        let render = CanvasRender {
            paper: (!transparent).then_some((paper, doc.paper)),
            scale: crate::readable::PAGE_SCALE * scale,
        };
        let page = canvas_pixels(item, render).ok_or_else(nothing)?;
        let bytes =
            encode_page(&page, format).ok_or_else(|| ExportError::Failed(tr!("export-failed")))?;
        Ok(vec![ExportFile::new(
            format.extension(),
            format.mime(),
            bytes,
        )])
    }
}

/// Option keys and values of the export sheet.
mod export {
    pub(super) const FORMAT: &str = "format";
    pub(super) const PDF: &str = "pdf";
    pub(super) const PNG: &str = "png";
    pub(super) const JPG: &str = "jpg";
    pub(super) const BACKGROUND: &str = "background";
    pub(super) const PAPER: &str = "paper";
    pub(super) const NONE: &str = "none";
    pub(super) const SCALE: &str = "scale";
}

impl CanvasContent {
    /// Summary of an ink document.
    #[must_use]
    #[sismo::function("canvas_kind::content_of")]
    pub fn of(doc: &crate::doc::Doc) -> Self {
        Self {
            layers: doc
                .layers
                .iter()
                .map(|layer| LayerSummary {
                    name: layer.name.clone(),
                    visible: layer.visible,
                })
                .collect(),
            marks: doc
                .bookmarks()
                .iter()
                .map(|bookmark| CanvasMark {
                    bookmark: bookmark.id.0,
                    body: places::named_note(
                        doc.point_name(bookmark.id).unwrap_or_default(),
                        &bookmark.body,
                    ),
                    color: bookmark.color.map(|[r, g, b, _]| [r, g, b]),
                    updated_at: bookmark.updated_at,
                })
                .chain(doc.zones().iter().map(|zone| CanvasMark {
                    bookmark: zone.id.0,
                    body: places::named_note(&zone.name, &zone.note),
                    color: zone.color.map(|[r, g, b, _]| [r, g, b]),
                    updated_at: zone.updated_at,
                }))
                .collect(),
        }
    }
}

/// Shortest pause between two cover renders of the same canvas.
const COVER_INTERVAL: std::time::Duration = std::time::Duration::from_secs(4);

static LAST_COVER: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<crate::library::ItemId, std::time::Instant>>,
> = std::sync::LazyLock::new(Default::default);

/// After a canvas was saved: refresh its summary (layers, points, zones),
/// search index and, at most every few seconds, its cover. Runs on the
/// thread that saved it.
#[sismo::function("canvas_kind::after_save")]
pub fn after_save(
    item: crate::library::ItemId,
    content: &CanvasContent,
    words: &Words,
    snapshot: &[u8],
) {
    let due = {
        let mut last = LAST_COVER.lock().unwrap_or_else(PoisonError::into_inner);
        let now = std::time::Instant::now();
        let due = last
            .get(&item)
            .is_none_or(|at| now.duration_since(*at) >= COVER_INTERVAL);
        if due {
            last.insert(item, now);
        }
        due
    };
    let Ok(handle) = crate::library::shared_blocking() else {
        return;
    };
    let found = pollster::block_on(handle.lock()).item(item).cloned();
    // Ink over another kind (PDF pages) saves through here too, but the
    // index and the cover belong to that kind: only a canvas has its own
    // places and is drawn from its strokes.
    let canvas = found.filter(|found| found.kind.is(KIND));
    if let Some(found) = canvas.as_ref().filter(|found| found.trashed.is_none()) {
        crate::plugins::builtin::canvas_kind().index_places(
            crate::plugins::content::meta(found),
            content,
            words,
        );
    }
    crate::plugins::content::write(
        item,
        KIND,
        &notin_plugin::payload::Payload::to_bytes(content),
    );
    let Some(found) = canvas else {
        crate::plugins::content::index_blocking(item);
        return;
    };
    if !due {
        return;
    }
    let paper = found.color.unwrap_or(UNTINTED_PAPER);
    let Ok(doc) = crate::doc::Doc::from_snapshot(snapshot) else {
        return;
    };
    let cover = crate::thumbnail::canvas(&doc, item, paper);
    let mut lib = pollster::block_on(handle.lock());
    if let Err(err) = pollster::block_on(lib.set_item_thumbnail(item, cover)) {
        tracing::error!("cover {item}: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Places;
    use crate::ids::BookmarkId;
    use crate::place::{Frame, Trace, Zone};

    fn mark(body: &str) -> CanvasMark {
        CanvasMark {
            bookmark: [1; 16],
            body: body.to_owned(),
            color: None,
            updated_at: 0,
        }
    }

    #[test]
    fn search_walks_bookmarks_of_every_canvas() {
        let kind = CanvasKind::default();
        let content = CanvasContent {
            layers: Vec::new(),
            marks: vec![mark("# Adopción\nde hijos"), mark("Otra cosa")],
        };
        let meta = DocMeta {
            id: DocId([2; 16]),
            name: "Mapa",
            updated_at: 0,
            tint: None,
            paper: notin_plugin::create::Paper::default(),
        };
        kind.index(meta, &content, None);
        let query = SearchQuery::new("ADOP", 10);
        let hits: Vec<_> = kind.search(&query).collect();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Adopción");
        kind.forget(DocId([2; 16]));
        assert_eq!(kind.search(&query).count(), 0);
    }

    const META: DocMeta<'static> = DocMeta {
        id: DocId([3; 16]),
        name: "Agua",
        updated_at: 0,
        tint: None,
        paper: notin_plugin::create::Paper::Blank,
    };

    fn words() -> Words {
        Words {
            places: places(),
            texts: vec![(
                crate::text_box::TextBoxId([6; 16]),
                "# Notas\n\nEl **evaporador** toma calor".to_owned(),
            )],
        }
    }

    fn places() -> Places {
        Places {
            names: [(BookmarkId([1; 16]), "Cae la presión".to_owned())].into(),
            zones: vec![Zone {
                id: BookmarkId([4; 16]),
                frame: Frame::between((0.0, 0.0), (50.0, 40.0)),
                name: "Ciclo".to_owned(),
                note: String::new(),
                color: Some([1, 2, 3, 255]),
                created_at: 0,
                updated_at: 0,
            }],
            traces: [(
                BookmarkId([5; 16]),
                Trace {
                    name: "Nube".to_owned(),
                    frame: Frame::default(),
                },
            )]
            .into(),
        }
    }

    #[test]
    fn a_name_is_the_title_and_the_note_keeps_its_own_text() {
        let kind = CanvasKind::default();
        let content = CanvasContent {
            layers: Vec::new(),
            marks: vec![mark("Cae la presión\n\nSube el aire")],
        };
        kind.index_places(META, &content, &words());
        let Some(Found::Here(point)) = kind.find_place([1; 16]) else {
            panic!("the point is there");
        };
        assert_eq!(point.title(), "Cae la presión");
        assert_eq!(point.note, "Sube el aire");
        let label = |id| kind.chip(META, &CanvasAnchor::place(id));
        assert_eq!(label([1; 16]).label, "Cae la presión");
        assert_eq!(label([4; 16]).label, "Ciclo");
        assert!(label([5; 16]).broken && label([5; 16]).label.contains("Nube"));
        assert_eq!(kind.doc_of_bookmark([5; 16]), Some(META.id));
        assert_eq!(kind.places_of(META.id).len(), 2);
    }

    #[test]
    fn a_summary_an_older_version_wrote_loses_no_zone() {
        // It lists the point without its name, and no zone.
        let content = CanvasContent {
            layers: Vec::new(),
            marks: vec![mark("Sube el aire")],
        };
        let kind = CanvasKind::default();
        kind.index_places(META, &content, &words());
        let titles: Vec<_> = kind.places_of(META.id).iter().map(Place::title).collect();
        assert_eq!(titles, ["Cae la presión", "Ciclo"]);
        let query = SearchQuery::new("ciclo", 10);
        assert_eq!(kind.search(&query).count(), 1);
    }

    #[test]
    fn the_texts_of_a_canvas_are_found_by_the_line_that_says_it() {
        let kind = CanvasKind::default();
        kind.index_places(META, &CanvasContent::default(), &words());
        let query = SearchQuery::new("EVAPORADOR toma", 10);
        let hits: Vec<_> = kind.search(&query).collect();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "El evaporador toma calor");
        assert_eq!(hits[0].anchor, CanvasAnchor::place([6; 16]));
        assert!(kind.find_place([6; 16]).is_none(), "it is no place");
    }

    #[test]
    fn the_summary_reads_the_same_in_a_version_without_zones() {
        let mut doc = crate::doc::Doc::default();
        doc.emit(crate::doc_op::DocOp::PutZone {
            zone: places().zones.remove(0),
        });
        let content = CanvasContent::of(&doc);
        assert_eq!(content.marks.len(), 1);
        assert_eq!(content.marks[0].title(), "Ciclo");
        assert_eq!(content.marks[0].bookmark, [4; 16]);
    }
}
