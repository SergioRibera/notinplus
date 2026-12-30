//! Moving a bottom sheet with the finger.
//!
//! - A sheet taller than most of the window rests at two heights: open
//!   part of the way, and as tall as it gets. Any other rests as tall as
//!   its content.
//! - Between them the sheet changes its height, so its footer stays in
//!   sight. Under the lowest one it goes down whole, and the veil behind
//!   clears.
//! - Over the content one finger moves both: going up the sheet grows
//!   first and then the content scrolls; going down the content comes back
//!   to its top first and then the sheet goes down. The finger never has to
//!   lift in between.
//! - On release the sheet glides to the nearest height, or to the next one
//!   the way it was flung.
//!
//! The header, the handle and the footer drag with the mouse too; the
//! content only with a finger, since a mouse drag there selects.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use freya::prelude::*;

use crate::modal::{ModalController, ModalDrag};

/// Travel before a press becomes a drag or a scroll.
const UNCERTAINTY_PX: f64 = 3.0;
/// Share of the lowest height under which a released sheet closes.
const KEEPS_OPEN: f32 = 0.48;
/// Speed, in px/s, past which a released sheet goes on the way it moved.
const MIN_FLING: f32 = 450.0;
/// How long the sheet takes to glide to a height, or out.
const SETTLE_MS: f32 = 225.0;
const LEAVE_MS: f32 = 170.0;
/// How much of the window a sheet with more content than fits takes when it
/// opens.
const PART: f32 = 0.6;
/// Content that needs no more of the window than this shows whole.
const WHOLE: f32 = 0.8;
/// Less window than this (a phone on its side, a keyboard up) is not worth
/// splitting.
const SPLITS_FROM: f32 = 560.0;
/// A finger still for this long on a text field is selecting in it.
const HOLD: Duration = Duration::from_millis(500);

/// The heights a sheet rests at; the same one twice when there is one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Stops {
    pub(super) low: f32,
    pub(super) high: f32,
}

impl Stops {
    /// For a sheet `natural` tall with all its content in sight, in a
    /// window with `room` for it.
    pub(super) fn new(natural: f32, room: f32) -> Self {
        let high = natural.min(room);
        let low = if room >= SPLITS_FROM && natural > room * WHOLE {
            room * PART
        } else {
            high
        };
        Self { low, high }
    }

    /// For a sheet that always shows as much as fits.
    pub(super) fn whole(natural: f32, room: f32) -> Self {
        let high = natural.min(room);
        Self { low: high, high }
    }

    pub(super) fn split(self) -> bool {
        self.high - self.low > 1.0
    }

    /// Where a sheet left at `shown` moving at `velocity` (px/s, positive
    /// downwards) goes; `None` to close it.
    fn settle(self, shown: f32, velocity: f32, closes: bool) -> Option<f32> {
        let kept = |keeps: bool| (keeps || !closes).then_some(self.low);
        if shown < self.low {
            return if velocity.abs() > MIN_FLING {
                kept(velocity < 0.0)
            } else {
                kept(shown > self.low * KEEPS_OPEN)
            };
        }
        let up = if velocity.abs() > MIN_FLING {
            velocity < 0.0
        } else {
            shown > f32::midpoint(self.low, self.high)
        };
        Some(if up { self.high } else { self.low })
    }
}

/// What a press over the sheet became.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Claim {
    #[default]
    Undecided,
    /// It moves the sheet, its content or both.
    Moves,
    /// Something in the content takes it.
    Content,
}

#[derive(Clone, Copy, Debug, Default)]
struct Gesture {
    /// Where and when the press went down; `None` while nothing presses.
    origin: Option<(CursorPoint, Instant)>,
    from_content: bool,
    claim: Claim,
    /// The last move.
    last: Option<(CursorPoint, Instant)>,
    /// Smoothed speed, px/s, positive downwards.
    velocity: f32,
    /// The sheet moved at some point.
    moved_sheet: bool,
    /// The last move went to the content.
    scrolling: bool,
    /// Where the content is, with the fraction its controller drops.
    scroll: f32,
}

/// What the last render laid the sheet out with.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Frame {
    stops: Stops,
    room: f32,
    /// What the sheet covers under its lowest edge.
    below: f32,
}

/// The state of one sheet; create with [`SheetDrag::use_new`] in the
/// component that renders it.
#[derive(Clone)]
pub(super) struct SheetDrag {
    enabled: bool,
    /// Whether dragging it down closes it.
    closes: bool,
    /// Its height while it moves; `None` at rest.
    shown: State<Option<f32>>,
    /// Which of its two heights it rests at.
    expanded: Rc<Cell<bool>>,
    frame: Rc<Cell<Frame>>,
    scroll: ScrollController,
    gesture: Rc<Cell<Gesture>>,
    /// The veil of the modal around the sheet, cleared as it goes down.
    veil: Option<State<f32>>,
    /// Bumped by every glide; an older one stops when it sees another.
    glide: Rc<Cell<u64>>,
}

