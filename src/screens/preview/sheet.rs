//! The canvas as a person uses it: drawing, selecting and what floats
//! over the sheet.

use std::cell::Cell;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use freya::prelude::*;
use freya_testing::prelude::*;
use notin_i18n::tr;

use super::{demo, out, sandbox, shell_with};
use crate::app::{CanvasMount, CanvasPane};
use crate::brush::{BrushPreset, InkPoint};
use crate::canvas::{Board, HeldTool, Pointer, lock};
use crate::library::{ItemId, ScratchId};

mod edges;
mod find;
mod links;
mod menus;
mod modes;
mod places;

const DESKTOP: (f32, f32) = (1440.0, 860.0);
const TABLET: (f32, f32) = (820.0, 1180.0);
const PHONE: (f32, f32) = (390.0, 844.0);

/// What is around a canvas that does not fill the window.
const OUTSIDE: Color = Color::from_rgb(255, 0, 255);

thread_local! {
    static MOUNT: Cell<Option<CanvasMount>> = const { Cell::new(None) };
    /// Document the next canvas belongs to; scratch without one.
    static ITEM: Cell<Option<ItemId>> = const { Cell::new(None) };
    static OPEN: Cell<Option<State<bool>>> = const { Cell::new(None) };
    /// Room left around the canvas for the rest of a window.
    static AROUND: Cell<f32> = const { Cell::new(0.0) };
}

/// A canvas filling the window under the app's toasts, until [`close`].
fn pane() -> Element {
    let open = use_state(|| true);
    let mount = use_hook(|| {
        let mount = ITEM.get().map_or_else(
            || CanvasMount::Ephemeral(ScratchId::fresh()),
            |id| CanvasMount::Item { id, slot: None },
        );
        MOUNT.set(Some(mount));
        OPEN.set(Some(open));
        mount
    });
    rect()
        .expanded()
        .background(OUTSIDE)
        .child(
            rect()
                .expanded()
                .padding(AROUND.get())
                .maybe_child(open.read().then(|| {
                    let (doc, pane) = crate::find::sheet::searched(mount);
                    crate::find::around(doc, pane, None, CanvasPane { mount })
                })),
        )
        .child(notin_ui_kit::ToastHost::new(0.0))
        .into_element()
}

fn settle(runner: &mut TestingRunner) {
    runner.poll_n(Duration::from_millis(20), 10);
    runner.sync_and_update();
}

