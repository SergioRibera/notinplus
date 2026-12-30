//! Overlay primitive shared by every dialog / sheet / popover in the
//! app.
//!
//! One controller ([`ModalController`]) lives at the root scope, one
//! portal ([`ModalPortal`]) sits as the last child of the app shell,
//! and every consumer calls
//! `ModalController::get().open(Modal::new(body).center())`.
//! `open` replaces the top modal; `push` stacks one above it (Settings
//! › Vincular). Escape and backdrop taps only reach the top one.
//!
//! # Builder style
//!
//! [`Modal`] follows the freya-widget convention: no `.build()`
//! terminator, setters consume `self`, and the type itself implements
//! [`Component`]. It is only rendered by [`ModalPortal`]; consumers
//! should not embed a `Modal` in their own tree.
//!
//! Consumers that need dialog-shaped bodies (title / description /
//! actions) can build them explicitly and hand the resulting element
//! to `Modal::new(body)`. Higher-level wrappers (Dialog, Sheet, …)
//! live in sibling modules and delegate here.

use freya::animation::{
    AnimNum, Ease, Function, OnChange, OnCreation, ReadAnimatedValue,
    use_animation_with_dependencies,
};
use freya::prelude::*;

use crate::components::TapExt;
use crate::viewport::Gutters;

/// Host-provided chrome hooks.
///
/// The covered edges of the window and a mask sink the modal publishes
/// its area to. Installed via
/// `use_provide_context(ModalChrome { … })` at app root; absent context
/// means default (nothing covered, no mask) which is the common case for
/// plugin-opened modals that do not need to block any underlying
/// stroke-canvas input.
#[derive(Clone, Default)]
pub struct ModalChrome {
    /// Live covered edges (system bars, cutouts, keyboard) in layout
    /// units.
    pub gutters: Option<Memo<Gutters>>,
    pub on_sized: Option<Callback<Area, ()>>,
    pub on_dismiss: Option<Callback<(), ()>>,
}

impl ModalChrome {
    /// The covered edges now; subscribes the caller to their changes.
    #[must_use]
    pub fn gutters(&self) -> Gutters {
        self.gutters
            .map(|gutters| *gutters.read())
            .unwrap_or_default()
    }
}

impl std::fmt::Debug for ModalChrome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModalChrome")
            .field("gutters", &self.gutters.map(|gutters| *gutters.peek()))
            .finish_non_exhaustive()
    }
}

/// Where the modal card sits inside the covered area.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ModalPlacement {
    /// Card centered horizontally + vertically over the backdrop.
    /// The default — matches the classic dialog shape.
    #[default]
    Center,
    /// Card anchored to the bottom of the covered area, spanning the
    /// full width by default. Consumers usually set their own
    /// horizontal padding on the body.
    BottomSheet,
    /// No wrapper alignment — the body positions itself with
    /// `Position::new_absolute()` inside the full-area backdrop. Use
    /// for popovers and FAB menus that anchor to a specific corner.
    Manual,
}

impl ModalPlacement {
    /// Card scale and vertical offset at entrance progress `settle`
    /// (0 just opened, 1 at rest). A sheet comes up from the edge it is
    /// anchored to, a dialog grows in place and a popover shows at rest.
    fn entrance(self, settle: f32) -> (f32, f32) {
        let rest = 1.0 - settle;
        match self {
            Self::Center => (0.04f32.mul_add(-rest, 1.0), 0.0),
            Self::BottomSheet => (1.0, 48.0 * rest),
            Self::Manual => (1.0, 0.0),
        }
    }

    /// Whether closing plays an exit. A popover has no motion of its own
    /// to play, so it would only linger; it goes at once.
    const fn plays_exit(self) -> bool {
        !matches!(self, Self::Manual)
    }
}

/// How long a closing modal takes to leave.
const EXIT_MS: u64 = 170;

/// How far the card of the modal around it was dragged away, 0 to 1. The
/// veil clears as much, so the window shows through as a sheet goes down.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ModalDrag(pub State<f32>);

impl std::fmt::Debug for ModalDrag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("ModalDrag").field(&*self.0.peek()).finish()
    }
}

