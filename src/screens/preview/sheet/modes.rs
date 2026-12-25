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

/// A press with the chosen tool on empty paper does what the tool does.
fn chosen_works(
    runner: &mut TestingRunner,
    board: &Arc<Mutex<Board>>,
    chosen: InputMode,
    after: &str,
) {
    assert_eq!(lock(board).input_mode(), chosen, "{after}");
    let marks = |board: &Arc<Mutex<Board>>| {
        let board = lock(board);
        board.doc().stroke_count()
    };
    let before = marks(board);
    match chosen {
        InputMode::Lasso => {
            drag(runner, (90.0, 280.0), (90.0, 280.0));
            runner.click_cursor((160.0, 320.0));
            settle(runner);
            assert_eq!(selected(board), 1, "{after}: a tap on the ink");
            named_key(runner, NamedKey::Escape);
        }
        InputMode::Text => {
            runner.click_cursor((200.0, 620.0));
            settle(runner);
            assert!(lock(board).text_session().is_some(), "{after}: writing");
            lock(board).end_text_session();
            settle(runner);
        }
        _ => {
            drag(runner, (120.0, 600.0), (200.0, 630.0));
            assert_eq!(marks(board), before + 1, "{after}: ink");
            lock(board).undo();
            settle(runner);
        }
    }
    assert_eq!(lock(board).input_mode(), chosen, "{after}, and a press");
}

fn command(runner: &mut TestingRunner, key: &str) {
    letter(runner, key, Modifiers::CONTROL);
}

fn focus_window(runner: &mut TestingRunner, focused: bool) {
    runner.run_in(|| {
        let mut state = Platform::get().current_window().is_app_focused;
        state.set(focused);
    });
    settle(runner);
}

type Passing = (&'static str, fn(&mut TestingRunner, &Arc<Mutex<Board>>));

/// What borrows a canvas for a while, ended every way there is.
const PASSING: [Passing; 9] = [
    ("everything selected, then Escape", |runner, _| {
        command(runner, "a");
        named_key(runner, NamedKey::Escape);
    }),
    (
        "everything selected, deleted and undone",
        |runner, board| {
            command(runner, "a");
            named_key(runner, NamedKey::Delete);
            lock(board).undo();
            settle(runner);
        },
    ),
    ("a duplicate, deleted", |runner, _| {
        command(runner, "a");
        command(runner, "d");
        named_key(runner, NamedKey::Delete);
    }),
    ("a point dropped and its card left", |runner, board| {
        letter(runner, "m", Modifiers::default());
        runner.click_cursor((220.0, 560.0));
        settle(runner);
        assert_eq!(lock(board).doc().bookmarks.len(), 1);
        for _ in 0..3 {
            if lock(board).picked_place().is_some() {
                named_key(runner, NamedKey::Escape);
            }
        }
    }),
    ("the point tool, left with Escape", |runner, _| {
        letter(runner, "m", Modifiers::default());
        named_key(runner, NamedKey::Escape);
    }),
    ("the zoom menu, opened and left", |runner, _| {
        press(runner, "Zoom");
        named_key(runner, NamedKey::Escape);
    }),
    ("the sheet menu, opened and left", |runner, _| {
        hold_touch(runner, (300.0, 560.0));
        named_key(runner, NamedKey::Escape);
    }),
    ("the window left with Space down", |runner, _| {
        key_event(
            runner,
            KeyboardEventName::KeyDown,
            Key::Character(" ".into()),
            Code::Space,
            Modifiers::default(),
        );
        settle(runner);
        focus_window(runner, false);
        focus_window(runner, true);
    }),
    ("the window left with the button down", |runner, _| {
        runner.press_cursor((220.0, 640.0));
        settle(runner);
        focus_window(runner, false);
        focus_window(runner, true);
        // What the button did up to then is not what is looked at here.
        runner.move_cursor((260.0, 660.0));
        settle(runner);
    }),
];

fn chosen_answers_after_everything(size: (f32, f32)) {
    for (key, chosen) in [
        ("p", InputMode::Draw),
        ("v", InputMode::Lasso),
        ("t", InputMode::Text),
    ] {
        let (mut runner, board) = drawn(size);
        letter(&mut runner, key, Modifiers::default());
        for (what, passes) in PASSING {
            passes(&mut runner, &board);
            lock(&board).end_text_session();
            settle(&mut runner);
            let after = format!("{} wide, {chosen:?}, {what}", size.0);
            chosen_works(&mut runner, &board, chosen, &after);
            assert!(strokes(&board) >= 2, "{after}: the ink is still there");
        }
        close(&mut runner);
    }
}

#[test]
fn the_chosen_tool_answers_after_everything_on_a_desktop() {
    chosen_answers_after_everything(DESKTOP);
}

#[test]
fn the_chosen_tool_answers_after_everything_on_a_tablet() {
    chosen_answers_after_everything(TABLET);
}

#[test]
fn the_chosen_tool_answers_after_everything_on_a_phone() {
    chosen_answers_after_everything(PHONE);
}
