//! The colour picker of texts: choosing, adjusting and warning.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use freya::prelude::*;
use freya_testing::prelude::*;
use notin_ui_kit::{ColorPicker, ContrastCheck, FirstColor, RecentColors};

const INKS: [Color; 10] = [
    Color::from_rgb(0, 0, 0),
    Color::from_rgb(239, 68, 68),
    Color::from_rgb(249, 115, 22),
    Color::from_rgb(234, 179, 8),
    Color::from_rgb(34, 197, 94),
    Color::from_rgb(6, 182, 212),
    Color::from_rgb(59, 130, 246),
    Color::from_rgb(168, 85, 247),
    Color::from_rgb(236, 72, 153),
    Color::from_rgb(148, 163, 184),
];

type Log = Rc<RefCell<Vec<String>>>;

fn run(current: Option<Color>, log: &Log, saved: &Log) -> TestingRunner {
    let (log, saved) = (Rc::clone(log), Rc::clone(saved));
    let app = move || {
        let saved = Rc::clone(&saved);
        RecentColors::use_root(
            || vec![Color::from_rgb(20, 120, 90), Color::from_rgb(200, 40, 90)],
            move |colors| saved.borrow_mut().push(colors[0].to_hex_string()),
        );
        let shown = use_state(|| true);
        let (picked, adjusted, ended) = (Rc::clone(&log), Rc::clone(&log), Rc::clone(&log));
        rect()
            .expanded()
            .background(Color::from_rgb(38, 41, 49))
            .color(Color::WHITE)
            .padding(12.0)
            .maybe_child(shown.read().then(|| {
                ColorPicker::new(INKS, current)
                    .first(FirstColor {
                        label: "Default".into(),
                        color: Some(Color::WHITE),
                    })
                    .checks([ContrastCheck::new(Color::WHITE, "Hard to read")])
                    .on_pick(move |color| {
                        picked
                            .borrow_mut()
                            .push(format!("pick {}", color.is_some()));
                        let mut shown = shown;
                        shown.set(false);
                    })
                    .on_adjust(move |_| adjusted.borrow_mut().push("adjust".into()))
                    .on_end(move || ended.borrow_mut().push("end".into()))
            }))
    };
    let (mut runner, ()) = TestingRunner::new(app, (276.0, 420.0).into(), |_| {}, 1.0);
    runner.sync_and_update();
    runner.sync_and_update();
    runner
}

fn shot(runner: &mut TestingRunner, name: &str) {
    runner.render_to_file(PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name));
}

#[test]
fn a_circle_is_chosen_at_once() {
    let (log, saved) = (Log::default(), Log::default());
    let mut runner = run(None, &log, &saved);
    shot(&mut runner, "picker_closed.png");
    // The second circle.
    runner.click_cursor((12.0 + 42.0 * 1.5, 30.0));
    runner.sync_and_update();
    assert_eq!(*log.borrow(), ["pick true"]);
    assert!(saved.borrow().is_empty());
}

#[test]
fn any_other_colour_shows_while_adjusted_and_is_kept_at_the_end() {
    let (log, saved) = (Log::default(), Log::default());
    let mut runner = run(None, &log, &saved);
    // The last circle opens the area.
    runner.click_cursor((12.0 + 42.0 * 5.5, 72.0));
    runner.sync_and_update();
    runner.click_cursor((150.0, 120.0));
    runner.sync_and_update();
    shot(&mut runner, "picker_open.png");
    assert_eq!(*log.borrow(), ["adjust"]);
    assert!(saved.borrow().is_empty());
    runner.click_cursor((12.0 + 42.0 * 0.5, 30.0));
    runner.sync_and_update();
    assert_eq!(*log.borrow(), ["adjust", "pick false", "end"]);
    assert_eq!(saved.borrow().len(), 1);
}

/// How tall the picker is, and whether it warns.
fn measured(runner: &TestingRunner) -> (f32, bool) {
    let height = runner
        .find_many(|node, _| {
            let area = node.layout().area;
            ((area.width() - ColorPicker::WIDTH).abs() < 0.5).then(|| area.height())
        })
        .into_iter()
        .fold(0.0, f32::max);
    let warnings = runner.find_many(|_, element| {
        Label::try_downcast(element).filter(|label| label.text == "Hard to read")
    });
    (height, warnings.len() > 1)
}

#[test]
fn warning_about_a_colour_moves_nothing() {
    let (log, saved) = (Log::default(), Log::default());
    let mut runner = run(None, &log, &saved);
    runner.click_cursor((12.0 + 42.0 * 5.5, 72.0));
    runner.sync_and_update();
    // Nearly black, then nearly white, which is what it is read against.
    runner.click_cursor((150.0, 220.0));
    runner.sync_and_update();
    let (dark, warned) = measured(&runner);
    assert!(!warned);
    runner.click_cursor((20.0, 110.0));
    runner.sync_and_update();
    shot(&mut runner, "picker_warns.png");
    let (pale, warned) = measured(&runner);
    assert!(warned);
    assert!((dark - pale).abs() < 0.5, "{dark} became {pale}");
}
