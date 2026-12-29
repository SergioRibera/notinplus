//! What a piece shows: its place as it is now, or the copy kept when it
//! was saved once that place is gone.

use freya::prelude::Bytes;
use notin_i18n::tr;
use notin_plugin::bookmark::SourceRef;

use super::{KIND, Piece, Saved};
use crate::library::{ItemId, LibraryData};
use crate::plugins::builtin::canvas::Found;
use crate::references::{self, ChipColor};

/// How the source of a piece is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// The piece shows what its source says now.
    Current,
    /// The document is there, the place is not (a highlight removed).
    Copy,
    /// The document is in the trash.
    Trashed,
    /// The document was deleted, or needs a plugin that is not here.
    Gone,
}

/// A piece ready to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// Markdown.
    pub text: String,
    pub source: String,
    pub icon: Bytes,
    pub color: ChipColor,
    pub standing: Standing,
}

/// The document `source` is in.
#[must_use]
pub fn document_of(source: &SourceRef) -> Option<ItemId> {
    match source {
        SourceRef::Plugin { item, .. } => Some(ItemId(*item)),
        SourceRef::Canvas { bookmark } => crate::plugins::builtin::canvas_kind()
            .doc_of_bookmark(bookmark.0)
            .map(|doc| ItemId(doc.0)),
        SourceRef::External { .. } => None,
    }
}

/// Whether `source` is a whole document rather than a place in one.
#[must_use]
pub const fn is_whole(source: &SourceRef) -> bool {
    matches!(source, SourceRef::Plugin { anchor, .. } if anchor.is_empty())
}

/// The text at `source` as it is now; `None` when its kind tells no text
/// or the place is gone.
fn text_now(source: &SourceRef, data: Option<&LibraryData>) -> Option<(String, Option<String>)> {
    if let Some(id) = references::place_of(source) {
        let Some(Found::Here(place)) = crate::plugins::builtin::canvas_kind().find_place(id) else {
            return None;
        };
        let text = place.text();
        let text = if text.trim().is_empty() {
            place.title()
        } else {
            text
        };
        let canvas = document_of(source)
            .and_then(|item| data?.item(item))
            .map(|found| found.name.clone());
        return Some((text, canvas));
    }
    match source {
        SourceRef::Canvas { .. } => None,
        SourceRef::Plugin {
            plugin_id, item, ..
        } if is_whole(source) => {
            let name = data
                .and_then(|data| data.item(ItemId(*item)))
                .map_or_else(|| kind_label(plugin_id), |found| found.name.clone());
            Some((name, Some(kind_label(plugin_id))))
        }
        // A collection inside a collection stays a name: showing its
        // pieces could come back to this one.
        SourceRef::Plugin { plugin_id, .. } if plugin_id == KIND => {
            let chip = references::display(source, data);
            (!chip.broken).then_some((chip.label, Some(kind_label(plugin_id))))
        }
        SourceRef::Plugin { .. } => {
            let quote = references::quote(source, data)?;
            let text = if quote.body.trim().is_empty() {
                quote.to_markdown()
            } else {
                quote.body
            };
            Some((text, Some(quote.source)))
        }
        SourceRef::External { url } => Some((url.clone(), None)),
    }
}

fn kind_label(plugin: &str) -> String {
    crate::plugins::kind_info(plugin).map_or_else(String::new, |info| info.label.into_owned())
}

/// Whether the kind of `source` can say what its places hold. Kinds that
/// cannot (the ink of a canvas) never tell a missing place from an empty one.
fn tells_text(source: &SourceRef) -> bool {
    if references::place_of(source).is_some() {
        return true;
    }
    match source {
        SourceRef::Canvas { .. } | SourceRef::External { .. } => true,
        SourceRef::Plugin { plugin_id, .. } => {
            plugin_id == KIND
                || is_whole(source)
                || crate::plugins::kind(plugin_id).is_some_and(|kind| kind.quotes())
        }
    }
}

