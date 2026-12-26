//! Every highlight stays as its own tip drew it.

use std::collections::HashMap;

use super::{Board, InputMode};
use crate::brush::{
    BrushConfig, BrushKind, BrushPreset, EraserMode, HighlighterTip, InkPoint, Stroke,
};
use crate::doc::Doc;
use crate::doc_op::DocOp;
use crate::ids::StrokeId;

const ROUND: HighlighterTip = HighlighterTip::Round;
const BEVEL: HighlighterTip = HighlighterTip::Bevel { angle_deg: 30.0 };
/// What a round highlight is drawn in here; the others are slanted.
const YELLOW: [u8; 4] = [250, 220, 60, 255];
const GREEN: [u8; 4] = [120, 220, 120, 255];

fn at((x, y): (f32, f32)) -> InkPoint {
    InkPoint::new(x, y, 128, 0, 8_000)
}

fn take_tip(board: &mut Board, tip: HighlighterTip) {
    board.set_brush_config(
        BrushKind::Highlighter,
        BrushConfig::Highlighter {
            tip,
            straight: false,
        },
    );
}

fn draw(board: &mut Board, tip: HighlighterTip, y: f32) -> StrokeId {
    board.choose_preset(BrushPreset::highlighter());
    take_tip(board, tip);
    board.set_current_color(if tip == ROUND { YELLOW } else { GREEN });
    board.begin(at((20.0, y)));
    for step in 1..=10_u8 {
        let x = f32::from(step).mul_add(20.0, 20.0);
        board.extend(at((x, (x / 30.0).sin().mul_add(12.0, y))));
    }
    board.end();
    board.doc().strokes().last().expect("a highlight").id
}

/// Two of each tip.
fn mixed() -> Board {
    let mut board = Board::default();
    for (tip, y) in [
        (ROUND, 40.0),
        (BEVEL, 100.0),
        (ROUND, 160.0),
        (BEVEL, 220.0),
    ] {
        draw(&mut board, tip, y);
    }
    board
}

/// Every one of the `count` highlights has, and is painted with, the tip its
/// colour says.
#[track_caller]
fn assert_own_tips(board: &Board, count: usize) {
    assert_eq!(board.doc().stroke_count(), count);
    for stroke in board.doc().strokes() {
        let tip = if stroke.color == YELLOW { ROUND } else { BEVEL };
        assert_eq!(board.doc().tip(stroke.id), Some(tip));
        let preset = board.doc().preset(stroke.brush).expect("a brush");
        let path = board.brush_registry.stroke_path(preset, stroke, Some(tip));
        assert!(board.cached_paths[&stroke.id] == path, "painted with it");
    }
}

/// `doc` as another device with other brushes opens it.
fn elsewhere(doc: &Doc) -> Board {
    let mut other = Board::default();
    take_tip(&mut other, HighlighterTip::Bevel { angle_deg: -60.0 });
    other.replace_doc(Doc::from_snapshot(&doc.snapshot_bytes().expect("save")).expect("open"));
    other
}

fn erase_across(board: &mut Board, x: f32) {
    board.set_brush_config(
        BrushKind::Eraser,
        BrushConfig::Eraser {
            mode: EraserMode::Point,
        },
    );
    board.choose_preset(BrushPreset::eraser());
    board.begin(at((x, 0.0)));
    for step in 1..=30_u8 {
        board.extend(at((x, f32::from(step) * 10.0)));
    }
    board.end();
}

#[test]
fn both_tips_live_in_one_document_on_every_device() {
    let mut here = mixed();
    assert_own_tips(&here, 4);
    let mut there = elsewhere(here.doc());
    assert_own_tips(&there, 4);

    // Another tip in hand, and highlights that arrive meanwhile.
    let since = there.doc().version();
    take_tip(&mut here, HighlighterTip::Bevel { angle_deg: 80.0 });
    draw(&mut here, ROUND, 280.0);
    there
        .merge_updates(&here.doc().updates_since(&since).expect("updates"))
        .expect("merge");
    assert_own_tips(&here, 5);
    assert_own_tips(&there, 5);
}

