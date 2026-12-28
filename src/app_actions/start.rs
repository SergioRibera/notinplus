//! The processes that run the actions. On the desktop: the window, one
//! without it that ends when nobody needs it, and one for each command. On a
//! phone: the one of the app, which the system may start without its window.

#[cfg(not(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "watchos",
    target_os = "visionos",
)))]
mod desktop;
mod phone;

#[cfg(not(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "watchos",
    target_os = "visionos",
)))]
pub(crate) use self::desktop::refresh;
#[cfg(not(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "watchos",
    target_os = "visionos",
)))]
pub use self::desktop::{Serving, command, serve, serve_without_window};
pub use self::phone::Phone;
#[cfg(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "watchos",
    target_os = "visionos",
))]
pub(crate) use self::phone::refresh;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use istmo_app_actions::{AppActions, Asker, ManifestError};
use notin_plugin::UserMessage as _;
use notin_sync::DocStatus;

use super::switch::Switches;
use super::{Library, NoteActionsSet};
use crate::library::{ItemId, bodies};

const APP_ID: &str = env!("ISTMO_APP_BUNDLE_ID");
/// How long it waits for other devices to take what changed.
const LONGEST_SYNC: Duration = Duration::from_secs(120);
/// Time for the other devices to show up.
const GREETING: Duration = Duration::from_secs(3);

static CLOSING: AtomicBool = AtomicBool::new(false);

fn grants_file() -> PathBuf {
    bodies::root_dir().join("app-grants.json")
}

fn actions(asker: Option<impl Asker>) -> Result<AppActions, ManifestError> {
    let builder = AppActions::builder(
        APP_ID,
        istmo_app_actions::manifest!(),
        NoteActionsSet(Library),
    )
    .with_dynamic(super::plugins::Plugins)
    .with_grants(grants_file())
    .enabled(|| !CLOSING.load(Ordering::Acquire) && Switches::load().enabled)
    .open_command_line(|| Switches::load().command_line_is_open)
    .with_question_text(super::window::question_text);
    match asker {
        Some(asker) => builder.with_asker(asker),
        None => builder,
    }
    .build()
}

/// Forgets what each client was given while the app asked by itself.
///
/// # Errors
///
/// When the file stays.
pub(crate) fn forget_permissions() -> std::io::Result<()> {
    match std::fs::remove_file(grants_file()) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Why a process without a window does not run actions.
#[derive(Debug)]
enum NotReady {
    Library(crate::library::LibraryError),
    /// Only a window lets the person decide about it.
    OldLibrary,
    Manifest(ManifestError),
}

impl std::fmt::Display for NotReady {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Library(err) => f.write_str(&err.user_message()),
            Self::OldLibrary => f.write_str("open the app: the library needs a decision first"),
            Self::Manifest(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for NotReady {}

/// Gets a process without a window ready, once its runtime is there.
async fn ready() -> Result<(), NotReady> {
    let found = crate::library::formats::on_this_device()
        .await
        .map_err(NotReady::Library)?;
    if found.is_some() {
        return Err(NotReady::OldLibrary);
    }
    crate::settings::Settings::use_without_interface();
    Ok(())
}

/// What changed in this process without a window, for the other devices.
#[derive(Debug, Default)]
struct Changed {
    items: Vec<ItemId>,
    last: Option<Instant>,
}

static CHANGED: Mutex<Changed> = Mutex::new(Changed {
    items: Vec::new(),
    last: None,
});

/// Something changed and no window is there to sync it.
pub(super) fn sync_later(item: Option<ItemId>) {
    let mut changed = CHANGED.lock().unwrap_or_else(PoisonError::into_inner);
    changed.items.extend(item);
    changed.last = Some(Instant::now());
    drop(changed);
    crate::sync::start();
}

/// Whether there is work left after the last action, sync for at most
/// `longest`.
fn is_busy(longest: Duration) -> bool {
    if crate::flows::create::is_preparing() {
        return true;
    }
    let changed = CHANGED.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(since) = changed.last.map(|last| last.elapsed()) else {
        return false;
    };
    if since >= longest {
        return false;
    }
    let sync = crate::sync::snapshot();
    let is_alone = sync.device.is_some() && sync.trusted.is_empty() && sync.shares.is_empty();
    if is_alone || sync.error.is_some() {
        return false;
    }
    since < GREETING
        || changed
            .items
            .iter()
            .any(|item| sync.docs.get(item) == Some(&DocStatus::Pending))
}

fn save() {
    crate::deferred::flush();
    crate::library::index::flush();
}

fn leave() {
    save();
    crate::sync::stop();
    // What arrived while it said goodbye.
    save();
}
