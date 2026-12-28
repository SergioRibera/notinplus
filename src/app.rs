//! Freya app shell — brush palette overlay + fullscreen drawing surface.
//!
//! The same `root` component drives desktop (`launch`) and mobile
//! (`#[istmo::mobile_app]`) entry points; only the launcher wrapper
//! differs.
//!
//! Layout is Procreate-shaped: the canvas fills the entire window at
//! `(0, 0)` so pen samples (which arrive in decor-view / fullscreen
//! coordinates from `PenCaptureView`) line up 1:1 with what the freya
//! canvas paints. The palette floats on top as an absolutely-positioned
//! overlay, offset by the safe-area insets published by the platform.

use std::sync::{Arc, Mutex};

use freya::prelude::*;
use freya::router::Outlet;
use notin_i18n::tr;

use istmo::plugins::EdgeInsets;

use crate::route::Route;

use crate::brushes::BrushSet;
use crate::canvas::{AnchorSourceRef, Board, InputMode, RedrawNotifier, drawing_surface, lock};
use crate::hooks::use_safe_area_insets;
use crate::library::{ItemId, ScratchId, TabTarget, ViewSlot};
use crate::prefs;

/// Which flavour of mount the surrounding [`canvas_root`] call represents.
/// Drives per-mount side effects (doc load, viewport sidecar routing)
/// without forcing every caller to re-implement the hook plumbing.
///
/// Plugin-specific concerns (the PDF background, a reader) live with
/// each kind's face. The shell only knows about generic doc flavours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum CanvasMount {
    /// Persisted canvas item — doc + viewport sidecar load from
    /// [`crate::library`] by id; autosave worker spawned on mount.
    /// `slot` names the pane showing it so two panes of the same item
    /// keep their own viewport and board.
    Item { id: ItemId, slot: Option<ViewSlot> },
    /// Scratch surface. No library item; [`crate::drafts`] keeps it.
    Ephemeral(ScratchId),
}

impl CanvasMount {
    /// Item id to drive autosave + viewport sidecar against, if any.
    pub(crate) const fn item(self) -> Option<ItemId> {
        match self {
            Self::Item { id, .. } => Some(id),
            Self::Ephemeral(_) => None,
        }
    }

    /// The pane showing this mount, if it sits in a mesa.
    pub(crate) const fn slot(self) -> Option<ViewSlot> {
        match self {
            Self::Item { slot, .. } => slot,
            Self::Ephemeral(_) => None,
        }
    }

    /// What a tab showing this mount would name.
    pub(crate) const fn target(self) -> TabTarget {
        match self {
            Self::Item { id, .. } => TabTarget::Item(id),
            Self::Ephemeral(id) => TabTarget::Scratch(id),
        }
    }
}

/// Freya context wrapper carrying the long-press anchor-ref closure
/// published by the enclosing linked-source plugin.
///
/// [`canvas_body`] consumes it with `try_consume_context`; when `None` (the
/// default for plain canvas routes) long-press pins land without a plugin
/// `SourceRef` attribution.
///
/// Clone / `PartialEq` are structural over the `Arc` pointer — two
/// contexts compare equal iff they wrap the same closure allocation.
#[derive(Clone)]
pub struct AnchorSourceCtx {
    pub source: AnchorSourceRef,
    /// What a long press on the page does before it drops a bookmark.
    pub text_press: Option<crate::canvas::TextPressRef>,
}

/// Provided by a face that paints its own pages under the ink (the PDF),
/// so the canvas it mounts does not lay the item's paper over them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FacePaintsBackground;

impl PartialEq for AnchorSourceCtx {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.source, &other.source)
    }
}

impl std::fmt::Debug for AnchorSourceCtx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AnchorSourceCtx").finish_non_exhaustive()
    }
}

/// What is kept of the tools of a board, and what of it is already on its
/// way to disk: its brushes with the document it shows, the rest for the
/// whole app.
struct ToolKeeper {
    board: Arc<Mutex<Board>>,
    mount: CanvasMount,
    brushes: BrushSet,
    pan: bool,
    style: notin_beautify::StyleProfile,
}

impl ToolKeeper {
    fn new(board: Arc<Mutex<Board>>, mount: CanvasMount) -> Self {
        let (brushes, pan, style) = Self::now(&board);
        Self {
            board,
            mount,
            brushes,
            pan,
            style,
        }
    }

