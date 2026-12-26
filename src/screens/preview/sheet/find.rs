//! Looking for words on the sheet, and diagrams as they are arranged.

use super::*;
use crate::brush::ShapeMode;
use crate::doc_op::DocOp;
use crate::text_box::{AUTO_TEXT_COLOR, TextBox, TextBoxId, TextFrame};

fn write(board: &Arc<Mutex<Board>>, at: (f32, f32), words: &str) {
    let mut doc = lock(board).doc().clone();
    let layer_id = doc.active_layer;
    doc.emit(DocOp::AddText {
        layer_id,
        text: TextBox {
            id: TextBoxId::new_v4(),
            frame: TextFrame::at(at.0, at.1),
            markdown: words.to_owned(),
            color: AUTO_TEXT_COLOR,
        },
    });
    lock(board).replace_doc(doc);
}

fn typed(runner: &mut TestingRunner, words: &str) {
    for c in words.chars() {
        letter(runner, &c.to_string(), Modifiers::default());
    }
    searched(runner);
}

/// Wait for what is typed to be looked for, off this thread.
fn searched(runner: &mut TestingRunner) {
    runner.poll_n(Duration::from_millis(20), 20);
    settle(runner);
}

fn found(board: &Arc<Mutex<Board>>) -> Option<crate::canvas::Found> {
    lock(board).found()
}

#[test]
fn words_are_found_one_after_another() {
    for (size, name) in [(DESKTOP, "desktop"), (PHONE, "phone")] {
        let (mut runner, board) = runner(size);
        write(&board, (120.0, 300.0), "El **evaporador** toma calor");
        write(&board, (2_400.0, 1_800.0), "Evaporador de reserva");
        write(&board, (140.0, 420.0), "Condensador");
        letter(&mut runner, "f", Modifiers::CONTROL);
        typed(&mut runner, "evap");
        assert_eq!(lock(&board).doc().layers[0].texts.len(), 3);
        assert!(label(&runner, "1 of 2").is_some());
        let first = found(&board).expect("shown");
        // The view glides to it.
        runner.poll_n(Duration::from_millis(20), 40);
        runner.render_to_file(out(&format!("find-{name}")));
        named_key(&mut runner, NamedKey::Enter);
        runner.poll_n(Duration::from_millis(20), 40);
        settle(&mut runner);
        assert!(label(&runner, "2 of 2").is_some());
        assert_ne!(found(&board), Some(first));
        runner.render_to_file(out(&format!("find-{name}-next")));
        press(&mut runner, "Next");
        searched(&mut runner);
        assert_eq!(found(&board), Some(first), "round again");
        typed(&mut runner, "xx");
        runner.render_to_file(out(&format!("find-{name}-typed")));
        assert!(label(&runner, "Nothing").is_some());
        named_key(&mut runner, NamedKey::Escape);
        searched(&mut runner);
        assert!(button(&runner, "Next").is_none(), "it closed");
        assert_eq!(found(&board), None);
    }
}

#[test]
fn what_was_found_can_be_deleted_or_the_canvas_closed() {
    let (mut runner, board) = runner(DESKTOP);
    write(&board, (120.0, 300.0), "uno");
    write(&board, (120.0, 500.0), "uno más");
    letter(&mut runner, "f", Modifiers::CONTROL);
    typed(&mut runner, "uno");
    let Some(crate::canvas::Found::Text(id)) = found(&board) else {
        panic!("a text");
    };
    let mut doc = lock(&board).doc().clone();
    doc.emit(DocOp::DeleteText { id });
    lock(&board).replace_doc(doc);
    settle(&mut runner);
    runner.render_to_surface();
    press(&mut runner, "Next");
    searched(&mut runner);
    assert!(label(&runner, "1 of 1").is_some());
    named_key(&mut runner, NamedKey::Enter);
    close(&mut runner);
}

fn figure(board: &Arc<Mutex<Board>>, mode: ShapeMode, from: (f32, f32), to: (f32, f32)) {
    let mut board = lock(board);
    board.choose_preset(BrushPreset::shape(mode));
    let at = |(x, y): (f32, f32)| InkPoint::new(x, y, 128, 0, 0);
    board.press_down(Pointer::Mouse, HeldTool::Own, at(from));
    board.press_move(Pointer::Mouse, at(to));
    board.press_up(Pointer::Mouse, to);
}

#[test]
fn a_diagram_is_joined_and_lined_up() {
    let (mut runner, board) = runner(DESKTOP);
    figure(&board, ShapeMode::Rect, (300.0, 200.0), (460.0, 280.0));
    figure(&board, ShapeMode::Rect, (640.0, 420.0), (800.0, 500.0));
    {
        let mut board = lock(&board);
        board.choose_preset(BrushPreset::shape(ShapeMode::Arrow));
        board.press_down(
            Pointer::Mouse,
            HeldTool::Own,
            InkPoint::new(464.0, 238.0, 128, 0, 0),
        );
        board.press_move(Pointer::Mouse, InkPoint::new(634.0, 455.0, 128, 0, 0));
    }
    settle(&mut runner);
    runner.render_to_file(out("diagram-holds"));
    lock(&board).press_up(Pointer::Mouse, (634.0, 455.0));
    settle(&mut runner);
    letter(&mut runner, "v", Modifiers::default());
    runner.click_cursor((720.0, 420.0));
    settle(&mut runner);
    runner.press_cursor((720.0, 460.0));
    for at in [(700.0, 400.0), (720.0, 300.0), (730.0, 243.0)] {
        runner.move_cursor(at);
        settle(&mut runner);
    }
    runner.render_to_file(out("diagram-guides"));
    // Closed while it moves.
    close(&mut runner);
}
