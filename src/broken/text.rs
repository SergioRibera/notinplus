//! Links inside markdown: listing them, and changing them while every
//! other word stays as it is.

use std::rc::Rc;

use freya_markdown_editor::document::{
    Atom, Block, BlockKind, Document, Inline, TextTarget, Transclusion,
};
use freya_markdown_editor::markdown::{Dialect, ParseOptions};
use notin_plugin::bookmark::SourceRef;

use super::Written;
use crate::deep_link::SCHEME;

/// What a link becomes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Swap {
    /// Plain text: what it was called, or what the quote said.
    Unlink,
    /// A link to another place.
    To {
        target: SourceRef,
        /// What that place is called.
        label: String,
        /// Markdown of a quote that follows it, when it can be quoted.
        quote: Option<String>,
    },
}

impl Swap {
    pub(super) const fn target(&self) -> Option<&SourceRef> {
        match self {
            Self::Unlink => None,
            Self::To { target, .. } => Some(target),
        }
    }
}

fn parse(markdown: &str) -> Document {
    Document::parse_with(
        markdown,
        &ParseOptions {
            embed: Some(Rc::new(|url: &str| url.starts_with(SCHEME))),
            ..ParseOptions::default()
        },
    )
}

/// Links to documents in `markdown`.
pub(super) fn links_in(markdown: &str) -> Vec<Written> {
    // Most texts have none, and reading them is not free.
    if markdown.contains(SCHEME) {
        links(&parse(markdown))
    } else {
        Vec::new()
    }
}

/// Links to documents in `document`, in order.
pub(super) fn links(document: &Document) -> Vec<Written> {
    let mut out = Vec::new();
    let mut add = |url: &str, label: &str, quote| {
        if let Some(target) = SourceRef::from_url(url) {
            out.push(Written {
                target,
                label: label.to_owned(),
                quote,
            });
        }
    };
    let mut texts = document.targets().into_iter().peekable();
    for block in document.blocks() {
        if let BlockKind::Transclusion(quote) = &block.kind {
            add(&quote.url, &quote.label, true);
        }
        // A table has a text per cell.
        while let Some(target) = texts.next_if(|target| target.block == block.id) {
            let atoms = document.inline(target).map(Inline::atoms);
            for atom in atoms.unwrap_or_default() {
                if let Atom::Embed { url, label, .. } = atom {
                    add(url, label, false);
                }
            }
        }
    }
    out
}

/// `markdown` with its links to `urls` changed; `None` when it has none.
pub(super) fn rewrite_markdown(markdown: &str, urls: &[String], swap: &Swap) -> Option<String> {
    if !urls.iter().any(|url| markdown.contains(url)) {
        return None;
    }
    let mut document = parse(markdown);
    (rewrite(&mut document, urls, swap) > 0)
        .then(|| document.to_markdown(Dialect::Rich).trim_end().to_owned())
}

/// Change the links to `urls` in `document`. How many there were.
pub(super) fn rewrite(document: &mut Document, urls: &[String], swap: &Swap) -> usize {
    let mut changed = 0;
    for target in document.targets() {
        changed += rewrite_text(document, target, urls, swap);
    }
    let quotes: Vec<_> = document
        .blocks()
        .iter()
        .filter_map(|block| match &block.kind {
            BlockKind::Transclusion(quote) if urls.contains(&quote.url) => {
                Some((block.id, quote.clone()))
            }
            _ => None,
        })
        .collect();
    for (id, quote) in quotes {
        if let Some(block) = document.block_mut(id) {
            block.kind = swapped_quote(&quote, swap);
            changed += 1;
        }
    }
    changed
}

fn rewrite_text(
    document: &mut Document,
    target: TextTarget,
    urls: &[String],
    swap: &Swap,
) -> usize {
    let hit = |atom: &Atom| matches!(atom, Atom::Embed { url, .. } if urls.contains(url));
    // Asked first: getting a block to change copies it.
    if !document
        .inline(target)
        .is_some_and(|text| text.atoms().iter().any(hit))
    {
        return 0;
    }
    let Some(text) = document.inline_mut(target) else {
        return 0;
    };
    let mut changed = 0;
    let mut index = 0;
    while let Some(atom) = text.atoms().get(index).cloned() {
        if !hit(&atom) {
            index += 1;
            continue;
        }
        changed += 1;
        match swap {
            Swap::Unlink => {
                // The text takes the place of the atom, so the next one
                // has this index now.
                let Some(at) = text.atom_position(index) else {
                    break;
                };
                text.replace(at..at + 1, atom.plain_text());
            }
            Swap::To { target, label, .. } => {
                if let Some(slot) = text.atom_mut(index) {
                    *slot = Atom::Embed {
                        url: target.to_url(),
                        label: label.clone(),
                        title: None,
                    };
                }
                index += 1;
            }
        }
    }
    changed
}

/// The block a live quote becomes.
fn swapped_quote(quote: &Transclusion, swap: &Swap) -> BlockKind {
    let Swap::To {
        target,
        label,
        quote: markdown,
    } = swap
    else {
        return plain_quote(quote);
    };
    if let Some(mut next) = markdown.as_deref().and_then(followed) {
        // Its colour is the reader's, not the source's.
        for (key, value) in &quote.attrs {
            if key == freya_markdown_editor::document::TRANSCLUSION_COLOR {
                next.set_attr(key, Some(value));
            }
        }
        return BlockKind::Transclusion(next);
    }
    let mut line = Inline::default();
    line.insert_atom(
        0,
        Atom::Embed {
            url: target.to_url(),
            label: label.clone(),
            title: None,
        },
    );
    BlockKind::Paragraph(line)
}

/// The quote `markdown` writes.
fn followed(markdown: &str) -> Option<Transclusion> {
    parse(markdown)
        .blocks()
        .iter()
        .find_map(|block| match &block.kind {
            BlockKind::Transclusion(quote) => Some(quote.clone()),
            _ => None,
        })
}

/// What `quote` said the last time and where it was from, as a quote of
/// its own.
fn plain_quote(quote: &Transclusion) -> BlockKind {
    let said = quote.fallback.trim();
    let label = quote.label.trim();
    // A drawing only has its name to keep.
    let lines = if said.is_empty() || said == label {
        label.to_owned()
    } else {
        format!("{said}\n\n{label}")
    };
    let mut whole = Inline::default();
    for block in parse(&lines).blocks() {
        let block: &Block = block;
        let Some(content) = block.kind.content() else {
            continue;
        };
        if !whole.is_empty() {
            let end = whole.len();
            whole.replace(end..end, "\n\n");
        }
        whole.append(content.clone());
    }
    BlockKind::Quote(whole)
}
