//! A button that asks for a second tap before it takes something away.

use std::borrow::Cow;
use std::time::Duration;

use freya::prelude::*;
use notin_i18n::tr;

use super::button::{Button, ButtonVariant};

/// Time the second tap is waited for.
const WINDOW: Duration = Duration::from_secs(3);

/// Reads its label; tapped once it asks, in red, for another tap, and
/// goes back to the label when none comes.
#[derive(Clone, PartialEq)]
pub struct ConfirmButton {
    label: Cow<'static, str>,
    variant: ButtonVariant,
    full_width: bool,
    short: bool,
    on_confirm: EventHandler<()>,
}

impl std::fmt::Debug for ConfirmButton {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfirmButton")
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl ConfirmButton {
    #[must_use]
    pub fn new(
        label: impl Into<Cow<'static, str>>,
        on_confirm: impl Into<EventHandler<()>>,
    ) -> Self {
        Self {
            label: label.into(),
            variant: ButtonVariant::DangerTonal,
            full_width: false,
            short: false,
            on_confirm: on_confirm.into(),
        }
    }

    /// How it looks before the first tap.
    #[must_use]
    pub const fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Ask in one word, where a longer button would squeeze the text
    /// beside it.
    #[must_use]
    pub const fn short(mut self, short: bool) -> Self {
        self.short = short;
        self
    }

    #[must_use]
    pub const fn full_width(mut self, full_width: bool) -> Self {
        self.full_width = full_width;
        self
    }
}

impl Component for ConfirmButton {
    #[cfg_attr(feature = "sismo", sismo::function("kit::confirm_button"))]
    fn render(&self) -> impl IntoElement {
        let mut asking = use_state(|| false);
        // Counts the first taps, so an old wait does not end a new one.
        let mut round = use_state(|| 0_u32);
        let armed = asking();
        let on_confirm = self.on_confirm.clone();
        let button = if armed {
            let question = if self.short {
                tr!("kit-confirm-again-short")
            } else {
                tr!("kit-confirm-again")
            };
            Button::new(question).variant(ButtonVariant::DangerFill)
        } else {
            Button::new(self.label.clone()).variant(self.variant)
        };
        let button = if self.full_width {
            button.full_width()
        } else {
            button
        };
        button.in_row().on_press(move |_| {
            if armed {
                asking.set(false);
                on_confirm.call(());
                return;
            }
            let this = round.peek().wrapping_add(1);
            round.set(this);
            asking.set(true);
            spawn(async move {
                async_io::Timer::after(WINDOW).await;
                if *round.peek() == this {
                    asking.set(false);
                }
            });
        })
    }
}