/// Modal descriptor. Cheap to clone (only holds an `Element` and a
/// handful of `Copy` fields), safe to stash inside a `State` for the
/// controller to read/write.
#[derive(Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is an independent switch of the builder"
)]
pub struct Modal {
    /// Tells this modal's overlay apart from the others while it leaves.
    id: u64,
    body: Element,
    placement: ModalPlacement,
    /// Shown and gone at once, with no entrance or exit.
    instant: bool,
    width: Option<f32>,
    dismiss_on_backdrop: bool,
    dismiss_on_escape: bool,
    backdrop_alpha: u8,
    /// Dims what is beneath without blurring it.
    sheer: bool,
    on_close: Option<NoArgCallback<()>>,
    opened_at: std::time::Instant,
}

impl std::fmt::Debug for Modal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Modal")
            .field("placement", &self.placement)
            .field("width", &self.width)
            .field("dismiss_on_backdrop", &self.dismiss_on_backdrop)
            .field("dismiss_on_escape", &self.dismiss_on_escape)
            .field("backdrop_alpha", &self.backdrop_alpha)
            .field("sheer", &self.sheer)
            .finish_non_exhaustive()
    }
}

impl PartialEq for Modal {
    // Force the portal to redraw every time a new Modal is pushed, even
    // when the shape happens to match structurally — bodies are opaque
    // `Element`s and equality across them is meaningless.
    fn eq(&self, _other: &Self) -> bool {
        false
    }
}

impl Modal {
    /// Start a new modal with the given body element. The body owns
    /// its own layout inside the placement-provided container.
    #[must_use]
    pub fn new(body: impl IntoElement + 'static) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self {
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            body: body.into_element(),
            placement: ModalPlacement::default(),
            instant: false,
            width: None,
            dismiss_on_backdrop: true,
            dismiss_on_escape: true,
            backdrop_alpha: 160,
            sheer: false,
            on_close: None,
            opened_at: std::time::Instant::now(),
        }
    }

    #[must_use]
    pub const fn placement(mut self, placement: ModalPlacement) -> Self {
        self.placement = placement;
        self
    }

    /// Appear and go at once. For surfaces opened from the keyboard many
    /// times a day (search, the command palette), where motion only slows.
    #[must_use]
    pub const fn instant(mut self) -> Self {
        self.instant = true;
        self
    }

    #[must_use]
    pub const fn center(self) -> Self {
        self.placement(ModalPlacement::Center)
    }

    #[must_use]
    pub const fn bottom_sheet(self) -> Self {
        self.placement(ModalPlacement::BottomSheet)
    }

    #[must_use]
    pub const fn manual(self) -> Self {
        self.placement(ModalPlacement::Manual)
    }

    /// Pin the card to a specific pixel width. Skipped for
    /// [`ModalPlacement::Manual`] since the body controls its own
    /// geometry.
    #[must_use]
    pub const fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Whether tapping outside the body dismisses the modal. Defaults
    /// to `true`.
    #[must_use]
    pub const fn dismiss_on_backdrop(mut self, dismiss: bool) -> Self {
        self.dismiss_on_backdrop = dismiss;
        self
    }

    /// Whether pressing `Escape` (desktop) or the Android back button
    /// dismisses the modal. Defaults to `true`. Android's hardware /
    /// gesture back arrives via winit as `NamedKey::BrowserBack`.
    #[must_use]
    pub const fn dismiss_on_escape(mut self, dismiss: bool) -> Self {
        self.dismiss_on_escape = dismiss;
        self
    }

    /// 0-255 alpha for the black scrim. Defaults to `160`; drop it to
    /// `0` for a transparent popover.
    #[must_use]
    pub const fn backdrop_alpha(mut self, alpha: u8) -> Self {
        self.backdrop_alpha = alpha;
        self
    }

    /// Dim what is beneath without blurring it, for a modal that shows
    /// there what it is about to do.
    #[must_use]
    pub const fn sheer(mut self) -> Self {
        self.sheer = true;
        self
    }

    /// Fired after the modal closes for any reason (backdrop click,
    /// explicit `ModalController::close`, replacement).
    #[must_use]
    pub fn on_close(mut self, f: impl Into<NoArgCallback<()>>) -> Self {
        self.on_close = Some(f.into());
        self
    }
}

#[derive(Clone, PartialEq, Default, Debug)]
struct ModalState {
    /// Open modals, bottom first. The last one is on top and receives
    /// Escape / back.
    stack: Vec<Modal>,
    /// Closed modals still playing their exit, with the depth they had.
    /// They take no input.
    leaving: Vec<(usize, Modal)>,
}

