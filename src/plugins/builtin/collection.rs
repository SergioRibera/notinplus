//! The collection kind: pieces of other documents kept by topic.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::{Mutex, MutexGuard, PoisonError};

use freya::icons::lucide;
use notin_i18n::tr;
use notin_plugin::bookmark::SourceRef;
use notin_plugin::create::{Created, CreationEntry, CreationError, CreationRequest};
use notin_plugin::doc::{DocId, DocMeta};
use notin_plugin::kind::{
    ChipView, DocumentKind, ExportFile, Hit, IndexReport, KindColor, KindInfo, OutlineIcon,
    OutlineNode, Quote, SearchQuery, SelectionSupport,
};
use notin_plugin::text::Folded;

use crate::collections::{self, Collection, CollectionAnchor, KIND, Piece, TopicId, live};
use crate::library::ItemId;

/// Create entry of an empty collection.
pub const ENTRY: &str = "collection";
/// Most pieces a live quote of a collection lists.
const MAX_QUOTED: usize = 50;
/// Longest a piece reads on one line, in characters.
const LINE_CHARS: usize = 160;

/// The collection kind.
#[derive(Debug, Default)]
pub struct CollectionKind {
    /// Names of the indexed collections, for search.
    names: Mutex<HashMap<DocId, String>>,
}

/// The first `LINE_CHARS` of `text` without markdown, on one line.
fn line(text: &str) -> String {
    let plain = live::plain(text);
    if plain.chars().count() <= LINE_CHARS {
        return plain;
    }
    let mut cut: String = plain.chars().take(LINE_CHARS).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('…');
    cut
}

impl CollectionKind {
    fn names(&self) -> MutexGuard<'_, HashMap<DocId, String>> {
        self.names.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// "Termodinámica" or "Termodinámica, Primera ley"; `None` when the
    /// topic or piece is gone.
    fn label(name: &str, held: &Collection, anchor: CollectionAnchor) -> Option<String> {
        match anchor {
            CollectionAnchor::Whole => Some(name.to_owned()),
            CollectionAnchor::Topic(id) => held.topic(id).map(
                |topic| tr!("collections-chip-topic", "name" => name, "topic" => topic.name.as_str()),
            ),
            CollectionAnchor::Piece(id) => held.piece(id).map(
                |piece| tr!("collections-chip-piece", "name" => name, "piece" => line(&piece.saved.text)),
            ),
        }
    }

    /// Pieces as a list, each with a chip to its source.
    fn list<'a>(pieces: impl Iterator<Item = &'a Piece>) -> String {
        let data = crate::state::LibraryView::try_get().and_then(|view| view.peek_data());
        let mut out = String::new();
        for piece in pieces.take(MAX_QUOTED) {
            let shown = live::show(piece, data.as_deref());
            let chip = crate::references::chip_markdown(&shown.source, &piece.source);
            let _ = writeln!(out, "- {} {chip}", line(&shown.text));
        }
        out
    }

    /// The whole collection as markdown, from the copies it keeps.
    fn markdown(name: &str, held: &Collection) -> String {
        let mut out = format!("# {name}\n");
        let mut section = |title: Option<&str>, topic: Option<TopicId>| {
            let mut pieces = held.pieces_in(topic).peekable();
            if pieces.peek().is_none() && topic.is_none() {
                return;
            }
            if let Some(title) = title {
                let _ = write!(out, "\n## {title}\n");
            }
            for piece in pieces {
                let _ = write!(out, "\n{}\n\n", piece.saved.text.trim());
                match piece.note.trim() {
                    "" => {}
                    // Emphasis does not go around several blocks.
                    note if note.contains('\n') => {
                        let _ = write!(out, "{note}\n\n");
                    }
                    note => {
                        let _ = write!(out, "*{note}*\n\n");
                    }
                }
                let _ = writeln!(
                    out,
                    "{}",
                    crate::references::chip_markdown(&piece.saved.source, &piece.source)
                );
            }
        };
        section(None, None);
        for topic in &held.topics {
            section(Some(&topic.name), Some(topic.id));
        }
        out
    }
}

impl DocumentKind for CollectionKind {
    type Anchor = CollectionAnchor;
    type Content = Collection;
    type Hits<'a> = std::vec::IntoIter<Hit<CollectionAnchor>>;

