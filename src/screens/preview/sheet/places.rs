//! Points and zones as a person finds them on the sheet.

use super::*;
use crate::canvas::PlaceFace;
use crate::place::{Frame, PLACE_COLORS};

/// [`runner`] over the canvas of a document.
pub(super) fn stored(size: (f32, f32)) -> (TestingRunner, Arc<Mutex<Board>>, ItemId) {
    let item = ItemId::new_v4();
    ITEM.set(Some(item));
    let (runner, board) = runner(size);
    (runner, board, item)
}

fn figure(board: &Arc<Mutex<Board>>, from: (f32, f32), to: (f32, f32)) {
    let mut board = lock(board);
    board.choose_preset(BrushPreset::shape(crate::brush::ShapeMode::Rect));
    for (index, at) in [from, to, to].into_iter().enumerate() {
        let at = InkPoint::new(at.0, at.1, 128, 0, 0);
        match index {
            0 => board.press_down(Pointer::Mouse, HeldTool::Own, at),
            1 => board.press_move(Pointer::Mouse, at),
            _ => board.press_up(Pointer::Mouse, (at.x, at.y)),
        }
    }
    board.choose_preset(BrushPreset::pen());
}

/// A diagram with a zone, a named point and one without a name.
pub(super) fn furnish(board: &Arc<Mutex<Board>>) {
    figure(board, (120.0, 200.0), (260.0, 260.0));
    figure(board, (200.0, 340.0), (340.0, 400.0));
    let mut board = lock(board);
    let zone = board
        .put_zone_around(Frame::between((100.0, 180.0), (360.0, 420.0)))
        .expect("a zone");
    board.describe_place(
        zone,
        PlaceFace {
            name: "Lado de alta presión".to_owned(),
            zone: true,
            ..PlaceFace::default()
        },
    );
    board.drop_point((150.0, 520.0));
    let named = board.picked_place().expect("dropped");
    board.describe_place(
        named,
        PlaceFace {
            name: "Cae la presión".to_owned(),
            color: Some(PLACE_COLORS[1]),
            ..PlaceFace::default()
        },
    );
    board.drop_point((300.0, 560.0));
    let plain = board.picked_place().expect("dropped");
    board.describe_place(
        plain,
        PlaceFace {
            color: Some(PLACE_COLORS[2]),
            ..PlaceFace::default()
        },
    );
    board.take_asked();
    board.clear_selection();
}

#[test]
fn places_on_the_sheet() {
    for (size, name) in [(DESKTOP, "desktop"), (PHONE, "phone")] {
        let (mut runner, board, _) = stored(size);
        furnish(&board);
        settle(&mut runner);
        runner.render_to_file(out(&format!("places-{name}")));
        runner.click_cursor((150.0, 510.0));
        settle(&mut runner);
        assert!(wait_for(&mut runner, "Note").is_some());
        runner.render_to_file(out(&format!("places-{name}-point")));
        runner.click_cursor((130.0, 160.0));
        settle(&mut runner);
        runner.render_to_file(out(&format!("places-{name}-zone")));
        press(&mut runner, "Cite");
        runner.render_to_file(out(&format!("places-{name}-card")));
        named_key(&mut runner, NamedKey::Escape);
        let mut view = lock(&board).viewport();
        view.scale = 0.35;
        lock(&board).set_viewport(view);
        settle(&mut runner);
        runner.render_to_file(out(&format!("places-{name}-far")));
    }
}