fn standing(source: &SourceRef, broken: bool, data: Option<&LibraryData>) -> Standing {
    let Some(item) = document_of(source) else {
        return if broken {
            Standing::Gone
        } else {
            Standing::Current
        };
    };
    let shared = matches!(source, SourceRef::Plugin { plugin_id, .. }
        if crate::plugins::kind_info(plugin_id).is_some_and(|info| info.shared_refs));
    match data.map(|data| data.item(item)) {
        Some(Some(found)) if found.trashed.is_some() && !shared => Standing::Trashed,
        Some(None) if !shared => Standing::Gone,
        _ if broken && !is_whole(source) => Standing::Copy,
        _ => Standing::Current,
    }
}

/// `piece` as it is now.
#[must_use]
#[sismo::function("collections::show")]
pub fn show(piece: &Piece, data: Option<&LibraryData>) -> Shown {
    let chip = references::display(&piece.source, data);
    let now = text_now(&piece.source, data).filter(|(text, _)| !text.trim().is_empty());
    let mut standing = standing(&piece.source, chip.broken, data);
    if now.is_none()
        && standing == Standing::Current
        && tells_text(&piece.source)
        && references::quote_unavailable(&piece.source).is_none()
    {
        standing = Standing::Copy;
    }
    let (text, source) = match (standing, now) {
        (Standing::Current, Some((text, source))) => (text, source.unwrap_or(chip.label)),
        (Standing::Current, None) => (piece.saved.text.clone(), chip.label),
        _ => (piece.saved.text.clone(), piece.saved.source.clone()),
    };
    Shown {
        text: if text.trim().is_empty() {
            source.clone()
        } else {
            text
        },
        source,
        icon: chip.icon,
        color: chip.color,
        standing,
    }
}

/// The copy to keep of `source`. `selected` is the text the user had
/// selected, for kinds that cannot tell it later.
#[must_use]
#[sismo::function("collections::capture")]
pub fn capture(source: &SourceRef, selected: Option<&str>, data: Option<&LibraryData>) -> Saved {
    let chip = references::display(source, data);
    let (text, place) = text_now(source, data).unwrap_or_default();
    let text = if text.trim().is_empty() {
        selected.unwrap_or_default().to_owned()
    } else {
        text
    };
    Saved::new(&text, place.unwrap_or(chip.label))
}

/// `markdown` on one line without its marks, for places that show plain
/// text.
#[must_use]
#[sismo::function("collections::plain")]
pub fn plain(markdown: &str) -> String {
    let text = said(markdown).join(" ");
    if text.is_empty() {
        tr!("collections-empty-piece")
    } else {
        text
    }
}

/// What each block of `markdown` says, without its marks. A live quote says
/// what it held when it was written.
#[must_use]
#[sismo::function("collections::said")]
pub fn said(markdown: &str) -> Vec<String> {
    use freya_markdown_editor::document::{BlockKind, Document, Inline};
    let document = Document::parse(markdown);
    let mut targets = document.targets().into_iter().peekable();
    let mut said_by = Vec::new();
    for block in document.blocks() {
        if let BlockKind::Transclusion(quote) = &block.kind {
            said_by.extend(said(&quote.fallback));
        }
        while let Some(target) = targets.next_if(|target| target.block == block.id) {
            said_by.extend(document.inline(target).map(Inline::plain_text));
        }
    }
    said_by.retain(|text| !text.trim().is_empty());
    said_by
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_quote_says_what_it_holds() {
        let markdown = "Antes\n\n> [!notein:live]\n>\n> Uno **dos**\n>\n> — [Libro](notein://a/b)\n\n| a | b |\n|---|---|\n| c | d |\n";
        assert_eq!(said(markdown), ["Antes", "Uno dos", "a", "b", "c", "d"]);
        assert_eq!(
            plain("> [!notein:live]\n>\n> Uno\n>\n> — [Libro](notein://a/b)\n"),
            "Uno"
        );
    }
}