impl SheetDrag {
    /// `scroll` is the controller of the content.
    pub(super) fn use_new(enabled: bool, closes: bool, scroll: ScrollController) -> Self {
        Self {
            enabled,
            closes,
            shown: use_state(|| None),
            expanded: use_hook(|| Rc::new(Cell::new(false))),
            frame: use_hook(|| Rc::new(Cell::new(Frame::default()))),
            scroll,
            gesture: use_hook(|| Rc::new(Cell::new(Gesture::default()))),
            veil: try_consume_context::<ModalDrag>().map(|ModalDrag(veil)| veil),
            glide: use_hook(|| Rc::new(Cell::new(0))),
        }
    }

    /// Lay the sheet out with these heights: its height now, and how far
    /// under its place it sits.
    pub(super) fn place(&self, stops: Stops, room: f32, below: f32) -> (f32, f32) {
        let before = self.frame.replace(Frame { stops, room, below });
        // Content that grows never shrinks the sheet it was seen whole in.
        #[allow(clippy::float_cmp, reason = "the same window, not a close one")]
        let same_window = before.room == room;
        if same_window && stops.split() && !before.stops.split() && before.stops.high > stops.low {
            self.expanded.set(true);
        }
        let shown = self.shown.read().unwrap_or_else(|| self.rest());
        (
            shown.clamp(stops.low, stops.high.max(stops.low)),
            (stops.low - shown).max(0.0),
        )
    }

    /// Whether it rests as tall as it gets; `None` when there is only one
    /// height.
    pub(super) fn expanded(&self) -> Option<bool> {
        (self.enabled && self.frame.get().stops.split()).then(|| self.expanded.get())
    }

    /// Go to the other height.
    pub(super) fn toggle(&self) {
        let stops = self.frame.get().stops;
        if stops.split() {
            self.rest_at(if self.expanded.get() {
                stops.low
            } else {
                stops.high
            });
        }
    }

    fn rest(&self) -> f32 {
        let stops = self.frame.get().stops;
        if self.expanded.get() {
            stops.high
        } else {
            stops.low
        }
    }

    fn now(&self) -> f32 {
        self.shown.peek().unwrap_or_else(|| self.rest())
    }

    /// Wire the whole sheet: presses outside the content start a drag here,
    /// and every release ends here.
    pub(super) fn sheet(&self, rect: Rect) -> Rect {
        if !self.enabled {
            return rect;
        }
        let (down, moved, up) = (self.clone(), self.clone(), self.clone());
        rect.on_pointer_down(move |e: Event<PointerEventData>| {
            let at = e.global_location();
            // The content saw this same press first.
            let taken = down
                .gesture
                .get()
                .origin
                .is_some_and(|(origin, _)| origin == at);
            if !taken && e.data().is_primary() {
                down.press(at, false, Claim::Undecided);
            }
        })
        .on_capture_global_pointer_move(move |e: Event<PointerEventData>| {
            if moved.drag_to(e.global_location(), false) {
                e.prevent_default();
            }
        })
        .on_capture_global_pointer_up(move |e: Event<PointerEventData>| {
            if up.release() {
                // The lift ends the drag; it presses nothing.
                e.prevent_default();
            }
        })
    }

    /// Wire the content. Its moves are left for whatever else follows
    /// them: a field has to see that the finger left.
    fn content(&self, rect: Rect) -> Rect {
        if !self.enabled {
            return rect;
        }
        let (down, moved) = (self.clone(), self.clone());
        rect.on_capture_global_pointer_move(move |e: Event<PointerEventData>| {
            moved.drag_to(e.global_location(), true);
        })
        .on_pointer_down(move |e: Event<PointerEventData>| {
            if e.data().is_primary() {
                let claim = if matches!(e.data(), PointerEventData::Touch(_)) {
                    Claim::Undecided
                } else {
                    Claim::Content
                };
                down.press(e.global_location(), true, claim);
            }
        })
    }

    #[cfg_attr(feature = "sismo", sismo::function("kit::sheet_drag_press"))]
    fn press(&self, at: CursorPoint, from_content: bool, claim: Claim) {
        // A press stops a glide where it is, and the finger takes it from
        // there.
        self.glide.set(self.glide.get().wrapping_add(1));
        let mut scroll = self.scroll;
        if from_content && claim == Claim::Undecided {
            scroll.begin_drag();
        }
        let now = Instant::now();
        self.gesture.set(Gesture {
            origin: Some((at, now)),
            from_content,
            claim,
            last: Some((at, now)),
            scroll: self.scrolled(),
            ..Gesture::default()
        });
    }

