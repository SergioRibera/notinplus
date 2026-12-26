//! Scratch canvases, kept on this device while a tab may show them: a
//! draft is still there after looking at another tab, going Home or
//! closing the app.
//!
//! The files live at `<library root>/drafts/<id>.bin`. They outlive the
//! tab that showed them until the app opens again, so closing a tab can
//! be undone.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::app::CanvasMount;
use crate::canvas::{Board, Viewport};
use crate::doc::Doc;
use crate::library::{ScratchId, bodies};

/// A draft nobody is showing right now.
struct Held {
    bytes: Vec<u8>,
    viewport: Viewport,
}

fn held() -> MutexGuard<'static, Option<HashMap<ScratchId, Held>>> {
    static HELD: Mutex<Option<HashMap<ScratchId, Held>>> = Mutex::new(None);
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

fn dir() -> PathBuf {
    bodies::root_dir().join("drafts")
}

fn file_name(id: ScratchId) -> String {
    format!("{:016x}.bin", id.0)
}

/// The canvas showing `id` goes away: remember what it holds and where
/// it was looking.
#[sismo::function("drafts::leave")]
pub(crate) fn leave(id: ScratchId, board: &Board) {
    match board.doc().snapshot_bytes() {
        Ok(bytes) => {
            held().get_or_insert_default().insert(
                id,
                Held {
                    bytes,
                    viewport: board.viewport(),
                },
            );
        }
        Err(err) => tracing::error!("draft {id:?}: {err}"),
    }
}

/// Write the draft shown on `board` to disk.
#[sismo::function("drafts::save")]
pub(crate) fn save(id: ScratchId, board: &Arc<Mutex<Board>>) {
    let bytes = crate::canvas::lock(board).doc().snapshot_bytes();
    let bytes = match bytes {
        Ok(bytes) => bytes,
        Err(err) => {
            tracing::error!("draft {id:?}: {err}");
            return;
        }
    };
    if let Err(err) = crate::persist::write_atomic(&dir().join(file_name(id)), &bytes) {
        tracing::error!("draft {id:?}: {err}");
    }
}

/// What draft `id` held when it was last shown, and where it looked.
#[must_use]
#[sismo::function("drafts::load")]
pub(crate) fn load(id: ScratchId) -> Option<(Doc, Option<Viewport>)> {
    let kept = held()
        .as_ref()
        .and_then(|all| all.get(&id))
        .map(|held| (held.bytes.clone(), Some(held.viewport)));
    let (bytes, viewport) =
        kept.or_else(|| Some((std::fs::read(dir().join(file_name(id))).ok()?, None)))?;
    match Doc::from_snapshot(&bytes) {
        Ok(doc) => Some((doc, viewport)),
        Err(err) => {
            tracing::error!("draft {id:?}: {err}");
            None
        }
    }
}

/// The content of draft `id`, shown or not. `None` when nothing was
/// ever written on it.
#[must_use]
pub(crate) fn written(id: ScratchId) -> Option<Doc> {
    let shown = crate::active_boards::get(CanvasMount::Ephemeral(id))
        .map(|board| crate::canvas::lock(&board).doc().clone());
    shown
        .or_else(|| load(id).map(|(doc, _)| doc))
        .filter(|doc| !doc.is_blank())
}

/// Forget every draft no tab shows.
pub(crate) fn keep_only(live: &HashSet<ScratchId>) {
    keep_only_in(&dir(), live);
}

fn keep_only_in(dir: &Path, live: &HashSet<ScratchId>) {
    let Ok(files) = std::fs::read_dir(dir) else {
        return;
    };
    let live: HashSet<String> = live.iter().map(|id| file_name(*id)).collect();
    for file in files.flatten() {
        if file.file_name().to_str().is_some_and(|n| live.contains(n)) {
            continue;
        }
        if let Err(err) = std::fs::remove_file(file.path()) {
            tracing::warn!("old draft {}: {err}", file.path().display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_drafts_of_a_tab_stay() {
        let dir = std::env::temp_dir().join(format!("notinplus-drafts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (open, closed) = (ScratchId(1), ScratchId(u64::MAX));
        for id in [open, closed] {
            std::fs::write(dir.join(file_name(id)), b"x").unwrap();
        }
        keep_only_in(&dir, &HashSet::from([open]));
        assert!(dir.join(file_name(open)).exists());
        assert!(!dir.join(file_name(closed)).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