/// A backdrop tap this soon after opening belongs to the gesture that
/// opened the modal (the release of a secondary click), not to the user
/// dismissing it.
const DISMISS_GRACE: std::time::Duration = std::time::Duration::from_millis(300);

/// Root-scoped controller shared across the app.
///
/// Look up with [`ModalController::get`]: the first call inside the process
/// installs the state on `ScopeId::ROOT` so subsequent calls in any
/// scope observe the same slot.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ModalController {
    state: State<ModalState>,
}

impl std::fmt::Debug for ModalController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModalController").finish_non_exhaustive()
    }
}

impl ModalController {
    /// Fetch (or lazily install) the controller.
    ///
    /// # Panics
    /// Panics if the root scope cannot host a new state — should never
    /// happen in a running freya app, but the underlying
    /// `create_in_scope` may abort in a corrupted runtime.
    #[must_use]
    pub fn get() -> Self {
        if let Some(rt) = try_consume_root_context::<Self>() {
            return rt;
        }
        let controller = Self {
            state: State::create_in_scope(ModalState::default(), ScopeId::ROOT),
        };
        provide_context_for_scope_id(controller, ScopeId::ROOT);
        controller
    }

    /// Replace the top modal with `modal` (or open it when none is
    /// open). Fires the replaced modal's `on_close`.
    #[cfg_attr(feature = "sismo", sismo::function("kit::modal_open"))]
    pub fn open(&mut self, modal: Modal) {
        let replaced = self.state.write().stack.pop();
        self.retire(replaced);
        self.state.write().stack.push(modal);
    }

    /// Open `modal` on top of the current one, which stays underneath
    /// (Settings › Vincular, a confirmation over a sheet).
    #[cfg_attr(feature = "sismo", sismo::function("kit::modal_push"))]
    pub fn push(&mut self, modal: Modal) {
        self.state.write().stack.push(modal);
    }

    /// Dismiss the current modal (fires `on_close` if set). No-op when
    /// nothing is open.
    #[cfg_attr(feature = "sismo", sismo::function("kit::modal_close"))]
    pub fn close(&mut self) {
        if !self.is_open() {
            return;
        }
        let closed = self.state.write().stack.pop();
        self.retire(closed);
    }

    /// Play the exit of a modal just taken off the stack and fire its
    /// `on_close`.
    #[cfg_attr(feature = "sismo", sismo::function("kit::modal_retire"))]
    fn retire(&mut self, modal: Option<Modal>) {
        if let Some(modal) = &modal
            && !modal.instant
            && modal.placement.plays_exit()
            && !crate::theme::reduce_motion()
        {
            self.leave(modal.clone());
        }
        Self::fire_on_close(modal);
    }

    /// Keep `modal` on screen while its exit plays, then drop it.
    #[cfg_attr(feature = "sismo", sismo::function("kit::modal_leave"))]
    fn leave(&mut self, modal: Modal) {
        let id = modal.id;
        let depth = self.state.peek().stack.len();
        self.state.write().leaving.push((depth, modal));
        let mut state = self.state;
        spawn_in_window(traced!("task::kit::modal_leave", async move {
            async_io::Timer::after(std::time::Duration::from_millis(EXIT_MS + 30)).await;
            state.write().leaving.retain(|(_, m)| m.id != id);
        }));
    }

    /// Run `f` when the top modal closes for any reason (backdrop,
    /// Escape, `close`).
    pub fn set_top_on_close(&mut self, f: impl Into<NoArgCallback<()>>) {
        if let Some(top) = self.state.write().stack.last_mut() {
            top.on_close = Some(f.into());
        }
    }

    /// Forget the top modal's close callback (it is being handed over
    /// elsewhere, not dismissed).
    pub fn clear_top_on_close(&mut self) {
        if let Some(top) = self.state.write().stack.last_mut() {
            top.on_close = None;
        }
    }

    /// Dismiss every open modal, top first.
    #[cfg_attr(feature = "sismo", sismo::function("kit::modal_close_all"))]
    pub fn close_all(&mut self) {
        while self.is_open() {
            self.close();
        }
    }

    /// Whether a modal is currently open. Useful for suppressing
    /// hotkeys or backdrop hits from outside handlers.
    #[must_use]
    pub fn is_open(&self) -> bool {
        !self.state.read().stack.is_empty()
    }

    /// How many modals are stacked.
    #[must_use]
    pub fn depth(&self) -> usize {
        self.state.read().stack.len()
    }

