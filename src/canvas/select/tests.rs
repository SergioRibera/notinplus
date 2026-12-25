use notin_beautify::{Pt, ShapeGeom};

use super::{Item, StrokeId};
use crate::brush::{BrushPreset, InkPoint, ShapeMode};
use crate::canvas::{Board, HeldTool, InputMode, Pointer};
use crate::doc::Doc;

fn at((x, y): (f32, f32)) -> InkPoint {
    InkPoint::new(x, y, 128, 0, 8_000)
}

fn drag(board: &mut Board, from: (f32, f32), to: (f32, f32)) {
    board.press_down(Pointer::Mouse, HeldTool::Own, at(from));
    for step in 1_u8..=6 {
        let t = f32::from(step) / 6.0;
        board.press_move(
            Pointer::Mouse,
            at((
                (to.0 - from.0).mul_add(t, from.0),
                (to.1 - from.1).mul_add(t, from.1),
            )),
        );
    }
    board.press_up(Pointer::Mouse, to);
}

fn tap(board: &mut Board, p: (f32, f32)) {
    board.press_down(Pointer::Mouse, HeldTool::Own, at(p));
    board.press_up(Pointer::Mouse, p);
}

/// Three strokes, bottom to top, and the select tool in hand.
fn inked() -> (Board, Vec<StrokeId>) {
    let mut board = Board::default();
    drag(&mut board, (40.0, 40.0), (140.0, 40.0));
    drag(&mut board, (40.0, 100.0), (140.0, 100.0));
    drag(&mut board, (400.0, 400.0), (460.0, 460.0));
    let ids = board.doc().strokes().map(|s| s.id).collect();
    board.set_input_mode(InputMode::Lasso);
    (board, ids)
}

fn boxed(board: &mut Board, from: (f32, f32), to: (f32, f32)) -> StrokeId {
    board.choose_preset(BrushPreset::shape(ShapeMode::Rect));
    drag(board, from, to);
    let id = board.doc().strokes().last().expect("a figure").id;
    board.set_input_mode(InputMode::Lasso);
    id
}

fn selected(board: &Board) -> Vec<StrokeId> {
    board
        .selection()
        .map(|s| s.strokes.clone())
        .unwrap_or_default()
}

#[test]
fn a_tap_takes_one_and_blank_paper_lets_go() {
    let (mut board, ids) = inked();
    tap(&mut board, (90.0, 43.0));
    assert_eq!(selected(&board), [ids[0]]);
    tap(&mut board, (90.0, 97.0));
    assert_eq!(selected(&board), [ids[1]]);
    tap(&mut board, (700.0, 90.0));
    assert!(board.selection().is_none());
}

#[test]
fn shift_adds_and_removes() {
    let (mut board, ids) = inked();
    tap(&mut board, (90.0, 40.0));
    board.set_select_adds(true);
    tap(&mut board, (90.0, 100.0));
    assert_eq!(selected(&board), ids[..2]);
    tap(&mut board, (700.0, 90.0));
    assert_eq!(selected(&board).len(), 2, "a miss keeps them");
    tap(&mut board, (90.0, 40.0));
    assert_eq!(selected(&board), [ids[1]]);
    // A loop adds too.
    board.press_down(Pointer::Mouse, HeldTool::Own, at((380.0, 380.0)));
    for p in [(480.0, 380.0), (480.0, 480.0), (380.0, 480.0)] {
        board.press_move(Pointer::Mouse, at(p));
    }
    board.press_up(Pointer::Mouse, (380.0, 380.0));
    assert_eq!(selected(&board).len(), 2);
}

#[test]
fn a_corner_scales_in_place_and_undoes_in_one_step() {
    let (mut board, ids) = inked();
    let before = board.doc().clone();
    board.set_select_adds(true);
    tap(&mut board, (90.0, 40.0));
    tap(&mut board, (90.0, 100.0));
    board.set_select_adds(false);
    let depth = board.undo_depth();
    let (x0, y0, x1, y1) = board.selection_screen_bounds().expect("a box");
    drag(
        &mut board,
        (x1, y1),
        (2.0f32.mul_add(x1 - x0, x0), 2.0f32.mul_add(y1 - y0, y0)),
    );
    let first = board.stroke(ids[0]).expect("still there").clone();
    let width = first.points.last().expect("points").x - first.points[0].x;
    assert!((width - 200.0).abs() < 40.0, "{width}");
    let brush = board.doc().preset(first.brush).expect("its brush");
    assert!(brush.size_scale > 1.6, "ink grows with it");
    let order: Vec<StrokeId> = board.doc().strokes().map(|s| s.id).collect();
    assert_eq!(order, ids, "what is on top stays on top");
    assert_eq!(board.undo_depth(), depth + 1);
    assert_eq!(selected(&board).len(), 2);

    assert!(board.undo());
    assert_eq!(board.doc().layers, before.layers);
    assert!(board.redo());
    assert_eq!(board.stroke(ids[0]), Some(&first));
}

