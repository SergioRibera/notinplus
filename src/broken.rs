//! Links that no longer lead anywhere: how each one is doing, and giving
//! it another target or taking it away. Nothing here changes on its own.

use std::sync::{Arc, Mutex};

use freya_markdown_editor::prelude::EditorController;
use notin_plugin::bookmark::SourceRef;

use crate::canvas::{Board, lock};
use crate::collections::{self, Piece};
use crate::library::graveyard::{Buried, Graveyard};
use crate::library::{ItemId, LibraryData};
use crate::plugins::builtin::canvas::Found;
use crate::pulse::Pulse;
use crate::references;

pub mod menu;
#[cfg(test)]
mod tests;
mod text;

pub use text::Swap;

/// How the target of a link is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// It opens.
    Fine,
    /// Its document was deleted for good.
    Deleted,
    /// Its canvas says the point or zone was deleted.
    PlaceDeleted,
    /// Its document is in the trash.
    Trashed,
    /// Nothing here knows its document: it was deleted long ago, or it has
    /// not been synced yet.
    NotHere,
    /// Its document is here and that place in it is not found: it was
    /// deleted, or the latest changes have not arrived.
    PlaceNotFound,
    /// The plugin that shows it is not installed.
    NeedsPlugin,
}

impl Standing {
    /// Its target is gone and will not come back by itself.
    #[must_use]
    pub const fn is_broken(self) -> bool {
        matches!(self, Self::Deleted | Self::PlaceDeleted)
    }

    /// Whether what holds it is still there to be opened.
    #[must_use]
    pub const fn opens(self) -> bool {
        matches!(self, Self::Fine | Self::PlaceDeleted | Self::PlaceNotFound)
    }
}

/// How `target` is doing in `data`.
#[must_use]
#[sismo::function("broken::standing")]
pub fn standing(target: &SourceRef, data: Option<&LibraryData>) -> Standing {
    // Without a library nothing can be said.
    let Some(data) = data else {
        return Standing::Fine;
    };
    let shared = match target {
        SourceRef::External { .. } => return Standing::Fine,
        SourceRef::Canvas { .. } => false,
        SourceRef::Plugin { plugin_id, .. } => match crate::plugins::kind(plugin_id) {
            Some(kind) => kind.info().shared_refs,
            None => return Standing::NeedsPlugin,
        },
    };
    if !shared {
        let Some(item) = collections::live::document_of(target) else {
            return Standing::NotHere;
        };
        match data.item(item) {
            Some(found) if found.trashed.is_some() => return Standing::Trashed,
            Some(_) => {}
            None if Graveyard::load().get(Buried::Item, item.0).is_some() => {
                return Standing::Deleted;
            }
            None => return Standing::NotHere,
        }
    }
    if let Some(id) = references::place_of(target) {
        return match crate::plugins::builtin::canvas_kind().find_place(id) {
            Some(Found::Here(_)) => Standing::Fine,
            Some(Found::Gone(_)) => Standing::PlaceDeleted,
            None => Standing::PlaceNotFound,
        };
    }
    if references::display(target, Some(data)).broken {
        return Standing::PlaceNotFound;
    }
    Standing::Fine
}

/// [`standing`] of a quote that follows `target`, which also has to find
/// the text it shows.
#[must_use]
#[sismo::function("broken::standing_of_quote")]
pub fn standing_of_quote(target: &SourceRef, data: Option<&LibraryData>) -> Standing {
    let now = standing(target, data);
    let silent = now == Standing::Fine
        && !references::pictured(target)
        && matches!(target, SourceRef::Plugin { .. })
        && references::quote_unavailable(target).is_none()
        && references::quote(target, data).is_none();
    if silent { Standing::PlaceNotFound } else { now }
}

/// Where links are written.
#[derive(Clone)]
pub enum Home {
    /// The text of an editor: a note, a box being edited, the note of a
    /// point.
    Editor(EditorController),
    /// Every text of a canvas.
    Board(Arc<Mutex<Board>>),
    /// The pieces of a collection.
    Collection(ItemId),
}