    #[cfg_attr(feature = "sismo", sismo::function("kit::modal_fire_on_close"))]
    fn fire_on_close(modal: Option<Modal>) {
        if let Some(cb) = modal.and_then(|m| m.on_close) {
            cb.call();
        }
    }
}

/// Renders the currently open modal (if any) over the tracked `area`.
/// Place as the **last child** of the app shell so it stacks above
/// every route.
#[derive(Clone, PartialEq, Eq)]
pub struct ModalPortal {
    area: State<Area>,
}

impl std::fmt::Debug for ModalPortal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModalPortal").finish_non_exhaustive()
    }
}

impl ModalPortal {
    #[must_use]
    pub fn new(area: impl Into<State<Area>>) -> Self {
        Self { area: area.into() }
    }
}

impl Component for ModalPortal {
    #[cfg_attr(feature = "sismo", sismo::function("kit::modal_portal"))]
    fn render(&self) -> impl IntoElement {
        let controller = ModalController::get();
        let ModalState { stack, leaving } = controller.state.read().clone();
        let top = stack.len().saturating_sub(1);
        // Whether a modal under `depth` already blurs what is beneath.
        let veiled_below = |depth: usize| {
            stack
                .iter()
                .take(depth)
                .any(|m| Veil::for_model(m, false) == Veil::Blur)
        };
        // A modal opened where another is still leaving (one sheet
        // swapped for the next) takes over that one's veil and keeps its
        // card back until the exit is over, so the two cards never cross.
        let leaving_at = |depth: usize| leaving.iter().any(|(d, _)| *d == depth);
        let open = stack.iter().enumerate().map(|(depth, model)| {
            let waiting = !model.instant && leaving_at(depth);
            (depth, model, false, waiting)
        });
        let closing = leaving.iter().map(|(depth, model)| {
            let handed_over = stack.len() > *depth;
            (*depth, model, true, handed_over)
        });
        let overlays: Vec<Element> = open
            .chain(closing)
            .map(|(depth, model, leaving, swapped)| {
                let veil = if leaving && swapped {
                    Veil::Clear
                } else {
                    Veil::for_model(model, veiled_below(depth))
                };
                // Keyed by modal, so a closing one keeps its overlay and
                // plays the exit instead of being built again.
                rect()
                    .key(model.id)
                    .child(ModalOverlay {
                        model: model.clone(),
                        area: self.area,
                        depth,
                        is_top: !leaving && depth == top,
                        leaving,
                        waiting: !leaving && swapped,
                        veil,
                    })
                    .into_element()
            })
            .collect();
        rect()
            .position(Position::new_absolute().top(0.0).left(0.0))
            .children(overlays)
    }
}

/// What a modal paints over the layers beneath it. Only the lowest
/// modal of a stack blurs; the ones above dim lightly so the blur is
/// never applied twice.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Veil {
    Blur,
    Dim,
    /// All of its alpha and no blur.
    Sheer,
    /// Popovers: nothing visible, but still solid so the pointer does
    /// not hover what lies under it.
    Clear,
}

impl Veil {
    const BLUR: f32 = 10.0;

    const fn for_layer(alpha: u8, below_is_veiled: bool) -> Self {
        match (alpha, below_is_veiled) {
            (0, _) => Self::Clear,
            (_, false) => Self::Blur,
            (_, true) => Self::Dim,
        }
    }

    /// The veil of `model` over layers that are blurred already or not.
    const fn for_model(model: &Modal, below_is_veiled: bool) -> Self {
        match Self::for_layer(model.backdrop_alpha, below_is_veiled) {
            Self::Blur if model.sheer => Self::Sheer,
            veil => veil,
        }
    }

    /// Scrim colour and blur radius at animation progress `t`.
    fn paint(self, alpha: u8, t: f32) -> (Color, f32) {
        let scaled = |a: f32| {
            // Clamped to 1..=255 so the scrim stays solid for hit testing.
            #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let a = (a * t).round().clamp(1.0, 255.0) as u8;
            Color::from_argb(a, 0, 0, 0)
        };
        match self {
            Self::Blur => (scaled(f32::from(alpha)), Self::BLUR * t),
            Self::Dim => (scaled(f32::from(alpha) / 3.0), 0.0),
            Self::Sheer => (scaled(f32::from(alpha)), 0.0),
            Self::Clear => (Color::from_argb(1, 0, 0, 0), 0.0),
        }
    }
}