    fn now(board: &Arc<Mutex<Board>>) -> (BrushSet, bool, notin_beautify::StyleProfile) {
        let board = lock(board);
        (
            BrushSet::of(&board),
            matches!(board.own_tool().mode, InputMode::Pan),
            board.style_profile().clone(),
        )
    }

    /// Keep what changed.
    #[sismo::function("app::keep_tools")]
    fn keep(&mut self) {
        let (brushes, pan, style) = Self::now(&self.board);
        if brushes != self.brushes {
            crate::brushes::keep(self.mount, brushes.clone());
            self.brushes = brushes;
        }
        let restyled = style != self.style;
        if pan == self.pan && !restyled {
            return;
        }
        // The brushes in this record are those from before documents had
        // their own: they stay as they are.
        let mut prefs = prefs::load_prefs();
        if pan != self.pan {
            prefs.input_mode_pan = pan;
        }
        if restyled {
            prefs.style.clone_from(&style);
        }
        if let Err(err) = prefs::save_prefs(&prefs) {
            tracing::error!("save_prefs: {err}");
            return;
        }
        self.pan = pan;
        if restyled {
            // The writing style follows the person to their other devices.
            crate::settings::stored::save_handwriting(&style);
            self.style = style;
        }
    }
}

/// What was just picked goes with a canvas that closes.
impl Drop for ToolKeeper {
    fn drop(&mut self) {
        self.keep();
    }
}

/// Keep the tools of `board` as they change, and when it closes.
fn spawn_tool_keeper(board: Arc<Mutex<Board>>, mount: CanvasMount, rx: flume::Receiver<()>) {
    let mut keeper = ToolKeeper::new(board, mount);
    spawn(traced!("task::app::tool_keeper", async move {
        while rx.recv_async().await.is_ok() {
            while rx.try_recv().is_ok() {}
            keeper.keep();
        }
    }));
}

pub fn run() {
    #[cfg(target_os = "android")]
    {
        use freya::prelude::NativeEvent;
        use winit::event_loop::EventLoop;
        use winit::platform::android::EventLoopBuilderExtAndroid;

        // Freya-winit's default launch path builds `EventLoop::builder().build()`
        // without threading in the `AndroidApp`, so it panics on
        // Android. Pre-build the event loop ourselves, hand off the app
        // handle that `#[istmo::mobile_app]` stashed, and pass the loop
        // in via `with_event_loop`.
        let Some(app) = istmo::android::android_app() else {
            tracing::error!("no AndroidApp: #[istmo::mobile_app] must run before app::run");
            return;
        };
        let event_loop = match EventLoop::<NativeEvent>::with_user_event()
            .with_android_app(app)
            .build()
        {
            Ok(event_loop) => event_loop,
            Err(err) => {
                tracing::error!("android event loop: {err}");
                return;
            }
        };
        install_global_router();
        launch(
            launch_config()
                .with_event_loop(event_loop)
                .with_window(WindowConfig::new(router_root).with_title("NotIn Plus")),
        );
    }

    #[cfg(not(target_os = "android"))]
    {
        use crate::persist::Persisted as _;

        install_global_router();
        // Wayland matches windows to their `.desktop` entry (and its icon)
        // by app id; the bundles name the entry after the bundle id.
        let mut window = WindowConfig::new(router_root)
            .with_title("NotIn Plus")
            .with_app_id(env!("ISTMO_APP_BUNDLE_ID"));
        if let Some(icon) = istmo::app_icon!() {
            window = window.with_icon(LaunchConfig::window_icon(icon));
        }
        let window = window
            .with_window_attributes(|attributes, event_loop| {
                crate::window_state::WindowState::load().apply(attributes, event_loop)
            })
            .with_on_close(|ctx, id| {
                if let Some(app) = ctx.windows.get(&id) {
                    let state = crate::window_state::WindowState::load().capture(app.window());
                    if let Err(err) = state.save() {
                        tracing::warn!("saving the window state: {err}");
                    }
                }
                CloseDecision::Close
            });
        let cfg = launch_config().with_window(window.with_window_handle(|window| {
            // Freya hands us the live winit `Window` exactly once at
            // creation. Upgrade the symbolic pen registration to a
            // real handle attach so the Linux Wayland / XInput2
            // backends can bind to the compositor; macOS / Windows
            // find their native view through the same call.
            if let Some(publisher) = crate::desktop::PEN_PUBLISHER.get()
                && let Err(err) = publisher.register_window(crate::WINDOW_ID, &*window)
            {
                tracing::warn!("pen register_window failed: {err}");
            }
            // The share sheet anchors on the window on macOS / Windows.
            if let Err(err) = istmo_window::WindowRegistry::global()
                .register(istmo_window::WindowId(crate::WINDOW_ID), &*window)
            {
                tracing::warn!("share window registration failed: {err}");
            }
        }));
        launch(cfg);
        crate::route::save_open_documents_and_wait();
        crate::deferred::flush();
        crate::library::index::flush();
        // The window is closed: let the other devices know right away.
        crate::sync::stop();
    }
}

