//! The Nota kind.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLockReadGuard};

use freya::icons::lucide;
use freya_markdown_editor::document::{Document, HeadingRef};
use notin_sdk::bookmark::SourceRef;
use notin_sdk::config::{ConfigEnumOption, ConfigField, ConfigValue};
use notin_sdk::create::{
    Created, CreationEntry, CreationError, CreationRequest, ImportPreview, ImportedFile,
};
use notin_sdk::doc::{DocId, DocMeta};
use notin_sdk::kind::{
    ActionEffect, ChipView, DocumentKind, ExportError, ExportFile, ExportValues, Hit, IndexReport,
    KindAction, KindColor, KindInfo, OutlineIcon, OutlineNode, Quote, SearchQuery,
};
use notin_sdk::services::Host;
use notin_sdk::text::Folded;
use notin_sdk::tr;
use wincode::{SchemaRead, SchemaWrite};

use crate::anchor::NoteAnchor;
use crate::index::{IndexedNote, NotesIndex};
use crate::{IMPORT_EXTENSIONS, IMPORT_MIME_TYPES, import_name};

/// Kind id stored with every note.
pub const KIND: &str = "io.notein.note";
/// Create entry of a note.
pub const ENTRY_NOTE: &str = "note";
/// Create entry of a markdown import.
pub const ENTRY_IMPORT_MARKDOWN: &str = "import-markdown";
/// Document action: copy the note as markdown.
pub const ACTION_COPY_MARKDOWN: &str = "copy-markdown";
/// Document action: share the note as a `.md` file.
pub const ACTION_SHARE_FILE: &str = "share-md";

const SNIPPET_CONTEXT: usize = 40;

/// What the shell stores for a note: its markdown.
#[derive(Clone, Debug, PartialEq, Eq, Default, SchemaWrite, SchemaRead)]
pub struct NoteContent {
    pub markdown: String,
}

impl NoteContent {
    /// Stored bytes of a note with `markdown`.
    #[must_use]
    #[cfg_attr(feature = "sismo", sismo::function("notes::kind_encode"))]
    pub fn encode(markdown: &str) -> Vec<u8> {
        use notin_sdk::payload::Payload;
        Self {
            markdown: markdown.to_owned(),
        }
        .to_bytes()
    }

    /// The markdown of stored note bytes; empty when they are not a note.
    #[must_use]
    #[cfg_attr(feature = "sismo", sismo::function("notes::kind_markdown_of"))]
    pub fn markdown_of(bytes: &[u8]) -> String {
        use notin_sdk::payload::Payload;
        Self::from_bytes(bytes)
            .map(|c| c.markdown)
            .unwrap_or_default()
    }
}

/// The note kind. Shares its index with whoever renders notes.
#[derive(Debug, Default)]
pub struct NotesKind {
    index: NotesIndex,
    /// The shell, once the plugin is installed: fixing a cited heading
    /// in a note that is not on screen writes its body.
    host: OnceLock<Host>,
}

impl NotesKind {
    #[must_use]
    pub fn new(index: NotesIndex) -> Self {
        Self {
            index,
            host: OnceLock::new(),
        }
    }

    /// Hand the kind the shell; the first one stays.
    pub fn attach(&self, host: &Host) {
        let _ = self.host.set(Arc::clone(host));
    }

    #[must_use]
    pub const fn notes_index(&self) -> &NotesIndex {
        &self.index
    }
}

/// Matches over every indexed note, read from the locked index: title
/// matches first, then headings, then body text.
pub struct NoteHits<'a> {
    notes: RwLockReadGuard<'a, HashMap<[u8; 16], IndexedNote>>,
    order: Vec<[u8; 16]>,
    needle: String,
    /// Notes already returned by an earlier pass.
    seen: Vec<[u8; 16]>,
    pass: u8,
    note: usize,
    heading: usize,
}

impl std::fmt::Debug for NoteHits<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NoteHits")
            .field("needle", &self.needle)
            .field("pass", &self.pass)
            .field("note", &self.note)
            .finish_non_exhaustive()
    }
}

impl NoteHits<'_> {
    const fn hit(
        doc: [u8; 16],
        anchor: NoteAnchor,
        title: String,
        snippet: String,
        score: f32,
    ) -> Hit<NoteAnchor> {
        Hit {
            doc: Some(DocId(doc)),
            anchor,
            title,
            snippet,
            score,
        }
    }
}