#[derive(Clone, PartialEq)]
struct ModalOverlay {
    model: Modal,
    area: State<Area>,
    depth: usize,
    is_top: bool,
    /// Closed: playing its exit, taking no input.
    leaving: bool,
    /// Opened over one still leaving at the same depth: the veil is
    /// already up, the card waits for the exit to end.
    waiting: bool,
    veil: Veil,
}

impl std::fmt::Debug for ModalOverlay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModalOverlay")
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

/// How far the veil and the card of a modal have come in, 0 to 1 each.
///
/// The card is never faded: freya applies opacity to every node on its
/// own, so a half-transparent card shows its own panels and the veil
/// through each other. The veil fades in behind it, and back out, a
/// little faster, when `leaving`, while the card grows (floating) or
/// rises (sheets) with its progress (see [`ModalPlacement::entrance`]).
/// `instant` modals skip both.
/// While `waiting` the entrance holds still and starts once it clears; a
/// modal that waited found the veil already up and never fades it in.
#[cfg_attr(feature = "sismo", sismo::function("kit::modal_use_progress"))]
fn use_progress(instant: bool, leaving: bool, waiting: bool) -> (f32, f32) {
    let took_over = use_hook(|| waiting);
    let entrance = use_animation_with_dependencies(&waiting, |conf, waiting| {
        conf.on_creation(if *waiting {
            OnCreation::Nothing
        } else {
            OnCreation::Run
        });
        conf.on_change(OnChange::Rerun);
        (
            AnimNum::new(0., 1.)
                .time(180)
                .ease(Ease::Out)
                .function(Function::Cubic),
            AnimNum::new(0., 1.)
                .time(240)
                .ease(Ease::Out)
                .function(Function::Expo),
        )
    });
    let exit = use_animation_with_dependencies(&leaving, |conf, leaving| {
        conf.on_creation(OnCreation::Finish);
        conf.on_change(OnChange::Rerun);
        AnimNum::new(1.0, if *leaving { 0.0 } else { 1.0 })
            .time(EXIT_MS)
            .ease(Ease::In)
            .function(Function::Cubic)
    });
    if instant || crate::theme::reduce_motion() {
        (1.0, 1.0)
    } else if leaving {
        let left = exit.get().value();
        (left, left)
    } else {
        let (fade, settle) = entrance.get().value();
        (if took_over { 1.0 } else { fade }, settle)
    }
}

