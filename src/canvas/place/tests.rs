use freya_engine::prelude::{Surface, raster_n32_premul};

use super::{Ask, PlaceFace, ZONE_ROOM};
use crate::brush::{BrushPreset, InkPoint};
use crate::canvas::{Board, HeldTool, InputMode, Pointer};
use crate::doc::Doc;
use crate::doc_op::DocOp;
use crate::ids::BookmarkId;
use crate::place::{Frame, PLACE_COLORS};
use crate::text_box::{TextBox, TextBoxId, TextFrame};

fn at(x: f32, y: f32) -> InkPoint {
    InkPoint::new(x, y, 128, 0, 8_000)
}

fn drag(board: &mut Board, from: (f32, f32), to: (f32, f32)) {
    board.press_down(Pointer::Mouse, HeldTool::Own, at(from.0, from.1));
    for step in 1_u8..=8 {
        let t = f32::from(step) / 8.0;
        board.press_move(
            Pointer::Mouse,
            at(
                (to.0 - from.0).mul_add(t, from.0),
                (to.1 - from.1).mul_add(t, from.1),
            ),
        );
    }
    board.press_up(Pointer::Mouse, to);
}

fn tap(board: &mut Board, (x, y): (f32, f32)) {
    board.press_down(Pointer::Mouse, HeldTool::Own, at(x, y));
    board.press_up(Pointer::Mouse, (x, y));
}

fn written(board: &mut Board, (x, y): (f32, f32), markdown: &str) -> TextBoxId {
    let id = TextBoxId::new_v4();
    board.apply_ops_as_one(vec![DocOp::AddText {
        layer_id: board.active_layer_id(),
        text: TextBox {
            id,
            frame: TextFrame::at(x, y),
            markdown: markdown.to_owned(),
            color: [0, 0, 0, 255],
        },
    }]);
    id
}

/// A board with one stroke from (100, 100) to (200, 160).
fn inked() -> Board {
    let mut board = Board::default();
    board.choose_preset(BrushPreset::pen());
    drag(&mut board, (100.0, 100.0), (200.0, 160.0));
    board
}

fn point(board: &mut Board, at: (f32, f32)) -> BookmarkId {
    board.drop_point(at);
    match board.take_asked() {
        Some(Ask::Card(id)) => id,
        other => panic!("asked for {other:?}"),
    }
}

fn named(name: &str) -> PlaceFace {
    PlaceFace {
        name: name.to_owned(),
        ..PlaceFace::default()
    }
}

fn position(board: &Board, id: BookmarkId) -> (f32, f32) {
    let point = board.doc().bookmark(id).expect("the point");
    let at = board.bookmark_world_position(point);
    (at.x, at.y)
}

fn painted(board: &Board) -> Vec<u8> {
    let mut surface: Surface = raster_n32_premul((400, 300)).expect("a surface");
    board.paint_places(surface.canvas());
    let pixels = surface.peek_pixels().expect("raster");
    pixels.bytes().expect("pixels").to_vec()
}

#[test]
fn a_new_point_and_its_name_undo_together() {
    let mut board = Board::default();
    board.set_input_mode(InputMode::Point);
    let id = point(&mut board, (50.0, 60.0));
    assert_eq!(board.input_mode(), InputMode::Lasso);
    assert_eq!(board.picked_place(), Some(id));
    for typed in ["C", "Ca", "Cae"] {
        board.describe_place(id, named(typed));
    }
    assert_eq!(board.doc().point_name(id), Some("Cae"));
    assert_eq!(board.undo_depth(), 1);
    board.undo();
    assert!(board.doc().bookmark(id).is_none());
    assert_eq!(board.doc().point_name(id), None);
    assert_eq!(board.picked_place(), None, "nothing to hold any more");
    board.redo();
    assert_eq!(board.doc().point_name(id), Some("Cae"));

    // Once its card closed, a new name is a change of its own.
    board.end_describing();
    board.describe_place(id, named("Sube"));
    board.undo();
    assert_eq!(board.doc().point_name(id), Some("Cae"));
}

