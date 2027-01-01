//! Titles and headings of every note, for the reference picker.

use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use crate::anchor::NoteAnchor;
use freya_markdown_editor::document::Document;

/// What the index knows about one note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexedNote {
    pub title: String,
    /// `(slug, text)` in document order.
    pub headings: Vec<(String, String)>,
    /// `(name, text)` of the highlights other documents point at.
    pub highlights: Vec<(String, String)>,
    /// Plain text of the body, for full-text search.
    pub body: String,
}

/// Characters of a highlight a reference to it shows.
const EXCERPT: usize = 40;

/// The start of `text` on one line.
fn excerpt(text: &Document) -> String {
    let plain = text
        .targets()
        .into_iter()
        .filter_map(|target| Some(text.inline(target)?.plain_text()))
        .collect::<Vec<_>>()
        .join(" ");
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    if plain.chars().count() <= EXCERPT {
        return plain;
    }
    let cut: String = plain.chars().take(EXCERPT).collect();
    format!("{}…", cut.trim_end())
}

/// Shared, thread safe map of library item id to note title + headings.
#[derive(Clone, Debug, Default)]
pub struct NotesIndex(Arc<RwLock<HashMap<[u8; 16], IndexedNote>>>);

impl NotesIndex {
    /// Store (or refresh) the note `item`.
    #[cfg_attr(feature = "sismo", sismo::function("notes::index_update"))]
    pub fn update(&self, item: [u8; 16], title: &str, markdown: &str) {
        let document = Document::parse(markdown);
        crate::values::publish(item, &document, markdown);
        let highlights = document
            .highlight_names()
            .into_iter()
            .filter_map(|name| {
                let text = excerpt(&document.highlighted(&name)?);
                (!text.is_empty()).then_some((name, text))
            })
            .collect();
        let headings = document
            .outline()
            .into_iter()
            .filter(|heading| !heading.text.trim().is_empty())
            .map(|heading| (heading.slug, heading.text))
            .collect();
        let note = IndexedNote {
            title: title.to_owned(),
            headings,
            highlights,
            body: markdown.to_owned(),
        };
        self.0
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(item, note);
    }

    /// Refresh the headings of a known note, keeping its title.
    #[cfg_attr(feature = "sismo", sismo::function("notes::index_update_body"))]
    pub fn update_body(&self, item: [u8; 16], markdown: &str) {
        let title = self
            .0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&item)
            .map(|note| note.title.clone());
        if let Some(title) = title {
            self.update(item, &title, markdown);
        }
    }

    /// Read access for search.
    pub fn read(&self) -> std::sync::RwLockReadGuard<'_, HashMap<[u8; 16], IndexedNote>> {
        self.0.read().unwrap_or_else(PoisonError::into_inner)
    }

    #[cfg_attr(feature = "sismo", sismo::function("notes::index_remove"))]
    pub fn remove(&self, item: [u8; 16]) {
        crate::values::withdraw(item);
        self.0
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&item);
    }

    /// Drop every note, before re-populating from the library.
    #[cfg_attr(feature = "sismo", sismo::function("notes::index_clear"))]
    pub fn clear(&self) {
        crate::values::withdraw_all();
        self.0
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    /// Markdown body of note `item`, as last indexed.
    #[must_use]
    #[cfg_attr(feature = "sismo", sismo::function("notes::index_body"))]
    pub fn body(&self, item: [u8; 16]) -> Option<String> {
        self.read().get(&item).map(|note| note.body.clone())
    }

    /// Current label of a reference to `item`: the note title, plus the
    /// heading or the start of the highlight the anchor names. `None` when
    /// the note is gone; a heading that no longer exists falls back to the title.
    #[must_use]
    #[cfg_attr(feature = "sismo", sismo::function("notes::index_label"))]
    pub fn label(&self, item: [u8; 16], anchor: &NoteAnchor) -> Option<String> {
        let note = self
            .0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&item)?
            .clone();
        let named = |list: &[(String, String)], name: &str| {
            list.iter()
                .find(|(candidate, _)| candidate == name)
                .map(|(_, text)| text.clone())
        };
        let heading = match anchor.highlight_name() {
            Some(name) => named(&note.highlights, name),
            None => anchor
                .heading
                .as_deref()
                .and_then(|slug| named(&note.headings, slug)),
        };
        Some(heading.map_or_else(
            || note.title.clone(),
            |text| format!("{} › {text}", note.title),
        ))
    }
}
