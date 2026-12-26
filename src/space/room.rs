//! How much room the panes on screen have, and where a document fits.

use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::library::{Pane, PaneId, PaneLayout, SplitOrientation, SplitSide};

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

/// A mesa as it shows in the room there is. The arrangement the user
/// made is never touched: with more room it is all back.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    Pane {
        pane: Pane,
        room: Room,
    },
    Split {
        /// Where the split is in the user's arrangement.
        path: Vec<SplitSide>,
        orientation: SplitOrientation,
        ratio: f32,
        /// The shares of the first side that leave both big enough.
        range: (f32, f32),
        first: Box<Self>,
        second: Box<Self>,
    },
}

/// Least room `layout` needs to show whole.
fn needed(layout: &PaneLayout) -> Room {
    match layout {
        PaneLayout::Leaf(_) => Room {
            width: MIN_WIDTH,
            height: MIN_HEIGHT,
        },
        PaneLayout::Split {
            orientation,
            first,
            second,
            ..
        } => along(*orientation, needed(first), needed(second)),
    }
}

/// Least room of two sides next to each other along `orientation`.
fn along(orientation: SplitOrientation, first: Room, second: Room) -> Room {
    match orientation {
        SplitOrientation::Horizontal => Room {
            width: first.width + second.width + DIVIDER,
            height: first.height.max(second.height),
        },
        SplitOrientation::Vertical => Room {
            width: first.width.max(second.width),
            height: first.height + second.height + DIVIDER,
        },
    }
}

const fn turned(orientation: SplitOrientation) -> SplitOrientation {
    match orientation {
        SplitOrientation::Horizontal => SplitOrientation::Vertical,
        SplitOrientation::Vertical => SplitOrientation::Horizontal,
    }
}

impl Shown {
    /// `layout` in `room`. A split that does not fit turns the other
    /// way; when it does not fit like that either, only the side with
    /// the pane in use shows.
    #[must_use]
    pub fn of(layout: &PaneLayout, room: Room, used: Option<PaneId>) -> Self {
        Self::at(layout, room, used, Vec::new())
    }

    /// Only the pane in use, for screens that show one at a time.
    #[must_use]
    pub fn only(pane: &Pane, room: Room) -> Self {
        Self::Pane {
            pane: pane.clone(),
            room,
        }
    }

    fn at(layout: &PaneLayout, room: Room, used: Option<PaneId>, path: Vec<SplitSide>) -> Self {
        let (orientation, ratio, first, second) = match layout {
            PaneLayout::Leaf(pane) => return Self::only(pane, room),
            PaneLayout::Split {
                orientation,
                ratio,
                first,
                second,
            } => (*orientation, *ratio, first, second),
        };
        let child = |side: SplitSide| {
            let mut path = path.clone();
            path.push(side);
            path
        };
        let (min_first, min_second) = (needed(first), needed(second));
        let fits = |way: &SplitOrientation| {
            let least = along(*way, min_first, min_second);
            least.width <= room.width && least.height <= room.height
        };
        let Some(orientation) = [orientation, turned(orientation)].into_iter().find(fits) else {
            // Its own splits may still have to give way.
            let in_second = used.is_some_and(|id| second.find_leaf(id).is_some());
            return if in_second {
                Self::at(second, room, used, child(SplitSide::Second))
            } else {
                Self::at(first, room, used, child(SplitSide::First))
            };
        };
        let (length, least_first, least_second) = match orientation {
            SplitOrientation::Horizontal => (room.width, min_first.width, min_second.width),
            SplitOrientation::Vertical => (room.height, min_first.height, min_second.height),
        };
        let length = length - DIVIDER;
        let range = (least_first / length, 1.0 - least_second / length);
        let ratio = ratio.clamp(range.0, range.1.max(range.0));
        let side = |share: f32| match orientation {
            SplitOrientation::Horizontal => Room {
                width: length * share,
                ..room
            },
            SplitOrientation::Vertical => Room {
                height: length * share,
                ..room
            },
        };
        Self::Split {
            orientation,
            ratio,
            range,
            first: Box::new(Self::at(first, side(ratio), used, child(SplitSide::First))),
            second: Box::new(Self::at(
                second,
                side(1.0 - ratio),
                used,
                child(SplitSide::Second),
            )),
            path,
        }
    }

