//! The processes that run the actions: the window, one without it that
//! ends when nobody needs it, and one for each command.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use istmo_app_actions::{AppActions, Asker, Command, ManifestError, ServeError};
use notin_plugin::UserMessage as _;
use notin_sync::DocStatus;

use super::switch::Switches;
use super::window::Window;
use super::{Library, NoteActionsSet};
use crate::library::{ItemId, bodies};

const APP_ID: &str = env!("ISTMO_APP_BUNDLE_ID");
/// How long a process without a window waits for one more action.
const IDLE: Duration = Duration::from_secs(60);
/// How long it waits for other devices to take what changed.
const LONGEST_SYNC: Duration = Duration::from_secs(120);
/// The same, for a command somebody waits for.
const LONGEST_SYNC_OF_COMMAND: Duration = Duration::from_secs(10);
/// Time for the other devices to show up.
const GREETING: Duration = Duration::from_secs(3);

static CLOSING: AtomicBool = AtomicBool::new(false);
static SERVING: Mutex<Option<istmo_app_actions::Serving>> = Mutex::new(None);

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
    .open_command_line(|| Switches::load().command_line_is_open);
    match asker {
        Some(asker) => builder.with_asker(asker),
        None => builder,
    }
    .build()
}

fn serving() -> MutexGuard<'static, Option<istmo_app_actions::Serving>> {
    SERVING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The window serving the actions. Dropping it ends that.
#[derive(Debug)]
pub struct Serving(());

impl Drop for Serving {
    fn drop(&mut self) {
        // What an action left goes to disk before another process may read
        // it.
        CLOSING.store(true, Ordering::Release);
        save();
        serving().take();
    }
}

/// Serves the actions from the window. Call it before anything reads the
/// library: a process that has it without a window leaves first.
#[must_use]
#[sismo::function("app_actions::serve")]
pub fn serve() -> Serving {
    match actions(Some(Window)) {
        Ok(actions) => match actions.serve() {
            Ok(started) => *serving() = Some(started),
            Err(err) => tracing::warn!("other apps cannot run actions: {err}"),
        },
        Err(err) => tracing::error!("actions: {err}"),
    }
    Serving(())
}

/// Tells who lists the actions that they changed, or were turned on or off.
pub(crate) fn refresh() {
    if let Some(serving) = &*serving()
        && let Err(err) = serving.refresh()
    {
        tracing::warn!("actions: {err}");
    }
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
    Runtime(istmo::IstmoError),
    Library(crate::library::LibraryError),
    /// Only a window lets the person decide about it.
    OldLibrary,
    Manifest(ManifestError),
    Serve(ServeError),
}

impl std::fmt::Display for NotReady {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Runtime(err) => write!(f, "the runtime: {err}"),
            Self::Library(err) => f.write_str(&err.user_message()),
            Self::OldLibrary => f.write_str("open the app: the library needs a decision first"),
            Self::Manifest(err) => err.fmt(f),
            Self::Serve(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for NotReady {}

fn without_window() -> Result<AppActions, NotReady> {
    crate::desktop::install_without_window().map_err(NotReady::Runtime)?;
    let found =
        pollster::block_on(crate::library::formats::on_this_device()).map_err(NotReady::Library)?;
    if found.is_some() {
        return Err(NotReady::OldLibrary);
    }
    crate::settings::Settings::use_without_interface();
    actions(None::<Window>).map_err(NotReady::Manifest)
}

/// Serves the actions without a window, until a window opens or nobody
/// needs it.
#[sismo::function("app_actions::serve_without_window")]
pub fn serve_without_window() -> ExitCode {
    let started = without_window()
        .and_then(|actions| actions.serve_without_window().map_err(NotReady::Serve));
    let serving = match started {
        Ok(serving) => serving,
        // Whoever asked for this one finds the other.
        Err(NotReady::Serve(ServeError::AlreadyRunning)) => return ExitCode::SUCCESS,
        Err(err) => {
            tracing::error!("actions: {err}");
            return ExitCode::FAILURE;
        }
    };
    serving.wait(IDLE, || is_busy(LONGEST_SYNC));
    leave();
    drop(serving);
    ExitCode::SUCCESS
}

/// Runs a command about the actions.
pub fn command(command: Command) -> ExitCode {
    command.run(APP_ID, without_window, || {
        while is_busy(LONGEST_SYNC_OF_COMMAND) {
            std::thread::sleep(Duration::from_millis(100));
        }
        leave();
    })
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
