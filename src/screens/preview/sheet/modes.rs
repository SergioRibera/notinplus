//! What a canvas goes back to after everything that borrows it for a while.

use super::places::stored;
use super::*;
use crate::canvas::InputMode;

/// Two strokes far from the bars.
fn drawn(size: (f32, f32)) -> (TestingRunner, Arc<Mutex<Board>>) {
    let (mut runner, board, _) = stored(size);
    drag(&mut runner, (120.0, 300.0), (200.0, 340.0));
    drag(&mut runner, (120.0, 500.0), (200.0, 540.0));
    assert_eq!(strokes(&board), 2);
    letter(&mut runner, "v", Modifiers::default());
    (runner, board)
}

/// Everywhere a press can land answers with the tool that is picked.
fn selecting_works(runner: &mut TestingRunner, board: &Arc<Mutex<Board>>, after: &str) {
    assert_eq!(lock(board).input_mode(), InputMode::Lasso, "{after}");
    for y in [320.0, 520.0] {
        // Nothing under this corner: it lets go.
        runner.click_cursor((330.0, 700.0));
        settle(runner);
        assert_eq!(selected(board), 0, "{after}: a tap on nothing");
        runner.click_cursor((160.0, y));
        settle(runner);
        assert_eq!(selected(board), 1, "{after}: a tap on the ink at {y}");
    }
    runner.click_cursor((330.0, 700.0));
    settle(runner);
    // The whole way round starts where the bars were.
    for start in [(90.0, 240.0), (160.0, 250.0), (230.0, 262.0)] {
        runner.press_cursor(start);
        for at in [(300.0, 250.0), (300.0, 600.0), (60.0, 600.0), (60.0, 250.0)] {
            runner.move_cursor(at);
        }
        runner.release_cursor(start);
        settle(runner);
        assert_eq!(selected(board), 2, "{after}: a loop from {start:?}");
        runner.click_cursor((330.0, 700.0));
        settle(runner);
    }
}

/// The last thing named `name`: what opened over the rest.
fn press_top(runner: &mut TestingRunner, name: &str) {
    wait_for(runner, name).unwrap_or_else(|| panic!("no {name}"));
    let all = runner.find_many(|node, element| {
        let a11y = element.accessibility();
        (a11y.builder.label()? == name).then(|| node.layout().area.center())
    });
    let at = all.last().expect("found");
    runner.click_cursor((f64::from(at.x), f64::from(at.y)));
    settle(runner);
}

#[test]
fn a_note_made_from_a_selection_and_deleted_leaves_the_tool_working() {
    for size in [DESKTOP, TABLET, PHONE] {
        let (mut runner, board) = drawn(size);
        runner.click_cursor((160.0, 320.0));
        settle(&mut runner);
        press(&mut runner, "Cite");
        named_key(&mut runner, NamedKey::Escape);
        selecting_works(&mut runner, &board, "a zone was made");
        let zone = lock(&board).doc().zones()[0].id;
        lock(&board).pick_place(zone);
        settle(&mut runner);
        press(&mut runner, "Note");
        press_top(&mut runner, "Delete");
        assert!(lock(&board).doc().zone(zone).is_none());
        selecting_works(&mut runner, &board, "its note was deleted");
    }
}
