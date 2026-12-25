//! One press on the canvas, whoever makes it: the pen, the mouse or a
//! finger.
//!
//! The first contact owns the press until it lifts, and what it does is
//! decided when it lands, so a tool picked half way through never splits a
//! gesture. The pen outranks the rest: some systems also report it as a
//! mouse press or a touch, and whichever of the two arrived first must not
//! leave a second stroke behind.

use super::{Board, InputMode};
use crate::brush::{BrushKind, BrushPreset, InkPoint};
use crate::pen_pump::PEN_TOUCH_FILTER_RADIUS;

/// Who presses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    Pen,
    Mouse,
    Finger(u64),
}

/// A tool the pen itself asks for while it touches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HeldTool {
    /// The one picked on the toolbar.
    #[default]
    Own,
    /// The eraser end.
    Eraser,
    /// The side button: selects.
    Select,
}

/// What a press does, settled when it lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Ink,
    /// Ink that a tap takes back: there is a point or a text under it.
    InkOrTap,
    Pan,
    /// A tap of the text and point tools.
    Tap,
    Lasso,
    /// Holds the picked point or zone.
    Place,
    /// Someone else handles it: a point to open, the PDF text overlay.
    Nothing,
}

/// The tool picked on the toolbar, which a [`HeldTool`] puts aside.
#[derive(Clone, Copy, Debug)]
pub struct OwnTool {
    pub mode: InputMode,
    pub preset: BrushPreset,
    pub color: [u8; 4],
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Press {
    pointer: Pointer,
    action: Action,
    own: Option<OwnTool>,
}

/// Why the active layer took nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusedBy {
    Hidden,
    Locked,
}

/// An edit the active layer refused, for the UI to explain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub layer: u32,
    pub name: String,
    pub by: RefusedBy,
}

impl Board {
    /// `pointer` touched the surface at `point` (surface pixels).
    #[sismo::function("press::down")]
    pub fn press_down(&mut self, pointer: Pointer, held: HeldTool, point: InkPoint) {
        if let Some(press) = self.press {
            if press.pointer == pointer {
                // Its lift got lost.
                self.finish_press(press);
            } else if pointer == Pointer::Pen {
                self.press_abort();
            } else {
                return;
            }
        }
        if pointer == Pointer::Pen {
            self.drop_pen_echoes(point.x, point.y);
        }
        let own = self.take_up(held);
        let action = if self.input_mode != InputMode::Text
            && self.text_session.is_some()
            && self.on_text_session(point.x, point.y)
        {
            // It belongs to the editor.
            Action::Nothing
        } else {
            if self.input_mode != InputMode::Text {
                self.end_text_session();
            }
            self.action_at(pointer, point.x, point.y)
        };
        self.press = Some(Press {
            pointer,
            action,
            own,
        });
        match action {
            Action::Ink => {
                self.clear_selection();
                self.begin_screen(point);
            }
            Action::InkOrTap => {
                self.clear_selection();
                self.begin_screen(point);
                self.text_press_down(point.x, point.y);
            }
            Action::Pan => self.pan_begin(point.x, point.y),
            Action::Tap => self.text_press_down(point.x, point.y),
            Action::Lasso => self.lasso_down(point.x, point.y),
            Action::Place => self.place_down((point.x, point.y)),
            Action::Nothing => {}
        }
    }

    /// The press of `pointer` moved to `point`.
    #[sismo::function("press::move")]
    pub fn press_move(&mut self, pointer: Pointer, point: InkPoint) {
        let Some(press) = self.press.filter(|p| p.pointer == pointer) else {
            return;
        };
        match press.action {
            Action::Ink => self.extend_screen(point),
            Action::InkOrTap => {
                self.text_press_move(point.x, point.y);
                self.extend_screen(point);
            }
            Action::Pan => self.pan_move(point.x, point.y),
            Action::Tap => self.text_press_move(point.x, point.y),
            Action::Lasso => self.lasso_move(point.x, point.y),
            Action::Place => self.place_move((point.x, point.y)),
            Action::Nothing => {}
        }
    }

