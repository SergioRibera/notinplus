//! Opening things on a mesa.
//!
//! Every path that shows a document comes through here so the rules of
//! where it lands live in one place.
//!
//! Which mesa: the one on screen; from anywhere else, the open desk of
//! this device; [`OpenHint::Desk`] names another.
//!
//! Where on it:
//!
//! * [`OpenHint::Focused`]: a tab on the pane in use.
//! * [`OpenHint::Beside`]: never over what the user is reading, on
//!   another pane, made next to the one in use when it is alone.
//! * [`OpenHint::At`]: a tab on a pane, or a pane beside or below it.
//!
//! A pane that does not fit where it was asked for goes to the other
//! side, or becomes a tab, and says so. A document already open on the
//! mesa is brought forward instead of opened twice; [`open_again`] is
//! how to get a second view of it.
//!
//! Views that render a mesa subscribe to [`changes`] so an open made
//! from outside their own callbacks (Home, a chip, a plugin) refreshes
//! them.

pub mod room;

use std::sync::{Mutex, OnceLock};

use notin_i18n::tr;
use notin_ui_kit::{Toast, ToastTone, Toasts};

pub use self::room::Spot;
use crate::library::shared as open_library;
use crate::library::{
    Library, LibraryError, NotFoundKind, PaneId, Result, SplitSide, TabTarget, WorkspaceId,
};
use crate::route::Route;

/// Where an opened tab should land.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OpenHint {
    Focused,
    Beside,
    At { pane: PaneId, spot: Spot },
    Desk(WorkspaceId),
}

/// Where a target ended up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Opened {
    pub workspace: WorkspaceId,
    pub pane: PaneId,
    /// Where it went, when that is not what was asked for.
    pub instead: Option<Spot>,
}

/// The mesa on screen, if one is.
#[must_use]
pub fn on_screen() -> Option<WorkspaceId> {
    match crate::app::global_router().current::<Route>() {
        Route::Space { id } => Some(id),
        Route::Home | Route::Trash => None,
    }
}

/// Open `target` and go to it. Fire and forget: failures are logged.
pub fn open(target: TabTarget, hint: OpenHint) {
    open_with(target, hint, false);
}

/// Open another view of `target` next to `pane`, though the mesa shows
/// it already. Both share the document; each looks where it wants.
pub fn open_again(target: TabTarget, pane: PaneId) {
    open_with(
        target,
        OpenHint::At {
            pane,
            spot: Spot::Beside,
        },
        true,
    );
}

fn open_with(target: TabTarget, hint: OpenHint, again: bool) {
    sismo::marker(match target {
        TabTarget::Item(_) => "open document",
        TabTarget::Scratch(_) => "open scratch canvas",
        TabTarget::Annotation(_) => "open annotation",
    });
    freya::prelude::spawn_in_window(traced!("task::space::open", async move {
        let Ok(handle) = open_library().await else {
            tracing::warn!("space::open: library unavailable");
            return;
        };
        let opened = {
            let mut lib = handle.lock().await;
            open_on(&mut lib, on_screen(), target, hint, again).await
        };
        match opened {
            Ok(opened) => {
                if let Some(spot) = opened.instead {
                    say_where(spot);
                }
                notify_changed();
                go_to(opened.workspace);
            }
            Err(err) => tracing::error!("space::open: {err}"),
        }
    }));
}

/// Say a document went somewhere else for want of room.
fn say_where(spot: Spot) {
    let text = match spot {
        Spot::Tab => tr!("mesa-landed-tab"),
        Spot::Beside => tr!("mesa-landed-beside"),
        Spot::Below => tr!("mesa-landed-below"),
    };
    Toasts::get().show(Toast::new(text).tone(ToastTone::Info));
}

fn go_to(workspace: WorkspaceId) {
    sismo::scope!("space::navigate");
    let route = Route::Space { id: workspace };
    let router = crate::app::global_router();
    if router.current::<Route>() != route {
        let _ = router.push(route);
    }
}

