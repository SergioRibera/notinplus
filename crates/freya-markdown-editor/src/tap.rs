//! Telling a tap from the end of a scroll.
//!
//! The finger that scrolls a note also lifts on something, and that lift
//! arrives as a press: nothing in the note may take it for a tap. The same
//! goes for the end of a drag.

use std::cell::Cell;
use std::time::{Duration, Instant};

use freya::prelude::*;
use freya_edit::TOUCH_SLOP;

/// The presses of a lift arrive with it.
const SAME_LIFT: Duration = Duration::from_millis(200);

thread_local! {
    /// Where and when the last finger that travelled lifted, or the last
    /// drag ended: what tells the presses of that lift from any later one.
    static LAST: Cell<Option<(CursorPoint, Instant)>> = const { Cell::new(None) };
}

/// The lift at `at` ends a gesture of its own: its presses are not taps.
/// To be called from a capture event, which runs before them.
pub(crate) fn take_lift(at: CursorPoint) {
    LAST.set(Some((at, Instant::now())));
}

/// The finger on an editor: where it went down and whether it travelled.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Swipe {
    from: Option<CursorPoint>,
    travelled: bool,
}

impl Swipe {
    pub(crate) const fn starting(at: CursorPoint) -> Self {
        Self {
            from: Some(at),
            travelled: false,
        }
    }

    pub(crate) fn moved(mut self, at: CursorPoint) -> Self {
        if let Some(from) = self.from {
            self.travelled |= (at.x - from.x).hypot(at.y - from.y) >= TOUCH_SLOP;
        }
        self
    }

    /// Capture events run first, so this is known before the presses of
    /// the same lift.
    pub(crate) fn lifted(self, at: CursorPoint) {
        if self.moved(at).travelled {
            take_lift(at);
        }
    }
}

/// Whether the lift at `at` ended a scroll or a drag.
pub(crate) fn ends_swipe(at: CursorPoint) -> bool {
    LAST.get().is_some_and(|(lift, when)| {
        (at.x - lift.x).abs() < 1. && (at.y - lift.y).abs() < 1. && when.elapsed() < SAME_LIFT
    })
}

/// `on_press` that ignores the lift of a finger that scrolled and the end
/// of a drag.
pub(crate) trait TapExt {
    fn on_tap(self, handler: impl Into<EventHandler<Event<PressEventData>>>) -> Self;
}

impl TapExt for Rect {
    fn on_tap(self, handler: impl Into<EventHandler<Event<PressEventData>>>) -> Self {
        let handler = handler.into();
        self.on_press(move |event: Event<PressEventData>| {
            let at = match event.data() {
                PressEventData::Mouse(mouse) => Some(mouse.global_location),
                PressEventData::Touch(touch) => Some(touch.global_location),
                PressEventData::Keyboard(_) | PressEventData::Accessibility(_) => None,
            };
            if !at.is_some_and(ends_swipe) {
                handler.call(event);
            }
        })
    }
}