impl Iterator for NoteHits<'_> {
    type Item = Hit<NoteAnchor>;

    #[cfg_attr(feature = "sismo", sismo::function("notes::hits_next"))]
    fn next(&mut self) -> Option<Self::Item> {
        if self.needle.is_empty() {
            return None;
        }
        while self.pass < 3 {
            while let Some(id) = self.order.get(self.note).copied() {
                let Some(note) = self.notes.get(&id) else {
                    self.note += 1;
                    continue;
                };
                match self.pass {
                    0 => {
                        self.note += 1;
                        if Folded::new(&note.title).find(&self.needle).is_some() {
                            self.seen.push(id);
                            return Some(Self::hit(
                                id,
                                NoteAnchor::default(),
                                note.title.clone(),
                                tr!("notes-hit-note"),
                                3.0,
                            ));
                        }
                    }
                    1 => {
                        if let Some((slug, text)) = note.headings.get(self.heading) {
                            self.heading += 1;
                            if Folded::new(text).find(&self.needle).is_some() {
                                self.seen.push(id);
                                return Some(Self::hit(
                                    id,
                                    NoteAnchor::heading(slug.clone()),
                                    format!("{} › {text}", note.title),
                                    tr!("notes-hit-section"),
                                    2.0,
                                ));
                            }
                            continue;
                        }
                        self.heading = 0;
                        self.note += 1;
                    }
                    _ => {
                        self.note += 1;
                        if self.seen.contains(&id) {
                            continue;
                        }
                        if let Some(excerpt) =
                            Folded::new(&note.body).excerpt(&self.needle, SNIPPET_CONTEXT)
                        {
                            return Some(Self::hit(
                                id,
                                NoteAnchor::default(),
                                note.title.clone(),
                                excerpt,
                                1.0,
                            ));
                        }
                    }
                }
            }
            self.pass += 1;
            self.note = 0;
        }
        None
    }
}

/// Turn the flat heading list into a tree: a heading owns the deeper
/// headings that follow it.
#[cfg_attr(feature = "sismo", sismo::function("notes::kind_nest"))]
fn nest(headings: &[HeadingRef]) -> Vec<OutlineNode<NoteAnchor>> {
    fn attach(
        stack: &mut [(u8, OutlineNode<NoteAnchor>)],
        roots: &mut Vec<OutlineNode<NoteAnchor>>,
        node: OutlineNode<NoteAnchor>,
    ) {
        match stack.last_mut() {
            Some((_, parent)) => parent.children.push(node),
            None => roots.push(node),
        }
    }
    let mut roots = Vec::new();
    let mut stack: Vec<(u8, OutlineNode<NoteAnchor>)> = Vec::new();
    for heading in headings {
        let level = heading.level.get();
        while let Some((_, done)) = stack.pop_if(|(open, _)| *open >= level) {
            attach(&mut stack, &mut roots, done);
        }
        let label = if heading.text.trim().is_empty() {
            tr!("notes-outline-untitled")
        } else {
            heading.text.clone()
        };
        let node = OutlineNode::new(label, Some(NoteAnchor::heading(heading.slug.clone())))
            .icon(OutlineIcon::Heading);
        stack.push((level, node));
    }
    while let Some((_, done)) = stack.pop() {
        attach(&mut stack, &mut roots, done);
    }
    roots
}

impl DocumentKind for NotesKind {
    type Anchor = NoteAnchor;
    type Content = NoteContent;
    type Hits<'a> = NoteHits<'a>;

    fn info(&self) -> KindInfo {
        KindInfo {
            id: KIND.into(),
            label: tr!("notes-kind-label").into(),
            plural: tr!("notes-kind-plural").into(),
            search_group: tr!("notes-kind-search-group").into(),
            icon: lucide::sticky_note(),
            color: KindColor::Note,
            supports_ink: false,
            has_paper: false,
            attachment: None,
            shared_refs: false,
            tint: true,
            notebook: false,
            body: true,
            records: false,
        }
    }

    #[cfg_attr(feature = "sismo", sismo::function("notes::kind_search"))]
    fn search<'a>(&'a self, query: &'a SearchQuery) -> NoteHits<'a> {
        let notes = self.index.read();
        let mut order: Vec<[u8; 16]> = notes.keys().copied().collect();
        order.sort_by_key(|id| {
            notes
                .get(id)
                .map(|n| n.title.to_lowercase())
                .unwrap_or_default()
        });
        NoteHits {
            notes,
            order,
            needle: query.folded(),
            seen: Vec::new(),
            pass: 0,
            note: 0,
            heading: 0,
        }
    }