fn runner(size: (f32, f32)) -> (TestingRunner, Arc<Mutex<Board>>) {
    sandbox();
    crate::ui_mask::reset();
    let app = shell_with(demo, pane, size, notin_ui_kit::Gutters::default());
    let (mut runner, ()) = TestingRunner::new(app, size.into(), |_| (), 1.0);
    // Nothing here may reach the clipboard of whoever runs the tests.
    runner.run_in(|| {
        GlobalContexts::get().insert_context(freya::clipboard::Clipboard::create(None));
    });
    settle(&mut runner);
    let mount = MOUNT.get().expect("mounted");
    let board = crate::active_boards::get(mount).expect("its board");
    {
        // Whatever tool another test left as the last one used.
        let mut board = lock(&board);
        board.set_tool_colors([]);
        board.set_highlights_straight(false);
        board.choose_preset(BrushPreset::pen());
        board.set_current_color(BrushPreset::pen().color);
    }
    settle(&mut runner);
    // The board learns the size of its sheet when it is painted.
    runner.render_to_surface();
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

/// The centre of the button named `name`.
fn button(runner: &TestingRunner, name: &str) -> Option<(f64, f64)> {
    runner.find(|node, element| {
        let a11y = element.accessibility();
        (a11y.builder.label()? == name).then(|| {
            let center = node.layout().area.center();
            (f64::from(center.x), f64::from(center.y))
        })
    })
}

/// Wait for a button or a label to show, however busy the machine is.
fn wait_for(runner: &mut TestingRunner, name: &str) -> Option<(f64, f64)> {
    for _ in 0..25 {
        if let Some(at) = button(runner, name).or_else(|| label(runner, name)) {
            return Some(at);
        }
        settle(runner);
    }
    None
}

fn wait_until(runner: &mut TestingRunner, done: impl Fn(&TestingRunner) -> bool) {
    let since = std::time::Instant::now();
    while !done(runner) {
        assert!(since.elapsed() < Duration::from_secs(20), "it never came");
        std::thread::sleep(Duration::from_millis(10));
        settle(runner);
    }
}

fn press(runner: &mut TestingRunner, name: &str) {
    let at = wait_for(runner, name);
    runner.click_cursor(at.unwrap_or_else(|| panic!("no {name}")));
    settle(runner);
}

fn key_event(
    runner: &mut TestingRunner,
    name: KeyboardEventName,
    key: Key,
    code: Code,
    modifiers: Modifiers,
) {
    runner.send_event(PlatformEvent::Keyboard {
        name,
        key,
        code,
        modifiers,
    });
    runner.sync_and_update();
}

fn letter(runner: &mut TestingRunner, letter: &str, modifiers: Modifiers) {
    let key = Key::Character(letter.to_owned());
    key_event(
        runner,
        KeyboardEventName::KeyDown,
        key.clone(),
        Code::Unidentified,
        modifiers,
    );
    key_event(
        runner,
        KeyboardEventName::KeyUp,
        key,
        Code::Unidentified,
        modifiers,
    );
    settle(runner);
}

fn named_key(runner: &mut TestingRunner, key: NamedKey) {
    for name in [KeyboardEventName::KeyDown, KeyboardEventName::KeyUp] {
        key_event(
            runner,
            name,
            Key::Named(key),
            Code::Unidentified,
            Modifiers::default(),
        );
        settle(runner);
    }
}

fn hold_touch(runner: &mut TestingRunner, at: (f64, f64)) {
    runner.press_touch(at);
    std::thread::sleep(Duration::from_millis(600));
    settle(runner);
    runner.release_touch(at);
    settle(runner);
}

fn selected(board: &Arc<Mutex<Board>>) -> usize {
    lock(board)
        .selection()
        .map_or(0, crate::canvas::Selection::len)
}

#[test]
fn holding_a_finger_opens_the_menu_and_holding_the_mouse_does_not() {
    let (mut runner, board) = runner(DESKTOP);
    runner.press_cursor((300.0, 300.0));
    std::thread::sleep(Duration::from_millis(600));
    settle(&mut runner);
    runner.release_cursor((300.0, 300.0));
    settle(&mut runner);
    assert!(label(&runner, "Drop a point").is_none());
    hold_touch(&mut runner, (300.0, 400.0));
    runner.render_to_file(out("canvas-menu"));
    press(&mut runner, "Drop a point");
    let points = lock(&board).doc().bookmarks.clone();
    assert_eq!(points.len(), 1);
    assert_eq!(selected(&board), 0);
}

#[test]
fn the_mouse_selects_moves_and_undoes() {
    let (mut runner, board) = runner(DESKTOP);
    drag(&mut runner, (300.0, 300.0), (500.0, 360.0));
    drag(&mut runner, (700.0, 300.0), (900.0, 360.0));
    letter(&mut runner, "v", Modifiers::default());
    runner.click_cursor((400.0, 330.0));
    settle(&mut runner);
    assert_eq!(selected(&board), 1);
    runner.render_to_file(out("canvas-selected"));
    assert!(wait_for(&mut runner, "Duplicate").is_some());

    drag(&mut runner, (400.0, 330.0), (400.0, 530.0));
    let y = lock(&board).selection_screen_bounds().expect("selected").1;
    assert!(y > 480.0, "moved to {y}");
    letter(&mut runner, "a", Modifiers::CONTROL);
    assert_eq!(selected(&board), 2);
    press(&mut runner, "More");
    runner.render_to_file(out("canvas-selected-more"));
    named_key(&mut runner, NamedKey::Escape);
    assert_eq!(selected(&board), 2, "Escape closed the menu only");
    named_key(&mut runner, NamedKey::Delete);
    assert_eq!(strokes(&board), 0);
}

#[test]
fn copies_go_through_the_clipboard_to_another_canvas() {
    let (mut runner, board) = runner(DESKTOP);
    crate::ink::clipboard::system::set_text("from a browser".to_owned());
    drag(&mut runner, (300.0, 300.0), (500.0, 360.0));
    letter(&mut runner, "v", Modifiers::default());
    letter(&mut runner, "a", Modifiers::CONTROL);
    letter(&mut runner, "c", Modifiers::CONTROL);
    close(&mut runner);
    drop(board);
    runner.run_in(|| {
        let mut open = OPEN.get().expect("mounted");
        open.set(true);
    });
    settle(&mut runner);
    let board = crate::active_boards::get(MOUNT.get().expect("mounted")).expect("its board");
    runner.render_to_surface();
    assert_eq!(strokes(&board), 0);
    runner.move_cursor((600.0, 500.0));
    letter(&mut runner, "v", Modifiers::CONTROL);
    assert_eq!((strokes(&board), selected(&board)), (1, 1));
    let (x0, y0, x1, y1) = lock(&board).selection_screen_bounds().expect("pasted");
    assert!((f32::midpoint(x0, x1) - 600.0).abs() < 2.0);
    assert!((f32::midpoint(y0, y1) - 500.0).abs() < 2.0);

    // Something newer from another app wins.
    crate::ink::clipboard::system::set_text("Caldera".to_owned());
    letter(&mut runner, "v", Modifiers::CONTROL);
    assert_eq!(strokes(&board), 1);
    assert_eq!(lock(&board).doc().layers[0].texts[0].markdown, "Caldera");
    // And a text copied here is one for other apps.
    letter(&mut runner, "x", Modifiers::CONTROL);
    assert_eq!(lock(&board).doc().layers[0].texts.len(), 0);
    assert_eq!(
        crate::ink::clipboard::system::text().as_deref(),
        Some("Caldera")
    );
}

/// Draw from side to side with a hand that shakes.
fn shaky(runner: &mut TestingRunner, y: f64) {
    runner.press_cursor((300.0, y));
    for step in 1..=10 {
        let up = if step % 2 == 0 { 14.0 } else { -14.0 };
        runner.move_cursor((f64::from(step).mul_add(30.0, 300.0), y + up));
    }
    runner.move_cursor((620.0, y));
    runner.release_cursor((620.0, y));
    settle(runner);
}

/// How many points the last stroke has, and how far it strays from `y`.
fn last_line(board: &Arc<Mutex<Board>>, y: f32) -> (usize, f32) {
    let board = lock(board);
    let stroke = board.doc().strokes().last().expect("drawn");
    let (_, top) = board.viewport().screen_to_world(0.0, y);
    let strays = stroke
        .points
        .iter()
        .map(|point| (point.y - top).abs())
        .fold(0.0, f32::max);
    (stroke.points.len(), strays)
}

#[test]
fn the_highlighter_draws_straight_when_asked_and_stays_that_way() {
    for (size, name) in [
        (DESKTOP, "desktop"),
        ((820.0, 1180.0), "tablet"),
        ((390.0, 844.0), "phone"),
    ] {
        let (mut runner, board) = runner(size);
        lock(&board).choose_preset(BrushPreset::highlighter());
        settle(&mut runner);
        press(&mut runner, &tr!("ink-tool-highlighter"));
        press(&mut runner, &tr!("ink-line-straight"));
        for _ in 0..10 {
            settle(&mut runner);
        }
        runner.render_to_file(out(&format!("canvas-highlighter-{name}")));
        assert!(lock(&board).highlights_straight());
        named_key(&mut runner, NamedKey::Escape);
        if name != "desktop" {
            continue;
        }
        shaky(&mut runner, 300.0);
        let (points, strays) = last_line(&board, 300.0);
        assert_eq!(points, 2);
        assert!(strays < 1.0, "{strays}");
        runner.render_to_file(out("canvas-highlighter-line"));

        // Closing the canvas forgets nothing.
        close(&mut runner);
        drop(board);
        runner.run_in(|| {
            let mut open = OPEN.get().expect("mounted");
            open.set(true);
        });
        settle(&mut runner);
        let board = crate::active_boards::get(MOUNT.get().expect("mounted")).expect("its board");
        assert!(lock(&board).highlights_straight(), "the next canvas too");
        press(&mut runner, &tr!("ink-tool-highlighter"));
        press(&mut runner, &tr!("ink-line-hand"));
        named_key(&mut runner, NamedKey::Escape);
        shaky(&mut runner, 500.0);
        let (points, strays) = last_line(&board, 500.0);
        assert!(points > 5 && strays > 10.0, "{points} {strays}");
    }
}

#[test]
fn copying_and_cutting_say_so_once_and_only_when_something_was_taken() {
    let (mut runner, board) = runner(DESKTOP);
    drag(&mut runner, (300.0, 300.0), (500.0, 360.0));
    letter(&mut runner, "v", Modifiers::default());
    let said = |runner: &TestingRunner, text: &str| {
        runner
            .find_many(|_, element| {
                Label::try_downcast(element)
                    .filter(|label| label.text == *text)
                    .map(|_| ())
            })
            .len()
    };
    letter(&mut runner, "c", Modifiers::CONTROL);
    letter(&mut runner, "x", Modifiers::CONTROL);
    assert_eq!(said(&runner, &tr!("ink-copied-drawing")), 0);
    assert_eq!(said(&runner, &tr!("ink-cut-drawing")), 0);

    letter(&mut runner, "a", Modifiers::CONTROL);
    letter(&mut runner, "c", Modifiers::CONTROL);
    assert_eq!(said(&runner, &tr!("ink-copied-drawing")), 1, "the keyboard");
    runner.render_to_file(out("canvas-copied"));
    letter(&mut runner, "c", Modifiers::CONTROL);
    press(&mut runner, "Copy");
    // The ones before are on their way out.
    wait_until(&mut runner, |runner| {
        said(runner, &tr!("ink-copied-drawing")) == 1
    });
    press(&mut runner, "More");
    press(&mut runner, "Cut");
    assert_eq!(strokes(&board), 0);
    assert_eq!(said(&runner, &tr!("ink-cut-drawing")), 1, "the menu");
    wait_until(&mut runner, |runner| {
        said(runner, &tr!("ink-copied-drawing")) == 0
    });

    lock(&board).paste_text("Caldera", (300.0, 300.0));
    settle(&mut runner);
    letter(&mut runner, "c", Modifiers::CONTROL);
    assert_eq!(said(&runner, &tr!("ink-copied-texts", "n" => 1)), 1);
}

#[test]
fn the_wheel_moves_and_with_control_zooms() {
    let (mut runner, board) = runner(DESKTOP);
    let view = |board: &Arc<Mutex<Board>>| lock(board).viewport();
    let before = view(&board);
    runner.scroll((600.0, 400.0), (0.0, -120.0));
    let moved = view(&board);
    assert!((moved.scale - before.scale).abs() < f32::EPSILON);
    assert!(moved.ty < before.ty);
    let (down, up) = (KeyboardEventName::KeyDown, KeyboardEventName::KeyUp);
    let control = Key::Named(NamedKey::Control);
    key_event(
        &mut runner,
        down,
        control.clone(),
        Code::ControlLeft,
        Modifiers::CONTROL,
    );
    let under = view(&board).screen_to_world(600.0, 400.0);
    runner.scroll((600.0, 400.0), (0.0, 120.0));
    key_event(
        &mut runner,
        up,
        control,
        Code::ControlLeft,
        Modifiers::default(),
    );
    let zoomed = view(&board);
    assert!(zoomed.scale > moved.scale);
    let still = zoomed.screen_to_world(600.0, 400.0);
    assert!((under.0 - still.0).abs() < 0.5 && (under.1 - still.1).abs() < 0.5);
    runner.scroll((600.0, 400.0), (0.0, 120.0));
    assert!((view(&board).scale - zoomed.scale).abs() < f32::EPSILON);
    settle(&mut runner);
    key_event(
        &mut runner,
        down,
        Key::Character("0".into()),
        Code::Digit0,
        Modifiers::CONTROL,
    );
    for _ in 0..40 {
        settle(&mut runner);
    }
    assert!((view(&board).scale - 1.0).abs() < 0.01);
}

#[test]
fn space_moves_the_sheet_and_lets_go() {
    let (mut runner, board) = runner(DESKTOP);
    let space = Key::Character(" ".into());
    let (down, up) = (KeyboardEventName::KeyDown, KeyboardEventName::KeyUp);
    key_event(
        &mut runner,
        down,
        space.clone(),
        Code::Space,
        Modifiers::default(),
    );
    drag(&mut runner, (300.0, 300.0), (400.0, 340.0));
    assert_eq!(strokes(&board), 0);
    assert!((lock(&board).viewport().tx - 100.0).abs() < 1.0);
    key_event(&mut runner, up, space, Code::Space, Modifiers::default());
    drag(&mut runner, (300.0, 300.0), (400.0, 340.0));
    assert_eq!(strokes(&board), 1);
}

#[test]
fn every_tool_has_its_key_and_its_options() {
    let (mut runner, board) = runner(DESKTOP);
    runner.render_to_file(out("canvas-bar-desktop"));
    press(&mut runner, "Write");
    runner.render_to_file(out("canvas-write-desktop"));
    press(&mut runner, "Marker");
    assert_eq!(lock(&board).current_kind(), crate::brush::BrushKind::Marker);
    runner.render_to_file(out("canvas-write-marker"));
    named_key(&mut runner, NamedKey::Escape);
    assert!(label(&runner, "Type").is_none());
    letter(&mut runner, "f", Modifiers::default());
    press(&mut runner, "Shapes");
    runner.render_to_file(out("canvas-shapes-desktop"));
    named_key(&mut runner, NamedKey::Escape);
    letter(&mut runner, "p", Modifiers::default());
    assert_eq!(
        lock(&board).current_kind(),
        crate::brush::BrushKind::Marker,
        "the brush it had"
    );
    letter(&mut runner, "m", Modifiers::default());
    runner.click_cursor((600.0, 300.0));
    settle(&mut runner);
    assert_eq!(lock(&board).doc().bookmarks.len(), 1);
}

#[test]
fn letters_typed_in_a_text_pick_no_tool() {
    let (mut runner, board) = runner(DESKTOP);
    letter(&mut runner, "t", Modifiers::default());
    runner.click_cursor((500.0, 300.0));
    settle(&mut runner);
    assert!(lock(&board).text_session().is_some());
    for c in ["e", "r", "v"] {
        letter(&mut runner, c, Modifiers::default());
    }
    runner.render_to_file(out("canvas-text-desktop"));
    assert_eq!(lock(&board).input_mode(), crate::canvas::InputMode::Text);
    named_key(&mut runner, NamedKey::Escape);
    assert!(lock(&board).text_session().is_none());
    let texts = lock(&board).doc().layers[0].texts.clone();
    assert_eq!(texts.len(), 1);
    assert_eq!(texts[0].markdown.trim(), "erv");
}

#[test]
fn closing_the_canvas_while_dragging_gliding_or_choosing() {
    // With a selection held by the mouse.
    let (mut runner, board) = runner(DESKTOP);
    drag(&mut runner, (300.0, 300.0), (500.0, 360.0));
    letter(&mut runner, "v", Modifiers::default());
    letter(&mut runner, "a", Modifiers::CONTROL);
    runner.press_cursor((400.0, 330.0));
    runner.move_cursor((440.0, 400.0));
    drop(board);
    close(&mut runner);
    runner.move_cursor((480.0, 420.0));
    runner.release_cursor((480.0, 420.0));
    settle(&mut runner);
}

#[test]
fn closing_the_canvas_with_a_menu_open() {
    let (mut runner, board) = runner(DESKTOP);
    drag(&mut runner, (300.0, 300.0), (500.0, 360.0));
    hold_touch(&mut runner, (600.0, 500.0));
    assert!(wait_for(&mut runner, "Select all").is_some());
    drop(board);
    close(&mut runner);
    if let Some(at) = label(&runner, "Select all") {
        runner.click_cursor(at);
        settle(&mut runner);
    }
}

#[test]
fn closing_the_canvas_while_the_view_glides() {
    let (mut runner, board) = runner(DESKTOP);
    drag(&mut runner, (300.0, 300.0), (500.0, 360.0));
    runner.scroll((600.0, 400.0), (0.0, -2_000.0));
    key_event(
        &mut runner,
        KeyboardEventName::KeyDown,
        Key::Character("!".into()),
        Code::Digit1,
        Modifiers::SHIFT,
    );
    runner.poll_n(Duration::from_millis(5), 2);
    drop(board);
    close(&mut runner);
    settle(&mut runner);
}

/// Do `change` on a copy of the canvas and send it back, as syncing with
/// another device does.
fn elsewhere(board: &Arc<Mutex<Board>>, change: impl FnOnce(&mut Board)) {
    let mut here = lock(board);
    let snapshot = here.doc().snapshot_bytes().expect("saves");
    let mut other = Board::default();
    other.replace_doc(crate::doc::Doc::from_snapshot(&snapshot).expect("loads"));
    change(&mut other);
    let updates = other.doc().updates_since(&here.doc().version());
    here.merge_updates(&updates.expect("differs"))
        .expect("merges");
}

/// What another device does while the selection is being dragged here.
#[test]
fn what_is_dragged_can_go_away() {
    let (mut runner, board) = runner(DESKTOP);
    drag(&mut runner, (300.0, 300.0), (500.0, 360.0));
    letter(&mut runner, "v", Modifiers::default());
    letter(&mut runner, "a", Modifiers::CONTROL);
    runner.press_cursor((400.0, 330.0));
    runner.move_cursor((440.0, 400.0));
    elsewhere(&board, |other| {
        other.select_all();
        other.selection_delete();
    });
    settle(&mut runner);
    runner.move_cursor((480.0, 420.0));
    runner.release_cursor((480.0, 420.0));
    settle(&mut runner);
    assert_eq!((strokes(&board), selected(&board)), (0, 0));
}

#[test]
fn the_phone_keeps_the_rest_of_the_tools_one_tap_away() {
    let (mut runner, board) = runner(PHONE);
    runner.render_to_file(out("canvas-bar-phone"));
    drag(&mut runner, (100.0, 300.0), (260.0, 360.0));
    press(&mut runner, "Select");
    runner.click_cursor((180.0, 330.0));
    settle(&mut runner);
    assert_eq!(selected(&board), 1);
    runner.render_to_file(out("canvas-selected-phone"));
    press(&mut runner, "More tools");
    runner.render_to_file(out("canvas-more-phone"));
    press(&mut runner, "Shapes");
    assert_eq!(
        lock(&board).current_kind(),
        crate::brush::BrushKind::Shape(crate::brush::ShapeMode::Line)
    );
    press(&mut runner, "Write");
    press(&mut runner, "Write");
    runner.render_to_file(out("canvas-write-phone"));
}

#[test]
fn the_tablet_bar_fits() {
    let (mut runner, _board) = runner(TABLET);
    runner.render_to_file(out("canvas-bar-tablet"));
    press(&mut runner, "100%");
    runner.render_to_file(out("canvas-zoom-tablet"));
}