/// The bundled fonts: the canvas hand, and those of every plugin.
#[sismo::function("app::launch_config")]
fn launch_config() -> LaunchConfig {
    let fonts = crate::plugins::catalog().fonts();
    fonts.into_iter().fold(
        LaunchConfig::new()
            .with_plugin(sismo_freya::SismoPlugin::default())
            .with_font(
                crate::canvas_text::FONT_FAMILY,
                crate::canvas_text::FONT_BYTES,
            ),
        |config, font| config.with_font(font.family, font.bytes),
    )
}

fn router_root() -> impl IntoElement {
    LibraryGate
}

/// What the stored library allows the app to do.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Gate {
    Checking,
    Open,
    Stop(crate::library::formats::Incompatible),
}

/// Look at the stored library before anything opens it: the app runs
/// on a library this build reads, and the person decides first what
/// happens to one it does not.
#[derive(Debug, PartialEq)]
struct LibraryGate;

impl Component for LibraryGate {
    #[sismo::function("app::library_gate")]
    fn render(&self) -> impl IntoElement {
        let mut gate = use_state(|| Gate::Checking);
        use_hook(move || {
            spawn(traced!("task::app::library_gate", async move {
                gate.set(match crate::library::formats::on_this_device().await {
                    Ok(Some(found)) => Gate::Stop(found),
                    // A store that cannot be read at all is reported by
                    // the library itself once the app opens it.
                    Ok(None) | Err(_) => Gate::Open,
                });
            }));
        });
        match *gate.read() {
            Gate::Checking => rect()
                .expanded()
                .background(notin_ui_kit::palette().bg)
                .into_element(),
            Gate::Open => AppShell.into_element(),
            Gate::Stop(found) => crate::screens::incompatible::IncompatibleScreen {
                found,
                done: EventHandler::new(move |()| gate.set(Gate::Open)),
            }
            .into_element(),
        }
    }
}

// `RouterContext` is `!Send + !Sync` (it holds an `Rc`-backed
// subscriber set + a `RefCell` history), so a cross-thread
// `OnceLock<RouterContext>` is impossible. The runtime creates
// exactly one on the UI thread and every consumer runs on the same
// thread (Freya event handlers + the shared task executor), so a
// thread-local cell is both correct and sufficient.
thread_local! {
    static GLOBAL_ROUTER: std::cell::OnceCell<freya::router::RouterContext> =
        const { std::cell::OnceCell::new() };
}

fn new_router() -> freya::router::RouterContext {
    freya::router::RouterContext::create_global::<crate::route::Route>(
        freya::router::RouterConfig::default().with_initial_path(crate::route::Route::Home),
    )
}

/// Create the router before launch, so every scope shares it.
fn install_global_router() {
    GLOBAL_ROUTER.with(|cell| {
        cell.get_or_init(new_router);
    });
}

/// The app's router.
#[must_use]
pub fn global_router() -> freya::router::RouterContext {
    GLOBAL_ROUTER.with(|cell| *cell.get_or_init(new_router))
}

/// Root layout that measures its own area and hosts the shared
/// [`ModalPortal`] as the last child of every route. Every dialog /
/// sheet / popover the app opens lands here on top of the router.
#[derive(Debug, PartialEq)]
struct AppShell;

