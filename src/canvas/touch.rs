//! Fingers on the canvas. One finger pans, two pinch and pan, a tap with
//! two undoes and with three redoes. Where no pen has been seen (or the
//! user asked for it) one finger uses the tool in hand instead.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::press::{HeldTool, Pointer};
use super::{Board, InputMode};
use crate::brush::InkPoint;

/// Longest touch of several fingers that still counts as a tap.
const TAP_TIME: Duration = Duration::from_millis(300);
/// Most each finger of a tap may move (surface pixels).
const TAP_SLOP: f32 = 14.0;
/// Pressure a finger draws with.
const FINGER_PRESSURE: u8 = 140;

/// Finger state beyond the pan/pinch tracker.
#[derive(Debug, Default)]
pub(super) struct TouchState {
    /// A single finger writes instead of panning.
    finger_draws: bool,
    /// Whoever drags pans, whatever the tool in hand.
    pan_hold: bool,
    /// Several fingers down at once, until all of them lift.
    contact: Option<Contact>,
}

/// Several fingers down at once.
#[derive(Clone, Debug)]
struct Contact {
    started: Instant,
    /// Where each finger landed; one that lifts stays.
    landed: HashMap<u64, (f32, f32)>,
    /// None went further than a tap allows.
    still: bool,
}

impl TouchState {
    /// Forget the contact in progress.
    pub(super) fn forget(&mut self) {
        self.contact = None;
    }

    pub(super) const fn pans_on_hold(&self) -> bool {
        self.pan_hold
    }
}

/// A finger at surface point `(sx, sy)` as an ink sample.
const fn sample(sx: f32, sy: f32) -> InkPoint {
    InkPoint::new(sx, sy, FINGER_PRESSURE, 0, 8_000)
}

impl Board {
    /// Let one finger write (no pen on this device, or the user's
    /// choice).
    pub const fn set_finger_draws(&mut self, draws: bool) {
        self.touch.finger_draws = draws;
    }

    #[must_use]
    pub const fn finger_draws(&self) -> bool {
        self.touch.finger_draws
    }

    /// Dragging pans while `hold`: Space is down, or the hand is picked
    /// where fingers write.
    pub const fn set_pan_hold(&mut self, hold: bool) {
        self.touch.pan_hold = hold;
    }

    const fn finger_writes(&self) -> bool {
        self.touch.finger_draws && !self.touch.pan_hold && !self.read_only
    }

    /// Register a new touch point.
    #[sismo::function("touch::down")]
    pub fn touch_down(&mut self, id: u64, sx: f32, sy: f32) {
        // Fingers do not take the page from under a pen that is writing.
        if self.is_pressing(Pointer::Pen) && !self.finger_positions.is_empty() {
            return;
        }
        self.finger_positions.insert(id, (sx, sy));
        let n = self.finger_positions.len();
        if n == 1 {
            let grabs = self.input_mode == InputMode::Lasso && self.selection_hit(sx, sy);
            if self.finger_writes() || (grabs && !self.touch.pan_hold) {
                self.press_down(Pointer::Finger(id), HeldTool::Own, sample(sx, sy));
            } else {
                self.touch_pan_finger = Some(id);
                self.pan_begin(sx, sy);
                self.text_press_down(sx, sy);
            }
        } else {
            self.text_press_cancel();
        }
        if n >= 2 && !self.gesture_active {
            self.gesture_active = true;
            if matches!(self.press_pointer(), Some(Pointer::Finger(_))) {
                self.press_abort();
            }
            self.pan_end();
            self.touch_pan_finger = None;
        }
        if n >= 2 {
            let landed = self.finger_positions.clone();
            match self.touch.contact.as_mut() {
                Some(contact) => {
                    contact.landed.insert(id, (sx, sy));
                }
                None => {
                    self.touch.contact = Some(Contact {
                        started: Instant::now(),
                        landed,
                        still: true,
                    });
                }
            }
        }
        self.gesture_baseline = self.compute_gesture_baseline();
    }

    /// Update a tracked finger.
    #[sismo::function("touch::move")]
    pub fn touch_move(&mut self, id: u64, sx: f32, sy: f32) {
        if !self.finger_positions.contains_key(&id) {
            return;
        }
        self.finger_positions.insert(id, (sx, sy));
        if self.gesture_active {
            let Some(new) = self.compute_gesture_baseline() else {
                return;
            };
            if let Some(contact) = self.touch.contact.as_mut()
                && let Some((x, y)) = contact.landed.get(&id)
                && (sx - x).hypot(sy - y) > TAP_SLOP
            {
                contact.still = false;
            }
            if let Some(prev) = self.gesture_baseline {
                let (dx, dy) = (
                    new.centroid.0 - prev.centroid.0,
                    new.centroid.1 - prev.centroid.1,
                );
                if dx != 0.0 || dy != 0.0 {
                    self.viewport_pan(dx, dy);
                }
                let factor = new.distance / prev.distance.max(1.0);
                if prev.distance > 1.0 && new.distance > 1.0 && (factor - 1.0).abs() > 1e-4 {
                    self.viewport_zoom_at(new.centroid.0, new.centroid.1, factor);
                }
            }
            self.gesture_baseline = Some(new);
            return;
        }
        if self.is_pressing(Pointer::Finger(id)) {
            self.press_move(Pointer::Finger(id), sample(sx, sy));
            return;
        }
        if self.touch_pan_finger == Some(id) {
            self.pan_move(sx, sy);
            self.text_press_move(sx, sy);
        }
    }

