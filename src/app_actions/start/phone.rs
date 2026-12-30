//! The actions that Android or iOS start.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use istmo::CancelToken;
use istmo_app_actions::{AppActions, SystemActions};

use super::{LONGEST_SYNC, NotReady, actions, is_busy, leave, ready, save};
use crate::app_actions::window::{self, Window};

/// Runs them, with the window or without it.
#[derive(Clone, Copy, Debug)]
pub struct Phone;

static ACTIONS: OnceLock<AppActions> = OnceLock::new();

/// The system asks for the list only when the app is installed.
#[cfg(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "watchos",
    target_os = "visionos",
))]
pub(crate) const fn refresh() {}

impl Phone {
    async fn actions() -> Result<&'static AppActions, NotReady> {
        if let Some(actions) = ACTIONS.get() {
            return Ok(actions);
        }
        // The app may not have run since it was updated.
        crate::paths::settle();
        if !window::is_open() {
            ready().await?;
        }
        let made = actions(Some(Window)).map_err(NotReady::Manifest)?;
        Ok(ACTIONS.get_or_init(|| made))
    }
}

impl SystemActions for Phone {
    async fn run(&self, request: String, cancel: CancelToken) -> String {
        let answer = match Self::actions().await {
            Ok(actions) => actions.run(request, cancel).await,
            Err(err) => {
                tracing::error!("actions: {err}");
                serde_json::json!({"error": {"kind": "Failed", "message": err.to_string()}})
                    .to_string()
            }
        };
        if !window::is_open() {
            // The system may end the process as soon as it has the answer.
            save();
            settle();
        }
        answer
    }
}

/// Lets the other devices take what changed, for as long as the system keeps
/// the process, and stops the sync unless a window needs it by then.
fn settle() {
    static SETTLING: AtomicBool = AtomicBool::new(false);
    if SETTLING.swap(true, Ordering::AcqRel) {
        return;
    }
    let waiting = std::thread::Builder::new()
        .name("notin-actions-settle".to_owned())
        .spawn(|| {
            while !window::is_open() && is_busy(LONGEST_SYNC) {
                std::thread::sleep(Duration::from_millis(250));
            }
            SETTLING.store(false, Ordering::Release);
            if !window::is_open() {
                leave();
            }
        });
    if let Err(err) = waiting {
        SETTLING.store(false, Ordering::Release);
        tracing::warn!("sync after an action: {err}");
    }
}