#[test]
fn a_zone_fits_what_is_selected_and_takes_its_name_from_the_text() {
    let mut board = inked();
    written(&mut board, (110.0, 110.0), "\n## **Alta** presión\nmás");
    board.select_all();
    let around = board.selection().expect("all of it").bounds;
    let zone = board.zone_from_selection().expect("a zone");
    assert!(board.selection().is_none());
    assert_eq!(board.picked_place(), Some(zone));
    let made = board.doc().zone(zone).expect("stored").clone();
    assert_eq!(made.name, "Alta presión");
    assert_eq!(made.frame, Frame::from(around).grown(ZONE_ROOM));
    // The same things again are the same zone.
    board.select_all();
    assert_eq!(board.zone_from_selection(), Some(zone));
    assert_eq!(board.doc().zones().len(), 1);
}

#[test]
fn a_tap_picks_and_a_tap_elsewhere_lets_go() {
    let mut board = inked();
    board.set_input_mode(InputMode::Lasso);
    let first = point(&mut board, (300.0, 200.0));
    let zone = board
        .put_zone_around(Frame::between((80.0, 80.0), (240.0, 180.0)))
        .expect("a zone");
    board.describe_place(zone, named("Zona"));
    tap(&mut board, (300.0, 190.0));
    assert_eq!(board.picked_place(), Some(first));
    tap(&mut board, (240.0, 170.0));
    assert_eq!(board.picked_place(), Some(zone), "a corner");
    tap(&mut board, (350.0, 280.0));
    assert_eq!(board.picked_place(), None);
    tap(&mut board, (90.0, 62.0));
    assert_eq!(board.picked_place(), Some(zone), "its name");
    // What is inside stays reachable, and one thing is held at a time.
    tap(&mut board, (150.0, 130.0));
    assert_eq!(board.picked_place(), None);
    assert!(board.selection().is_some());
    board.pick_place(first);
    assert!(board.selection().is_none());

    // The pen writes over places, and a tap of it picks them.
    board.choose_preset(BrushPreset::pen());
    board.set_input_mode(InputMode::Draw);
    let strokes = board.doc().stroke_count();
    tap(&mut board, (300.0, 195.0));
    assert_eq!(board.picked_place(), Some(first));
    assert_eq!(board.doc().stroke_count(), strokes);
    drag(&mut board, (20.0, 250.0), (60.0, 250.0));
    assert_eq!(board.picked_place(), None);
    assert_eq!(board.doc().stroke_count(), strokes + 1);

    board.set_places_hidden(true);
    assert_eq!(board.place_at((300.0, 195.0)), None);
}

#[test]
fn the_picked_place_is_dragged_and_undone() {
    let mut board = inked();
    board.set_input_mode(InputMode::Lasso);
    let zone = board
        .put_zone_around(Frame::between((80.0, 80.0), (240.0, 180.0)))
        .expect("a zone");
    drag(&mut board, (240.0, 180.0), (300.0, 220.0));
    let frame = |board: &Board| board.doc().zone(zone).expect("stored").frame;
    assert_eq!(frame(&board), Frame::between((80.0, 80.0), (300.0, 220.0)));
    // By its border it goes whole.
    drag(&mut board, (180.0, 80.0), (190.0, 100.0));
    assert_eq!(frame(&board), Frame::between((90.0, 100.0), (310.0, 240.0)));
    board.undo();
    board.undo();
    assert_eq!(frame(&board), Frame::between((80.0, 80.0), (240.0, 180.0)));
    // A corner pulled over the opposite one never makes it vanish.
    drag(&mut board, (240.0, 180.0), (80.0, 80.0));
    let least = frame(&board);
    assert!(least.x1 - least.x0 >= crate::place::ZONE_MIN_SIDE);

    let id = point(&mut board, (300.0, 40.0));
    board.describe_place(id, named("Aquí"));
    drag(&mut board, (300.0, 30.0), (340.0, 60.0));
    assert_eq!(position(&board, id), (340.0, 70.0));
    assert_eq!(board.doc().point_name(id), Some("Aquí"));
    board.undo();
    assert_eq!(position(&board, id), (300.0, 40.0));

    // A drag taken away leaves it.
    board.pick_place(id);
    board.press_down(Pointer::Mouse, HeldTool::Own, at(300.0, 30.0));
    board.press_move(Pointer::Mouse, at(360.0, 90.0));
    assert!(board.picked_on_screen().is_none(), "no bar after the hand");
    board.press_abort();
    assert_eq!(position(&board, id), (300.0, 40.0));
    assert!(board.picked_on_screen().is_some());
}

