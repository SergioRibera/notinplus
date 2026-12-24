//! The map of the library: every document and how it connects.

mod documents;
mod graph;
mod hand;
mod layout;
mod paint;
mod scene;
mod stage;
mod view;

use freya::prelude::*;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{Modal, ModalController};

use crate::persist::Persisted;

/// Open the map over whatever is on screen.
#[sismo::function("map::open")]
pub fn open() {
    sismo::marker("screen: map");
    ModalController::get().open(
        Modal::new(Map)
            .manual()
            .dismiss_on_backdrop(false)
            .dismiss_on_escape(false),
    );
}

/// How the maps were left on this device.
#[istmo::message]
#[derive(Debug, Default, Clone, PartialEq)]
struct Left {
    documents: LeftMap,
}

#[istmo::message]
#[derive(Debug, Default, Clone, PartialEq)]
struct LeftMap {
    /// Offset and scale, when the user moved the map.
    view: Option<(f32, f32, f32)>,
    /// Shown as a list.
    list: bool,
}

impl Persisted for Left {
    const FILE: &'static str = "map-view.bin";
}

impl LeftMap {
    fn view(&self) -> Option<view::View> {
        self.view
            .filter(|(tx, ty, scale)| {
                tx.is_finite() && ty.is_finite() && scale.is_finite() && *scale > 0.0
            })
            .map(|(tx, ty, scale)| view::View { tx, ty, scale })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Map;

impl Component for Map {
    #[sismo::function("map::map")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let size = *Platform::get().current_window().root_size.read();
        let insets = *crate::hooks::use_safe_area_insets().read();
        rect()
            .position(Position::new_absolute().top(0.0).left(0.0))
            .width(Size::px(size.width))
            .height(Size::px(size.height))
            .background(p.bg)
            .padding((insets.top, insets.right, 0.0, insets.left))
            .child(documents::Documents {
                bottom_inset: insets.bottom,
            })
    }
}
