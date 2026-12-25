//! Choosing a place to cite on a copy of a canvas: a tap takes the point or
//! zone there, or drops a point; a loop makes a zone. Nothing else can be
//! picked or changed.

use super::select::hull;
use super::{Board, InputMode};
use crate::bookmark::{Bookmark, WorldPoint};
use crate::doc_op::DocOp;
use crate::ids::BookmarkId;
use crate::place::{Frame, Zone};

/// A place chosen, and what makes it when the canvas did not have it.
#[derive(Clone, Debug, PartialEq)]
pub enum Chosen {
    Kept { id: BookmarkId, zone: bool },
    Point(Bookmark),
    Zone(Zone),
}

impl Chosen {
    #[must_use]
    pub const fn id(&self) -> BookmarkId {
        match self {
            Self::Kept { id, .. } => *id,
            Self::Point(point) => point.id,
            Self::Zone(zone) => zone.id,
        }
    }

    #[must_use]
    pub const fn is_zone(&self) -> bool {
        matches!(self, Self::Zone(_) | Self::Kept { zone: true, .. })
    }

    /// What the canvas has to apply to have it.
    #[must_use]
    pub fn into_op(self) -> Option<DocOp> {
        match self {
            Self::Kept { .. } => None,
            Self::Point(bookmark) => Some(DocOp::AddBookmark { bookmark }),
            Self::Zone(zone) => Some(DocOp::PutZone { zone }),
        }
    }
}

/// The choice in progress.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Choosing {
    /// The place made for it, replaced by the next one.
    made: Option<BookmarkId>,
}

impl Board {
    /// From now on this board, a copy, only chooses places.
    #[sismo::function("choose::start")]
    pub fn start_choosing(&mut self) {
        self.set_input_mode(InputMode::Lasso);
        self.set_finger_draws(true);
        self.choosing = Some(Choosing::default());
    }

    #[must_use]
    pub const fn is_choosing(&self) -> bool {
        self.choosing.is_some()
    }

    /// Whether presses may hold the picked place: while choosing, only one
    /// made for it.
    pub(super) fn may_hold_place(&self) -> bool {
        self.choosing
            .is_none_or(|choosing| choosing.made.is_some() && choosing.made == self.picked_place())
    }

    /// What is chosen right now.
    #[must_use]
    #[sismo::function("choose::chosen")]
    pub fn chosen(&self) -> Option<Chosen> {
        let made = self.choosing?.made;
        let id = self.picked_place()?;
        let is_new = made == Some(id);
        if let Some(zone) = self.doc.zone(id) {
            return Some(if is_new {
                Chosen::Zone(zone.clone())
            } else {
                Chosen::Kept { id, zone: true }
            });
        }
        let point = self.doc.bookmark(id)?;
        Some(if is_new {
            Chosen::Point(point.clone())
        } else {
            Chosen::Kept { id, zone: false }
        })
    }

    /// Drop the place made before, unless it is `keep`.
    fn forget_made(&mut self, keep: Option<BookmarkId>) {
        let Some(id) = self
            .choosing
            .as_mut()
            .and_then(|choosing| choosing.made.take_if(|made| Some(*made) != keep))
        else {
            return;
        };
        let op = if self.doc.zone(id).is_some() {
            DocOp::DeleteZone { id }
        } else {
            DocOp::DeleteBookmark { id }
        };
        self.apply_ops_as_one(vec![op]);
    }

    /// A tap at the surface point while choosing.
    #[sismo::function("choose::tap")]
    pub(super) fn choose_at(&mut self, at: (f32, f32)) {
        if self.pick_place_at(at) {
            self.forget_made(self.picked_place());
            return;
        }
        self.unpick();
        self.forget_made(None);
        let (x, y) = self.screen_to_world(at.0, at.1);
        if let Some(id) = self.put_point(WorldPoint::new(x, y)) {
            self.pick_place(id);
            self.choosing = Some(Choosing { made: Some(id) });
        }
        self.notify();
    }

