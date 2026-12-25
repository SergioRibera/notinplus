//! Cards the user put somewhere, on any map.

use std::collections::HashSet;

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::{Toast, ToastTone, Toasts};

use super::scene::Key;
use super::stage::Navigator;
use crate::library::places::{self, MapId};

/// Moves the cards of a map and keeps where they are.
#[derive(Clone, PartialEq)]
pub(super) struct Placing {
    map: MapId,
    nav: Navigator,
    /// Bumped when cards are put somewhere else.
    arranged: State<u64>,
}

impl std::fmt::Debug for Placing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Placing")
            .field("map", &self.map)
            .finish_non_exhaustive()
    }
}

/// The places of `map`, seen through `nav`.
pub(super) fn use_placing(map: MapId, nav: &Navigator) -> Placing {
    Placing {
        map,
        nav: nav.clone(),
        arranged: use_state(|| 0),
    }
}

impl Placing {
    /// Run the caller again when cards are put somewhere else.
    pub(super) fn watch(&self) {
        self.arranged.read();
    }

    /// Keep a card where it was dropped, and with the first one all the
    /// others where they are, so none moves by itself later.
    #[sismo::function("map::place")]
    pub(super) fn place(&self, corners: &[(Key, (f32, f32))], key: Key, corner: (f32, f32)) {
        let known: HashSet<Key> = places::of(self.map)
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        let settle = corners
            .iter()
            .filter(|(other, _)| *other != key && !known.contains(other))
            .map(|&(other, at)| (other, Some(at)));
        self.arrange(settle.chain([(key, Some(corner))]));
    }

    fn arrange(&self, to: impl IntoIterator<Item = (Key, Option<(f32, f32)>)>) {
        if let Err(err) = places::put(self.map, to) {
            tracing::error!("map places: {err}");
            Toasts::get().show(Toast::new(tr!("map-places-failed")).tone(ToastTone::Error));
        }
        let mut arranged = self.arranged;
        let next = arranged.peek().wrapping_add(1);
        arranged.set(next);
    }

    /// Let the app set the map out again; the toast brings back what
    /// was there.
    #[sismo::function("map::tidy")]
    pub(super) fn tidy(&self) {
        let before = places::of(self.map);
        self.arrange(before.iter().map(|&(key, _)| (key, None)));
        self.nav.fit();
        if before.is_empty() {
            return;
        }
        let placing = self.clone();
        Toasts::get().show(
            Toast::new(tr!("map-tidied")).action(tr!("map-undo"), move |()| {
                placing.arrange(before.iter().map(|&(key, at)| (key, Some(at))));
            }),
        );
    }
}