impl Component for AppShell {
    #[sismo::function("app::app_shell")]
    fn render(&self) -> impl IntoElement {
        #[cfg(target_os = "android")]
        use_hook(crate::android_clipboard::install);
        let area = use_state(Area::default);
        let settings = {
            sismo::scope!("app::settings_root");
            crate::settings::use_settings_root()
        };
        {
            sismo::scope!("app::updates_root");
            crate::update::use_updates_root();
        }
        // Before anything new is created.
        use_hook(crate::brushes::begin);
        crate::state::use_library_root();
        crate::screens::home::use_browse_root();
        crate::external_files::use_external_root();
        crate::plugins::host::use_host_pump();
        use_hook(move || {
            sismo::scope!("app::startup_jobs");
            crate::plugins::content::index_library();
            let retention = settings.read().library.trash_retention.millis();
            crate::state::edit(crate::state::LibraryEdit::EmptyTrash, async move |lib| {
                lib.purge_expired(retention).await.map(drop)
            });
        });
        // Text is formatted at render time in the process-global
        // language, so a language change remounts the routed views.
        let lang = use_memo(move || settings.interface_lang());
        let insets = *crate::hooks::provide_safe_area_root().read();
        // Share the measured window area with any descendant that
        // wants to clamp its own popup/overlay inside the viewport —
        // see `notin_ui_kit::ViewportArea` + `clamp_popup_top`.
        provide_context(notin_ui_kit::ViewportArea(area));
        // Share the global router context at AppShell scope so
        // sibling subtrees (`ModalPortal`, `HostOverlay`) see it via
        // `RouterContext::get()` / `::try_get()`. The actual Router
        // component is replaced by `Outlet` below — it would create
        // its own scope-local context and leave siblings blind.
        use_provide_context(global_router);
        // Drain the font-registration buffer that plugins fill via
        // `Host::load_font` during pre-launch `install_host`. This
        // must run inside the freya scheduler context — `use_hook`
        // runs once per `AppShell` mount, exactly when `Platform::get`
        // becomes safe to call.
        use_hook(|| {
            sismo::scope!("app::sync_start");
            crate::sync::start();
        });
        {
            sismo::scope!("app::presence_root");
            crate::sync::use_presence();
        }
        use_hook(crate::deep_link::listen);
        use_hook(crate::external_files::listen);
        use_hook(crate::opened_files::listen);
        #[cfg(not(any(
            target_os = "android",
            target_os = "ios",
            target_os = "tvos",
            target_os = "watchos",
            target_os = "visionos",
        )))]
        use_hook(crate::app_actions::window::listen);
        crate::deep_link::use_launcher_shortcuts();
        use_hook(|| {
            sismo::scope!("app::session_end_listen");
            crate::session_end::listen();
        });
        use_hook(|| {
            sismo::scope!("app::collab_listen");
            crate::screens::collab::listen();
            crate::screens::collab::prune_recents();
        });
        use_hook(|| {
            sismo::scope!("app::announce_crash");
            crate::diagnostics::ui::announce_crash();
        });
        // Files dragged over the window from the system (desktop).
        let mut dragging = use_state(|| false);
        #[cfg(not(any(
            target_os = "android",
            target_os = "ios",
            target_os = "tvos",
            target_os = "watchos",
            target_os = "visionos",
        )))]
        use_hook(move || crate::dropped_files::listen_system(dragging));
        rect()
            .expanded()
            .background(notin_ui_kit::palette().bg)
            .on_global_file_hover(move |_| {
                if !crate::dropped_files::dragging_out() {
                    dragging.set(true);
                }
            })
            .on_global_file_hover_cancelled(move |_| dragging.set(false))
            .on_file_drop(move |e: Event<FileEventData>| {
                dragging.set(false);
                // The app's own document, dragged out and let go on itself.
                if !crate::dropped_files::dragging_out() {
                    crate::dropped_files::dropped(e.file_paths.clone());
                }
            })
            .on_sized({
                let mut area = area;
                move |e: Event<SizedEventData>| area.set(e.area)
            })
            // Router context is installed at the window root via
            // `with_root_context`, so every window-scoped descendant
            // (including sibling `HostOverlay`) sees it. We mount the
            // outlet directly instead of wrapping another `Router`
            // component — otherwise the inner `Router` scope creates
            // its own context and siblings outside its subtree would
            // again lose access.
            .child(
                rect()
                    .expanded()
                    .key(*lang.read())
                    .child(Outlet::<Route>::new()),
            )
            .child(crate::selection::StickySelection)
            .child(crate::external_files::ExternalOverlay)
            .child({
                // Install the host-side ModalChrome context before the
                // portal materialises its children, so every modal
                // body inherits the shell's safe-area insets + pen-mask
                // hooks. Plugin-opened modals that bypass the shell
                // portal still work with the default (no inset, no
                // mask) chrome.
                crate::components::modal::provide_host_modal_chrome();
                crate::components::ModalPortal::new(area)
            })
            .child(crate::dropped_files::DropOverlay { dragging })
            .child(notin_ui_kit::ToastHost::new(insets.bottom))
            .child(crate::follow::FollowFrame { top: insets.top })
    }
}

