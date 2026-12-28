//! The window, the process without one and the commands.

use std::process::ExitCode;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use istmo_app_actions::{AppActions, Command, ServeError};

use super::{APP_ID, CLOSING, LONGEST_SYNC, NotReady, actions, is_busy, leave, save};
use crate::app_actions::window::Window;

/// How long a process without a window waits for one more action.
const IDLE: Duration = Duration::from_secs(60);
/// The same, for a command somebody waits for.
const LONGEST_SYNC_OF_COMMAND: Duration = Duration::from_secs(10);

static SERVING: Mutex<Option<istmo_app_actions::Serving>> = Mutex::new(None);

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

/// Why a process without a window does not run actions.
#[derive(Debug)]
enum NotStarted {
    Runtime(istmo::IstmoError),
    NotReady(NotReady),
    Serve(ServeError),
}

impl std::fmt::Display for NotStarted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Runtime(err) => write!(f, "the runtime: {err}"),
            Self::NotReady(err) => err.fmt(f),
            Self::Serve(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for NotStarted {}

fn without_window() -> Result<AppActions, NotStarted> {
    crate::desktop::install_without_window().map_err(NotStarted::Runtime)?;
    pollster::block_on(super::ready()).map_err(NotStarted::NotReady)?;
    actions(None::<Window>)
        .map_err(NotReady::Manifest)
        .map_err(NotStarted::NotReady)
}

/// Serves the actions without a window, until a window opens or nobody
/// needs it.
#[sismo::function("app_actions::serve_without_window")]
pub fn serve_without_window() -> ExitCode {
    let started = without_window()
        .and_then(|actions| actions.serve_without_window().map_err(NotStarted::Serve));
    let serving = match started {
        Ok(serving) => serving,
        // Whoever asked for this one finds the other.
        Err(NotStarted::Serve(ServeError::AlreadyRunning)) => return ExitCode::SUCCESS,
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