    /// Follow the pointer; `true` while it moves the sheet. The content and
    /// the rest of the sheet each follow only the presses they started.
    #[cfg_attr(feature = "sismo", sismo::function("kit::sheet_drag_to"))]
    fn drag_to(&self, at: CursorPoint, via_content: bool) -> bool {
        let mut g = self.gesture.get();
        let (Some((origin, since)), Some((before, then))) = (g.origin, g.last) else {
            return false;
        };
        if g.from_content != via_content || g.claim == Claim::Content {
            return false;
        }
        if g.claim == Claim::Undecided {
            let (dx, dy) = ((at.x - origin.x).abs(), (at.y - origin.y).abs());
            if dx.max(dy) < UNCERTAINTY_PX {
                return false;
            }
            let selecting = via_content && since.elapsed() >= HOLD && in_text_field();
            g.claim = if dy > dx && !selecting {
                Claim::Moves
            } else {
                Claim::Content
            };
            if g.claim == Claim::Content {
                self.gesture.set(g);
                return false;
            }
        }
        #[allow(
            clippy::cast_possible_truncation,
            reason = "window coordinates fit an f32"
        )]
        let dy = (at.y - before.y) as f32;
        let now = Instant::now();
        let elapsed = now.duration_since(then).as_secs_f32();
        if elapsed > 0.0 {
            g.velocity = g.velocity.mul_add(0.4, dy / elapsed * 0.6);
        }
        g.last = Some((at, now));

        let shown = self.now();
        let stops = self.frame.get().stops;
        // The part of the move each one takes, the sheet growing first and
        // the content coming back first.
        let by_content = match (via_content, dy < 0.0) {
            (false, _) => 0.0,
            (true, true) => (dy + (stops.high - shown).max(0.0)).min(0.0),
            (true, false) => dy.min(-g.scroll),
        };
        let by_sheet = dy - by_content;
        if by_content != 0.0 {
            let mut scroll = self.scroll;
            scroll.drag((before - at).to_f32());
            self.scroll_by(&mut g, by_content);
        }
        let lowest = if self.closes { 0.0 } else { stops.low };
        let next = (shown - by_sheet).clamp(lowest, stops.high.max(lowest));
        if (next - shown).abs() > f32::EPSILON {
            g.moved_sheet = true;
            self.show(next);
        }
        g.scrolling = by_content.abs() > by_sheet.abs();
        self.gesture.set(g);
        true
    }

    /// Move the content `dy` with the finger.
    fn scroll_by(&self, g: &mut Gesture, dy: f32) {
        let mut scroll = self.scroll;
        let farthest = scroll.bounds.peek().map_or(0.0, |(content, viewport)| {
            (content.height - viewport.height).max(0.0)
        });
        g.scroll = (g.scroll + dy).clamp(-farthest, 0.0);
        #[allow(clippy::cast_possible_truncation, reason = "a scroll position")]
        scroll.scroll_to_y(g.scroll.round() as i32);
    }

    fn scrolled(&self) -> f32 {
        self.scroll.position().y.min(0.0)
    }

    /// End the press; `true` when it moved the sheet.
    #[cfg_attr(feature = "sismo", sismo::function("kit::sheet_drag_release"))]
    fn release(&self) -> bool {
        let g = self.gesture.replace(Gesture::default());
        if g.claim != Claim::Moves {
            // A press that stopped a glide lets it end.
            if g.origin.is_some() && self.shown.peek().is_some() {
                self.settle(0.0);
            }
            return false;
        }
        // A finger that stopped before lifting is not flinging.
        let resting = g
            .last
            .is_none_or(|(_, then)| then.elapsed() > Duration::from_millis(100));
        let stops = self.frame.get().stops;
        let shown = self.now();
        let settled = (shown - stops.high).abs() < 0.5 || (shown - stops.low).abs() < 0.5;
        if g.scrolling && settled {
            self.rest_at(shown);
            let mut scroll = self.scroll;
            let bounds = *scroll.bounds.peek();
            if let Some((content, viewport)) = bounds.filter(|_| !resting) {
                scroll.release_drag(scroll.position(), content, viewport);
            }
        } else {
            self.settle(if resting { 0.0 } else { g.velocity });
        }
        g.moved_sheet
    }

    /// Glide to where the sheet belongs after moving at `velocity`.
    fn settle(&self, velocity: f32) {
        let Frame { stops, below, .. } = self.frame.get();
        let shown = self.now();
        if let Some(height) = stops.settle(shown, velocity, self.closes) {
            self.rest_at(height);
        } else {
            let left = (shown / stops.low.max(1.0)).clamp(0.0, 1.0);
            self.glide_to(-below, LEAVE_MS * left, false);
            ModalController::get().close();
        }
    }

    /// Glide to `height`, one of the two, and stay there.
    fn rest_at(&self, height: f32) {
        let Frame { stops, .. } = self.frame.get();
        if stops.split() {
            self.expanded
                .set((height - stops.high).abs() < (height - stops.low).abs());
        }
        let far = (self.now() - height).abs() / stops.low.max(1.0);
        self.glide_to(height, SETTLE_MS * far.clamp(0.4, 1.0), true);
    }

    fn show(&self, height: f32) {
        let mut state = self.shown;
        state.set(Some(height));
        if let Some(mut veil) = self.veil {
            let low = self.frame.get().stops.low.max(1.0);
            veil.set_if_modified(((low - height) / low).clamp(0.0, 1.0));
        }
    }

    /// Ease the sheet to `to` over `ms`, decelerating. When it `stays`, it
    /// follows its content again once there.
    #[cfg_attr(feature = "sismo", sismo::function("kit::sheet_drag_glide_to"))]
    fn glide_to(&self, to: f32, ms: f32, stays: bool) {
        let token = self.glide.get().wrapping_add(1);
        self.glide.set(token);
        let from = self.now();
        let arrive = move |this: &Self| {
            this.show(to);
            if stays {
                let mut shown = this.shown;
                shown.set(None);
            }
        };
        if crate::theme::reduce_motion() || ms <= 0.0 || (from - to).abs() < 0.5 {
            arrive(self);
            return;
        }
        let this = self.clone();
        let ticker = RenderingTicker::get();
        let window = Platform::get().current_window();
        spawn(traced!("task::kit::sheet_glide", async move {
            let started = Instant::now();
            loop {
                window.request_redraw();
                ticker.tick().await;
                if this.glide.get() != token {
                    return;
                }
                let t = started.elapsed().as_secs_f32() * 1000.0 / ms;
                if t >= 1.0 {
                    arrive(&this);
                    return;
                }
                let eased = 1.0 - (1.0 - t).powi(3);
                this.show((to - from).mul_add(eased, from));
            }
        }));
    }
}