    /// The panes in it with their room, in reading order.
    #[must_use]
    pub fn panes(&self) -> Vec<(PaneId, Room)> {
        match self {
            Self::Pane { pane, room } => vec![(pane.id, *room)],
            Self::Split { first, second, .. } => {
                let mut panes = first.panes();
                panes.extend(second.panes());
                panes
            }
        }
    }
}

/// What is on screen now.
#[derive(Default)]
struct OnScreen {
    panes: Vec<(PaneId, Room)>,
    /// The whole mesa.
    desk: Option<Room>,
    /// One pane at a time: a phone.
    single: bool,
}

fn on_screen() -> MutexGuard<'static, OnScreen> {
    static ON_SCREEN: Mutex<OnScreen> = Mutex::new(OnScreen {
        panes: Vec::new(),
        desk: None,
        single: false,
    });
    ON_SCREEN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The mesa shows `shown` in `desk`, a `single` pane at a time or all.
pub fn note(desk: Room, single: bool, shown: &Shown) {
    *on_screen() = OnScreen {
        panes: shown.panes(),
        desk: Some(desk),
        single,
    };
}

/// Whether the screen shows one pane at a time.
#[must_use]
pub fn single() -> bool {
    on_screen().single
}

/// Where a document asked for at `wanted` of `pane` ends up. A pane that
/// is not on screen is taken to be as big as the mesa.
#[must_use]
pub fn landing(pane: PaneId, wanted: Spot) -> Spot {
    let held = on_screen();
    if held.single {
        return Spot::Tab;
    }
    held.panes
        .iter()
        .find(|(id, _)| *id == pane)
        .map(|(_, room)| *room)
        .or(held.desk)
        .map_or(wanted, |room| room.landing(wanted))
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn room(width: f32, height: f32) -> Room {
        Room { width, height }
    }

    #[test]
    fn a_document_goes_where_it_fits() {
        assert_eq!(room(1200.0, 400.0).landing(Spot::Beside), Spot::Beside);
        assert_eq!(room(1200.0, 400.0).landing(Spot::Below), Spot::Beside);
        assert_eq!(room(700.0, 900.0).landing(Spot::Beside), Spot::Below);
        assert_eq!(room(700.0, 500.0).landing(Spot::Beside), Spot::Tab);
        assert_eq!(room(2000.0, 2000.0).landing(Spot::Tab), Spot::Tab);
    }

    #[test]
    fn panes_turn_or_fold_when_they_do_not_fit() {
        let (left, right) = (PaneId([1; 16]), PaneId([2; 16]));
        let layout = PaneLayout::Split {
            orientation: SplitOrientation::Horizontal,
            ratio: 0.1,
            first: Box::new(PaneLayout::leaf(left)),
            second: Box::new(PaneLayout::leaf(right)),
        };
        let wide = Shown::of(&layout, room(1200.0, 800.0), None);
        assert!(matches!(
            wide,
            Shown::Split {
                orientation: SplitOrientation::Horizontal,
                ..
            }
        ));
        // Kept narrower than a pane is worth, it gets what it needs.
        assert!(wide.panes()[0].1.width >= MIN_WIDTH - 0.5);

        let tall = Shown::of(&layout, room(800.0, 1100.0), None);
        assert!(matches!(
            tall,
            Shown::Split {
                orientation: SplitOrientation::Vertical,
                ..
            }
        ));

        let small = Shown::of(&layout, room(800.0, 500.0), Some(right));
        assert_eq!(small.panes(), [(right, room(800.0, 500.0))]);
    }
}
