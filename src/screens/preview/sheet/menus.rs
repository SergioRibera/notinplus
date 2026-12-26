//! The menus over a canvas, opened and pressed as a person does.

use super::*;
use crate::canvas::Viewport;

/// Draw two strokes, look elsewhere and pick `item` in the zoom menu.
fn zoomed(size: (f32, f32), item: &str) -> (Arc<Mutex<Board>>, Viewport) {
    let (mut runner, board) = runner(size);
    drag(&mut runner, (100.0, 300.0), (200.0, 360.0));
    drag(&mut runner, (220.0, 500.0), (340.0, 560.0));
    let start = Viewport {
        tx: 60.0,
        ty: 40.0,
        scale: 0.6,
    };
    {
        let mut board = lock(&board);
        board.select_tap(150.0, 330.0);
        assert!(board.selection().is_some());
        board.set_viewport(start);
    }
    settle(&mut runner);
    press(&mut runner, "Zoom");
    press(&mut runner, item);
    runner.poll_n(Duration::from_millis(20), 30);
    settle(&mut runner);
    assert!(button(&runner, item).is_none(), "the menu closed");
    let start = lock(&board).viewport();
    drop(runner);
    (board, start)
}

fn close_to(a: Viewport, b: Viewport) -> bool {
    (a.tx - b.tx).abs() < 0.5 && (a.ty - b.ty).abs() < 0.5 && (a.scale - b.scale).abs() < 0.001
}

#[test]
fn every_item_of_the_zoom_menu_moves_the_view() {
    for size in [DESKTOP, TABLET, PHONE] {
        let (board, seen) = zoomed(size, "See everything");
        assert!(close_to(seen, lock(&board).view_of_all().expect("ink")));
        let (board, seen) = zoomed(size, "See the selection");
        assert!(close_to(
            seen,
            lock(&board).view_of_selection().expect("held")
        ));
        let (_, seen) = zoomed(size, "Real size, 100%");
        assert!((seen.scale - 1.0).abs() < 0.001, "{seen:?}");
    }
}

#[test]
fn the_zoom_menu_hides_places_and_looks_for_words() {
    for size in [DESKTOP, TABLET, PHONE] {
        let (mut runner, board) = runner(size);
        lock(&board).drop_point((100.0, 300.0));
        lock(&board).clear_selection();
        settle(&mut runner);
        named_key(&mut runner, NamedKey::Escape);
        press(&mut runner, "Zoom");
        press(&mut runner, "Hide points and zones");
        assert!(lock(&board).places_hidden());
        press(&mut runner, "Zoom");
        press(&mut runner, "Show points and zones");
        assert!(!lock(&board).places_hidden());
        press(&mut runner, "Zoom");
        press(&mut runner, &tr!("find-bar-open"));
        for c in ["e", "v"] {
            letter(&mut runner, c, Modifiers::default());
        }
        assert!(label(&runner, "Nothing").is_some(), "typing goes to it");
        assert_eq!(lock(&board).input_mode(), crate::canvas::InputMode::Draw);
    }
}

#[test]
fn every_item_of_the_sheet_menu_works() {
    for size in [DESKTOP, TABLET, PHONE] {
        let (mut runner, board) = runner(size);
        drag(&mut runner, (100.0, 300.0), (200.0, 360.0));
        hold_touch(&mut runner, (300.0, 500.0));
        press(&mut runner, "Select all");
        assert_eq!(selected(&board), 1);
        press(&mut runner, "Copy");
        lock(&board).clear_selection();
        settle(&mut runner);
        hold_touch(&mut runner, (300.0, 500.0));
        press(&mut runner, "Paste");
        assert_eq!(strokes(&board), 2);
        hold_touch(&mut runner, (320.0, 200.0));
        press(&mut runner, "Drop a point");
        assert_eq!(lock(&board).doc().bookmarks.len(), 1);
    }
}

#[test]
fn every_item_of_the_selection_menu_works() {
    for size in [DESKTOP, TABLET, PHONE] {
        let (mut runner, board) = runner(size);
        drag(&mut runner, (100.0, 300.0), (200.0, 360.0));
        let upper = {
            let mut board = lock(&board);
            let below = board.active_layer_id();
            let upper = board.add_layer();
            board.set_active_layer(below);
            upper
        };
        settle(&mut runner);
        letter(&mut runner, "v", Modifiers::default());
        lock(&board).select_all();
        settle(&mut runner);
        press(&mut runner, "More");
        press(&mut runner, "Change layer");
        press(&mut runner, "Layer 2");
        assert_eq!(
            lock(&board).doc().layer(upper).map(|l| l.strokes.len()),
            Some(1)
        );
        press(&mut runner, "More");
        press(&mut runner, "Cut");
        assert_eq!(strokes(&board), 0);
    }
}

#[test]
fn every_row_of_more_tools_works_on_a_phone() {
    let (mut runner, board) = runner(PHONE);
    drag(&mut runner, (100.0, 300.0), (200.0, 360.0));
    lock(&board).undo();
    settle(&mut runner);
    press(&mut runner, "More tools");
    press(&mut runner, "Redo");
    assert_eq!(strokes(&board), 1);
    lock(&board).select_all();
    settle(&mut runner);
    press(&mut runner, "Copy");
    press(&mut runner, "More tools");
    press(&mut runner, "Paste");
    assert_eq!(strokes(&board), 2);
    press(&mut runner, "More tools");
    press(&mut runner, "Layers");
    assert!(wait_for(&mut runner, "New layer").is_some());
    named_key(&mut runner, NamedKey::Escape);
    for (tool, mode) in [
        ("Text", crate::canvas::InputMode::Text),
        ("Point", crate::canvas::InputMode::Point),
    ] {
        press(&mut runner, "More tools");
        press(&mut runner, tool);
        assert_eq!(lock(&board).input_mode(), mode);
    }
}
