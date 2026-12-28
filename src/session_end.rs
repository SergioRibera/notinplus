//! A shared session is over for this device: the owner ended it, threw
//! us out, or we walked away.
//!
//! The documents it brought stay on screen until the person acknowledges, then
//! the tabs close, the copies go and the shell returns home. Until then
//! the end is kept on disk, so a restart asks again instead of leaving
//! the copies behind without a word.

use std::path::PathBuf;
use std::sync::Mutex;

use notin_sync::Removal;

use crate::library::ItemId;

const FILE: &str = "session_ends.bin";
/// Permanent shares that stopped, until the person hears about them.
const UNSHARED_FILE: &str = "unshared.bin";

/// One session that ended for a guest.
#[derive(wincode::SchemaWrite, wincode::SchemaRead, Clone, PartialEq, Eq, Debug)]
pub struct SessionEnd {
    pub title: String,
    pub docs: Vec<ItemId>,
    pub reason: Removal,
}

/// Ends waiting for the UI to pick them up.
static PENDING: Mutex<Vec<SessionEnd>> = Mutex::new(Vec::new());
/// Ends announced and not resolved yet, as on disk; `None` until read.
static UNRESOLVED: Mutex<Option<Vec<SessionEnd>>> = Mutex::new(None);
/// Held while [`UNSHARED_FILE`] changes. Those shares are only on disk: they
/// may stop while no window is there to say it.
static UNSHARED: Mutex<()> = Mutex::new(());
static WAKERS: Mutex<Vec<flume::Sender<()>>> = Mutex::new(Vec::new());

fn locked<T>(slot: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
    slot.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Run `f` on the unresolved ends, reading them from disk the first
/// time; those left by an earlier run are queued for the UI again.
fn with_unresolved<T>(f: impl FnOnce(&mut Vec<SessionEnd>) -> T) -> T {
    let mut slot = locked(&UNRESOLVED);
    let ends = slot.get_or_insert_with(|| {
        let earlier: Vec<SessionEnd> = load(FILE);
        locked(&PENDING).extend(earlier.iter().cloned());
        earlier
    });
    let out = f(ends);
    drop(slot);
    out
}

fn path(file: &str) -> PathBuf {
    crate::library::bodies::root_dir().join(file)
}

#[sismo::function("session_end::load")]
fn load<T>(file: &str) -> Vec<T>
where
    Vec<T>: istmo::codec::Decode,
{
    std::fs::read(path(file))
        .ok()
        .and_then(|bytes| notin_plugin::decode(&bytes).ok())
        .unwrap_or_default()
}

#[sismo::function("session_end::store")]
fn store<T>(file: &str, ends: &[T])
where
    [T]: istmo::codec::Encode,
{
    let path = path(file);
    let written = if ends.is_empty() {
        match std::fs::remove_file(&path) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    } else {
        match notin_plugin::encode(ends) {
            Ok(bytes) => crate::persist::write_atomic(&path, &bytes),
            Err(err) => {
                tracing::warn!("session end: encode: {err}");
                return;
            }
        }
    };
    if let Err(err) = written {
        tracing::warn!("session end: save {}: {err}", path.display());
    }
}

/// Queue a session end for the UI. Callable from any thread.
#[sismo::function("session_end::announce")]
pub(crate) fn announce(end: SessionEnd) {
    with_unresolved(|ends| {
        ends.push(end.clone());
        store(FILE, ends);
    });
    locked(&PENDING).push(end);
    wake();
}

/// Tell the person a permanent share is no longer shared with them; their
/// copy stays. Callable from any thread.
#[sismo::function("session_end::announce_unshared")]
pub(crate) fn announce_unshared(title: String, reason: Removal) {
    let turn = locked(&UNSHARED);
    let mut stored = load(UNSHARED_FILE);
    stored.push((title, reason));
    store(UNSHARED_FILE, &stored);
    drop(turn);
    wake();
}

/// Those the person has not heard about, from earlier runs too. They are
/// told once.
fn take_unshared() -> Vec<(String, Removal)> {
    let turn = locked(&UNSHARED);
    let stored = load(UNSHARED_FILE);
    if !stored.is_empty() {
        store::<(String, Removal)>(UNSHARED_FILE, &[]);
    }
    drop(turn);
    stored
}

fn wake() {
    locked(&WAKERS).retain(|tx| tx.send(()).is_ok());
}

/// Watch for session ends from the app root. A session we left
/// ourselves resolves at once; one closed on us asks first. Ends left
/// unanswered by an earlier run ask again.
pub fn listen() {
    with_unresolved(|_| ());
    let (tx, rx) = flume::unbounded();
    locked(&WAKERS).push(tx);
    freya::prelude::spawn_in_window(async move {
        loop {
            {
                sismo::scope!("session_end::wake");
                let ends: Vec<SessionEnd> = locked(&PENDING).drain(..).collect();
                for end in ends {
                    match end.reason {
                        Removal::Left => resolve(end),
                        Removal::Ended | Removal::Expelled => {
                            crate::screens::collab::session_ended(&end);
                        }
                    }
                }
                let unshared = take_unshared();
                for (title, reason) in unshared {
                    crate::screens::collab::share_stopped(&title, reason);
                }
            }
            if rx.recv_async().await.is_err() {
                break;
            }
        }
    });
}

/// Close the session's tabs, drop its copies and go home.
#[sismo::function("session_end::resolve")]
pub fn resolve(end: SessionEnd) {
    with_unresolved(|ends| {
        if let Some(at) = ends.iter().position(|e| *e == end) {
            ends.remove(at);
            store(FILE, ends);
        }
    });
    freya::prelude::spawn_in_window(async move {
        let Ok(handle) = crate::library::shared().await else {
            tracing::warn!("session end: library unavailable");
            return;
        };
        {
            let mut lib = handle.lock().await;
            if let Err(err) = lib.close_item_tabs(&end.docs).await {
                tracing::warn!("session end: close tabs: {err}");
            }
            for item in &end.docs {
                if let Err(err) = lib.forget_item(*item).await {
                    tracing::warn!("session end: drop {item}: {err}");
                }
            }
        }
        crate::space::notify_changed();
        let _ = crate::app::global_router().push(crate::route::Route::Home);
    });
}

#[cfg(test)]
mod tests {
    use super::{Removal, UNSHARED_FILE, announce_unshared, load, take_unshared};

    #[test]
    fn a_share_that_stopped_is_told_once_and_survives_a_restart() {
        crate::paths::sandbox();
        announce_unshared("Curso".to_owned(), Removal::Ended);
        let stored: Vec<(String, Removal)> = load(UNSHARED_FILE);
        assert_eq!(stored, [("Curso".to_owned(), Removal::Ended)]);
        assert_eq!(take_unshared(), stored);
        assert_eq!(take_unshared(), []);
    }
}
