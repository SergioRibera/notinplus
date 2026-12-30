//! A bottom sheet under a finger: its heights, its content and closing it.

use std::time::Duration;

use freya::prelude::*;
use freya_testing::prelude::*;
use notin_ui_kit::{Gutters, ModalChrome, ModalController, ModalPortal, Sheet};

const WINDOW: (f32, f32) = (390.0, 800.0);
/// The system bar under the sheet.
const BAR: f32 = 24.0;
const ROW: f32 = 50.0;

fn app(rows: usize) -> impl Fn() -> Element {
    move || {
        let area = use_state(|| Area::new((0.0, 0.0).into(), WINDOW.into()));
        let covered = use_memo(|| Gutters {
            bottom: BAR,
            ..Gutters::default()
        });
        use_provide_context(move || ModalChrome {
            gutters: Some(covered),
            ..ModalChrome::default()
        });
        use_hook(move || {
            Sheet::titled("Sheet")
                .children((0..rows).map(|i| {
                    rect()
                        .key(i)
                        .width(Size::fill())
                        .height(Size::px(ROW - 14.0))
                        .child(format!("Row {i}"))
                        .into_element()
                }))
                .footer(label().text("Footer"))
                .open();
        });
        rect()
            .expanded()
            .background(Color::from_rgb(120, 60, 60))
            .child(ModalPortal::new(area))
            .into_element()
    }
}

fn run(rows: usize) -> TestingRunner {
    let (mut runner, ()) = TestingRunner::new(app(rows), WINDOW.into(), |_| {}, 1.0);
    settle(&mut runner);
    runner
}

fn settle(runner: &mut TestingRunner) {
    runner.poll(Duration::from_millis(8), Duration::from_millis(500));
    runner.sync_and_update();
}

/// Top of the text `text`.
fn top(runner: &TestingRunner, text: &str) -> f32 {
    runner
        .find(|node, element| {
            Label::try_downcast(element)
                .is_some_and(|label| label.text.as_ref() == text)
                .then(|| node.layout().area.min_y())
        })
        .unwrap_or_else(|| panic!("{text} is laid out"))
}

/// Drag a finger from `from` by `dy` in small steps, and hold it there.
fn drag(runner: &mut TestingRunner, from: f64, dy: f64) {
    runner.press_touch((190.0, from));
    for step in 1..=20 {
        runner.move_touch((190.0, from + dy * f64::from(step) / 20.0));
    }
    std::thread::sleep(Duration::from_millis(120));
}

fn lift(runner: &mut TestingRunner, at: f64) {
    runner.release_touch((190.0, at));
    settle(runner);
}

fn depth(runner: &TestingRunner) -> usize {
    runner.run_in(|| ModalController::get().depth())
}

fn shot(runner: &mut TestingRunner, name: &str) {
    runner.render_to_file(std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name));
}

#[test]
fn a_short_sheet_shows_whole_over_the_system_bar() {
    let mut runner = run(3);
    shot(&mut runner, "sheet_short.png");
    let footer = top(&runner, "Footer");
    assert!(footer > 700.0 && footer < 800.0 - BAR, "footer at {footer}");
    // Dragging up does not lift it.
    let title = top(&runner, "Sheet");
    drag(&mut runner, f64::from(title) + 5.0, -200.0);
    assert!((top(&runner, "Sheet") - title).abs() < 1.0);
    lift(&mut runner, f64::from(title) - 195.0);
}

#[test]
fn one_finger_grows_the_sheet_and_then_scrolls_it() {
    let mut runner = run(40);
    shot(&mut runner, "sheet_part.png");
    let (title, footer) = (top(&runner, "Sheet"), top(&runner, "Footer"));
    assert!(title > 280.0, "opens part of the way: {title}");
    let row = top(&runner, "Row 0");

    // Up to the top the content goes with the sheet, then it scrolls.
    drag(&mut runner, 600.0, -500.0);
    shot(&mut runner, "sheet_whole.png");
    let whole = top(&runner, "Sheet");
    assert!(whole < 80.0, "as tall as it gets: {whole}");
    assert!(
        (top(&runner, "Footer") - footer).abs() < 1.0,
        "the footer stays"
    );
    let travelled = row - top(&runner, "Row 0");
    assert!((490.0..=502.0).contains(&travelled), "went {travelled}");
    // Back down with the same finger: the content first.
    for step in 1..=20 {
        runner.move_touch((190.0, 5.0f64.mul_add(f64::from(step), 100.0)));
    }
    assert!((top(&runner, "Sheet") - whole).abs() < 1.0);
    std::thread::sleep(Duration::from_millis(120));
    lift(&mut runner, 200.0);
    assert!((top(&runner, "Sheet") - whole).abs() < 1.0, "it stays open");
    assert_eq!(depth(&runner), 1);
}

#[test]
fn it_goes_down_to_part_of_the_way_and_then_closes() {
    let mut runner = run(40);
    let part = top(&runner, "Sheet");
    drag(&mut runner, f64::from(part) + 5.0, -200.0);
    lift(&mut runner, f64::from(part) - 195.0);
    let whole = top(&runner, "Sheet");
    assert!(whole < 80.0, "as tall as it gets: {whole}");

    drag(&mut runner, f64::from(whole) + 5.0, 200.0);
    lift(&mut runner, f64::from(whole) + 205.0);
    assert!((top(&runner, "Sheet") - part).abs() < 1.0);
    assert_eq!(depth(&runner), 1);

    // From the content too, being at its top.
    drag(&mut runner, 500.0, 280.0);
    lift(&mut runner, 780.0);
    assert_eq!(depth(&runner), 0);
}

#[test]
fn it_rests_on_the_bottom_after_going_past_where_it_opened() {
    let mut runner = run(40);
    let (part, footer) = (top(&runner, "Sheet"), top(&runner, "Footer"));
    drag(&mut runner, f64::from(part) + 5.0, -200.0);
    lift(&mut runner, f64::from(part) - 195.0);
    let whole = f64::from(top(&runner, "Sheet"));
    drag(&mut runner, whole + 5.0, 350.0);
    assert!(top(&runner, "Sheet") > part, "lower than where it opened");
    lift(&mut runner, whole + 355.0);
    assert!((top(&runner, "Sheet") - part).abs() < 1.0);
    assert!((top(&runner, "Footer") - footer).abs() < 1.0);
}

#[test]
fn a_press_over_it_closes_it() {
    let mut runner = run(40);
    std::thread::sleep(Duration::from_millis(400));
    runner.click_cursor((190.0, 60.0));
    settle(&mut runner);
    assert_eq!(depth(&runner), 0);
}