    /// Drop a finger from the tracker.
    #[sismo::function("touch::up")]
    pub fn touch_up(&mut self, id: u64) {
        let lifted = self.finger_positions.remove(&id);
        if self.is_pressing(Pointer::Finger(id)) {
            self.press_up(Pointer::Finger(id), lifted.unwrap_or_default());
        } else if let Some((sx, sy)) = lifted
            && self.touch_pan_finger == Some(id)
        {
            self.text_press_up(sx, sy);
        }
        if self.touch_pan_finger == Some(id) {
            self.touch_pan_finger = None;
            self.pan_end();
        }
        if self.finger_positions.is_empty() {
            self.contact_ended();
        }
        if self.finger_positions.len() < 2 {
            if self.gesture_active {
                // A zoom just ended: repaint so the ink is drawn sharp again.
                self.notify();
            }
            self.gesture_active = false;
            self.gesture_baseline = None;
            if self.touch_pan_finger.is_none()
                && self.press_pointer().is_none()
                && let Some((&remaining, &(sx, sy))) = self.finger_positions.iter().next()
                && self.touch.contact.is_none()
            {
                self.touch_pan_finger = Some(remaining);
                self.pan_begin(sx, sy);
            }
        } else {
            self.gesture_baseline = self.compute_gesture_baseline();
        }
    }

    /// The system took finger `id` away: whatever it was doing is dropped.
    #[sismo::function("touch::cancel")]
    pub fn touch_cancel(&mut self, id: u64) {
        self.text_press_cancel();
        self.touch.forget();
        self.press_cancel(Pointer::Finger(id));
        self.touch_up(id);
    }

    /// Whatever is down stops doing anything until it lifts.
    pub fn drop_contacts(&mut self) {
        self.press_abort();
        self.text_press_cancel();
        self.touch.forget();
        self.touch_pan_finger = None;
        self.pan_end();
    }

    /// The last of several fingers lifted: a short, still touch of two
    /// undoes, and of three redoes.
    #[sismo::function("touch::contact_ended")]
    fn contact_ended(&mut self) {
        let Some(contact) = self.touch.contact.take() else {
            return;
        };
        if !contact.still || contact.started.elapsed() > TAP_TIME {
            return;
        }
        match contact.landed.len() {
            2 => {
                self.undo();
            }
            3 => {
                self.redo();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::canvas::Board;

    fn stroke_count(board: &Board) -> usize {
        board.doc().stroke_count()
    }

    #[test]
    fn finger_writes_when_allowed_and_pans_otherwise() {
        let mut board = Board::default();
        board.touch_down(1, 10.0, 10.0);
        board.touch_move(1, 40.0, 40.0);
        board.touch_up(1);
        assert_eq!(stroke_count(&board), 0, "a finger pans by default");

        board.set_finger_draws(true);
        board.touch_down(2, 10.0, 10.0);
        board.touch_move(2, 40.0, 40.0);
        board.touch_move(2, 60.0, 45.0);
        board.touch_up(2);
        assert_eq!(stroke_count(&board), 1, "a finger writes once allowed");

        board.set_pan_hold(true);
        board.touch_down(3, 10.0, 10.0);
        board.touch_move(3, 90.0, 90.0);
        board.touch_up(3);
        assert_eq!(stroke_count(&board), 1, "holding Mover pans");
    }

    #[test]
    fn two_fingers_undo_and_three_redo() {
        let mut board = Board::default();
        board.set_finger_draws(true);
        board.touch_down(1, 10.0, 10.0);
        board.touch_move(1, 50.0, 50.0);
        board.touch_up(1);
        assert_eq!(stroke_count(&board), 1);
        let tap = |board: &mut Board, fingers: std::ops::Range<u64>| {
            for id in fingers.clone() {
                board.touch_down(id, 100.0, 100.0);
            }
            for id in fingers {
                board.touch_up(id);
            }
        };
        tap(&mut board, 10..12);
        assert_eq!(stroke_count(&board), 0, "the stroke was undone");
        tap(&mut board, 10..13);
        assert_eq!(stroke_count(&board), 1, "and done again");
        tap(&mut board, 10..14);
        assert_eq!(stroke_count(&board), 1, "a whole hand does nothing");
    }

    #[test]
    fn two_fingers_pan_and_pinch_without_undoing() {
        let mut board = Board::default();
        board.set_finger_draws(true);
        board.touch_down(1, 10.0, 10.0);
        board.touch_move(1, 50.0, 50.0);
        board.touch_up(1);
        board.touch_down(1, 100.0, 100.0);
        board.touch_down(2, 200.0, 100.0);
        board.touch_move(1, 140.0, 130.0);
        board.touch_move(2, 240.0, 130.0);
        let moved = board.viewport();
        assert!((moved.scale - 1.0).abs() < 0.05, "{moved:?}");
        assert!((moved.tx - 40.0).abs() < 12.0, "{moved:?}");
        board.touch_move(2, 340.0, 130.0);
        assert!(board.viewport().scale > 1.5);
        board.touch_up(1);
        board.touch_up(2);
        assert_eq!(stroke_count(&board), 1);
    }

    #[test]
    fn second_finger_cancels_the_finger_stroke() {
        let mut board = Board::default();
        board.set_finger_draws(true);
        board.touch_down(1, 10.0, 10.0);
        board.touch_move(1, 30.0, 30.0);
        board.touch_down(2, 80.0, 80.0);
        board.touch_up(1);
        board.touch_up(2);
        assert_eq!(stroke_count(&board), 0);
    }
}
