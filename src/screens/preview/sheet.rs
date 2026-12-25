//! The canvas as a person uses it: drawing, selecting and what floats
//! over the sheet.

use std::cell::Cell;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use freya::prelude::*;
use freya_testing::prelude::*;

use super::{demo, out, sandbox, shell_with};
use crate::app::{CanvasMount, CanvasPane};
use crate::brush::{BrushPreset, InkPoint};
use crate::canvas::{Board, HeldTool, Pointer, lock};
use crate::library::ScratchId;

const DESKTOP: (f32, f32) = (1440.0, 860.0);

thread_local! {
    static MOUNT: Cell<Option<CanvasMount>> = const { Cell::new(None) };
    static OPEN: Cell<Option<State<bool>>> = const { Cell::new(None) };
}

/// A canvas filling the window under the app's toasts, until [`close`].
fn pane() -> Element {
    let open = use_state(|| true);
    let mount = use_hook(|| {
        let mount = CanvasMount::Ephemeral(ScratchId::fresh());
        MOUNT.set(Some(mount));
        OPEN.set(Some(open));
        mount
    });
    rect()
        .expanded()
        .maybe_child(open.read().then(|| CanvasPane { mount }))
        .child(notin_ui_kit::ToastHost::new(0.0))
        .into_element()
}

fn settle(runner: &mut TestingRunner) {
    runner.poll_n(Duration::from_millis(20), 10);
    runner.sync_and_update();
}

fn runner(size: (f32, f32)) -> (TestingRunner, Arc<Mutex<Board>>) {
    sandbox();
    let app = shell_with(demo, pane, size, notin_ui_kit::Gutters::default());
    let (mut runner, ()) = TestingRunner::new(app, size.into(), |_| (), 1.0);
    settle(&mut runner);
    let mount = MOUNT.get().expect("mounted");
    let board = crate::active_boards::get(mount).expect("its board");
    {
        // Whatever tool another test left as the last one used.
        let mut board = lock(&board);
        board.set_tool_colors([]);
        board.choose_preset(BrushPreset::pen());
        board.set_current_color(BrushPreset::pen().color);
    }
    settle(&mut runner);
    (runner, board)
}

/// Close the canvas, as closing its tab does.
fn close(runner: &mut TestingRunner) {
    runner.run_in(|| {
        let mut open = OPEN.get().expect("mounted");
        open.set(false);
    });
    settle(runner);
    assert!(crate::active_boards::get(MOUNT.get().expect("mounted")).is_none());
}

fn drag(runner: &mut TestingRunner, from: (f64, f64), to: (f64, f64)) {
    runner.press_cursor(from);
    for step in 1..=8 {
        let t = f64::from(step) / 8.0;
        runner.move_cursor((
            (to.0 - from.0).mul_add(t, from.0),
            (to.1 - from.1).mul_add(t, from.1),
        ));
    }
    runner.release_cursor(to);
    settle(runner);
}

fn label(runner: &TestingRunner, text: &str) -> Option<(f64, f64)> {
    runner
        .find(|node, element| {
            Label::try_downcast(element)
                .filter(|l| l.text.contains(text))
                .map(|_| node.layout().area)
        })
        .map(|area| (f64::from(area.center().x), f64::from(area.center().y)))
}

fn strokes(board: &Arc<Mutex<Board>>) -> usize {
    lock(board).doc().stroke_count()
}

#[test]
fn the_mouse_draws_and_the_wheel_leaves_the_ink_alone() {
    let (mut runner, board) = runner(DESKTOP);
    drag(&mut runner, (300.0, 300.0), (500.0, 360.0));
    assert_eq!(strokes(&board), 1);
    // Mid-stroke the sheet does not move under the ink.
    runner.press_cursor((300.0, 500.0));
    runner.move_cursor((340.0, 510.0));
    runner.scroll((340.0, 510.0), (0.0, 120.0));
    runner.move_cursor((380.0, 520.0));
    runner.release_cursor((380.0, 520.0));
    settle(&mut runner);
    assert_eq!(strokes(&board), 2);
    // Over the toolbar the mouse presses buttons, not the sheet.
    runner.click_cursor((720.0, 820.0));
    settle(&mut runner);
    assert_eq!(strokes(&board), 2);
}

#[test]
fn a_hidden_layer_warns_and_offers_to_show_it() {
    let (mut runner, board) = runner(DESKTOP);
    let layer = lock(&board).active_layer_id();
    lock(&board).set_layer_visible(layer, false);
    drag(&mut runner, (300.0, 300.0), (500.0, 360.0));
    drag(&mut runner, (300.0, 400.0), (500.0, 460.0));
    assert_eq!(strokes(&board), 0);
    assert!(label(&runner, "is hidden").is_some());
    runner.render_to_file(out("canvas-layer-hidden"));
    let show = label(&runner, "Show").expect("the way out");
    runner.click_cursor(show);
    settle(&mut runner);
    drag(&mut runner, (300.0, 300.0), (500.0, 360.0));
    assert_eq!(strokes(&board), 1);
}

#[test]
fn the_layer_warning_outlives_its_canvas() {
    let (mut runner, board) = runner(DESKTOP);
    let layer = lock(&board).active_layer_id();
    lock(&board).set_layer_locked(layer, true);
    drag(&mut runner, (300.0, 300.0), (500.0, 360.0));
    drop(board);
    close(&mut runner);
    let unlock = label(&runner, "Unlock").expect("still showing");
    runner.click_cursor(unlock);
    settle(&mut runner);
}

#[test]
fn closing_the_canvas_in_the_middle_of_a_stroke() {
    let (mut runner, board) = runner(DESKTOP);
    runner.press_cursor((300.0, 300.0));
    runner.move_cursor((360.0, 320.0));
    lock(&board).press_down(
        Pointer::Pen,
        HeldTool::Select,
        InkPoint::new(500.0, 400.0, 128, 0, 0),
    );
    close(&mut runner);
    runner.move_cursor((400.0, 340.0));
    runner.release_cursor((400.0, 340.0));
    settle(&mut runner);
    assert_eq!(strokes(&board), 0);
}

#[test]
fn holding_a_finger_marks_the_place_and_holding_the_mouse_does_not() {
    let (mut runner, board) = runner(DESKTOP);
    runner.press_cursor((300.0, 300.0));
    std::thread::sleep(Duration::from_millis(600));
    settle(&mut runner);
    runner.release_cursor((300.0, 300.0));
    settle(&mut runner);
    assert_eq!(lock(&board).doc().bookmarks.len(), 0);
    runner.press_touch((300.0, 400.0));
    std::thread::sleep(Duration::from_millis(600));
    settle(&mut runner);
    runner.release_touch((300.0, 400.0));
    settle(&mut runner);
    assert_eq!(lock(&board).doc().bookmarks.len(), 1);
}