    #[cfg_attr(feature = "sismo", sismo::function("notes::kind_index"))]
    fn index(
        &self,
        doc: DocMeta<'_>,
        content: &NoteContent,
        _attachment: Option<&[u8]>,
    ) -> IndexReport {
        self.index.update(doc.id.0, doc.name, &content.markdown);
        IndexReport::complete(1)
    }

    #[cfg_attr(feature = "sismo", sismo::function("notes::kind_forget"))]
    fn forget(&self, doc: DocId) {
        self.index.remove(doc.0);
    }

    #[cfg_attr(feature = "sismo", sismo::function("notes::kind_outline"))]
    fn outline(&self, content: &NoteContent) -> Vec<OutlineNode<NoteAnchor>> {
        nest(&Document::parse(&content.markdown).outline())
    }

    #[cfg_attr(feature = "sismo", sismo::function("notes::kind_chip"))]
    fn chip(&self, doc: DocMeta<'_>, anchor: &NoteAnchor) -> ChipView {
        self.index
            .label(doc.id.0, anchor)
            .map_or_else(|| ChipView::broken(doc.name), ChipView::new)
    }

    fn quotes(&self) -> bool {
        true
    }

    #[cfg_attr(feature = "sismo", sismo::function("notes::kind_quote"))]
    fn quote(&self, doc: DocMeta<'_>, anchor: &NoteAnchor) -> Option<Quote> {
        let source = self.index.label(doc.id.0, anchor)?;
        let live = self
            .host
            .get()
            .map(|host| host.body(doc.id).text())
            .filter(|text| !text.is_empty());
        let markdown = live.or_else(|| self.index.body(doc.id.0))?;
        let body = crate::passage(&markdown, anchor)?;
        Some(Quote::new(body, source))
    }

    fn actions(&self) -> Vec<KindAction> {
        vec![
            KindAction {
                id: ACTION_COPY_MARKDOWN.into(),
                label: tr!("notes-action-copy-markdown").into(),
                icon: lucide::clipboard_copy(),
            },
            KindAction {
                id: ACTION_SHARE_FILE.into(),
                label: tr!("notes-action-share-file").into(),
                icon: lucide::share_2(),
            },
        ]
    }

    #[cfg_attr(feature = "sismo", sismo::function("notes::kind_run_action"))]
    fn run_action(&self, id: &str, doc: DocMeta<'_>, content: &NoteContent) -> ActionEffect {
        match id {
            ACTION_COPY_MARKDOWN => ActionEffect::Copy {
                text: content.markdown.clone(),
                toast: tr!("notes-toast-copied-markdown"),
            },
            ACTION_SHARE_FILE => ActionEffect::Share {
                file_name: format!("{}.md", doc.name.trim()),
                mime: "text/markdown".to_owned(),
                bytes: content.markdown.clone().into_bytes(),
            },
            _ => ActionEffect::Done,
        }
    }

    fn creation_entries(&self) -> Vec<CreationEntry> {
        vec![
            CreationEntry::new(
                ENTRY_NOTE,
                tr!("notes-entry-note"),
                lucide::sticky_note(),
                KindColor::Note,
            )
            .subtitle(tr!("notes-entry-note-subtitle"))
            .starter(1)
            .named()
            .sheet(
                tr!("notes-entry-note-sheet-title"),
                Some(tr!("notes-entry-note-name-hint")),
                false,
            ),
            CreationEntry::new(
                ENTRY_IMPORT_MARKDOWN,
                "Markdown",
                lucide::file_input(),
                KindColor::Note,
            )
            .subtitle(tr!("notes-entry-import-subtitle"))
            .import(
                tr!("notes-entry-import-title"),
                &IMPORT_EXTENSIONS,
                &IMPORT_MIME_TYPES,
            ),
        ]
    }

    #[cfg_attr(feature = "sismo", sismo::function("notes::kind_create"))]
    fn create(
        &self,
        entry: &str,
        request: CreationRequest<'_>,
    ) -> Result<Created<NoteContent>, CreationError> {
        match entry {
            ENTRY_NOTE => Ok(Created {
                name: request.name.trim().to_owned(),
                content: NoteContent::default(),
                attachment: None,
            }),
            ENTRY_IMPORT_MARKDOWN => {
                let file = request.file.ok_or(CreationError::MissingFile)?;
                let markdown = String::from_utf8(file.bytes.to_vec())
                    .map_err(|_| CreationError::Unreadable(tr!("notes-import-not-text")))?;
                let name = if request.name.trim().is_empty() {
                    import_name(Some(file.name), &markdown)
                } else {
                    request.name.trim().to_owned()
                };
                Ok(Created {
                    name,
                    content: NoteContent { markdown },
                    attachment: None,
                })
            }
            other => Err(CreationError::UnknownEntry(other.to_owned())),
        }
    }