impl PartialEq for Home {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Editor(a), Self::Editor(b)) => a == b,
            (Self::Board(a), Self::Board(b)) => Arc::ptr_eq(a, b),
            (Self::Collection(a), Self::Collection(b)) => a == b,
            _ => false,
        }
    }
}

impl std::fmt::Debug for Home {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Editor(_) => "Home::Editor",
            Self::Board(_) => "Home::Board",
            Self::Collection(_) => "Home::Collection",
        })
    }
}

/// A target some document links to and does not reach.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Broken {
    pub target: SourceRef,
    /// What the document calls it.
    pub label: String,
    pub standing: Standing,
    /// How many times the document links to it.
    pub times: usize,
}

/// A link as a document has it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Written {
    target: SourceRef,
    label: String,
    /// It shows what its target says.
    quote: bool,
}

/// How to take back what was just done to the links of a document.
#[derive(Clone)]
pub struct Undo(Step);

#[derive(Clone)]
enum Step {
    /// The editor, as many changes in as when it was done.
    Editor(EditorController, u64),
    /// The canvas, with as much to undo as when it was done.
    Board(Arc<Mutex<Board>>, usize),
    /// The pieces as they were.
    Collection(ItemId, Vec<Piece>),
}

impl std::fmt::Debug for Undo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            Step::Editor(..) => "Undo::Editor",
            Step::Board(..) => "Undo::Board",
            Step::Collection(..) => "Undo::Collection",
        })
    }
}

impl Undo {
    /// Take it back. `false` when the document changed since, or is
    /// closed: its own undo is the one that knows the order.
    #[sismo::function("broken::undo")]
    pub fn run(self) -> bool {
        let done = match self.0 {
            Step::Editor(editor, at) => {
                let last = editor.is_mounted() && editor.local_revision() == at;
                if last {
                    editor.undo();
                }
                last
            }
            Step::Board(board, depth) => {
                let mut board = lock(&board);
                board.undo_depth() == depth && board.undo()
            }
            Step::Collection(item, pieces) => collections::edit(item, |held| {
                for piece in pieces {
                    match held.piece_mut(piece.id) {
                        Some(now) => {
                            now.source = piece.source;
                            now.saved = piece.saved;
                        }
                        None => held.pieces.push(piece),
                    }
                }
            }),
        };
        changes().beat();
        done
    }
}

static CHANGES: Pulse = Pulse::new();

/// Beats when links were repaired, and when a document can be asked for
/// its links that could not be before.
#[must_use]
pub fn changes() -> &'static Pulse {
    &CHANGES
}

impl Home {
    /// Where `item`, which is on screen, keeps its links.
    #[must_use]
    pub fn of(item: ItemId, data: &LibraryData) -> Option<Self> {
        if data.item(item)?.kind.is(collections::KIND) {
            return Some(Self::Collection(item));
        }
        crate::editor::body_editor(item)
            .map(Self::Editor)
            .or_else(|| crate::active_boards::get_item(item).map(Self::Board))
    }

    /// Whether its links can be changed on this device.
    #[must_use]
    pub fn is_editable(&self) -> bool {
        match self {
            Self::Editor(editor) => editor.is_mounted() && !editor.is_read_only(),
            Self::Board(board) => !lock(board).is_read_only(),
            Self::Collection(item) => crate::sync::can_edit(*item),
        }
    }

    fn written(&self) -> Vec<Written> {
        match self {
            Self::Editor(editor) if editor.is_mounted() => editor.with_document(text::links),
            Self::Editor(_) => Vec::new(),
            Self::Board(board) => {
                let board = lock(board);
                board_links(&board)
            }
            Self::Collection(item) => collections::get(*item)
                .pieces
                .iter()
                .map(|piece| Written {
                    target: piece.source.clone(),
                    label: collections::live::plain(if piece.saved.text.is_empty() {
                        &piece.saved.source
                    } else {
                        &piece.saved.text
                    }),
                    quote: false,
                })
                .collect(),
        }
    }

