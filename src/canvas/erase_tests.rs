//! Ink goes where the eraser passes, and stays everywhere else.

use freya_engine::prelude::{SkColor, raster_n32_premul};

use super::{Board, SurfaceBounds};
use crate::brush::{BrushConfig, BrushKind, BrushPreset, EraserMode, HighlighterTip, InkPoint};

const SIZE: (i32, i32) = (640, 200);
const Y: f32 = 100.0;

fn at(x: f32, y: f32) -> InkPoint {
    InkPoint::new(x, y, 128, 0, 8_000)
}

/// Where the board shows ink.
fn ink(board: &Board) -> Vec<bool> {
    let mut surface = raster_n32_premul(SIZE).expect("a surface");
    surface.canvas().clear(SkColor::WHITE);
    let bounds = SurfaceBounds {
        min_x: 0.0,
        min_y: 0.0,
        max_x: 640.0,
        max_y: 200.0,
    };
    board.paint_layers(surface.canvas(), bounds, 0..1, None);
    let image = surface.image_snapshot();
    let pixels = image.peek_pixels().expect("pixels in memory");
    (0..SIZE.1)
        .flat_map(|y| (0..SIZE.0).map(move |x| (x, y)))
        .map(|spot| pixels.get_color(spot) != SkColor::WHITE)
        .collect()
}

/// A level highlight across several cells of the index.
fn highlighted(tip: HighlighterTip, straight: bool) -> Board {
    let mut board = Board::default();
    board.choose_preset(BrushPreset::highlighter());
    board.set_brush_config(
        BrushKind::Highlighter,
        BrushConfig::Highlighter { tip, straight },
    );
    board.begin(at(20.0, Y));
    for step in 1..=60_u8 {
        board.extend(at(f32::from(step).mul_add(10.0, 20.0), Y));
    }
    board.end();
    board
}

fn hold_eraser(board: &mut Board, mode: EraserMode) {
    board.choose_preset(BrushPreset::eraser());
    board.set_brush_config(BrushKind::Eraser, BrushConfig::Eraser { mode });
}

fn highlights() -> impl Iterator<Item = (HighlighterTip, bool)> {
    [
        HighlighterTip::Round,
        HighlighterTip::Bevel { angle_deg: 60.0 },
    ]
    .into_iter()
    .flat_map(|tip| [(tip, true), (tip, false)])
}

#[test]
fn a_highlight_goes_where_the_eraser_touches_it() {
    let radius = 0.5 * BrushPreset::eraser().width(at(0.0, 0.0).pressure_f32(), 0.0);
    for (tip, straight) in highlights() {
        // Its middle, then its edge, where the line itself is not reached.
        for dy in [0.0, 13.0] {
            let case = format!("{tip:?}, straight {straight}, {dy} off");
            let mut board = highlighted(tip, straight);
            let whole = ink(&board);
            hold_eraser(&mut board, EraserMode::Point);
            board.begin(at(320.0, Y + dy));
            let shown = ink(&board);
            board.end();
            let left = ink(&board);
            assert_eq!(board.doc().stroke_count(), 2, "{case}");
            assert!(shown == left, "{case}: what was seen is what stays");
            for (i, (had, has)) in whole.iter().zip(&left).enumerate() {
                let i = u16::try_from(i % 640).ok().zip(u16::try_from(i / 640).ok());
                let (x, y) = i.expect("a small picture");
                let (x, y) = (f32::from(x) + 0.5, f32::from(y) + 0.5);
                if (x - 320.0).hypot(y - Y - dy) < radius - 1.0 {
                    assert!(!has, "{case}: ink under the eraser at {x} {y}");
                }
                if (x - 320.0).abs() > radius + 9.0 {
                    assert_eq!(had, has, "{case}: at {x} {y}");
                }
            }
            assert!(board.undo());
            assert!(ink(&board) == whole, "{case}: back in one step");
        }
    }
}

#[test]
fn whole_and_boxed_erasing_reach_the_edge_of_a_highlight() {
    for (tip, straight) in highlights() {
        let mut board = highlighted(tip, straight);
        hold_eraser(&mut board, EraserMode::Stroke);
        board.begin(at(320.0, Y + 13.0));
        board.end();
        assert_eq!(board.doc().stroke_count(), 0, "{tip:?} {straight}");
        assert!(board.undo());
        hold_eraser(&mut board, EraserMode::SelectionRect);
        for (y, left) in [(Y + 10.0, 1), (Y + 4.0, 0)] {
            board.begin(at(315.0, y));
            board.extend(at(325.0, Y + 30.0));
            board.end();
            assert_eq!(board.doc().stroke_count(), left, "{tip:?} {straight}");
        }
    }
}