    fn info(&self) -> KindInfo {
        KindInfo {
            id: KIND.into(),
            label: tr!("collections-kind-label").into(),
            plural: tr!("collections-kind-plural").into(),
            search_group: tr!("collections-kind-plural").into(),
            icon: lucide::layers(),
            color: KindColor::Custom([155, 123, 235]),
            supports_ink: false,
            has_paper: false,
            attachment: None,
            shared_refs: false,
            tint: true,
            notebook: false,
            body: false,
            records: true,
        }
    }

    #[sismo::function("collection_kind::search")]
    fn search<'a>(&'a self, query: &'a SearchQuery) -> Self::Hits<'a> {
        let needle = query.folded();
        let mut hits = Vec::new();
        if needle.is_empty() {
            return hits.into_iter();
        }
        let matches = |text: &str| Folded::new(text).find(&needle).is_some();
        let mut names: Vec<(DocId, String)> = self
            .names()
            .iter()
            .map(|(id, name)| (*id, name.clone()))
            .collect();
        names.sort_by_cached_key(|(id, name)| (name.to_lowercase(), id.0));
        for (doc, name) in names {
            let held = collections::get(ItemId(doc.0));
            let hit = |anchor, title, snippet, score| Hit {
                doc: Some(doc),
                anchor,
                title,
                snippet,
                score,
            };
            let count = tr!("collections-piece-count", "count" => held.pieces.len());
            if matches(&name) {
                hits.push(hit(CollectionAnchor::Whole, name.clone(), count, 3.0));
            }
            for topic in held.topics.iter().filter(|t| matches(&t.name)) {
                let anchor = CollectionAnchor::Topic(topic.id);
                let title = Self::label(&name, &held, anchor).unwrap_or_default();
                hits.push(hit(anchor, title, tr!("collections-topic"), 2.0));
            }
            for piece in &held.pieces {
                if matches(&piece.saved.text) || matches(&piece.note) {
                    hits.push(hit(
                        CollectionAnchor::Piece(piece.id),
                        line(&piece.saved.text),
                        tr!("collections-hit-piece", "name" => name.as_str()),
                        1.0,
                    ));
                }
            }
        }
        hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        hits.truncate(query.limit);
        hits.into_iter()
    }

    #[sismo::function("collection_kind::index")]
    fn index(
        &self,
        doc: DocMeta<'_>,
        content: &Collection,
        _attachment: Option<&[u8]>,
    ) -> IndexReport {
        self.names().insert(doc.id, doc.name.to_owned());
        collections::refresh(ItemId(doc.id.0), content);
        IndexReport::complete(1)
    }

    fn forget(&self, doc: DocId) {
        self.names().remove(&doc);
        collections::forget(ItemId(doc.0));
    }

    #[sismo::function("collection_kind::outline")]
    fn outline(&self, content: &Collection) -> Vec<OutlineNode<CollectionAnchor>> {
        content
            .topics
            .iter()
            .map(|topic| {
                OutlineNode::new(topic.name.clone(), Some(CollectionAnchor::Topic(topic.id)))
                    .icon(OutlineIcon::Section)
                    .meta(content.pieces_in(Some(topic.id)).count().to_string())
            })
            .collect()
    }

    fn summary(&self, content: &Collection) -> Option<String> {
        Some(tr!("collections-piece-count", "count" => content.pieces.len()))
    }

    fn chip(&self, doc: DocMeta<'_>, anchor: &CollectionAnchor) -> ChipView {
        let held = collections::get(ItemId(doc.id.0));
        Self::label(doc.name, &held, *anchor)
            .map_or_else(|| ChipView::broken(doc.name), ChipView::new)
    }

    fn quotes(&self) -> bool {
        true
    }

    #[sismo::function("collection_kind::quote")]
    fn quote(&self, doc: DocMeta<'_>, anchor: &CollectionAnchor) -> Option<Quote> {
        let held = collections::get(ItemId(doc.id.0));
        let source = Self::label(doc.name, &held, *anchor)?;
        match *anchor {
            CollectionAnchor::Whole => Some(Quote::new(Self::list(held.pieces.iter()), source)),
            CollectionAnchor::Topic(id) => {
                Some(Quote::new(Self::list(held.pieces_in(Some(id))), source))
            }
            CollectionAnchor::Piece(id) => {
                let data = crate::state::LibraryView::try_get().and_then(|view| view.peek_data());
                let shown = live::show(held.piece(id)?, data.as_deref());
                Some(Quote::new(
                    shown.text,
                    tr!("collections-quoted-piece", "source" => shown.source, "name" => doc.name),
                ))
            }
        }
    }

