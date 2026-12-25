//! The tool the user chose, and the ones that take its place for a while.
//!
//! [`Board::input_mode`] is what presses do right now. When that is not
//! what was chosen, the chosen tool waits in [`Hand`], together with what
//! brings it back: the pen lifting its eraser end, or nothing being held
//! any more after a paste. There is one tool waiting at most, and
//! [`Board::hand_back`] is the only way back to it. Choosing any tool
//! forgets it.

use super::{Board, InputMode};
use crate::brush::{BrushKind, BrushPreset};

use super::press::HeldTool;

/// The tool picked on the toolbar.
#[derive(Clone, Copy, Debug)]
pub struct OwnTool {
    pub mode: InputMode,
    pub preset: BrushPreset,
    pub color: [u8; 4],
}

/// What brings the chosen tool back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Until {
    /// The pen lifts the end or the button that asked for another.
    Lift,
    /// The point is dropped.
    Dropped,
    /// Nothing is held any more.
    LetGo,
}

#[derive(Clone, Copy, Debug)]
struct Waiting {
    own: OwnTool,
    until: Until,
}

/// The chosen tool, while another one is in its place.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Hand {
    waiting: Option<Waiting>,
}

impl Board {
    /// The tool picked on the toolbar, also while another takes its place.
    #[must_use]
    pub fn own_tool(&self) -> OwnTool {
        self.hand.waiting.map_or_else(
            || self.tool_in_hand(),
            |waiting| match waiting.until {
                Until::Lift => waiting.own,
                // Its brush can still be changed meanwhile.
                Until::Dropped | Until::LetGo => OwnTool {
                    mode: waiting.own.mode,
                    ..self.tool_in_hand()
                },
            },
        )
    }

    const fn tool_in_hand(&self) -> OwnTool {
        OwnTool {
            mode: self.input_mode,
            preset: self.current_preset,
            color: self.current_color,
        }
    }

    /// Put the chosen tool aside `until` something brings it back.
    fn put_aside(&mut self, until: Until) {
        let own = self.own_tool();
        self.hand.waiting = Some(Waiting { own, until });
    }

    /// The chosen tool comes back.
    pub(super) fn hand_back(&mut self) {
        let own = self.own_tool();
        if self.hand.waiting.take().is_none() {
            return;
        }
        self.input_mode = own.mode;
        self.current_preset = own.preset;
        self.current_color = own.color;
        self.touch_text_scene();
        self.notify();
    }

    /// A tool gets chosen: the one that waited does not come back.
    pub(super) fn hand_chooses(&mut self, mode: InputMode) {
        self.let_go_of_held_tool();
        if mode == InputMode::Point {
            // Dropping one is all it does.
            if self.input_mode != InputMode::Point {
                self.put_aside(Until::Dropped);
            }
        } else {
            self.hand.waiting = None;
        }
    }

    /// Switch to the tool the pen asks for while it touches.
    pub(super) fn take_up(&mut self, held: HeldTool) {
        if held == HeldTool::Own {
            return;
        }
        self.end_text_session();
        if held == HeldTool::Select {
            self.take_back_shortcut();
        }
        self.put_aside(Until::Lift);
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
    }

    /// The press is over, and with it what the pen asked for.
    pub(super) fn press_over(&mut self) {
        if self.holds_a_tool() {
            self.hand_back();
        }
        self.settle_hand();
    }

    fn holds_a_tool(&self) -> bool {
        self.hand
            .waiting
            .is_some_and(|waiting| waiting.until == Until::Lift)
    }

    /// End a press made with a tool the pen held, before the toolbar's own
    /// tool changes under it.
    pub(super) fn let_go_of_held_tool(&mut self) {
        if self.holds_a_tool() {
            self.press_abort();
        }
    }

    /// Something was just selected for the user: select until it is let go.
    pub(super) fn select_for_now(&mut self) {
        self.let_go_of_held_tool();
        if self.input_mode != InputMode::Lasso {
            self.put_aside(Until::LetGo);
            self.press_abort();
            self.input_mode = InputMode::Lasso;
            self.pan_end();
            self.text_press_cancel();
            self.touch_text_scene();
        }
        self.settle_hand();
        self.notify();
    }

    /// The point was dropped.
    pub(super) fn point_dropped(&mut self) {
        if self.input_mode != InputMode::Point {
            return;
        }
        if let Some(waiting) = self.hand.waiting.as_mut() {
            waiting.until = Until::LetGo;
        }
        self.input_mode = InputMode::Lasso;
        self.touch_text_scene();
    }