/// Reactive signals the drawing chrome (toolbar, overlays, sidebar)
/// binds to. Mirrors a Board's live state so the chrome can live above
/// a split layout and still drive whichever pane is currently active.
///
/// All fields are freya [`State`]s — cheap to copy into closures. The
/// active board slot is populated by [`canvas_body`] on mount and
/// cleared on unmount; chrome rendering is a no-op while it is `None`
/// so a transient state (route transition, focus switch) does not
/// crash the overlays.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ChromeState {
    pub(crate) active_board: State<Option<Arc<Mutex<Board>>>>,
    /// Item id backing the active board, if any. Mirrors
    /// `active_board` so overlays that need to address the mount by
    /// library id (e.g. "open the edit sheet for this doc") can
    /// resolve without going through the router — the router points
    /// at a `WorkspaceView` when panes are nested inside one, so its
    /// `canvas_item()` would always be `None` for those mounts.
    pub(crate) active_item: State<Option<ItemId>>,
    /// The point or zone whose card or note has to open.
    pub(crate) asked_place: State<Option<crate::canvas::Ask>>,
    /// Editor of the canvas text box under edit, shared by the boxes and
    /// the formatting bar the chrome docks.
    pub(crate) text_editor: crate::canvas_text::TextEditorSlot,
    /// Last window area of the canvas text toolbar. Bottom overlays add its
    /// height to their offset while a box is edited so they sit above it.
    pub(crate) text_toolbar_area: State<Area>,
    /// What the ink chrome shows, synced by the redraw pump.
    pub(crate) ink: crate::ink::InkState,
}

/// Allocate the chrome signals. Call once per shell that hosts a chrome
/// instance — a route root for single-pane views, a workspace root
/// above multiple panes.
pub(crate) fn use_chrome_state() -> ChromeState {
    ChromeState {
        active_board: use_state(|| Option::<Arc<Mutex<Board>>>::None),
        active_item: use_state(|| Option::<ItemId>::None),
        asked_place: use_state(|| None),
        text_editor: crate::canvas_text::TextEditorSlot::use_slot(),
        text_toolbar_area: use_state(Area::default),
        ink: crate::ink::InkState::use_state(),
    }
}

/// Component wrapper combining [`canvas_body`] and [`canvas_chrome`]
/// into a single pane-local unit. Each instance owns its own
/// [`ChromeState`], so the chrome (toolbar, overlays,
/// bookmark sidebar) is scoped to the pane's body area — not the
/// workspace shell, which would otherwise paint over sibling tab bars.
///
/// Required when the body is mounted inside a dynamic container
/// (workspace pane tree, tabbed shells): the Freya hook runtime demands
/// stable per-component hook order, which only holds when each dynamic
/// child owns its own component instance.
#[derive(Clone, PartialEq)]
pub(crate) struct CanvasPane {
    pub mount: CanvasMount,
}

impl Component for CanvasPane {
    #[sismo::function("app::canvas_pane")]
    fn render(&self) -> impl IntoElement {
        let state = use_chrome_state();
        use_provide_context(move || state.text_editor.popup_reporter());
        // The pages under the sheet, when it is over a PDF.
        let pages = use_hook(try_consume_context::<crate::find::sheet::PagesSlot>);
        crate::find::sheet::use_sheet(self.mount, pages);
        let insets = use_safe_area_insets();
        let pad = *insets.read();
        rect()
            .width(Size::fill())
            .height(Size::fill())
            .content(Content::Flex)
            .child(canvas_body(self.mount, &state))
            .child(canvas_chrome(&state, pad, self.mount))
    }
}