    #[cfg_attr(feature = "sismo", sismo::function("notes::kind_inspect"))]
    fn inspect(
        &self,
        _entry: &str,
        file: ImportedFile<'_>,
    ) -> Result<ImportPreview, CreationError> {
        let text = String::from_utf8_lossy(file.bytes).into_owned();
        let headings = Document::parse(&text).outline().len();
        let words = text.split_whitespace().count();
        Ok(ImportPreview {
            name: import_name(Some(file.name), &text),
            details: Some(tr!(
                "notes-import-details",
                "file" => file.name,
                "headings" => headings,
                "words" => words,
            )),
            preview: Some(text.lines().take(8).collect::<Vec<_>>().join("\n")),
        })
    }

    fn excerpt(&self, content: &NoteContent) -> Option<String> {
        Some(content.markdown.clone())
    }

    #[cfg_attr(feature = "sismo", sismo::function("notes::kind_references"))]
    fn references(&self, content: &NoteContent) -> Option<Vec<SourceRef>> {
        Some(notin_sdk::link::scan_links(&content.markdown).collect())
    }

    #[cfg_attr(feature = "sismo", sismo::function("notes::kind_export"))]
    fn export(
        &self,
        _doc: DocMeta<'_>,
        content: &NoteContent,
        _attachment: Option<&[u8]>,
    ) -> Option<ExportFile> {
        Some(ExportFile::new(
            "md",
            "text/markdown",
            content.markdown.clone().into_bytes(),
        ))
    }

    fn exports(&self) -> bool {
        true
    }

    fn export_fields(
        &self,
        _doc: DocMeta<'_>,
        _content: &NoteContent,
        _attachment: Option<&[u8]>,
    ) -> Vec<ConfigField> {
        vec![
            ConfigField::choice(
                export::FORMAT,
                &tr!("notes-export-format"),
                [
                    ConfigEnumOption::new(export::PDF, tr!("notes-export-pdf")),
                    ConfigEnumOption::new(export::MARKDOWN, tr!("notes-export-markdown")),
                ],
                export::PDF,
            ),
            ConfigField::choice(
                export::PAPER,
                &tr!("notes-export-paper"),
                [
                    ConfigEnumOption::new(export::A4, tr!("notes-export-paper-a4")),
                    ConfigEnumOption::new(export::LETTER, tr!("notes-export-paper-letter")),
                ],
                export::A4,
            )
            .only_when(export::FORMAT, [ConfigValue::String(export::PDF.into())]),
        ]
    }

    #[cfg_attr(feature = "sismo", sismo::function("notes::kind_export_with"))]
    fn export_with(
        &self,
        doc: DocMeta<'_>,
        content: &NoteContent,
        _attachment: Option<&[u8]>,
        values: &ExportValues,
    ) -> Result<Vec<ExportFile>, ExportError> {
        if values.str_or(export::FORMAT, export::PDF) == export::MARKDOWN {
            return Ok(vec![ExportFile::new(
                "md",
                "text/markdown",
                content.markdown.clone().into_bytes(),
            )]);
        }
        let setup = freya_markdown_math::document::PdfSetup {
            paper: match values.str_or(export::PAPER, export::A4) {
                export::LETTER => freya_markdown_math::document::Paper::Letter,
                _ => freya_markdown_math::document::Paper::A4,
            },
            title: (!doc.name.is_empty()).then(|| doc.name.to_owned()),
            lang: None,
        };
        // Images of the note come from its own folder, through the host.
        let host = self.host.get();
        let resource = |path: &str| host.and_then(|host| host.asset(doc.id, path));
        let pdf = freya_markdown_math::document::markdown_pdf(&content.markdown, &setup, &resource)
            .map_err(|err| ExportError::Failed(err.to_string()))?;
        Ok(vec![ExportFile::new("pdf", "application/pdf", pdf)])
    }

