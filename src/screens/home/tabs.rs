//! The two halves of Home at the root of the library: the documents and
//! the collections. The app opens on the one last seen.

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::TapExt;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{Text, TextRole};

use super::Browse;
use crate::persist::Persisted;

/// Which half shows.
#[istmo::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HomeTab {
    #[default]
    Library,
    Collections,
}

/// The half last seen on this device.
#[istmo::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
struct LastTab {
    tab: HomeTab,
}

impl Persisted for LastTab {
    const FILE: &'static str = "home-tab";
}

impl HomeTab {
    const ALL: [Self; 2] = [Self::Library, Self::Collections];

    /// The one last seen.
    #[must_use]
    pub fn last() -> Self {
        LastTab::load().tab
    }

    pub(super) fn remember(self) {
        if let Err(err) = (LastTab { tab: self }).save() {
            tracing::warn!("home tab: {err}");
        }
    }

    fn label(self) -> String {
        match self {
            Self::Library => tr!("common-library"),
            Self::Collections => tr!("collections-kind-plural"),
        }
    }
}

/// The two names, the one showing underlined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tabs;

impl Component for Tabs {
    #[sismo::function("home::tabs")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let browse = Browse::get();
        let now = browse.tab();
        rect()
            .horizontal()
            .height(Size::fill())
            .cross_align(Alignment::Center)
            .spacing(20.0)
            .children(HomeTab::ALL.map(|tab| {
                let active = tab == now;
                rect()
                    .key(tab as u8)
                    .height(Size::fill())
                    .main_align(Alignment::Center)
                    .a11y_role(AccessibilityRole::Tab)
                    .a11y_focusable(true)
                    .a11y_alt(tab.label())
                    .border(Border::new().fill(p.accent).width(BorderWidth {
                        bottom: if active { 3.0 } else { 0.0 },
                        ..BorderWidth::default()
                    }))
                    .on_tap(move |_| browse.show(tab))
                    .child(
                        Text::new(tab.label())
                            .role(TextRole::Heading)
                            .color(if active { p.t1 } else { p.t3 })
                            .lines(1),
                    )
                    .into_element()
            }))
    }
}