    /// `pointer` lifted where it last was.
    #[sismo::function("press::up")]
    pub fn press_up(&mut self, pointer: Pointer, (x, y): (f32, f32)) {
        let Some(press) = self.press.filter(|p| p.pointer == pointer) else {
            return;
        };
        if press.action == Action::Tap {
            self.press = None;
            self.text_press_up(x, y);
            self.put_back(press.own);
        } else if press.action == Action::InkOrTap && self.ink_was_a_tap(x, y) {
            self.press = None;
            self.put_back(press.own);
        } else {
            self.finish_press(press);
        }
    }

    /// The system took the contact of `pointer` away: nothing it was doing
    /// stays.
    #[sismo::function("press::cancel")]
    pub fn press_cancel(&mut self, pointer: Pointer) {
        if self.press.is_some_and(|p| p.pointer == pointer) {
            self.press_abort();
        }
    }

    /// Drop the press in progress, whoever makes it.
    #[sismo::function("press::abort")]
    pub fn press_abort(&mut self) {
        let Some(press) = self.press.take() else {
            return;
        };
        match press.action {
            Action::Ink => self.cancel(),
            Action::InkOrTap => {
                self.text_press_cancel();
                self.cancel();
            }
            Action::Pan => self.pan_end(),
            Action::Tap => self.text_press_cancel(),
            Action::Lasso => self.lasso_cancel(),
            Action::Place => self.place_cancel(),
            Action::Nothing => {}
        }
        self.put_back(press.own);
    }

    /// Whether `pointer` is pressing, and every sample of it counts: ink
    /// keeps them all, the rest only need the last one.
    #[must_use]
    pub fn press_inks(&self, pointer: Pointer) -> bool {
        self.press.is_some_and(|p| {
            p.pointer == pointer && matches!(p.action, Action::Ink | Action::InkOrTap)
        })
    }

    /// Who owns the press in progress.
    #[must_use]
    pub fn press_pointer(&self) -> Option<Pointer> {
        self.press.map(|p| p.pointer)
    }

    /// Whether `pointer` owns the press in progress.
    #[must_use]
    pub fn is_pressing(&self, pointer: Pointer) -> bool {
        self.press.is_some_and(|p| p.pointer == pointer)
    }

    /// End `press` keeping what it did.
    fn finish_press(&mut self, press: Press) {
        self.press = None;
        match press.action {
            Action::Ink => self.end(),
            Action::InkOrTap => {
                self.text_press_cancel();
                self.end();
            }
            Action::Pan => self.pan_end(),
            Action::Tap => self.text_press_cancel(),
            Action::Lasso => self.lasso_up(),
            Action::Place => self.place_up(),
            Action::Nothing => {}
        }
        self.put_back(press.own);
    }

    fn action_at(&self, pointer: Pointer, x: f32, y: f32) -> Action {
        if self.touch.pans_on_hold() && !matches!(pointer, Pointer::Finger(_)) {
            return Action::Pan;
        }
        if self.input_mode != InputMode::Select && self.holds_place((x, y)) {
            return Action::Place;
        }
        match self.input_mode {
            InputMode::Lasso => Action::Lasso,
            InputMode::Text | InputMode::Point => Action::Tap,
            InputMode::Select if matches!(pointer, Pointer::Finger(_)) => Action::Ink,
            InputMode::Select => Action::Nothing,
            InputMode::Pan if !matches!(pointer, Pointer::Finger(_)) => Action::Pan,
            InputMode::Draw | InputMode::Pan => {
                if self.selection_hit(x, y) {
                    Action::Lasso
                } else if self.place_at((x, y)).is_some()
                    || (pointer != Pointer::Pen && self.text_at_screen(x, y))
                {
                    Action::InkOrTap
                } else {
                    Action::Ink
                }
            }
        }
    }

    /// The press that lifts at `(x, y)` inked a dot, but it was a tap: on a
    /// point it opens it, and a second one on a text edits it. The dots of
    /// both go.
    fn ink_was_a_tap(&mut self, x: f32, y: f32) -> bool {
        let Some(at) = self.end_tap(x, y) else {
            return false;
        };
        if self.pick_place_at(at) {
            self.cancel();
            return true;
        }
        let second = self.is_second_tap(at.0, at.1);
        if !second {
            // This dot may be the first of two.
            let depth = self.undo_depth();
            self.end();
            self.dotted = (self.undo_depth() > depth).then(|| self.undo_depth());
            return true;
        }
        self.cancel();
        if self.dotted.take() == Some(self.undo_depth()) {
            self.undo();
        }
        let (wx, wy) = self.viewport.screen_to_world(at.0, at.1);
        if let Some(id) = self.editable_text_at(wx, wy) {
            self.begin_text_edit(id);
        }
        true
    }

