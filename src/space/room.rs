//! How much room the panes on screen have, and where a document fits.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::library::{PaneId, SplitOrientation};

/// Smallest a pane is worth having.
pub const MIN_WIDTH: f32 = 420.0;
pub const MIN_HEIGHT: f32 = 320.0;
/// Room the divider between two panes takes.
pub const DIVIDER: f32 = 12.0;

/// Where a document goes, seen from a pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Spot {
    /// A tab more in it.
    #[default]
    Tab,
    /// A pane on its right.
    Beside,
    /// A pane under it.
    Below,
}

impl Spot {
    pub const ALL: [Self; 3] = [Self::Tab, Self::Beside, Self::Below];

    /// The split it takes, if any.
    #[must_use]
    pub const fn split(self) -> Option<SplitOrientation> {
        match self {
            Self::Tab => None,
            Self::Beside => Some(SplitOrientation::Horizontal),
            Self::Below => Some(SplitOrientation::Vertical),
        }
    }
}

/// The room of one pane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub width: f32,
    pub height: f32,
}

impl Room {
    /// Whether two panes fit in it, split along `orientation`.
    #[must_use]
    pub fn takes(self, orientation: SplitOrientation) -> bool {
        match orientation {
            SplitOrientation::Horizontal => self.width >= MIN_WIDTH.mul_add(2.0, DIVIDER),
            SplitOrientation::Vertical => self.height >= MIN_HEIGHT.mul_add(2.0, DIVIDER),
        }
    }

    /// Where a document asked for at `wanted` ends up: the other split
    /// when that one does not fit, a tab when neither does.
    #[must_use]
    pub fn landing(self, wanted: Spot) -> Spot {
        let order = match wanted {
            Spot::Tab => return Spot::Tab,
            Spot::Beside => [Spot::Beside, Spot::Below],
            Spot::Below => [Spot::Below, Spot::Beside],
        };
        order
            .into_iter()
            .find(|spot| spot.split().is_some_and(|o| self.takes(o)))
            .unwrap_or(Spot::Tab)
    }
}

/// What was measured on screen last.
#[derive(Default)]
struct Measured {
    panes: HashMap<PaneId, Room>,
    /// The whole mesa.
    desk: Option<Room>,
    /// One pane at a time: a phone.
    single: bool,
}

fn measured() -> MutexGuard<'static, Option<Measured>> {
    static MEASURED: Mutex<Option<Measured>> = Mutex::new(None);
    MEASURED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Pane `pane` is this big now.
pub fn note_pane(pane: PaneId, room: Room) {
    measured().get_or_insert_default().panes.insert(pane, room);
}

/// The whole mesa is this big now, and shows a `single` pane or all.
pub fn note_desk(room: Room, single: bool) {
    let mut held = measured();
    let held = held.get_or_insert_default();
    held.desk = Some(room);
    held.single = single;
}

/// Whether the screen shows one pane at a time.
#[must_use]
pub fn single() -> bool {
    measured().as_ref().is_some_and(|held| held.single)
}

/// Where a document asked for at `wanted` of `pane` ends up. A pane that
/// was never on screen is taken to be as big as the mesa.
#[must_use]
pub fn landing(pane: PaneId, wanted: Spot) -> Spot {
    let held = measured();
    let Some(held) = held.as_ref() else {
        return wanted;
    };
    if held.single {
        return Spot::Tab;
    }
    held.panes
        .get(&pane)
        .copied()
        .or(held.desk)
        .map_or(wanted, |room| room.landing(wanted))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_goes_where_it_fits() {
        let room = |width, height| Room { width, height };
        assert_eq!(room(1200.0, 400.0).landing(Spot::Beside), Spot::Beside);
        assert_eq!(room(1200.0, 400.0).landing(Spot::Below), Spot::Beside);
        assert_eq!(room(700.0, 900.0).landing(Spot::Beside), Spot::Below);
        assert_eq!(room(700.0, 500.0).landing(Spot::Beside), Spot::Tab);
        assert_eq!(room(2000.0, 2000.0).landing(Spot::Tab), Spot::Tab);
    }
}