    /// The loop `path` (world) closed while choosing: a zone around what it
    /// holds, or as big as the loop on blank paper.
    #[sismo::function("choose::loop")]
    pub(super) fn choose_around(&mut self, path: &[(f32, f32)]) {
        self.forget_made(None);
        let frame = self
            .box_enclosed_by(path)
            .or_else(|| hull(path.iter().copied()).map(Frame::from));
        let before = self.doc.zones().len();
        if let Some(id) = frame.and_then(|frame| self.put_zone_around(frame))
            // One already there is only picked.
            && self.doc.zones().len() > before
        {
            self.choosing = Some(Choosing { made: Some(id) });
        }
        self.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::super::{HeldTool, Pointer};
    use super::*;
    use crate::brush::InkPoint;

    fn at(x: f32, y: f32) -> InkPoint {
        InkPoint::new(x, y, 128, 0, 8_000)
    }

    fn drag(board: &mut Board, path: &[(f32, f32)]) {
        let (first, last) = (path[0], path[path.len() - 1]);
        board.press_down(Pointer::Mouse, HeldTool::Own, at(first.0, first.1));
        for (x, y) in &path[1..] {
            board.press_move(Pointer::Mouse, at(*x, *y));
        }
        board.press_up(Pointer::Mouse, last);
    }

    fn choosing() -> Board {
        let mut board = Board::default();
        board.start_choosing();
        board
    }

    const LOOP: [(f32, f32); 5] = [
        (100.0, 100.0),
        (300.0, 100.0),
        (300.0, 260.0),
        (100.0, 260.0),
        (100.0, 105.0),
    ];

    #[test]
    fn a_tap_drops_one_point_and_the_next_one_replaces_it() {
        let mut board = choosing();
        drag(&mut board, &[(200.0, 200.0)]);
        let first = board.chosen().expect("a point");
        assert!(!first.is_zone());
        drag(&mut board, &[(500.0, 400.0)]);
        let second = board.chosen().expect("another");
        assert_ne!(first.id(), second.id());
        assert_eq!(board.doc().bookmarks().len(), 1);
        assert!(matches!(second.into_op(), Some(DocOp::AddBookmark { .. })));
    }

    #[test]
    fn a_loop_makes_a_zone_and_a_tap_after_it_leaves_only_the_point() {
        let mut board = choosing();
        drag(&mut board, &LOOP);
        let chosen = board.chosen().expect("a zone");
        assert!(chosen.is_zone());
        assert!(matches!(chosen.into_op(), Some(DocOp::PutZone { .. })));
        drag(&mut board, &[(600.0, 500.0)]);
        assert!(board.doc().zones().is_empty());
        assert_eq!(board.doc().bookmarks().len(), 1);
    }

    #[test]
    fn a_place_the_canvas_has_is_taken_as_it_is_and_cannot_be_moved() {
        let mut board = Board::default();
        let kept = board
            .put_zone_around(Frame::between((100.0, 100.0), (300.0, 260.0)))
            .expect("a zone");
        board.clear_selection();
        board.start_choosing();
        let before = board.doc().zone(kept).cloned();
        drag(&mut board, &[(100.0, 100.0)]);
        let chosen = board.chosen().expect("the zone");
        assert_eq!(
            chosen,
            Chosen::Kept {
                id: kept,
                zone: true
            }
        );
        assert_eq!(chosen.into_op(), None);
        drag(
            &mut board,
            &[(100.0, 100.0), (140.0, 150.0), (180.0, 190.0)],
        );
        assert_eq!(board.doc().zone(kept).cloned(), before);
    }

    #[test]
    fn a_canvas_that_cannot_change_offers_only_what_it_has() {
        let mut board = choosing();
        board.set_read_only(true);
        drag(&mut board, &[(200.0, 200.0)]);
        drag(&mut board, &LOOP);
        assert_eq!(board.chosen(), None);
    }
}