/// Mount a canvas pane: creates the per-mount [`Board`], wires input,
/// publishes the handle to `state.active_board` so sibling chrome can
/// drive it, and returns the Freya drawing surface. Chrome lives at a
/// parent / workspace level — this fn contributes nothing visible
/// beyond the strokes + background it paints.
///
/// Prefer wrapping call sites inside [`CanvasPane`] when mounting from
/// a dynamic container (pane tree, tab bar); the free fn is kept for
/// single-pane routes that call it exactly once per render.
#[sismo::function("app::canvas_body")]
pub(crate) fn canvas_body(mount: CanvasMount, state: &ChromeState) -> impl IntoElement {
    // When an ancestor hoisted the mount — e.g.
    // `DocLinkedView::render` creates the board at the shell level so
    // both halves of a split-view share it — pick up the provided
    // `Board` from context instead of standing up a fresh one. The
    // reuse path skips every init side-effect (prefs workers,
    // redraw-sync, active_boards registration, `init_canvas_mount`)
    // because the hoisting parent already ran them; we still seed the
    // local `ChromeState` signals so the per-side chrome reflects the
    // shared board's current state.
    let shared_board = freya::prelude::try_consume_context::<Arc<Mutex<Board>>>();
    let is_shared = shared_board.is_some();
    let board = use_hook({
        let shared_board = shared_board;
        let mut state_copy = *state;
        move || {
            if let Some(b) = shared_board {
                seed_chrome_from_board(&b, &mut state_copy, mount);
                return b;
            }
            mount_board(mount, &state_copy)
        }
    });
    use_drop({
        let board = Arc::clone(&board);
        let mut active_setter = state.active_board;
        let mut active_item_setter = state.active_item;
        move || {
            sismo::scope!("drop::canvas_body");
            // Per-surface pen-pump deregistration lives inside
            // `drawing_surface`; it owns the surface id and runs its
            // own `use_drop`.
            //
            // Shared mount: lifecycle (active_boards + cancel + the
            // chrome signals) belongs to the hoisting ancestor (see
            // [`crate::doc_linked::DocLinkedView`]'s `use_drop`).
            // Doing it here would clear state the ancestor just
            // re-seeded on a split-toggle remount.
            if is_shared {
                return;
            }
            crate::active_boards::clear_if(mount, &board);
            // Drop any in-flight stroke so a tap mid-navigation does
            // not deliver a trailing Up into the mounted board after
            // its view has already unmounted. An open text edit is kept.
            let mut guard = lock(&board);
            guard.end_text_session();
            guard.press_abort();
            guard.cancel();
            if let CanvasMount::Ephemeral(id) = mount {
                crate::drafts::leave(id, &guard);
            }
            drop(guard);
            // Pointer-equality guard: a newer mount may already have
            // claimed the slot during the route transition.
            let same = active_setter
                .peek()
                .as_ref()
                .is_some_and(|cur| Arc::ptr_eq(cur, &board));
            if same {
                active_setter.set(None);
                if *active_item_setter.peek() == mount.item() {
                    active_item_setter.set(None);
                }
            }
        }
    });
    let anchor_ctx = freya::prelude::try_consume_context::<AnchorSourceCtx>();
    let anchor_source = anchor_ctx.as_ref().map(|ctx| Arc::clone(&ctx.source));
    let text_press = anchor_ctx.and_then(|ctx| ctx.text_press);
    rect()
        .width(Size::fill())
        .height(Size::fill())
        .content(Content::Flex)
        .child(drawing_surface(
            &board,
            state.text_editor,
            mount.item(),
            anchor_source,
            text_press,
        ))
}