/// Make `workspace` the active mesa and navigate to it.
pub fn open_space(workspace: WorkspaceId) {
    freya::prelude::spawn_in_window(traced!("task::space::open_mesa", async move {
        let Ok(handle) = open_library().await else {
            return;
        };
        let switched = {
            let mut lib = handle.lock().await;
            lib.set_active_workspace(Some(workspace)).await
        };
        match switched {
            Ok(()) => {
                notify_changed();
                go_to(workspace);
            }
            Err(err) => tracing::error!("space::open_space: {err}"),
        }
    }));
}

/// Open here what another device has open, and go to it.
pub fn bring(from: WorkspaceId) {
    freya::prelude::spawn_in_window(traced!("task::space::bring", async move {
        let Ok(handle) = open_library().await else {
            return;
        };
        let brought = handle.lock().await.bring_tabs(from).await;
        match brought {
            Ok(desk) => open_space(desk),
            Err(err) => tracing::error!("space::bring: {err}"),
        }
    }));
}

/// Open `target` in `lib`, on the mesa `on_screen` or the open desk.
/// With `again`, even when it is already there.
///
/// # Errors
/// Library persistence failures, or a hint naming a pane or a mesa that
/// is gone.
#[sismo::function("notinplus::space::open")]
pub async fn open_on(
    lib: &mut Library,
    on_screen: Option<WorkspaceId>,
    target: TabTarget,
    hint: OpenHint,
    again: bool,
) -> Result<Opened> {
    let workspace = match (hint, on_screen) {
        (OpenHint::Desk(id), _) => id,
        (_, Some(id)) if lib.workspace(id).is_some() => id,
        _ => lib.open_desk()?,
    };
    lib.set_active_workspace(Some(workspace)).await?;
    let missing = || LibraryError::NotFound(NotFoundKind::Workspace(workspace));
    let ws = lib.workspace(workspace).ok_or_else(missing)?;

    if !again && let Some((pane, index)) = ws.find_tab(target) {
        lib.focus_pane_tab(workspace, pane, index).await?;
        return Ok(Opened {
            workspace,
            pane,
            instead: None,
        });
    }

    let used = ws.pane_in_use().ok_or_else(missing)?;
    let used_is_blank = ws
        .layout
        .find_leaf(used)
        .is_some_and(|pane| pane.tabs.is_empty());
    let (pane, wanted) = match hint {
        OpenHint::Focused | OpenHint::Desk(_) => (used, Spot::Tab),
        OpenHint::At { pane, spot } => {
            ws.layout.find_leaf(pane).ok_or_else(missing)?;
            (pane, spot)
        }
        // Nothing is being read there.
        OpenHint::Beside if used_is_blank => (used, Spot::Tab),
        OpenHint::Beside => {
            let other = ws.layout.neighbour(used);
            other.map_or((used, Spot::Beside), |other| (other, Spot::Tab))
        }
    };
    let spot = room::landing(pane, wanted);
    let pane = match spot.split() {
        None => pane,
        Some(orientation) => {
            lib.split_workspace_pane(workspace, pane, orientation, SplitSide::Second)
                .await?
        }
    };
    lib.add_tab(workspace, pane, target).await?;
    lib.focus_workspace_pane(workspace, Some(pane)).await?;
    Ok(Opened {
        workspace,
        pane,
        // A phone never had another place for it.
        instead: (spot != wanted && !room::single()).then_some(spot),
    })
}

type Listeners = Mutex<Vec<flume::Sender<()>>>;

fn listeners() -> &'static Listeners {
    static L: OnceLock<Listeners> = OnceLock::new();
    L.get_or_init(|| Mutex::new(Vec::new()))
}

/// Receiver that gets a tick whenever a mesa changed outside the view
/// that renders it. Drop it to unsubscribe.
#[must_use]
pub fn changes() -> flume::Receiver<()> {
    let (tx, rx) = flume::unbounded();
    if let Ok(mut list) = listeners().lock() {
        list.push(tx);
        sismo::counter!("space.listeners", list.len());
    }
    rx
}

/// Wake every live [`changes`] subscriber.
#[sismo::function("space::notify_changed")]
pub fn notify_changed() {
    if let Ok(mut list) = listeners().lock() {
        list.retain(|tx| tx.send(()).is_ok());
        sismo::counter!("space.listeners", list.len());
    }
}