#[test]
fn a_selection_is_cited_as_a_zone() {
    let (mut runner, board, item) = stored(DESKTOP);
    figure(&board, (300.0, 300.0), (500.0, 380.0));
    letter(&mut runner, "v", Modifiers::default());
    letter(&mut runner, "a", Modifiers::CONTROL);
    runner.render_to_file(out("places-selection"));
    press(&mut runner, "Cite");
    let zone = lock(&board).picked_place().expect("a zone");
    assert!(wait_for(&mut runner, "Cite this zone").is_some());
    letter(&mut runner, "V", Modifiers::default());
    letter(&mut runner, "a", Modifiers::default());
    let name =
        |board: &Arc<Mutex<Board>>| lock(board).doc().zone(zone).map(|zone| zone.name.clone());
    assert_eq!(name(&board).as_deref(), Some("Va"));
    press(&mut runner, "Copy citation");
    assert!(label(&runner, "Cite this zone").is_none(), "it closed");
    let copied = crate::ink::clipboard::system::text().expect("copied");
    assert_eq!(
        copied,
        crate::references::chip_markdown("Va", &crate::ink::link(item, zone))
    );
    // The zone and its name were one step.
    let depth = lock(&board).undo_depth();
    letter(&mut runner, "z", Modifiers::CONTROL);
    if lock(&board).undo_depth() == depth {
        // The shell routes the key; here the board stands alone.
        lock(&board).undo();
    }
    assert_eq!(name(&board), None);
    settle(&mut runner);
}

#[test]
fn a_new_point_opens_its_card_and_the_bar_deletes_it() {
    let (mut runner, board, _) = stored(DESKTOP);
    letter(&mut runner, "m", Modifiers::default());
    runner.click_cursor((400.0, 400.0));
    settle(&mut runner);
    assert!(wait_for(&mut runner, "Cite this point").is_some());
    named_key(&mut runner, NamedKey::Escape);
    let id = lock(&board).picked_place().expect("still picked");
    press(&mut runner, "Delete");
    assert!(lock(&board).doc().bookmark(id).is_none());
    assert!(button(&runner, "Note").is_none());

    lock(&board).undo();
    settle(&mut runner);
    runner.click_cursor((400.0, 390.0));
    settle(&mut runner);
    press(&mut runner, "Note");
    runner.render_to_file(out("places-note"));
    named_key(&mut runner, NamedKey::Escape);
}

#[test]
fn hidden_places_stay_hidden_for_the_document() {
    let (mut runner, board, item) = stored(DESKTOP);
    furnish(&board);
    settle(&mut runner);
    press(&mut runner, "Zoom");
    runner.render_to_file(out("places-zoom-menu"));
    press(&mut runner, "Hide points and zones");
    assert!(lock(&board).places_hidden());
    assert!(crate::ink::hidden_in(item));
    drop(board);
    close(&mut runner);
    runner.run_in(|| {
        let mut open = OPEN.get().expect("mounted");
        open.set(true);
    });
    settle(&mut runner);
    let board = crate::active_boards::get(MOUNT.get().expect("mounted")).expect("its board");
    assert!(lock(&board).places_hidden());
    lock(&board).drop_point((200.0, 200.0));
    settle(&mut runner);
    assert!(!crate::ink::hidden_in(item), "a new one shows them again");
}

#[test]
fn closing_the_canvas_with_a_card_a_note_or_a_drag_going_on() {
    for step in ["card", "note", "drag", "arrival"] {
        let (mut runner, board, _) = stored(DESKTOP);
        furnish(&board);
        settle(&mut runner);
        runner.click_cursor((130.0, 160.0));
        settle(&mut runner);
        let zone = lock(&board).picked_place().expect("the zone");
        match step {
            "card" => press(&mut runner, "Cite"),
            "note" => press(&mut runner, "Note"),
            "drag" => {
                runner.press_cursor((360.0, 420.0));
                runner.move_cursor((390.0, 460.0));
                // Someone else deletes it under the hand.
                elsewhere(&board, |other| {
                    other.delete_place(zone);
                });
                runner.move_cursor((400.0, 470.0));
            }
            _ => lock(&board).arrive_at(zone),
        }
        drop(board);
        close(&mut runner);
        runner.move_cursor((410.0, 480.0));
        runner.release_cursor((410.0, 480.0));
        settle(&mut runner);
        letter(&mut runner, "x", Modifiers::default());
        named_key(&mut runner, NamedKey::Escape);
        runner.click_cursor((900.0, 700.0));
        settle(&mut runner);
        runner.render_to_surface();
    }
}