/// Create a fresh `Board` for `mount`, restore its brushes,
/// spawn the autosave + prefs + redraw-sync workers, publish the
/// board to `active_boards` + the chrome's `active_board` signal, and
/// install the `Arc<Mutex<Board>>` as a context value so descendants
/// can look it up. Returns the `Arc` for the caller to hold.
///
/// Separated from [`canvas_body`] so shells that need to hoist the
/// mount above a split-view layout (see
/// [`crate::doc_linked::DocLinkedView`]) can run the init at a
/// container scope and have inner canvas calls reuse the published
/// board via `try_consume_context`.
///
/// Must be called inside a component render — spawn + `provide_context`
/// resolve against the current scope.
#[sismo::function("app::mount_board")]
pub(crate) fn mount_board(mount: CanvasMount, state: &ChromeState) -> Arc<Mutex<Board>> {
    let mut active_setter = state.active_board;
    let mut active_item_setter = state.active_item;
    let ink = state.ink;
    let mut asking = state.asked_place;

    let created_at = mount.item().and_then(|item| {
        let data = crate::state::LibraryView::try_get()?.peek_data()?;
        Some(data.item(item)?.created_at)
    });
    let brushes = crate::brushes::on(mount, created_at);
    let board = Arc::new(Mutex::new(Board::default()));
    let window = Platform::get().current_window();
    let (notifier, rx) = RedrawNotifier::new();
    let (prefs_tx, prefs_rx) = flume::unbounded::<()>();
    {
        let mut g = lock(&board);
        g.set_notifier(notifier);
        // Before any UI reads the tools, and before the sink is there: this
        // is not a change to write.
        brushes.take_up(&mut g);
        let saved = prefs::load_prefs();
        g.set_input_mode(saved.input_mode());
        // Learned here or on another device; the toolbar file only holds it
        // from before it travelled.
        g.set_style_profile(crate::settings::stored::handwriting().unwrap_or(saved.style));
        g.set_prefs_sink(prefs_tx);
        if let Some(item) = mount.item() {
            g.set_places_hidden(crate::ink::hidden_in(item));
        }
    }
    spawn_idle_timer(
        &board,
        crate::canvas::WORD_IDLE,
        Board::set_word_waker,
        Board::flush_word,
    );
    spawn_idle_timer(
        &board,
        crate::canvas::HOLD_STILL,
        Board::set_hold_waker,
        Board::hold_elapsed,
    );
    // Seed chrome signals from the restored board state. Done after
    // the prefs apply so overlays open on the correct preset / size
    // / mode on first paint.
    {
        let seen = crate::ink::InkSnapshot::of(&lock(&board));
        ink.show(seen);
    }
    spawn_tool_keeper(Arc::clone(&board), mount, prefs_rx);
    let sync_board = Arc::clone(&board);
    let mut warning = None;
    spawn(traced!("task::app::redraw_sync", async move {
        while rx.recv_async().await.is_ok() {
            sismo::scope!("app::redraw_sync");
            window.request_redraw();
            let (seen, refusal, asked) = {
                let mut board = lock(&sync_board);
                (
                    crate::ink::InkSnapshot::of(&board),
                    board.take_refusal(),
                    board.take_asked(),
                )
            };
            if let Some(hidden) = ink.hides_otherwise(&seen)
                && let Some(item) = mount.item()
            {
                crate::ink::remember_hidden(item, hidden);
            }
            ink.show(seen);
            if asked.is_some() {
                asking.set(asked);
            }
            if let Some(refusal) = refusal {
                warning = Some(explain_refusal(&sync_board, &refusal, warning));
            }
        }
    }));
    // Provide to descendants (settings modal, split-view sibling
    // panes, …) so they can consume via `try_consume_context::
    // <Arc<Mutex<Board>>>()` and operate on this mount's board.
    provide_context(Arc::clone(&board));
    crate::active_boards::set(mount, Arc::clone(&board));
    crate::route::init_canvas_mount(mount, &board);
    // Publish for the sibling chrome. Any previously-published board
    // (a prior mount of the same shell) is overwritten — last-mount
    // -wins matches the pen pump semantics.
    active_setter.set(Some(Arc::clone(&board)));
    active_item_setter.set(mount.item());
    board
}

/// Say why the active layer took nothing and offer the way out, in place of
/// the `previous` warning. The button does nothing once the canvas closed.
fn explain_refusal(
    board: &Arc<Mutex<Board>>,
    refusal: &crate::canvas::Refusal,
    previous: Option<notin_ui_kit::ToastId>,
) -> notin_ui_kit::ToastId {
    use crate::canvas::RefusedBy;
    use notin_ui_kit::{Toast, ToastTone, Toasts};

    // "Layer 1" already says what it is.
    let kind = tr!("ink-layer");
    let layer = if refusal.name.starts_with(&kind) {
        refusal.name.clone()
    } else {
        tr!("ink-layer-named", "layer" => refusal.name.clone())
    };
    let (text, fix) = match refusal.by {
        RefusedBy::Hidden => (
            tr!("ink-layer-hidden", "layer" => layer),
            tr!("ink-layer-show"),
        ),
        RefusedBy::Locked => (
            tr!("ink-layer-locked", "layer" => layer),
            tr!("ink-layer-unlock"),
        ),
    };
    let board = Arc::downgrade(board);
    let refusal = refusal.clone();
    let mut toasts = Toasts::get();
    if let Some(previous) = previous {
        toasts.dismiss(previous);
    }
    toasts.show(
        Toast::new(text)
            .tone(ToastTone::Info)
            .action(fix, move |()| {
                if let Some(board) = board.upgrade() {
                    lock(&board).lift_refusal(&refusal);
                }
            }),
    )
}