#[test]
fn the_handle_below_turns() {
    let (mut board, ids) = inked();
    tap(&mut board, (90.0, 40.0));
    let (x0, _, x1, y1) = board.selection_screen_bounds().expect("a box");
    let handle = (f32::midpoint(x0, x1), y1 + super::TURN_STEM);
    // A quarter turn clockwise: the handle goes from below to the left.
    board.press_down(Pointer::Mouse, HeldTool::Own, at(handle));
    board.press_move(Pointer::Mouse, at((60.0, 70.0)));
    board.press_move(Pointer::Mouse, at((30.0, 40.0)));
    board.press_up(Pointer::Mouse, (30.0, 40.0));
    let points = &board.stroke(ids[0]).expect("still there").points;
    let (a, b) = (points[0], points[points.len() - 1]);
    assert!((a.x - b.x).abs() < 0.5, "it stands up: {a:?} {b:?}");
    assert!((b.y - a.y - 100.0).abs() < 1.0);
}

#[test]
fn a_figure_is_taken_from_inside_with_the_text_in_it() {
    let mut board = Board::default();
    let figure = boxed(&mut board, (100.0, 100.0), (400.0, 260.0));
    tap(&mut board, (150.0, 140.0));
    assert_eq!(selected(&board), [figure]);

    // The second tap writes in its middle.
    tap(&mut board, (150.0, 140.0));
    let text = board.text_session().expect("writing").clone();
    let (cx, _) = text.frame.center(20.0);
    assert!((cx - 250.0).abs() < 1.0);
    assert!(board.drafts_in_figure());
    board.set_text_height(text.id, 60.0);
    let (_, cy) = board.text_session().expect("writing").frame.center(60.0);
    assert!((cy - 180.0).abs() < 1.0, "it grows both ways");
    board.set_session_markdown("<div align=\"center\">\n\nCaldera\n\n</div>");
    tap(&mut board, (700.0, 500.0));
    assert!(board.text_session().is_none());

    tap(&mut board, (105.0, 180.0));
    let selection = board.selection().expect("the figure");
    assert_eq!((selection.strokes.len(), selection.texts.len()), (1, 1));
    // A tap on the words takes only them, and a second one edits them.
    std::thread::sleep(super::DOUBLE_TAP);
    tap(&mut board, (250.0, 180.0));
    assert_eq!(selected(&board), []);
    tap(&mut board, (250.0, 180.0));
    assert_eq!(board.text_session().map(|t| t.id), Some(text.id));
}

#[test]
fn a_blank_text_in_a_figure_leaves_nothing() {
    let mut board = Board::default();
    boxed(&mut board, (100.0, 100.0), (400.0, 260.0));
    tap(&mut board, (150.0, 140.0));
    tap(&mut board, (150.0, 140.0));
    board.set_session_markdown("<div align=\"center\">\n\n\n\n</div>");
    tap(&mut board, (700.0, 500.0));
    assert!(board.doc().layers.iter().all(|l| l.texts.is_empty()));
}

#[test]
fn arrows_nudge_and_a_run_of_them_undoes_together() {
    let (mut board, ids) = inked();
    tap(&mut board, (90.0, 40.0));
    let depth = board.undo_depth();
    for _ in 0..5 {
        board.nudge_selection(2.0, 0.0);
    }
    assert_eq!(board.undo_depth(), depth + 1);
    let x = |board: &Board| board.stroke(ids[0]).expect("there").points[0].x;
    assert!((x(&board) - 50.0).abs() < 0.01);
    assert!(board.undo());
    assert!((x(&board) - 40.0).abs() < 0.01);
}

/// Another replica of the document, and what it changed.
fn from_elsewhere(board: &Board, change: impl FnOnce(&mut Board)) -> Vec<u8> {
    let bytes = board.doc().snapshot_bytes().expect("a snapshot");
    let mut other = Board::default();
    other.replace_doc(Doc::from_snapshot(&bytes).expect("it loads"));
    let since = other.doc().version();
    change(&mut other);
    other.doc().updates_since(&since).expect("updates")
}