impl Component for ModalOverlay {
    #[cfg_attr(feature = "sismo", sismo::function("kit::modal_overlay"))]
    fn render(&self) -> impl IntoElement {
        let area = *self.area.read();
        let model = self.model.clone();
        // Optional host chrome — insets (bottom gutter) + mask sink.
        // Absent context means a plugin-mounted modal that does not
        // need safe-area padding or pen-input blocking.
        let chrome = use_try_consume::<ModalChrome>().unwrap_or_default();
        let gutters = chrome.gutters();
        let dismiss_sink = chrome.on_dismiss.clone();
        use_drop(move || {
            #[cfg(feature = "sismo")]
            sismo::scope!("drop::modal_overlay");
            if let Some(cb) = dismiss_sink {
                cb.call(());
            }
        });

        let (fade, settle) = use_progress(model.instant, self.leaving, self.waiting);

        let width = area.width();
        let height = area.height();
        // Where the card may sit: the window without its covered edges
        // (system bars, cutouts, keyboard). The backdrop still covers the
        // whole window so taps on those edges dismiss the modal.
        let frame = gutters.inside(area);
        let placement = model.placement;
        let dismiss = model.dismiss_on_backdrop;
        let dismiss_on_escape = model.dismiss_on_escape && self.is_top;
        // Two overlay levels per modal (veil and card), under toasts and hints.
        let level = (crate::tokens::layer::MODAL
            + 2 * u8::try_from(self.depth.min(5)).unwrap_or(5))
        .min(crate::tokens::layer::MODAL_MAX - 1);
        let ModalDrag(dragged) = use_provide_context(|| ModalDrag(State::create(0.0)));
        let cleared = 1.0 - dragged.read().clamp(0.0, 1.0);
        let (scrim, blur) = self.veil.paint(model.backdrop_alpha, fade * cleared);
        let (scale, rise) = placement.entrance(settle);
        let opened_at = model.opened_at;
        // A pinned width never runs past the side gutters.
        let body_width = model.width.map(|w| w.min((frame.width() - 32.0).max(0.0)));
        let body = model.body;

        // Backdrop and card are rendered as **siblings** under the
        // top-level layer-overlay rect. Freya bubbles press events up
        // the ancestor chain of the hit element, never across siblings
        // — so a click on the card can never trigger the backdrop's
        // dismiss handler, and nested `Modal::open` calls from inside
        // a card body install the new modal without the previous
        // card's backdrop re-closing it. Empty-space clicks still
        // land directly on the backdrop, which fires `close` when
        // `dismiss_on_backdrop` is set.
        //
        // Manual placement is a special case: the body positions
        // itself absolutely (e.g. FabMenu anchors its card to the
        // bottom-right), so we skip the card_container wrapper and
        // paint the body directly as backdrop's sibling. A wrapper
        // rect would cover the full area and swallow empty-space
        // clicks that should have dismissed the popover.
        let body_node = rect()
            .layer(Layer::OverlayLevel(level + 1))
            .maybe(body_width.is_some(), |r| {
                r.width(Size::px(body_width.unwrap_or_default()))
            })
            .scale((scale, scale))
            .child(body);

        let card_layer = match placement {
            ModalPlacement::Manual => body_node.offset_y(rise).into_element(),
            ModalPlacement::Center | ModalPlacement::BottomSheet => {
                card_container(placement, frame, height)
                    // The container moves it, being of one size: a rect
                    // that hugs its content and gets an offset and another
                    // height at once is left where the old height put it.
                    .offset_y(rise)
                    .layer(Layer::OverlayLevel(level + 1))
                    .child(body_node)
                    .into_element()
            }
        };

        rect()
            .layer(Layer::OverlayLevel(level))
            .position(Position::new_absolute().top(0.0).left(0.0))
            .width(Size::px(width))
            .height(Size::px(height))
            .interactive(!self.leaving)
            .on_sized({
                let sink = chrome.on_sized;
                move |e: Event<SizedEventData>| {
                    if let Some(cb) = &sink {
                        cb.call(e.area);
                    }
                }
            })
            .maybe(dismiss_on_escape, |r| {
                r.on_global_key_down(|e: Event<KeyboardEventData>| {
                    if matches!(e.key, Key::Named(NamedKey::Escape | NamedKey::BrowserBack)) {
                        e.stop_propagation();
                        ModalController::get().close();
                    }
                })
            })
            .child(
                rect()
                    .position(Position::new_absolute().top(0.0).left(0.0))
                    .width(Size::px(width))
                    .height(Size::px(height))
                    .background(scrim)
                    .maybe(blur > 0.0, |r| r.backdrop_blur(blur))
                    .maybe(dismiss && self.is_top, |r| {
                        r.on_tap(move |_| {
                            if opened_at.elapsed() >= DISMISS_GRACE {
                                ModalController::get().close();
                            }
                        })
                    }),
            )
            .maybe_child((!self.waiting).then_some(card_layer))
    }
}

/// Placement-aware wrapper that positions the card; it takes no presses, so
/// those around the card reach the backdrop sibling underneath. `frame` is
/// the window without its covered edges, where centred cards sit in the
/// middle, and `window` the height of all of it.
/// Sheets rest on the bottom of the window and keep their own content above
/// the system bar and the keyboard.
#[cfg_attr(feature = "sismo", sismo::function("kit::modal_card_container"))]
fn card_container(placement: ModalPlacement, frame: Area, window: f32) -> Rect {
    match placement {
        ModalPlacement::Center => rect()
            .position(
                Position::new_absolute()
                    .top(frame.min_y())
                    .left(frame.min_x()),
            )
            .width(Size::px(frame.width()))
            .height(Size::px(frame.height()))
            .center(),
        // As tall as the window, with the sheet at its end: held by its own
        // bottom, a sheet that changes height stays where the old one put
        // it. What it leaves free lets presses through to the backdrop.
        ModalPlacement::BottomSheet => rect()
            .position(Position::new_absolute().top(0.0).left(frame.min_x()))
            .width(Size::px(frame.width()))
            .height(Size::px(window))
            .main_align(Alignment::End)
            .cross_align(Alignment::Center),
        // Manual: body owns positioning, wrapper unused (handled by
        // caller emitting `body_node` directly as backdrop sibling).
        ModalPlacement::Manual => rect(),
    }
}
