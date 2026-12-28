//! The maps of the library: every document and how it connects, and
//! every collection and what it is related to.

mod collections;
mod documents;
mod export;
mod graph;
mod hand;
mod layout;
mod paint;
mod placing;
mod scene;
mod stage;
mod view;

#[cfg(test)]
pub(in crate::screens) use stage::probe;

use std::cell::RefCell;
use std::rc::Rc;

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{Modal, ModalController, Segmented};

use crate::library::places::MapId;
use crate::persist::Persisted;
use crate::state::LibraryView;

/// Height of the header of a map.
const HEADER: f32 = 72.0;
/// The same on a phone.
const HEADER_COMPACT: f32 = 60.0;

/// Open the map of documents over whatever is on screen.
#[sismo::function("map::open")]
pub fn open() {
    show(MapId::Documents);
}

/// Open the map of collections over whatever is on screen.
#[sismo::function("map::open_collections")]
pub fn open_collections() {
    show(MapId::Collections);
}

fn show(first: MapId) {
    sismo::marker("screen: map");
    ModalController::get().open(
        Modal::new(Map { first })
            .manual()
            .dismiss_on_backdrop(false)
            .dismiss_on_escape(false),
    );
}

/// How the maps were left on this device.
#[istmo::message]
#[derive(Debug, Default, Clone, PartialEq)]
struct LeftMaps {
    documents: LeftMap,
    collections: LeftMap,
}

#[istmo::message]
#[derive(Debug, Default, Clone, PartialEq)]
struct LeftMap {
    /// Offset and scale, when the user moved the map.
    view: Option<(f32, f32, f32)>,
    /// Shown as a list.
    list: bool,
}

impl Persisted for LeftMaps {
    const FILE: &'static str = "map-view.bin";
}

/// What the map of collections leaves out on this device.
#[istmo::message]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Quiet {
    /// Nothing the app would relate is drawn.
    suggestions: bool,
}

impl Persisted for Quiet {
    const FILE: &'static str = "map-quiet.bin";
}

impl LeftMap {
    /// Where `nav` is looking; subscribes the caller.
    fn of(nav: &stage::Navigator) -> Self {
        let view = nav.view();
        Self {
            view: nav.chosen().map(|_| (view.tx, view.ty, view.scale)),
            list: false,
        }
    }

    fn view(&self) -> Option<view::View> {
        self.view
            .filter(|(tx, ty, scale)| {
                tx.is_finite() && ty.is_finite() && scale.is_finite() && *scale > 0.0
            })
            .map(|(tx, ty, scale)| view::View { tx, ty, scale })
    }
}

/// How the maps are being left, written once when they close.
#[derive(Clone, Debug)]
struct Left(Rc<RefCell<LeftMaps>>);

impl PartialEq for Left {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

fn use_left() -> Left {
    let left = use_hook(|| {
        // Tests run at once over one scratch folder: each starts with a
        // map nobody has moved.
        let left = if cfg!(test) {
            LeftMaps::default()
        } else {
            LeftMaps::load()
        };
        Left(Rc::new(RefCell::new(left)))
    });
    let opened = use_hook(|| left.0.borrow().clone());
    let closing = left.clone();
    use_drop(move || {
        let left = closing.0.borrow();
        if *left != opened
            && let Err(err) = left.save()
        {
            tracing::warn!("map view: {err}");
        }
    });
    left
}

/// Goes from one map to the other. Only offered once there is a
/// collection to see.
#[derive(Clone, Copy, PartialEq)]
struct MapTabs {
    now: State<MapId>,
    offered: bool,
}

impl std::fmt::Debug for MapTabs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MapTabs")
            .field("offered", &self.offered)
            .finish_non_exhaustive()
    }
}

impl MapTabs {
    const ALL: [MapId; 2] = [MapId::Documents, MapId::Collections];

    fn switch(self) -> Option<Segmented> {
        let mut now = self.now;
        let at = Self::ALL.iter().position(|map| *map == *now.read());
        self.offered.then(|| {
            Segmented::new(
                [tr!("map-show-documents"), tr!("collections-kind-plural")],
                at.unwrap_or(0),
            )
            .on_select(move |i| {
                if let Some(map) = Self::ALL.get(i) {
                    now.set_if_modified(*map);
                }
            })
        })
    }

    /// The switch on its own row, under the header of a phone.
    fn row(self) -> Option<Rect> {
        let switch = self.switch()?.full_width();
        Some(
            rect()
                .width(Size::fill())
                .padding((0.0, documents::EDGE_COMPACT, 8.0, documents::EDGE_COMPACT))
                .child(switch),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Map {
    first: MapId,
}

impl Component for Map {
    #[sismo::function("map::map")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let size = *Platform::get().current_window().root_size.read();
        let insets = *crate::hooks::use_safe_area_insets().read();
        let first = self.first;
        let now = use_state(move || first);
        let left = use_left();
        let gathered = LibraryView::get().data().is_some_and(|data| {
            data.live_items()
                .any(|i| i.kind.is(crate::collections::KIND))
        });
        let tabs = MapTabs {
            now,
            offered: gathered || *now.read() == MapId::Collections,
        };
        let bottom_inset = insets.bottom;
        rect()
            .position(Position::new_absolute().top(0.0).left(0.0))
            .width(Size::px(size.width))
            .height(Size::px(size.height))
            .background(p.bg)
            .padding((insets.top, insets.right, 0.0, insets.left))
            .child(match *now.read() {
                MapId::Documents => {
                    rect()
                        .key("documents")
                        .expanded()
                        .child(documents::Documents {
                            bottom_inset,
                            left,
                            tabs,
                        })
                }
                MapId::Collections => {
                    rect()
                        .key("collections")
                        .expanded()
                        .child(collections::Collections {
                            bottom_inset,
                            left,
                            tabs,
                        })
                }
            })
    }
}
