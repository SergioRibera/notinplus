//! Popups are seen for the first time where they stay, and what changes
//! size afterwards keeps the edge next to its trigger.

use std::cell::Cell;
use std::time::Duration;

use freya::prelude::*;
use freya_testing::prelude::*;
use notin_ui_kit::{Floating, ModalController, ModalPortal, Popover, PopoverAlign, PopoverSide};

const WINDOW: (f32, f32) = (900.0, 640.0);
/// Width of the popup under test, which nothing else has.
const WIDTH: f32 = 200.0;

/// What the popup hangs from, and whether it goes above it.
type Anchored = State<Option<(Area, bool)>>;

thread_local! {
    static HEIGHT: Cell<Option<State<f32>>> = const { Cell::new(None) };
    static FLOATING: Cell<Option<Anchored>> = const { Cell::new(None) };
}

/// Content whose height the test changes.
#[derive(Clone, PartialEq)]
struct Body {
    starts: f32,
}

impl Component for Body {
    fn render(&self) -> impl IntoElement {
        let starts = self.starts;
        let height = use_state(move || starts);
        use_hook(|| HEIGHT.set(Some(height)));
        rect()
            .width(Size::px(WIDTH))
            .height(Size::px(*height.read()))
            .border(Border::new().fill((200, 30, 30)).width(1.0))
    }
}

fn app() -> Element {
    let area = use_state(|| Area::new((0.0, 0.0).into(), WINDOW.into()));
    let floating = use_state(|| None);
    use_hook(|| FLOATING.set(Some(floating)));
    let held = *floating.read();
    rect()
        .expanded()
        .maybe_child(held.map(|(at, above): (Area, bool)| {
            let bar = Floating::new(at, Body { starts: 48.0 }).centered();
            if above { bar.above() } else { bar }
        }))
        .child(ModalPortal::new(area))
        .into_element()
}

fn runner() -> TestingRunner {
    let (mut runner, ()) = TestingRunner::new(app, WINDOW.into(), |_| {}, 1.0);
    runner.sync_and_update();
    runner
}

/// Where the popup shows, if it can be seen at all: its outer box, as the
/// content of one that is growing spills out of it, clipped.
fn seen(runner: &TestingRunner) -> Option<Area> {
    runner.find(|node, element| {
        let framed = !element.style().borders.is_empty();
        let wide = (node.layout().area.width() - WIDTH).abs() < 0.5;
        (framed && wide).then_some(())?;
        let clear = element
            .effect()
            .and_then(|effect| effect.opacity)
            .is_none_or(|opacity| opacity > 0.0);
        (clear && !hidden(runner, node.layout().area)).then(|| node.layout().area)
    })
}

/// Whether something around `inside` paints nothing.
fn hidden(runner: &TestingRunner, inside: Area) -> bool {
    runner
        .find(|other, element| {
            let clear = element.effect().and_then(|effect| effect.opacity) == Some(0.0);
            let around = other.layout().area;
            (clear && around.width() > 0.0 && around.intersects(&inside)).then_some(())
        })
        .is_some()
}

/// The places seen over the next frames, without repeats.
fn frames(runner: &mut TestingRunner) -> Vec<Area> {
    let mut places: Vec<Area> = Vec::new();
    for _ in 0..12 {
        runner.sync_and_update();
        if let Some(at) = seen(runner)
            && places.last() != Some(&at)
        {
            places.push(at);
        }
        runner.poll_n(Duration::from_millis(4), 1);
    }
    places
}

fn grow(runner: &mut TestingRunner, height: f32) -> Vec<Area> {
    runner.run_in(|| {
        let mut state = HEIGHT.get().expect("open");
        state.set(height);
    });
    frames(runner)
}

fn anchors() -> Vec<Area> {
    [
        (430.0, 40.0),
        (430.0, 300.0),
        (430.0, 590.0),
        (4.0, 300.0),
        (860.0, 300.0),
        (860.0, 600.0),
    ]
    .into_iter()
    .map(|at| Area::new(at.into(), (36.0, 30.0).into()))
    .collect()
}

fn inside(at: Area) {
    assert!(
        at.min_x() >= 7.0 && at.max_x() <= WINDOW.0 - 7.0,
        "sideways: {at:?}"
    );
    assert!(
        at.min_y() >= 7.0 && at.max_y() <= WINDOW.1 - 7.0,
        "up and down: {at:?}"
    );
}

#[test]
fn a_popover_shows_once_in_its_place_and_grows_from_its_trigger() {
    for anchor in anchors() {
        for side in [PopoverSide::Above, PopoverSide::Below] {
            for align in [PopoverAlign::Start, PopoverAlign::Center, PopoverAlign::End] {
                let mut runner = runner();
                runner.run_in(|| {
                    Popover::new(anchor, Body { starts: 120.0 })
                        .width(WIDTH)
                        .side(side)
                        .align(align)
                        .open();
                });
                let shown = frames(&mut runner);
                assert_eq!(shown.len(), 1, "{anchor:?} {side:?} moved: {shown:?}");
                let first = shown[0];
                inside(first);
                let over = first.max_y() <= anchor.min_y();
                assert!(
                    over || first.min_y() >= anchor.max_y(),
                    "covers its trigger"
                );
                for height in [180.0, 90.0, 230.0] {
                    for at in grow(&mut runner, height) {
                        inside(at);
                        let (now, before) = if over {
                            (at.max_y(), first.max_y())
                        } else {
                            (at.min_y(), first.min_y())
                        };
                        assert!((now - before).abs() < 1.0, "{anchor:?}: {before} to {now}");
                        assert!((at.min_x() - first.min_x()).abs() < 1.0);
                    }
                }
                runner.run_in(|| ModalController::get().close());
                runner.sync_and_update();
            }
        }
    }
}

#[test]
fn what_floats_over_a_place_shows_once_in_it() {
    for anchor in anchors() {
        for above in [true, false] {
            let mut runner = runner();
            runner.run_in(|| {
                let mut state = FLOATING.get().expect("mounted");
                state.set(Some((anchor, above)));
            });
            let shown = frames(&mut runner);
            assert_eq!(shown.len(), 1, "{anchor:?} moved: {shown:?}");
            inside(shown[0]);
            let over = shown[0].max_y() <= anchor.min_y();
            for at in grow(&mut runner, 96.0) {
                inside(at);
                let kept = if over {
                    at.max_y() - shown[0].max_y()
                } else {
                    at.min_y() - shown[0].min_y()
                };
                assert!(kept.abs() < 1.0, "{anchor:?}: jumped {kept}");
            }
        }
    }
}