/// Whether what has the focus is written in.
fn in_text_field() -> bool {
    matches!(
        Platform::get()
            .current_window()
            .focused_accessibility_node
            .peek()
            .role(),
        AccessibilityRole::TextInput
            | AccessibilityRole::MultilineTextInput
            | AccessibilityRole::SearchInput
            | AccessibilityRole::PasswordInput
    )
}

impl PartialEq for SheetDrag {
    fn eq(&self, other: &Self) -> bool {
        self.enabled == other.enabled
            && self.closes == other.closes
            && Rc::ptr_eq(&self.gesture, &other.gesture)
    }
}

/// The content of a sheet, inside its scroll view: where a finger moves
/// both.
#[derive(Clone, PartialEq)]
pub(super) struct SheetContent {
    pub(super) drag: SheetDrag,
    pub(super) body: Element,
}

impl Component for SheetContent {
    #[cfg_attr(feature = "sismo", sismo::function("kit::sheet_content"))]
    fn render(&self) -> impl IntoElement {
        self.drag
            .content(rect().width(Size::fill()))
            .child(self.body.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_does_not_fit_opens_part_of_the_way() {
        assert!(!Stops::new(500.0, 760.0).split());
        let long = Stops::new(1400.0, 760.0);
        assert!((long.low - 456.0).abs() < 0.01 && (long.high - 760.0).abs() < 0.01);
        // With the keyboard up it takes all there is.
        assert!(!Stops::new(1400.0, 460.0).split());
    }

    #[test]
    fn a_released_sheet_goes_to_the_nearest_height_or_where_it_was_flung() {
        let stops = Stops {
            low: 400.0,
            high: 700.0,
        };
        assert_eq!(stops.settle(600.0, 0.0, true), Some(700.0));
        assert_eq!(stops.settle(500.0, 0.0, true), Some(400.0));
        assert_eq!(stops.settle(420.0, -900.0, true), Some(700.0));
        // From the top a fling stops half way instead of closing.
        assert_eq!(stops.settle(690.0, 900.0, true), Some(400.0));
        assert_eq!(stops.settle(390.0, 900.0, true), None);
        assert_eq!(stops.settle(150.0, 0.0, true), None);
        assert_eq!(stops.settle(150.0, 0.0, false), Some(400.0));
    }
}