    /// Touches that are the pen seen twice, or that would keep it from
    /// writing. A finger panning somewhere else goes on.
    fn drop_pen_echoes(&mut self, x: f32, y: f32) {
        let echo = self
            .finger_positions
            .values()
            .any(|(fx, fy)| (fx - x).hypot(fy - y) < PEN_TOUCH_FILTER_RADIUS);
        if echo || self.gesture_active {
            self.finger_positions.clear();
            self.gesture_baseline = None;
            self.gesture_active = false;
            self.touch_pan_finger = None;
            self.touch.forget();
            self.pan_end();
            self.text_press_cancel();
        }
    }

    /// Switch to the tool the pen asks for, returning the toolbar's own.
    fn take_up(&mut self, held: HeldTool) -> Option<OwnTool> {
        if held == HeldTool::Own {
            return None;
        }
        self.end_text_session();
        if held == HeldTool::Select {
            self.take_back_shortcut();
        }
        let own = self.own_tool();
        match held {
            HeldTool::Eraser => {
                let mut eraser = BrushPreset::eraser();
                if let Some(scale) = self.size_scales.get(&BrushKind::Eraser) {
                    eraser.size_scale = *scale;
                }
                self.input_mode = InputMode::Draw;
                self.current_preset = eraser;
            }
            HeldTool::Select => self.input_mode = InputMode::Lasso,
            HeldTool::Own => {}
        }
        self.touch_text_scene();
        Some(own)
    }

    fn put_back(&mut self, own: Option<OwnTool>) {
        let Some(own) = own else {
            return;
        };
        self.input_mode = own.mode;
        self.current_preset = own.preset;
        self.current_color = own.color;
        self.touch_text_scene();
        self.notify();
    }

    /// The tool picked on the toolbar, also while the pen holds another.
    #[must_use]
    pub fn own_tool(&self) -> OwnTool {
        self.press.and_then(|p| p.own).unwrap_or(OwnTool {
            mode: self.input_mode,
            preset: self.current_preset,
            color: self.current_color,
        })
    }

    /// End a press made with a tool the pen held, before the toolbar's own
    /// tool changes under it.
    pub(super) fn let_go_of_held_tool(&mut self) {
        if self.press.is_some_and(|p| p.own.is_some()) {
            self.press_abort();
        }
    }

    /// The active layer, when it takes edits. A refusal is kept for the UI
    /// to explain.
    pub(super) fn layer_to_edit(&mut self) -> Option<u32> {
        let layer = self.doc.layer(self.doc.active_layer)?;
        let by = if !layer.visible {
            RefusedBy::Hidden
        } else if layer.locked {
            RefusedBy::Locked
        } else {
            return Some(layer.id);
        };
        self.refusal = Some(Refusal {
            layer: layer.id,
            name: layer.name.clone(),
            by,
        });
        self.notify();
        None
    }

    /// The last edit the active layer refused, once.
    pub const fn take_refusal(&mut self) -> Option<Refusal> {
        self.refusal.take()
    }