#[test]
fn a_tip_undoes_and_redoes_with_its_stroke() {
    let mut board = mixed();
    let depth = board.undo_depth();
    draw(&mut board, BEVEL, 280.0);
    assert_eq!(board.undo_depth(), depth + 1);
    take_tip(&mut board, ROUND);
    assert!(board.undo());
    assert_own_tips(&board, 4);
    assert!(board.redo());
    assert_own_tips(&board, 5);

    board.clear();
    assert_eq!(board.doc().stroke_count(), 0);
    assert!(board.undo());
    assert_own_tips(&board, 5);
}

#[test]
fn what_is_left_of_an_erased_highlight_has_its_tip() {
    let mut board = mixed();
    erase_across(&mut board, 120.0);
    assert_own_tips(&board, 8);
    assert_own_tips(&elsewhere(board.doc()), 8);
    assert!(board.undo());
    assert_own_tips(&board, 4);
    assert!(board.redo());
    assert_own_tips(&board, 8);
}

#[test]
fn a_selection_takes_its_tips_along() {
    let mut board = mixed();
    take_tip(&mut board, HighlighterTip::Bevel { angle_deg: 80.0 });
    board.set_input_mode(InputMode::Lasso);
    board.select_all();
    board.nudge_selection(10.0, 5.0);
    assert_own_tips(&board, 4);
    let clip = board.copy_selection().expect("copied");
    board.selection_duplicate();
    assert_own_tips(&board, 8);
    assert!(board.undo());
    let layer = board.add_layer();
    board.select_all();
    board.selection_to_layer(layer);
    assert_own_tips(&board, 4);
    assert_own_tips(&elsewhere(board.doc()), 4);

    let mut other = Board::default();
    take_tip(&mut other, HighlighterTip::Bevel { angle_deg: -60.0 });
    assert!(other.paste_clip(&clip, (300.0, 300.0), &HashMap::new()));
    assert_own_tips(&other, 4);
    assert!(other.undo());
    assert!(other.redo());
    assert_own_tips(&other, 4);
}

/// Highlights that do not say their tip follow the brushes, and so do
/// their copies and pieces.
#[test]
fn a_highlight_without_a_tip_is_never_given_one() {
    let mut board = mixed();
    let ids: Vec<StrokeId> = board.doc().strokes().map(|s| s.id).collect();
    for id in ids {
        board.apply_op_untracked(DocOp::SetStrokeTip { id, tip: None });
    }
    let doc = board.doc().clone();
    let mut board = elsewhere(&doc);
    board.set_input_mode(InputMode::Lasso);
    board.select_all();
    board.selection_duplicate();
    erase_across(&mut board, 120.0);
    assert!(board.doc().stroke_count() > 8);
    let same = |board: &Board, stroke: &Stroke, tip| {
        let preset = board.doc().preset(stroke.brush).expect("a brush");
        board.cached_paths[&stroke.id] == board.brush_registry.stroke_path(preset, stroke, tip)
    };
    let theirs = Some(HighlighterTip::Bevel { angle_deg: -60.0 });
    for stroke in board.doc().strokes() {
        assert_eq!(board.doc().tip(stroke.id), None);
        assert!(same(&board, stroke, theirs));
    }
}

#[test]
fn other_ink_has_no_tip() {
    let mut board = Board::default();
    for preset in [BrushPreset::pen(), BrushPreset::marker()] {
        board.choose_preset(preset);
        board.begin(at((20.0, 20.0)));
        board.extend(at((120.0, 60.0)));
        board.end();
    }
    assert_eq!(board.doc().stroke_count(), 2);
    assert!(
        board
            .doc()
            .strokes()
            .all(|s| board.doc().tip(s.id).is_none())
    );
}
