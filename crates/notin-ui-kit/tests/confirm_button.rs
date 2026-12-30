//! What takes something away waits for a second tap.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use freya::prelude::*;
use freya_testing::prelude::*;
use notin_ui_kit::ConfirmButton;

fn label(runner: &TestingRunner) -> String {
    runner
        .find(|_, element| Label::try_downcast(element).map(|label| label.text.to_string()))
        .expect("the button has a label")
}

#[test]
fn only_the_second_tap_confirms() {
    let done = Rc::new(Cell::new(0));
    let app = {
        let done = done.clone();
        move || {
            let done = done.clone();
            rect()
                .expanded()
                .child(ConfirmButton::new("Forget", move |()| {
                    done.set(done.get() + 1);
                }))
        }
    };
    let (mut runner, ()) = TestingRunner::new(app, (300.0, 100.0).into(), |_| {}, 1.0);
    runner.sync_and_update();
    let at = (20.0, 16.0);

    runner.click_cursor(at);
    runner.sync_and_update();
    assert_eq!(done.get(), 0);
    assert_ne!(label(&runner), "Forget");

    // Left alone it goes back, and the next tap is a first one again.
    runner.poll(Duration::from_millis(100), Duration::from_millis(3500));
    assert_eq!(label(&runner), "Forget");
    runner.click_cursor(at);
    runner.sync_and_update();
    assert_eq!(done.get(), 0);

    runner.click_cursor(at);
    runner.sync_and_update();
    assert_eq!(done.get(), 1);
    assert_eq!(label(&runner), "Forget");
}