    fn selection(&self) -> SelectionSupport {
        SelectionSupport::NONE
    }

    fn creation_entries(&self) -> Vec<CreationEntry> {
        vec![
            CreationEntry::new(
                ENTRY,
                tr!("collections-kind-label"),
                lucide::layers(),
                self.info().color,
            )
            .subtitle(tr!("collections-entry-subtitle"))
            .named()
            .sheet(
                tr!("collections-new"),
                Some(tr!("collections-new-hint")),
                true,
            ),
        ]
    }

    fn create(
        &self,
        entry: &str,
        request: CreationRequest<'_>,
    ) -> Result<Created<Collection>, CreationError> {
        if entry != ENTRY {
            return Err(CreationError::UnknownEntry(entry.to_owned()));
        }
        let name = match request.name.trim() {
            "" => tr!("collections-kind-label"),
            name => name.to_owned(),
        };
        Ok(Created {
            name,
            content: Collection::default(),
            attachment: None,
        })
    }

    fn excerpt(&self, content: &Collection) -> Option<String> {
        content.pieces.first().map(|piece| piece.saved.text.clone())
    }

    #[sismo::function("collection_kind::references")]
    fn references(&self, content: &Collection) -> Option<Vec<SourceRef>> {
        Some(content.pieces.iter().map(|p| p.source.clone()).collect())
    }

    #[sismo::function("collection_kind::export")]
    fn export(
        &self,
        doc: DocMeta<'_>,
        content: &Collection,
        _attachment: Option<&[u8]>,
    ) -> Option<ExportFile> {
        Some(ExportFile::new(
            "md",
            "text/markdown",
            Self::markdown(doc.name, content).into_bytes(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collections::{PieceId, Saved};

    fn meta(id: DocId) -> DocMeta<'static> {
        DocMeta {
            id,
            name: "Termodinámica",
            updated_at: 0,
            tint: None,
            paper: notin_plugin::create::Paper::default(),
        }
    }

    fn content() -> Collection {
        let mut held = Collection::default();
        let topic = held.topic_named("Primera ley", 1);
        held.add(Piece {
            id: PieceId::fresh(),
            source: SourceRef::External {
                url: "https://example.org".into(),
            },
            topic: Some(topic),
            saved: Saved::new("La **energía** no se crea", "example.org"),
            color: None,
            note: "Para el parcial".into(),
            added_at: 5,
        });
        held
    }

    #[test]
    fn search_finds_names_topics_pieces_and_notes() {
        let kind = CollectionKind::default();
        let doc = DocId(*uuid::Uuid::new_v4().as_bytes());
        kind.index(meta(doc), &content(), None);
        let titles = |text: &str| -> Vec<String> {
            kind.search(&SearchQuery::new(text, 10))
                .map(|hit| hit.title)
                .collect()
        };
        assert_eq!(titles("TERMODINAMICA"), ["Termodinámica"]);
        assert_eq!(titles("primera ley").len(), 1);
        assert_eq!(titles("energia"), ["La energía no se crea"]);
        assert_eq!(titles("parcial"), ["La energía no se crea"]);
        kind.forget(doc);
        assert_eq!(titles("energia"), Vec::<String>::new());
    }

    #[test]
    fn a_topic_quotes_its_pieces() {
        let kind = CollectionKind::default();
        let doc = DocId(*uuid::Uuid::new_v4().as_bytes());
        let held = content();
        let topic = held.topics[0].id;
        kind.index(meta(doc), &held, None);
        let quote = kind
            .quote(meta(doc), &CollectionAnchor::Topic(topic))
            .unwrap();
        assert!(quote.body.starts_with("- "), "{}", quote.body);
        assert!(quote.source.contains("Primera ley"));
        assert!(
            kind.chip(meta(doc), &CollectionAnchor::Topic(TopicId::fresh()))
                .broken
        );
    }

    #[test]
    fn exports_every_piece_under_its_topic() {
        let markdown = CollectionKind::markdown("Termodinámica", &content());
        let (topic, piece) = (
            markdown.find("## Primera ley").unwrap(),
            markdown.find("La **energía**").unwrap(),
        );
        assert!(topic < piece);
        assert!(markdown.contains("*Para el parcial*"));
    }
}
