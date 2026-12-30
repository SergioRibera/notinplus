//! Soft keyboard on Android.
//!
//! Freya configures the keyboard from the focused field (note editors get a multi-line keyboard
//! whose return key types line breaks) and brings it back when the focused field is tapped. Note
//! editors tell it the text around the caret ([`input_context`]), so it suggests, corrects and
//! capitalizes from what is written instead of from an empty field.

use freya::prelude::*;
use freya_markdown_editor::prelude::InputContext;

/// Input context handler for note editors.
#[sismo::function("soft_keyboard::input_context")]
pub fn input_context(context: &InputContext) {
    Platform::get().current_window().set_ime_surrounding_text(
        context.text.clone(),
        context.cursor,
        context.anchor,
    );
}

/// Ask for the soft keyboard when a text field holds the focus but the keyboard is hidden, e.g.
/// after focusing an editor from code.
#[allow(
    clippy::missing_const_for_fn,
    reason = "only the desktop stub of the Android call is const"
)]
#[sismo::function("soft_keyboard::show")]
pub fn show() {
    android::show();
}

/// [`show`] once the caret a button just placed has landed in its field.
#[sismo::function("soft_keyboard::show_soon")]
pub fn show_soon() {
    spawn_in_window(traced!("task::soft_keyboard::show_soon", async {
        async_io::Timer::after(std::time::Duration::from_millis(60)).await;
        show();
    }));
}

/// Put the soft keyboard away, leaving the focus where it is.
#[allow(
    clippy::missing_const_for_fn,
    reason = "only the desktop stub of the Android call is const"
)]
#[sismo::function("soft_keyboard::hide")]
pub fn hide() {
    android::hide();
}

/// Whether writing here brings a soft keyboard up.
#[must_use]
#[allow(clippy::missing_const_for_fn, reason = "tests ask a thread local")]
pub fn exists() -> bool {
    #[cfg(test)]
    if PRETENDED.get() {
        return true;
    }
    cfg!(target_os = "android")
}

#[cfg(test)]
thread_local! {
    /// Screens are drawn as on a phone.
    pub(crate) static PRETENDED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(target_os = "android")]
mod android {
    pub(super) fn hide() {
        if let Some(app) = istmo::android::android_app() {
            app.hide_soft_input(false);
        }
    }

    pub(super) fn show() {
        let shown = istmo::plugins::SafeArea::acquire()
            .and_then(|safe_area| safe_area.current_or_default())
            .is_ok_and(|insets| insets.ime.bottom > 0.0);
        if !shown && let Some(app) = istmo::android::android_app() {
            app.show_soft_input(true);
        }
    }
}

#[cfg(not(target_os = "android"))]
mod android {
    pub(super) const fn show() {}
    pub(super) const fn hide() {}
}