#[test]
fn a_deleted_place_leaves_what_it_was() {
    let mut board = inked();
    let id = point(&mut board, (300.0, 200.0));
    board.describe_place(id, named("Cae"));
    let zone = board
        .put_zone_around(Frame::between((80.0, 80.0), (240.0, 180.0)))
        .expect("a zone");
    assert!(board.delete_place(id));
    assert!(board.delete_place(zone));
    assert_eq!(board.picked_place(), None);
    let trace = board.doc().trace(id).expect("what it was");
    assert_eq!(trace.name, "Cae");
    assert_eq!(trace.frame.bounds(), (300.0, 200.0, 300.0, 200.0));
    assert!(board.doc().trace(zone).is_some());
    board.undo();
    board.undo();
    assert_eq!(board.doc().point_name(id), Some("Cae"));
    assert!(board.doc().zone(zone).is_some());
    assert_eq!(board.doc().traces().count(), 0);
}

#[test]
fn places_go_with_what_they_are_on() {
    let mut board = inked();
    let text = written(&mut board, (120.0, 110.0), "dentro");
    let on_text = {
        let frame = board.doc().text(text).expect("the text").frame;
        (frame.x + 4.0, frame.y + 4.0)
    };
    let free = board.add_bookmark(
        crate::bookmark::WorldPoint::new(on_text.0, on_text.1),
        0.0,
        1,
    );
    let stuck = board.add_bookmark(crate::bookmark::WorldPoint::new(100.0, 100.0), 40.0, 1);
    let away = board.add_bookmark(crate::bookmark::WorldPoint::new(600.0, 600.0), 0.0, 1);
    board.select_all();
    let zone = board.zone_from_selection().expect("a zone");
    let before = board.doc().zone(zone).expect("stored").frame;
    board.select_all();
    let depth = board.undo_depth();
    board.nudge_selection(30.0, 10.0);
    let frame = board.doc().zone(zone).expect("stored").frame;
    assert!((frame.x0 - before.x0 - 30.0).abs() < 0.01);
    assert!((frame.y1 - before.y1 - 10.0).abs() < 0.01);
    assert_eq!(position(&board, free), (on_text.0 + 30.0, on_text.1 + 10.0));
    assert_eq!(position(&board, stuck), (130.0, 110.0));
    assert_eq!(position(&board, away), (600.0, 600.0));
    assert_eq!(board.undo_depth(), depth + 1);
    board.undo();
    assert_eq!(board.doc().zone(zone).expect("stored").frame, before);
    assert_eq!(position(&board, free), on_text);

    // Scaled from its bottom right corner, the point keeps its spot.
    board.select_all();
    let b = board.selection_screen_bounds().expect("selected");
    let held = board.selection().expect("selected").bounds;
    drag(&mut board, (b.2, b.3), (b.2 + 200.0, b.3 + 200.0));
    let now = board.selection().expect("selected").bounds;
    let scale = (now.3 - now.1) / (held.3 - held.1);
    let (x, y) = position(&board, stuck);
    let ink = board.doc().layers[0].strokes[0].display_points()[0];
    assert!(scale > 1.0);
    assert!((x - ink.x).abs() < 1.0 && (y - ink.y).abs() < 1.0);

    // With only a part of what it holds, a zone stays.
    let frame = board.doc().zone(zone).expect("stored").frame;
    tap(&mut board, (700.0, 700.0));
    board.select_tap(ink.x, ink.y);
    board.nudge_selection(5.0, 0.0);
    assert_eq!(board.doc().zone(zone).expect("stored").frame, frame);
}

