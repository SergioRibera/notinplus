//! A mesa being used: opening beside, dragging a tab, its menu, and the
//! panes in the room a smaller window has.

use std::time::Duration;

use freya::prelude::*;
use freya_testing::prelude::*;

use super::{desk, out, sandbox, shell};

const DESKTOP: (f32, f32) = (1440.0, 900.0);

fn runner(size: (f32, f32)) -> TestingRunner {
    sandbox();
    let app = shell(desk, size, notin_ui_kit::Gutters::default());
    let (mut runner, ()) = TestingRunner::new(app, size.into(), |_| (), 1.0);
    settle(&mut runner);
    runner
}

fn settle(runner: &mut TestingRunner) {
    for _ in 0..3 {
        runner.poll_n(Duration::from_millis(40), 6);
        runner.sync_and_update();
    }
}

#[test]
fn choosing_what_to_open_shows_where() {
    let mut runner = runner(DESKTOP);
    // The + of the left pane.
    runner.click_cursor((733.0, 76.0));
    settle(&mut runner);
    runner.render_to_file(out("mesa-open-tab"));
    runner.press_key(Key::Named(NamedKey::Tab));
    settle(&mut runner);
    // 780 wide: there is no room at the side.
    runner.render_to_file(out("mesa-open-beside"));
}

#[test]
fn dragging_a_tab_shows_its_card_and_where_it_lands() {
    let mut runner = runner(DESKTOP);
    runner.press_cursor((290.0, 76.0));
    for step in 0..12 {
        let at = f64::from(step) / 11.0;
        runner.move_cursor((790.0_f64.mul_add(at, 290.0), 740.0_f64.mul_add(at, 76.0)));
        runner.sync_and_update();
    }
    settle(&mut runner);
    runner.render_to_file(out("mesa-drag-below"));
    runner.move_cursor((1100.0, 450.0));
    settle(&mut runner);
    runner.render_to_file(out("mesa-drag-middle"));
}

#[test]
fn a_finger_drags_a_tab_out_of_its_strip() {
    let mut runner = runner(DESKTOP);
    runner.press_touch((290.0, 76.0));
    for step in 1..370 {
        runner.move_touch((290.0, f64::from(step).mul_add(2.0, 76.0)));
    }
    settle(&mut runner);
    runner.render_to_file(out("mesa-drag-finger"));
}

#[test]
fn the_menu_of_a_tab_renders() {
    let mut runner = runner(DESKTOP);
    runner.click_cursor((767.0, 76.0));
    settle(&mut runner);
    runner.render_to_file(out("mesa-tab-menu"));
}

#[test]
fn panes_give_way_in_a_smaller_window() {
    for (name, size) in [
        ("mesa-turned", (820.0, 1180.0)),
        ("mesa-folded", (820.0, 560.0)),
    ] {
        runner(size).render_to_file(out(name));
    }
}

const PHONE: (f32, f32) = (390.0, 844.0);

#[test]
fn a_phone_has_one_row_and_the_rest_in_sheets() {
    let mut runner = runner(PHONE);
    runner.render_to_file(out("mesa-phone"));
    for (name, at) in [("opened", (330.0, 26.0)), ("menu", (366.0, 26.0))] {
        let mut runner = self::runner(PHONE);
        runner.click_cursor(at);
        settle(&mut runner);
        runner.render_to_file(out(&format!("mesa-phone-{name}")));
        if name == "opened" {
            runner.press_touch((280.0, 658.0));
            for step in 1..70 {
                runner.move_touch((f64::from(step).mul_add(-2.0, 280.0), 658.0));
            }
            runner.render_to_file(out("mesa-phone-swipe"));
        }
    }
}

#[test]
fn what_is_typed_can_be_found_in_the_document_in_use() {
    let mut runner = runner(DESKTOP);
    runner.click_cursor((1150.0, 26.0));
    settle(&mut runner);
    runner.render_to_file(out("mesa-palette"));
    runner.write_text("efesios");
    settle(&mut runner);
    std::thread::sleep(Duration::from_millis(400));
    settle(&mut runner);
    runner.render_to_file(out("mesa-palette-typed"));
}