    /// Make the layer that refused an edit take the next one.
    #[sismo::function("press::lift_refusal")]
    pub fn lift_refusal(&mut self, refusal: &Refusal) {
        match refusal.by {
            RefusedBy::Hidden => self.set_layer_visible(refusal.layer, true),
            RefusedBy::Locked => self.set_layer_locked(refusal.layer, false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32) -> InkPoint {
        InkPoint::new(x, y, 128, 0, 8_000)
    }

    fn drag(board: &mut Board, pointer: Pointer, held: HeldTool, from: (f32, f32), to: (f32, f32)) {
        board.press_down(pointer, held, at(from.0, from.1));
        for step in 1_u8..=8 {
            let t = f32::from(step) / 8.0;
            let x = (to.0 - from.0).mul_add(t, from.0);
            let y = (to.1 - from.1).mul_add(t, from.1);
            board.press_move(pointer, at(x, y));
        }
        board.press_up(pointer, to);
    }

    #[test]
    fn the_mouse_draws_erases_and_selects() {
        let mut board = Board::default();
        drag(
            &mut board,
            Pointer::Mouse,
            HeldTool::Own,
            (20.0, 20.0),
            (80.0, 80.0),
        );
        assert_eq!(board.doc().stroke_count(), 1);

        board.set_input_mode(InputMode::Lasso);
        board.press_down(Pointer::Mouse, HeldTool::Own, at(0.0, 0.0));
        for (x, y) in [(100.0, 0.0), (100.0, 100.0), (0.0, 100.0)] {
            board.press_move(Pointer::Mouse, at(x, y));
        }
        board.press_up(Pointer::Mouse, (0.0, 0.0));
        assert_eq!(board.selection().map(|s| s.strokes.len()), Some(1));

        board.choose_preset(BrushPreset::eraser());
        board.set_current_size(4.0);
        drag(
            &mut board,
            Pointer::Mouse,
            HeldTool::Own,
            (20.0, 20.0),
            (80.0, 80.0),
        );
        assert_eq!(board.doc().stroke_count(), 0);
    }

    #[test]
    fn a_pen_also_seen_as_a_mouse_or_a_finger_draws_once() {
        for echo in [Pointer::Mouse, Pointer::Finger(3)] {
            // The echo first.
            let mut board = Board::default();
            board.press_down(echo, HeldTool::Own, at(10.0, 10.0));
            board.press_down(Pointer::Pen, HeldTool::Own, at(10.0, 10.0));
            for x in [20.0, 40.0, 60.0] {
                board.press_move(echo, at(x, 12.0));
                board.press_move(Pointer::Pen, at(x, 12.0));
            }
            board.press_up(echo, (60.0, 12.0));
            board.press_up(Pointer::Pen, (60.0, 12.0));
            assert_eq!(board.doc().stroke_count(), 1, "{echo:?} first");

            // The pen first.
            let mut board = Board::default();
            board.press_down(Pointer::Pen, HeldTool::Own, at(10.0, 10.0));
            board.press_down(echo, HeldTool::Own, at(10.0, 10.0));
            board.press_move(Pointer::Pen, at(40.0, 12.0));
            board.press_up(Pointer::Pen, (40.0, 12.0));
            board.press_up(echo, (40.0, 12.0));
            assert_eq!(board.doc().stroke_count(), 1, "pen before {echo:?}");
        }
    }

    #[test]
    fn a_touch_that_is_the_pen_does_not_pan_under_it() {
        let mut board = Board::default();
        board.touch_down(1, 100.0, 100.0);
        board.press_down(Pointer::Pen, HeldTool::Own, at(102.0, 101.0));
        board.touch_move(1, 180.0, 100.0);
        board.press_move(Pointer::Pen, at(180.0, 100.0));
        board.press_up(Pointer::Pen, (180.0, 100.0));
        board.touch_up(1);
        assert!(board.viewport().tx.abs() < f32::EPSILON, "the page stayed");
        assert_eq!(board.doc().stroke_count(), 1);
    }

    #[test]
    fn the_eraser_end_erases_and_gives_the_tool_back() {
        let mut board = Board::default();
        board.set_current_color([200, 0, 0, 255]);
        drag(
            &mut board,
            Pointer::Pen,
            HeldTool::Own,
            (20.0, 20.0),
            (24.0, 20.0),
        );
        board.set_input_mode(InputMode::Text);
        board.press_down(Pointer::Pen, HeldTool::Eraser, at(18.0, 20.0));
        assert_eq!(board.current_kind(), BrushKind::Eraser);
        assert_eq!(board.own_tool().preset.kind, BrushKind::Pen);
        board.press_move(Pointer::Pen, at(26.0, 20.0));
        board.press_up(Pointer::Pen, (26.0, 20.0));
        assert_eq!(board.doc().stroke_count(), 0);
        assert_eq!(board.input_mode(), InputMode::Text);
        assert_eq!(board.current_kind(), BrushKind::Pen);
        assert_eq!(board.current_color(), [200, 0, 0, 255]);
    }

    #[test]
    fn the_side_button_selects_and_the_pen_then_moves_or_writes() {
        let mut board = Board::default();
        drag(
            &mut board,
            Pointer::Pen,
            HeldTool::Own,
            (40.0, 40.0),
            (60.0, 60.0),
        );
        board.press_down(Pointer::Pen, HeldTool::Select, at(20.0, 20.0));
        for (x, y) in [(90.0, 20.0), (90.0, 90.0), (20.0, 90.0)] {
            board.press_move(Pointer::Pen, at(x, y));
        }
        board.press_up(Pointer::Pen, (20.0, 20.0));
        assert_eq!(board.input_mode(), InputMode::Draw);
        assert!(board.selection().is_some(), "the selection stays");

        drag(
            &mut board,
            Pointer::Pen,
            HeldTool::Own,
            (50.0, 50.0),
            (150.0, 50.0),
        );
        assert_eq!(board.doc().stroke_count(), 1, "it moved, it did not write");

        drag(
            &mut board,
            Pointer::Pen,
            HeldTool::Own,
            (400.0, 400.0),
            (440.0, 440.0),
        );
        assert!(board.selection().is_none());
        assert_eq!(board.doc().stroke_count(), 2);
    }

    #[test]
    fn picking_a_tool_mid_press_gives_the_held_one_up() {
        let mut board = Board::default();
        board.press_down(Pointer::Pen, HeldTool::Eraser, at(10.0, 10.0));
        board.choose_preset(BrushPreset::marker());
        board.press_move(Pointer::Pen, at(30.0, 10.0));
        board.press_up(Pointer::Pen, (30.0, 10.0));
        assert_eq!(board.current_kind(), BrushKind::Marker);
        assert_eq!(
            board.previous_preset().map(|p| p.kind),
            Some(BrushKind::Pen)
        );
    }

    #[test]
    fn a_hidden_or_locked_layer_says_so() {
        let mut board = Board::default();
        let layer = board.active_layer_id();
        for (by, hide) in [(RefusedBy::Hidden, true), (RefusedBy::Locked, false)] {
            if hide {
                board.set_layer_visible(layer, false);
            } else {
                board.set_layer_locked(layer, true);
            }
            for preset in [BrushPreset::pen(), BrushPreset::eraser()] {
                board.choose_preset(preset);
                drag(
                    &mut board,
                    Pointer::Pen,
                    HeldTool::Own,
                    (10.0, 10.0),
                    (50.0, 50.0),
                );
                assert_eq!(board.doc().stroke_count(), 0);
                let refusal = board.take_refusal().expect("a warning");
                assert_eq!((refusal.layer, refusal.by), (layer, by));
                assert!(board.take_refusal().is_none(), "said once");
            }
            board.begin_text_draft(10.0, 10.0);
            assert!(board.text_session().is_none());
            let refusal = board.take_refusal().expect("text warns too");
            board.lift_refusal(&refusal);
        }
        board.choose_preset(BrushPreset::pen());
        drag(
            &mut board,
            Pointer::Pen,
            HeldTool::Own,
            (10.0, 10.0),
            (50.0, 50.0),
        );
        assert_eq!(board.doc().stroke_count(), 1);
    }

    #[test]
    fn each_tool_keeps_its_colour() {
        let mut board = Board::default();
        board.set_current_color([1, 2, 3, 255]);
        board.choose_preset(BrushPreset::highlighter());
        assert_eq!(board.current_color(), BrushPreset::highlighter().color);
        board.set_current_color([4, 5, 6, 255]);
        board.choose_preset(BrushPreset::eraser());
        board.choose_preset(BrushPreset::pen());
        assert_eq!(board.current_color(), [1, 2, 3, 255]);
        board.choose_preset(BrushPreset::highlighter());
        assert_eq!(board.current_color(), [4, 5, 6, 255]);
        // Every figure is one tool.
        board.choose_preset(BrushPreset::shape(crate::brush::ShapeMode::Line));
        board.set_current_color([7, 8, 9, 255]);
        board.choose_preset(BrushPreset::shape(crate::brush::ShapeMode::Arrow));
        assert_eq!(board.current_color(), [7, 8, 9, 255]);
    }
}
