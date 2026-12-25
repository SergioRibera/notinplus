//! Links of a text of a canvas that do not open, pressed while it is
//! edited.

use notin_i18n::tr;
use notin_plugin::bookmark::SourceRef;

use super::places::stored;
use super::*;
use crate::doc_op::DocOp;
use crate::text_box::{AUTO_TEXT_COLOR, TextBox, TextBoxId, TextFrame};

/// A document nobody here has heard of.
fn missing() -> SourceRef {
    SourceRef::Plugin {
        plugin_id: notin_notes::kind::KIND.to_owned(),
        item: [0x5a; 16],
        anchor: Vec::new(),
        selection: None,
    }
}

fn with_text(board: &Arc<Mutex<Board>>, markdown: String) -> TextBoxId {
    let id = TextBoxId::new_v4();
    let mut board = lock(board);
    let mut doc = board.doc().clone();
    doc.emit(DocOp::AddText {
        layer_id: doc.active_layer,
        text: TextBox {
            id,
            frame: TextFrame::at(60.0, 300.0),
            markdown,
            color: AUTO_TEXT_COLOR,
        },
    });
    board.replace_doc(doc);
    id
}

fn says(board: &Arc<Mutex<Board>>, id: TextBoxId) -> String {
    let board = lock(board);
    board
        .doc()
        .text(id)
        .expect("kept")
        .markdown
        .trim_end()
        .to_owned()
}

/// Wait for the text under edit to have its link, or not.
fn linked(runner: &mut TestingRunner, board: &Arc<Mutex<Board>>, wanted: bool) {
    for _ in 0..50 {
        let now = lock(board)
            .text_session()
            .is_some_and(|text| text.markdown.contains("notein://"));
        if now == wanted {
            return;
        }
        settle(runner);
    }
    panic!("the link is there: {}", !wanted);
}

#[test]
fn a_link_is_removed_from_the_text_being_edited() {
    for size in [DESKTOP, TABLET, PHONE] {
        let (mut runner, board, _) = stored(size);
        let chip = crate::references::chip_markdown("Apuntes viejos", &missing());
        let id = with_text(&board, format!("Ver {chip}"));
        settle(&mut runner);
        letter(&mut runner, "t", Modifiers::default());
        runner.click_cursor((80.0, 327.0));
        settle(&mut runner);
        assert!(lock(&board).text_session().is_some(), "it is edited");
        press(&mut runner, "Apuntes viejos");
        press(&mut runner, &tr!("broken-remove"));
        linked(&mut runner, &board, false);
        // The one of the toast; the one of the bar has no words.
        let undo = label(&runner, &tr!("flows-undo")).expect("offered");
        runner.click_cursor(undo);
        linked(&mut runner, &board, true);
        lock(&board).end_text_session();
        assert_eq!(says(&board, id), format!("Ver {chip}"));
        settle(&mut runner);

        runner.click_cursor((80.0, 327.0));
        settle(&mut runner);
        assert!(lock(&board).text_session().is_some(), "edited again");
        press(&mut runner, "Apuntes viejos");
        press(&mut runner, &tr!("broken-remove"));
        linked(&mut runner, &board, false);
        lock(&board).end_text_session();
        assert_eq!(says(&board, id), "Ver Apuntes viejos");
        close(&mut runner);
    }
}

#[test]
fn a_press_moves_the_caret_of_the_text_being_edited() {
    let (mut runner, board, _) = stored(DESKTOP);
    let id = with_text(&board, "Una línea de texto".to_owned());
    settle(&mut runner);
    letter(&mut runner, "t", Modifiers::default());
    runner.click_cursor((80.0, 327.0));
    settle(&mut runner);
    // Past the end of the line, inside the box.
    runner.click_cursor((330.0, 327.0));
    settle(&mut runner);
    letter(&mut runner, "s", Modifiers::default());
    lock(&board).end_text_session();
    assert_eq!(says(&board, id), "Una línea de textos");
}

#[test]
fn the_pen_draws_over_a_text_with_links() {
    let (mut runner, board, _) = stored(DESKTOP);
    let chip = crate::references::chip_markdown("Apuntes viejos", &missing());
    with_text(&board, format!("Ver {chip}"));
    settle(&mut runner);
    drag(&mut runner, (70.0, 327.0), (300.0, 327.0));
    assert_eq!(strokes(&board), 1);
}
