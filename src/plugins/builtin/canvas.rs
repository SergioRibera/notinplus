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
    KindInfo, Mark, OutlineIcon, OutlineNode, SearchQuery, SelectionSupport,
};
use wincode::{SchemaRead, SchemaWrite};

/// Kind id stored with every canvas.
pub const KIND: &str = "io.notein.canvas";
/// Create entry of a canvas.
pub const ENTRY_CANVAS: &str = "canvas";
/// Create entry of a scratch canvas (discarded unless saved).
pub const ENTRY_SCRATCH: &str = "scratch";
/// Create entry of a notebook beside another document.
pub const ENTRY_NOTEBOOK: &str = "notebook";
/// Paper of covers and exports of a canvas the user did not tint.
const UNTINTED_PAPER: [u8; 4] = [247, 245, 240, 255];

/// One layer, as the panel lists it.
#[derive(Clone, Debug, PartialEq, Eq, SchemaWrite, SchemaRead)]
pub struct LayerSummary {
    pub name: String,
    pub visible: bool,
}

/// A bookmark pinned on the canvas.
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
        self.body
            .lines()
            .map(|line| line.trim_start_matches('#').trim())
            .find(|line| !line.is_empty())
            .map_or_else(|| tr!("plugins-canvas-bookmark"), str::to_owned)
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

#[derive(Debug, Default)]
struct MarkIndex {
    docs: Vec<(DocId, String, Vec<CanvasMark>)>,
}

/// The canvas kind. Indexes bookmark bodies so search finds them.
#[derive(Debug, Default)]
pub struct CanvasKind {
    index: RwLock<MarkIndex>,
}

/// Bookmarks matching a query, read straight from the locked index.
pub struct MarkHits<'a> {
    index: RwLockReadGuard<'a, MarkIndex>,
    needle: String,
    doc: usize,
    mark: usize,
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
        while let Some((doc, name, marks)) = self.index.docs.get(self.doc) {
            while let Some(mark) = marks.get(self.mark) {
                self.mark += 1;
                if notin_plugin::fold(&mark.body).contains(&self.needle) {
                    return Some(Hit {
                        doc: Some(*doc),
                        anchor: CanvasAnchor {
                            bookmark: Some(mark.bookmark),
                            layer: None,
                        },
                        title: mark.title(),
                        snippet: tr!("plugins-canvas-hit-snippet", "name" => name.as_str()),
                        score: 1.0,
                    });
                }
            }
            self.doc += 1;
            self.mark = 0;
        }
        None
    }
}

impl CanvasKind {
    /// The canvas holding bookmark `bookmark`, if indexed.
    #[must_use]
    #[sismo::function("canvas_kind::doc_of_bookmark")]
    pub fn doc_of_bookmark(&self, bookmark: [u8; 16]) -> Option<DocId> {
        self.index
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .docs
            .iter()
            .find(|(_, _, marks)| marks.iter().any(|m| m.bookmark == bookmark))
            .map(|(doc, _, _)| *doc)
    }

    /// What bookmark `bookmark` says, if indexed.
    #[must_use]
    #[sismo::function("canvas_kind::body_of_bookmark")]
    pub fn body_of_bookmark(&self, bookmark: [u8; 16]) -> Option<String> {
        self.index
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .docs
            .iter()
            .flat_map(|(_, _, marks)| marks)
            .find(|m| m.bookmark == bookmark)
            .map(|m| m.body.clone())
    }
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
            index: self.index.read().unwrap_or_else(PoisonError::into_inner),
            needle: query.folded(),
            doc: 0,
            mark: 0,
        }
    }

    #[sismo::function("canvas_kind::index")]
    fn index(
        &self,
        doc: DocMeta<'_>,
        content: &CanvasContent,
        _attachment: Option<&[u8]>,
    ) -> IndexReport {
        let mut index = self.index.write().unwrap_or_else(PoisonError::into_inner);
        index.docs.retain(|(id, _, _)| *id != doc.id);
        if !content.marks.is_empty() {
            index
                .docs
                .push((doc.id, doc.name.to_owned(), content.marks.clone()));
            drop(index);
        }
        IndexReport::complete(1)
    }

    #[sismo::function("canvas_kind::forget")]
    fn forget(&self, doc: DocId) {
        self.index
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .docs
            .retain(|(id, _, _)| *id != doc);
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
                anchor: CanvasAnchor {
                    bookmark: Some(mark.bookmark),
                    layer: None,
                },
                title: mark.title(),
                snippet: mark.body.lines().skip(1).collect::<Vec<_>>().join(" "),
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
        match anchor.bookmark {
            Some(_) => ChipView::new(tr!("plugins-canvas-chip-bookmark", "name" => doc.name)),
            None => ChipView::new(doc.name),
        }
    }

    fn selection(&self) -> SelectionSupport {
        SelectionSupport::NONE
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
                    body: bookmark.body.clone(),
                    color: bookmark.color.map(|[r, g, b, _]| [r, g, b]),
                    updated_at: bookmark.updated_at,
                })
                .collect(),
        }
    }
}

/// Shortest pause between two cover renders of the same canvas.
const COVER_INTERVAL: std::time::Duration = std::time::Duration::from_secs(4);

static LAST_COVER: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<crate::library::ItemId, std::time::Instant>>,
> = std::sync::LazyLock::new(Default::default);

/// After a canvas was saved: refresh its summary (layers, bookmarks),
/// search index and, at most every few seconds, its cover. Runs on the
/// thread that saved it.
#[sismo::function("canvas_kind::after_save")]
pub fn after_save(item: crate::library::ItemId, content: &CanvasContent, snapshot: &[u8]) {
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
    crate::plugins::content::write(
        item,
        KIND,
        &notin_plugin::payload::Payload::to_bytes(content),
    );
    crate::plugins::content::index_blocking(item);
    if !due {
        return;
    }
    let Ok(handle) = crate::library::shared_blocking() else {
        return;
    };
    // Ink over another kind (PDF pages) saves through here too, but the
    // cover belongs to that kind: only a canvas is drawn from its strokes.
    let paper = match pollster::block_on(handle.lock()).item(item) {
        Some(found) if found.kind.is(KIND) => found.color.unwrap_or(UNTINTED_PAPER),
        _ => return,
    };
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
}