#[test]
fn another_device_changes_what_is_held() {
    let mut board = inked();
    board.set_input_mode(InputMode::Lasso);
    let zone = board
        .put_zone_around(Frame::between((80.0, 80.0), (240.0, 180.0)))
        .expect("a zone");
    let mut other =
        Doc::from_snapshot(&board.doc().snapshot_bytes().expect("saves")).expect("reads");
    board.press_down(Pointer::Mouse, HeldTool::Own, at(240.0, 180.0));
    board.press_move(Pointer::Mouse, at(280.0, 200.0));
    let mut renamed = other.zone(zone).expect("there too").clone();
    renamed.name = "Desde el teléfono".to_owned();
    other.emit(DocOp::PutZone { zone: renamed });
    let updates = other
        .updates_since(&board.doc().version())
        .expect("updates");
    board.merge_updates(&updates).expect("merges");
    board.press_up(Pointer::Mouse, (280.0, 200.0));
    let stored = board.doc().zone(zone).expect("stored").clone();
    assert_eq!(stored.name, "Desde el teléfono");
    assert_eq!(stored.frame, Frame::between((80.0, 80.0), (280.0, 200.0)));

    // Deleted there while it is dragged here: nothing is left to hold.
    let mut other =
        Doc::from_snapshot(&board.doc().snapshot_bytes().expect("saves")).expect("reads");
    board.press_down(Pointer::Mouse, HeldTool::Own, at(280.0, 200.0));
    board.press_move(Pointer::Mouse, at(320.0, 260.0));
    other.emit(DocOp::DeleteZone { id: zone });
    let updates = other
        .updates_since(&board.doc().version())
        .expect("updates");
    board.merge_updates(&updates).expect("merges");
    board.press_move(Pointer::Mouse, at(330.0, 260.0));
    board.press_up(Pointer::Mouse, (330.0, 260.0));
    assert!(board.doc().zones().is_empty());
    assert_eq!(board.picked_place(), None);
}

#[test]
fn a_place_that_is_shown_gets_framed_even_after_it_is_gone() {
    let mut board = inked();
    board.last_surface_size = (400.0, 300.0);
    let zone = board
        .put_zone_around(Frame::between((1000.0, 1000.0), (3000.0, 1400.0)))
        .expect("a zone");
    let view = board.view_on_place(zone).expect("a view");
    assert!(view.scale < 0.2);
    board.delete_place(zone);
    assert_eq!(board.view_on_place(zone), Some(view));
    assert_eq!(board.view_on_place(BookmarkId::new_v4()), None);
    // Far away, a point is brought near enough to read its name.
    let id = point(&mut board, (50.0, 50.0));
    board.viewport.scale = 0.1;
    assert!(board.view_on_place(id).expect("a view").scale > super::FAR);
}

#[test]
fn hidden_places_paint_nothing_until_something_leads_to_them() {
    let mut board = inked();
    board.last_surface_size = (400.0, 300.0);
    let blank = painted(&board);
    let id = point(&mut board, (300.0, 200.0));
    board.describe_place(
        id,
        PlaceFace {
            name: "Cae".to_owned(),
            color: Some(PLACE_COLORS[1]),
            ..PlaceFace::default()
        },
    );
    assert_ne!(painted(&board), blank);
    board.set_places_hidden(true);
    assert_eq!(painted(&board), blank);
    board.arrive_at(id);
    assert!(!board.places_hidden());
    assert_ne!(painted(&board), blank);
}

#[test]
fn a_name_goes_where_there_is_no_ink() {
    let mut board = Board::default();
    board.set_input_mode(InputMode::Draw);
    board.last_surface_size = (400.0, 300.0);
    let id = board.add_bookmark(crate::bookmark::WorldPoint::new(200.0, 150.0), 0.0, 1);
    board.describe_place(id, named("Nombre"));
    painted(&board);
    let side = |board: &Board| board.places.sides.borrow().of[&id];
    assert_eq!(side(&board), super::paint::Side::Right);
    board.choose_preset(BrushPreset::pen());
    drag(&mut board, (225.0, 80.0), (225.0, 200.0));
    painted(&board);
    assert_eq!(side(&board), super::paint::Side::Left);
}

#[test]
fn nothing_changes_on_a_canvas_that_is_only_read() {
    let mut board = inked();
    let zone = board
        .put_zone_around(Frame::between((80.0, 80.0), (240.0, 180.0)))
        .expect("a zone");
    board.set_read_only(true);
    board.describe_place(zone, named("No"));
    assert!(!board.delete_place(zone));
    board.pick_place(zone);
    assert!(!board.holds_place((240.0, 180.0)));
    assert_eq!(board.doc().zone(zone).expect("stored").name, "");
}