#[test]
fn a_change_from_elsewhere_mid_drag_never_leaves_ghosts() {
    let (mut board, ids) = inked();
    board.select_all();
    assert_eq!(selected(&board).len(), 3);
    let updates = from_elsewhere(&board, |other| {
        other.set_input_mode(InputMode::Lasso);
        tap(other, (90.0, 40.0));
        other.selection_delete();
    });
    board.press_down(Pointer::Mouse, HeldTool::Own, at((200.0, 200.0)));
    board.press_move(Pointer::Mouse, at((220.0, 200.0)));
    board.merge_updates(&updates).expect("merges");
    board.press_move(Pointer::Mouse, at((230.0, 200.0)));
    board.press_up(Pointer::Mouse, (230.0, 200.0));
    assert_eq!(selected(&board), ids[1..]);
    assert_eq!(board.doc().stroke_count(), 2);
    let x = board.stroke(ids[1]).expect("there").points[0].x;
    assert!((x - 70.0).abs() < 0.01, "the rest moved: {x}");
}

#[test]
fn undo_hide_and_replace_let_go_of_what_is_gone() {
    let (mut board, ids) = inked();
    tap(&mut board, (430.0, 430.0));
    assert_eq!(selected(&board), [ids[2]]);
    assert!(board.undo());
    assert!(board.selection().is_none(), "its stroke was undone");

    tap(&mut board, (90.0, 40.0));
    let layer = board.active_layer_id();
    board.set_layer_visible(layer, false);
    assert!(board.selection().is_none());
    board.set_layer_visible(layer, true);

    tap(&mut board, (90.0, 40.0));
    board.press_down(Pointer::Mouse, HeldTool::Own, at((90.0, 40.0)));
    board.press_move(Pointer::Mouse, at((190.0, 40.0)));
    board.replace_doc(Doc::default());
    board.press_up(Pointer::Mouse, (190.0, 40.0));
    assert!(board.selection().is_none());
    assert_eq!(board.doc().stroke_count(), 0);
}

#[test]
fn a_canvas_to_look_at_selects_but_never_changes() {
    let (mut board, ids) = inked();
    let before = board.doc().clone();
    board.set_read_only(true);
    board.set_input_mode(InputMode::Lasso);
    tap(&mut board, (90.0, 40.0));
    assert_eq!(selected(&board), [ids[0]]);
    drag(&mut board, (90.0, 40.0), (190.0, 90.0));
    board.nudge_selection(4.0, 0.0);
    board.selection_duplicate();
    board.selection_delete();
    assert_eq!(board.doc().layers, before.layers);
    assert_eq!(board.doc().brushes, before.brushes);
}

#[test]
fn a_resized_stroke_reaches_another_device() {
    let (mut board, ids) = inked();
    let mut other = Board::default();
    let bytes = board.doc().snapshot_bytes().expect("a snapshot");
    other.replace_doc(Doc::from_snapshot(&bytes).expect("it loads"));
    let since = board.doc().version();
    tap(&mut board, (430.0, 430.0));
    let (_, _, x1, y1) = board.selection_screen_bounds().expect("a box");
    drag(&mut board, (x1, y1), (x1 + 80.0, y1 + 80.0));
    let updates = board.doc().updates_since(&since).expect("updates");
    other.merge_updates(&updates).expect("merges");
    assert_eq!(other.doc().layers, board.doc().layers);
    assert_eq!(other.doc().brushes, board.doc().brushes);
    assert_eq!(other.stroke(ids[2]), board.stroke(ids[2]));
}

#[test]
fn what_is_drawn_beats_the_figure_around_it() {
    let mut board = Board::default();
    let big = boxed(&mut board, (50.0, 50.0), (500.0, 400.0));
    let small = boxed(&mut board, (100.0, 100.0), (200.0, 200.0));
    assert_eq!(board.item_at(150.0, 150.0), Some(Item::Stroke(small)));
    assert_eq!(board.item_at(400.0, 300.0), Some(Item::Stroke(big)));
    assert_eq!(board.item_at(700.0, 300.0), None);
    let geom = &board
        .stroke(small)
        .and_then(|s| s.shape.as_ref())
        .expect("a figure")
        .geom;
    assert!(matches!(geom, ShapeGeom::Polygon { points } if points[0] != Pt::new(0.0, 0.0)));
}
