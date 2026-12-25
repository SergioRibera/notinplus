//! What floats over a canvas stays inside it, wherever the sheet goes.

use super::places::{furnish, stored};
use super::*;
use crate::canvas::Viewport;

const AROUND_IT: f32 = 90.0;

/// A canvas in the middle of a window.
fn inset(size: (f32, f32)) -> (TestingRunner, Arc<Mutex<Board>>) {
    AROUND.set(AROUND_IT);
    let (runner, board, _) = stored(size);
    AROUND.set(0.0);
    (runner, board)
}

/// How many pixels outside the canvas are not what was there.
fn painted_outside(runner: &mut TestingRunner, (width, height): (f32, f32)) -> usize {
    let png = runner.render();
    let image = image::load_from_memory(png.as_bytes())
        .expect("a picture")
        .into_rgb8();
    let inside = |at: u32, length: f32| {
        #[expect(clippy::cast_precision_loss, reason = "a pixel of a window")]
        let at = at as f32;
        at >= AROUND_IT - 1.0 && at <= length - AROUND_IT
    };
    image
        .enumerate_pixels()
        .filter(|(x, y, pixel)| {
            !(inside(*x, width) && inside(*y, height)) && pixel.0 != [255, 0, 255]
        })
        .count()
}

fn look(runner: &mut TestingRunner, board: &Arc<Mutex<Board>>, by: (f32, f32)) {
    lock(board).set_viewport(Viewport {
        tx: by.0,
        ty: by.1,
        scale: 1.0,
    });
    settle(runner);
}

/// Take the sheet past every edge and corner of the canvas and check that
/// `named`, of the bar over what is held, can still be pressed.
fn stays_inside(
    runner: &mut TestingRunner,
    board: &Arc<Mutex<Board>>,
    size: (f32, f32),
    (named, shot): (&str, &str),
) {
    let far = (size.0 - 60.0, size.1 - 60.0);
    for (x, y) in [
        (0.0, 0.0),
        (0.0, -240.0),
        (0.0, -330.0),
        (0.0, -900.0),
        (0.0, far.1 - 320.0),
        (0.0, far.1),
        (-260.0, 0.0),
        (-900.0, 0.0),
        (far.0 - 240.0, 0.0),
        (far.0, 0.0),
        (-200.0, -300.0),
        (far.0 - 240.0, far.1 - 320.0),
    ] {
        look(runner, board, (x, y));
        let at = button(runner, named).unwrap_or_else(|| panic!("no {named} at {x},{y}"));
        assert!(
            at.0 > f64::from(AROUND_IT) && at.0 < f64::from(size.0 - AROUND_IT),
            "{named} at {at:?} with the sheet at {x},{y}"
        );
        assert!(
            at.1 > f64::from(AROUND_IT) && at.1 < f64::from(size.1 - AROUND_IT),
            "{named} at {at:?} with the sheet at {x},{y}"
        );
        let outside = painted_outside(runner, size);
        runner.render_to_file(out(&format!("edges-{shot}-{}-{x}-{y}", size.0)));
        assert_eq!(
            outside, 0,
            "{shot} painted outside with the sheet at {x},{y}"
        );
    }
}

#[test]
fn the_selection_and_its_bar_stay_on_the_canvas() {
    for size in [DESKTOP, TABLET, (700.0, 844.0)] {
        let (mut runner, board) = inset(size);
        let around = f64::from(AROUND_IT);
        drag(
            &mut runner,
            (around + 140.0, around + 240.0),
            (around + 260.0, around + 320.0),
        );
        letter(&mut runner, "v", Modifiers::default());
        lock(&board).select_all();
        settle(&mut runner);
        stays_inside(&mut runner, &board, size, ("Duplicate", "selection"));
    }
}

#[test]
fn the_bars_of_points_and_zones_stay_on_the_canvas() {
    for size in [DESKTOP, TABLET, (700.0, 844.0)] {
        let (mut runner, board) = inset(size);
        furnish(&board);
        let (zone, point) = {
            let board = lock(&board);
            (board.doc().zones()[0].id, board.doc().bookmarks[0].id)
        };
        for (id, shot) in [(zone, "zone"), (point, "point")] {
            lock(&board).pick_place(id);
            settle(&mut runner);
            stays_inside(&mut runner, &board, size, ("Note", shot));
        }
    }
}