    /// How many times it links to `target`.
    #[must_use]
    pub fn times(&self, target: &SourceRef) -> usize {
        let url = target.to_url();
        self.written()
            .iter()
            .filter(|link| link.target.to_url() == url)
            .count()
    }

    /// The links that do not lead anywhere now, in the order they are
    /// written, each target once.
    #[must_use]
    #[sismo::function("broken::list")]
    pub fn broken(&self, data: &LibraryData) -> Vec<Broken> {
        let mut out: Vec<Broken> = Vec::new();
        for link in self.written() {
            let url = link.target.to_url();
            if let Some(known) = out.iter_mut().find(|known| known.target.to_url() == url) {
                known.times += 1;
                continue;
            }
            let standing = if link.quote {
                standing_of_quote(&link.target, Some(data))
            } else {
                standing(&link.target, Some(data))
            };
            if standing != Standing::Fine {
                out.push(Broken {
                    target: link.target,
                    label: link.label,
                    standing,
                    times: 1,
                });
            }
        }
        out
    }

    /// Point every link to one of `targets` at what `swap` says, as one
    /// step to undo. `None` when nothing changed.
    #[sismo::function("broken::change")]
    pub fn change(&self, targets: &[SourceRef], swap: &Swap) -> Option<Undo> {
        if !self.is_editable() {
            return None;
        }
        if let Swap::To { target, .. } = swap {
            references::pin(target);
        }
        let urls: Vec<String> = targets.iter().map(SourceRef::to_url).collect();
        let step = match self {
            Self::Editor(editor) => {
                let mut document = editor.document();
                if text::rewrite(&mut document, &urls, swap) == 0 {
                    return None;
                }
                editor.set_document(document);
                Step::Editor(*editor, editor.local_revision())
            }
            Self::Board(board) => {
                let mut held = lock(board);
                if !held.change_links(
                    |markdown| text::rewrite_markdown(markdown, &urls, swap),
                    |target| urls.contains(&target.to_url()),
                    swap.target(),
                ) {
                    return None;
                }
                let depth = held.undo_depth();
                drop(held);
                Step::Board(Arc::clone(board), depth)
            }
            Self::Collection(item) => Step::Collection(*item, change_pieces(*item, &urls, swap)?),
        };
        changes().beat();
        Some(Undo(step))
    }
}

/// Point the pieces of `item` at another place, or take them out. The
/// pieces as they were, or `None` when nothing changed.
fn change_pieces(item: ItemId, urls: &[String], swap: &Swap) -> Option<Vec<Piece>> {
    let before: Vec<Piece> = collections::get(item)
        .pieces
        .iter()
        .filter(|piece| urls.contains(&piece.source.to_url()))
        .cloned()
        .collect();
    let changed = collections::edit(item, |held| match swap {
        Swap::Unlink => held
            .pieces
            .retain(|piece| !before.iter().any(|gone| gone.id == piece.id)),
        Swap::To { target, .. } => {
            let data = crate::state::LibraryView::try_get().and_then(|view| view.peek_data());
            let saved = collections::live::capture(target, None, data.as_deref());
            for piece in &before {
                if let Some(now) = held.piece_mut(piece.id) {
                    now.source = target.clone();
                    now.saved = saved.clone();
                }
            }
        }
    });
    changed.then_some(before)
}

fn board_links(board: &Board) -> Vec<Written> {
    let doc = board.doc();
    let mut out = Vec::new();
    for layer in &doc.layers {
        for text in &layer.texts {
            out.extend(text::links_in(&text.markdown));
        }
    }
    for zone in doc.zones() {
        out.extend(text::links_in(&zone.note));
    }
    for point in doc.bookmarks() {
        out.extend(text::links_in(&point.body));
        out.extend(point.refs.iter().map(|target| Written {
            target: target.clone(),
            label: match target {
                SourceRef::Plugin {
                    selection: Some(said),
                    ..
                } => said.clone(),
                _ => doc.point_name(point.id).unwrap_or_default().to_owned(),
            },
            quote: false,
        }));
    }
    out
}