    /// Leave a tool that was only there for a while. `false` when the one
    /// in hand is the chosen one.
    #[sismo::function("hand::leave")]
    pub fn leave_passing_tool(&mut self) -> bool {
        let passing = self.hand.waiting.is_some();
        self.let_go_of_held_tool();
        self.hand_back();
        passing
    }

    /// Bring the chosen tool back once nothing is held: whatever let go of
    /// it calls this.
    pub(super) fn settle_hand(&mut self) {
        let done = self.press.is_none()
            && self.text_session.is_none()
            && self.selection().is_none()
            && self.picked_place().is_none();
        if done
            && self
                .hand
                .waiting
                .is_some_and(|waiting| waiting.until == Until::LetGo)
        {
            self.hand_back();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Pointer;
    use super::*;
    use crate::brush::InkPoint;

    fn at((x, y): (f32, f32)) -> InkPoint {
        InkPoint::new(x, y, 128, 0, 8_000)
    }

    fn drag(board: &mut Board, pointer: Pointer, held: HeldTool, path: &[(f32, f32)]) {
        board.press_down(pointer, held, at(path[0]));
        for to in path {
            board.press_move(pointer, at(*to));
        }
        board.press_up(pointer, path[path.len() - 1]);
    }

    /// A press of the chosen tool does what that tool does.
    fn answers(board: &mut Board, chosen: InputMode, after: &str) {
        assert_eq!(board.input_mode(), chosen, "{after}");
        assert_eq!(board.own_tool().mode, chosen, "{after}");
        match chosen {
            InputMode::Draw => {
                let before = board.doc().stroke_count();
                drag(
                    board,
                    Pointer::Mouse,
                    HeldTool::Own,
                    &[(500.0, 500.0), (560.0, 520.0)],
                );
                assert_eq!(board.doc().stroke_count(), before + 1, "{after}: ink");
            }
            InputMode::Lasso => {
                board.undo();
                board.redo();
                let around = [
                    (-500.0, -500.0),
                    (1500.0, -500.0),
                    (1500.0, 1500.0),
                    (-500.0, 1500.0),
                    (-500.0, -400.0),
                ];
                drag(board, Pointer::Mouse, HeldTool::Own, &around);
                assert!(board.selection().is_some(), "{after}: a loop");
                board.clear_selection();
            }
            InputMode::Text => {
                board.press_down(Pointer::Mouse, HeldTool::Own, at((700.0, 700.0)));
                board.press_up(Pointer::Mouse, (700.0, 700.0));
                assert!(board.text_session().is_some(), "{after}: writing");
                board.end_text_session();
            }
            InputMode::Pan => {
                let from = board.viewport().tx;
                drag(
                    board,
                    Pointer::Mouse,
                    HeldTool::Own,
                    &[(500.0, 500.0), (560.0, 520.0)],
                );
                assert!((board.viewport().tx - from).abs() > 1.0, "{after}: moving");
            }
            InputMode::Point | InputMode::Select => {}
        }
        assert_eq!(board.input_mode(), chosen, "{after}, and a press");
    }

    fn paste(board: &mut Board) {
        assert!(board.paste_text("hola", (900.0, 900.0)));
    }

    /// Everything that takes the place of the chosen tool, and how it ends.
    /// What borrows the hand, by name.
    type Passing = (&'static str, fn(&mut Board));

    const PASSING: [Passing; 21] = [
        ("a paste, then a tap on nothing", |b| {
            paste(b);
            drag(b, Pointer::Mouse, HeldTool::Own, &[(5.0, 900.0)]);
        }),
        ("a paste, then Escape", |b| {
            paste(b);
            b.clear_selection();
        }),
        ("a paste, deleted", |b| {
            paste(b);
            b.selection_delete();
        }),
        ("a paste, undone", |b| {
            paste(b);
            b.undo();
        }),
        ("two pastes, undone", |b| {
            paste(b);
            paste(b);
            b.undo();
            b.undo();
        }),
        ("a paste, written on and left", |b| {
            paste(b);
            let id = b.selection().expect("the text").texts[0];
            b.begin_text_edit(id);
            b.end_text_session();
            b.clear_selection();
        }),
        ("a paste, its text deleted while writing", |b| {
            paste(b);
            let id = b.selection().expect("the text").texts[0];
            b.begin_text_edit(id);
            b.delete_session_text();
            b.clear_selection();
        }),
        ("a paste made a zone, deleted", |b| {
            paste(b);
            let zone = b.zone_from_selection().expect("a zone");
            b.pick_place(zone);
            b.delete_place(zone);
        }),
        ("a picture, let go", |b| {
            assert!(b.add_image_at_view_center("a.png", (20, 20)));
            b.clear_selection();
        }),
        ("all selected, let go", |b| {
            b.select_all();
            b.clear_selection();
        }),
        ("all selected, deleted and undone", |b| {
            b.select_all();
            b.selection_delete();
            b.undo();
        }),
        ("a point dropped, let go", |b| {
            b.set_input_mode(InputMode::Point);
            drag(b, Pointer::Mouse, HeldTool::Own, &[(300.0, 700.0)]);
            b.clear_selection();
        }),
        ("a point dropped, deleted", |b| {
            b.set_input_mode(InputMode::Point);
            drag(b, Pointer::Mouse, HeldTool::Own, &[(300.0, 700.0)]);
            let id = b.doc().bookmarks[0].id;
            b.pick_place(id);
            b.delete_place(id);
        }),
        ("a point dropped, undone", |b| {
            b.set_input_mode(InputMode::Point);
            drag(b, Pointer::Mouse, HeldTool::Own, &[(300.0, 700.0)]);
            b.undo();
            b.clear_selection();
        }),
        ("the point tool, left", |b| {
            b.set_input_mode(InputMode::Point);
            assert!(b.leave_passing_tool());
        }),
        ("the eraser end", |b| {
            drag(
                b,
                Pointer::Pen,
                HeldTool::Eraser,
                &[(300.0, 700.0), (340.0, 700.0)],
            );
        }),
        ("the eraser end, taken away", |b| {
            b.press_down(Pointer::Pen, HeldTool::Eraser, at((300.0, 700.0)));
            b.press_cancel(Pointer::Pen);
        }),
        ("the eraser end over a paste", |b| {
            paste(b);
            drag(
                b,
                Pointer::Pen,
                HeldTool::Eraser,
                &[(300.0, 700.0), (340.0, 700.0)],
            );
            b.clear_selection();
        }),
        ("the side button", |b| {
            drag(
                b,
                Pointer::Pen,
                HeldTool::Select,
                &[(300.0, 700.0), (340.0, 700.0), (340.0, 740.0)],
            );
            b.clear_selection();
        }),
        ("the window left with Space and the button down", |b| {
            b.set_pan_hold(true);
            b.press_down(Pointer::Mouse, HeldTool::Own, at((300.0, 700.0)));
            b.unattended();
        }),
        ("another document", |b| {
            paste(b);
            let doc = b.doc().clone();
            b.replace_doc(doc);
        }),
    ];

    #[test]
    fn the_chosen_tool_comes_back_after_everything() {
        for chosen in [
            InputMode::Draw,
            InputMode::Lasso,
            InputMode::Text,
            InputMode::Pan,
        ] {
            for (what, passes) in PASSING {
                let mut board = Board {
                    last_surface_size: (1600.0, 1200.0),
                    ..Board::default()
                };
                drag(
                    &mut board,
                    Pointer::Mouse,
                    HeldTool::Own,
                    &[(100.0, 100.0), (160.0, 120.0)],
                );
                board.set_input_mode(chosen);
                passes(&mut board);
                answers(&mut board, chosen, &format!("{chosen:?}, {what}"));
            }
        }
    }

    #[test]
    fn a_tool_chosen_meanwhile_stays() {
        let mut board = Board::default();
        paste(&mut board);
        assert_eq!(board.input_mode(), InputMode::Lasso);
        board.set_input_mode(InputMode::Lasso);
        board.clear_selection();
        assert_eq!(board.input_mode(), InputMode::Lasso, "it was chosen");
        board.set_input_mode(InputMode::Draw);
        paste(&mut board);
        board.choose_preset(BrushPreset::highlighter());
        assert_eq!(board.input_mode(), InputMode::Draw);
        assert_eq!(board.own_tool().preset.kind, BrushKind::Highlighter);
    }

    #[test]
    fn a_press_whose_lift_got_lost_gives_way() {
        for (lost, next) in [
            (Pointer::Pen, Pointer::Mouse),
            (Pointer::Finger(1), Pointer::Mouse),
            (Pointer::Mouse, Pointer::Finger(1)),
        ] {
            let mut board = Board::default();
            board.set_input_mode(InputMode::Lasso);
            board.press_down(lost, HeldTool::Own, at((10.0, 10.0)));
            // At once it may be the same contact seen twice.
            board.press_down(next, HeldTool::Own, at((12.0, 10.0)));
            assert!(board.is_pressing(lost));
            board.age_press();
            board.press_down(next, HeldTool::Own, at((12.0, 10.0)));
            assert!(board.is_pressing(next), "{lost:?}, then {next:?}");
        }
    }
}