/// Reuse-path helper: seed a fresh `ChromeState`'s signals from an
/// existing `Board` published by [`mount_board`] at an ancestor
/// scope. Mirror of the signal-seeding block inside `mount_board` —
/// kept separate so the fresh init path never pays the extra
/// zoom-signal write when the chrome state is one it already seeded.
fn seed_chrome_from_board(board: &Arc<Mutex<Board>>, state: &mut ChromeState, mount: CanvasMount) {
    let seen = crate::ink::InkSnapshot::of(&lock(board));
    state.ink.show(seen);
    state.active_board.set(Some(Arc::clone(board)));
    state.active_item.set(mount.item());
}

#[sismo::function("app::canvas_chrome")]
pub(crate) fn canvas_chrome(
    state: &ChromeState,
    pad: EdgeInsets,
    mount: CanvasMount,
) -> impl IntoElement {
    // Per-pane area probe. Descendants (bookmark card overlay, popups)
    // consume `PaneArea` to clamp against the pane's own bounds instead
    // of the full window.
    let pane_area_signal = use_state(Area::default);
    provide_context(notin_ui_kit::PaneArea(pane_area_signal));
    let Some(board) = state.active_board.read().clone() else {
        return rect();
    };
    let bar_shown = state.text_editor.editing.read().is_some();
    let lift = pad.bottom
        + if bar_shown {
            state.text_toolbar_area.read().height()
        } else {
            0.0
        };
    rect()
        .width(Size::percent(100.))
        .height(Size::percent(100.))
        .layer(Layer::Overlay)
        .position(Position::new_absolute().top(0.0).left(0.0))
        .on_sized({
            let mut setter = pane_area_signal;
            move |e: Event<SizedEventData>| {
                if *setter.peek() != e.area {
                    setter.set(e.area);
                }
            }
        })
        .child(crate::ink::Chrome {
            board: Arc::clone(&board),
            item: *state.active_item.read(),
            state: state.ink,
            lift,
            slot: mount.slot(),
            find: crate::find::sheet::searched(mount),
        })
        .child(crate::ink::AskedPlace {
            board: Arc::clone(&board),
            asked: state.asked_place,
            origin: {
                let area = *pane_area_signal.read();
                (area.min_x(), area.min_y())
            },
            item: *state.active_item.read(),
        })
        .child(crate::canvas_text::text_toolbar(
            &board,
            state.text_editor,
            state.text_toolbar_area,
            pad,
        ))
}

/// Run `fire` on the board once it has been idle for `wait` since the
/// last generation it sent through the waker `install` sets up; a newer
/// generation arriving during the wait restarts it. Exits when the board
/// (and its sender) drops. Closes handwritten words and snaps held
/// strokes to figures.
fn spawn_idle_timer(
    board: &Arc<Mutex<Board>>,
    wait: std::time::Duration,
    install: fn(&mut Board, flume::Sender<u64>),
    fire: fn(&mut Board, u64),
) {
    let (tx, rx) = flume::unbounded::<u64>();
    install(&mut lock(board), tx);
    let board = Arc::downgrade(board);
    spawn(traced!("task::app::idle_timer", async move {
        while let Ok(mut generation) = rx.recv_async().await {
            loop {
                async_io::Timer::after(wait).await;
                match rx.try_recv() {
                    Ok(newer) => generation = newer,
                    Err(_) => break,
                }
            }
            let Some(board) = board.upgrade() else {
                return;
            };
            sismo::scope!("app::idle_timer_fire");
            fire(&mut lock(&board), generation);
        }
    }));
}
