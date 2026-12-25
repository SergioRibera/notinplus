//! Copying what is selected on a canvas and pasting it there, on another
//! one or, as text, anywhere else.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::{Toast, ToastId, ToastTone, Toasts};

use crate::canvas::{Board, Clip, Holds, lock};
use crate::editor::images::ItemImages;
use crate::library::ItemId;

/// The last thing copied from a canvas.
struct Copied {
    clip: Clip,
    /// Document it was copied from, which holds its pictures.
    from: Option<ItemId>,
    /// What the system clipboard held right after. Once it holds something
    /// else, that is newer.
    system: Option<String>,
}

thread_local! {
    static COPIED: RefCell<Option<Copied>> = const { RefCell::new(None) };
}

#[cfg(not(test))]
pub(crate) mod system {
    use freya::clipboard::Clipboard;

    pub(crate) fn text() -> Option<String> {
        Clipboard::get().ok()
    }

    /// `false` when the system did not take it.
    pub(crate) fn set_text(text: String) -> bool {
        Clipboard::set(text)
            .inspect_err(|err| tracing::warn!("copying to the system clipboard: {err:?}"))
            .is_ok()
    }
}

/// Tests never reach the clipboard of whoever runs them.
#[cfg(test)]
pub(crate) mod system {
    use std::cell::RefCell;

    thread_local! {
        static TEXT: RefCell<Option<String>> = const { RefCell::new(None) };
    }

    pub(crate) fn text() -> Option<String> {
        TEXT.with_borrow(Clone::clone)
    }

    pub(crate) fn set_text(text: String) -> bool {
        TEXT.set(Some(text));
        true
    }
}

fn system_text() -> Option<String> {
    system::text().filter(|text| !text.is_empty())
}

/// Copy the selection and say so; its texts also reach other apps.
/// Nothing selected, nothing said.
#[sismo::function("ink::copy")]
pub(super) fn copy(board: &Arc<Mutex<Board>>, item: Option<ItemId>) {
    if let Some(held) = take(board, item) {
        say(match held {
            Holds::Drawing => tr!("ink-copied-drawing"),
            Holds::Texts(n) => tr!("ink-copied-texts", "n" => n),
            Holds::Pictures(n) => tr!("ink-copied-pictures", "n" => n),
            Holds::Mixed => tr!("ink-copied-mixed"),
        });
    }
}

/// Show `what` happened, in the place of the notice before it.
fn say(what: String) {
    thread_local! {
        static LAST: Cell<Option<ToastId>> = const { Cell::new(None) };
    }
    let mut toasts = Toasts::get();
    if let Some(last) = LAST.take() {
        toasts.dismiss(last);
    }
    LAST.set(Some(toasts.show(Toast::new(what).tone(ToastTone::Done))));
}

/// Keep a copy of the selection; `None` when nothing is selected.
fn take(board: &Arc<Mutex<Board>>, item: Option<ItemId>) -> Option<Holds> {
    let clip = lock(board).copy_selection()?;
    let holds = clip.holds();
    if let Some(text) = clip.text() {
        system::set_text(text);
    }
    let copied = Copied {
        clip,
        from: item,
        system: system_text(),
    };
    COPIED.with_borrow_mut(|slot| *slot = Some(copied));
    Some(holds)
}

#[sismo::function("ink::cut")]
pub(super) fn cut(board: &Arc<Mutex<Board>>, item: Option<ItemId>) {
    if lock(board).is_read_only() {
        return;
    }
    if let Some(held) = take(board, item) {
        lock(board).selection_delete();
        say(match held {
            Holds::Drawing => tr!("ink-cut-drawing"),
            Holds::Texts(n) => tr!("ink-cut-texts", "n" => n),
            Holds::Pictures(n) => tr!("ink-cut-pictures", "n" => n),
            Holds::Mixed => tr!("ink-cut-mixed"),
        });
    }
}

/// Paste what was copied last, here or in another app, at the world point
/// (under the pointer when there is none).
#[sismo::function("ink::paste")]
pub(super) fn paste(board: &Arc<Mutex<Board>>, item: Option<ItemId>, at: Option<(f32, f32)>) {
    let at = at.unwrap_or_else(|| lock(board).landing_point());
    let system = system_text();
    let ours = COPIED.with_borrow(|copied| {
        copied
            .as_ref()
            .filter(|copied| system.is_none() || copied.system == system)
            .map(|copied| (copied.clip.clone(), copied.from))
    });
    let Some((clip, from)) = ours else {
        if let Some(text) = system {
            lock(board).paste_text(&text, at);
        }
        return;
    };
    match (from, item) {
        (Some(from), Some(to)) if from != to && clip.assets().next().is_some() => {
            let board = Arc::clone(board);
            spawn_in_window(async move {
                let assets = bring_pictures(&clip, from, to).await;
                lock(&board).paste_clip(&clip, at, &assets);
            });
        }
        _ => {
            lock(board).paste_clip(&clip, at, &HashMap::new());
        }
    }
}

/// Copy the pictures of `clip` from one document to the other; what each
/// is called there. One that cannot be read shows as missing.
async fn bring_pictures(clip: &Clip, from: ItemId, to: ItemId) -> HashMap<String, String> {
    let (source, target) = (ItemImages::new(from), ItemImages::new(to));
    let mut names = HashMap::new();
    for asset in clip.assets() {
        if names.contains_key(asset) {
            continue;
        }
        let stored = match source.read(asset).await {
            Ok(raw) => target.store(raw).await,
            Err(err) => Err(err),
        };
        match stored {
            Ok(stored) => {
                names.insert(asset.to_owned(), stored.name);
            }
            Err(err) => crate::editor::images::report_add_failure(&err),
        }
    }
    names
}