    /// Name the cited highlight, or fix the anchor of the cited heading,
    /// so the link survives their text changing: in the open editor when the note is on
    /// screen, in its body otherwise.
    #[cfg_attr(feature = "sismo", sismo::function("notes::kind_cited"))]
    fn cited(&self, doc: DocId, anchor: &NoteAnchor) {
        if let Some(name) = anchor.highlight_name() {
            crate::highlight::keep(doc, name);
            return;
        }
        let Some(slug) = anchor.heading.as_deref() else {
            return;
        };
        if let Some(controller) = crate::face::open_editor(doc) {
            let heading = controller
                .document()
                .outline()
                .into_iter()
                .find(|heading| heading.slug == slug && !heading.pinned);
            if let Some(heading) = heading {
                controller.set_heading_anchor(heading.block, Some(heading.slug));
            }
            return;
        }
        let Some(host) = self.host.get() else {
            return;
        };
        let body = host.body(doc);
        if let Some(pinned) = crate::pin_heading(&body.text(), slug) {
            body.set(&pinned);
            host.store(doc, KIND).save(NoteContent::encode(&pinned));
        }
    }
}

/// Name a note takes from its first non-empty line when the user left
/// the name empty.
#[must_use]
#[cfg_attr(feature = "sismo", sismo::function("notes::kind_name_from_body"))]
pub fn name_from_body(markdown: &str) -> Option<String> {
    markdown
        .lines()
        .map(|line| line.trim_start_matches('#').trim())
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(80).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heading_quotes_its_section_from_the_index() {
        let kind = indexed();
        let meta = DocMeta {
            id: DocId([7; 16]),
            name: "Apuntes del sábado",
            updated_at: 0,
            tint: None,
            paper: notin_sdk::create::Paper::default(),
        };
        let quote = kind
            .quote(meta, &NoteAnchor::heading("idea-central"))
            .expect("quote");
        assert!(quote.body.starts_with("La adopción"), "{}", quote.body);
        assert_eq!(quote.source, "Apuntes del sábado › Idea central");
        assert!(kind.quote(meta, &NoteAnchor::heading("nada")).is_none());
    }

    fn indexed() -> NotesKind {
        let kind = NotesKind::default();
        let meta = DocMeta {
            id: DocId([7; 16]),
            name: "Apuntes del sábado",
            updated_at: 0,
            tint: None,
            paper: notin_sdk::create::Paper::default(),
        };
        let content = NoteContent {
            markdown: "# Idea central\n\nLa adopción no es sólo legal.\n\n## Preguntas\n"
                .to_owned(),
        };
        kind.index(meta, &content, None);
        kind
    }

    #[test]
    fn titles_then_headings_then_body() {
        let kind = indexed();
        let titles: Vec<_> = kind
            .search(&SearchQuery::new("sábado", 10))
            .map(|h| h.score)
            .collect();
        assert_eq!(titles, [3.0]);
        let headings: Vec<_> = kind
            .search(&SearchQuery::new("PREGUNTAS", 10))
            .map(|h| h.title)
            .collect();
        assert_eq!(headings, ["Apuntes del sábado › Preguntas"]);
        let body: Vec<_> = kind
            .search(&SearchQuery::new("adopción", 10))
            .map(|h| h.snippet)
            .collect();
        assert_eq!(body.len(), 1);
        assert!(body[0].contains("adopción"));
    }

    #[test]
    fn outline_nests_headings_by_level() {
        let content = NoteContent {
            markdown: "# A\n\n## A.1\n\n### A.1.a\n\n## A.2\n\n# B".to_owned(),
        };
        let outline = NotesKind::default().outline(&content);
        let labels = |nodes: &[OutlineNode<NoteAnchor>]| -> Vec<String> {
            nodes.iter().map(|node| node.label.clone()).collect()
        };
        assert_eq!(labels(&outline), ["A", "B"]);
        assert_eq!(labels(&outline[0].children), ["A.1", "A.2"]);
        assert_eq!(labels(&outline[0].children[0].children), ["A.1.a"]);
    }

    #[test]
    fn first_line_names_an_unnamed_note() {
        assert_eq!(
            name_from_body("\n\n# Diario\nhoy").as_deref(),
            Some("Diario")
        );
        assert_eq!(name_from_body("   \n"), None);
    }
}

/// Keys and values of the export sheet's options.
mod export {
    pub(super) const FORMAT: &str = "format";
    pub(super) const PDF: &str = "pdf";
    pub(super) const MARKDOWN: &str = "md";
    pub(super) const PAPER: &str = "paper";
    pub(super) const A4: &str = "a4";
    pub(super) const LETTER: &str = "letter";
}
