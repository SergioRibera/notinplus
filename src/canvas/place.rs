//! Points and zones on the canvas: making them, picking the one tapped,
//! changing it and going to it.
//!
//! A picked place is not a selection: picking one lets go of the other.
//! Canvases over a document (the pages of a PDF) keep points only, and
//! open their note when one is tapped.

use std::cell::RefCell;
use std::time::Instant;

use freya_canvas_bg::AttributionMode;

use super::select::{Reshape, Selection};
use super::surface::AnchorSourceRef;
use super::{Board, Bounds, Viewport};
use crate::bookmark::{Bookmark, Rgba, StrokeAnchor, WorldPoint};
use crate::doc_op::DocOp;
use crate::ids::BookmarkId;
use crate::place::{Frame, Trace, Zone};

mod paint;

pub(super) use paint::paint_number;

/// How near a tap has to land to be on a point (surface pixels).
const TAP_RADIUS: f32 = 20.0;
/// World distance at which a new point sticks to a stroke and follows it.
const STICKY_RADIUS: f32 = 40.0;
/// Room a zone leaves around what it was made for (world).
pub(super) const ZONE_ROOM: f32 = 14.0;
/// How near a press has to land to hold a corner or the border of the
/// picked zone (surface pixels).
const GRIP_REACH: f32 = 16.0;
const EDGE_REACH: f32 = 8.0;
/// Zoom under which places lose their names and get smaller.
const FAR: f32 = 0.45;
/// Zoom a point is shown at, at least, when something leads to it.
const NEAR: f32 = 0.6;
/// Longest name taken from the text inside a zone.
const NAME_MAX: usize = 48;

/// What the UI should open for a place, once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Its note.
    Note(BookmarkId),
    /// Its name and colour, to cite it.
    Card(BookmarkId),
}

/// The picked place as the UI shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picked {
    pub id: BookmarkId,
    /// What it takes of the surface, in pixels.
    pub bounds: Bounds,
}

/// Name, note and colour of a place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlaceFace {
    pub name: String,
    /// Markdown.
    pub note: String,
    pub color: Option<Rgba>,
    pub zone: bool,
}

/// Where the picked place is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grip {
    /// All of it.
    Whole,
    /// A corner of a zone, clockwise from the top left.
    Corner(usize),
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    id: BookmarkId,
    grip: Grip,
    /// Surface point it started at.
    start: (f32, f32),
    /// World offset so far; `None` until it really moves.
    by: Option<(f32, f32)>,
}

/// A place something led to, while it still shows it.
#[derive(Clone, Copy, Debug)]
struct Arrival {
    id: BookmarkId,
    since: Instant,
}

/// Places as the UI reaches them.
#[derive(Default)]
pub(super) struct Places {
    /// The page a point sits on, for canvases over a document.
    source: Option<AnchorSourceRef>,
    asked: Option<Ask>,
    picked: Option<BookmarkId>,
    drag: Option<Drag>,
    arrival: Option<Arrival>,
    hidden: bool,
    /// The last describe, and how deep the undo stack was after it: typing
    /// a name undoes in one go, with the place it was given to if it is new.
    described: Option<(BookmarkId, usize)>,
    /// When ink last went down, to let names come back after writing.
    inked: Option<Instant>,
    /// Which side of its point each name is on.
    sides: RefCell<paint::Sides>,
}

impl std::fmt::Debug for Places {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Places")
            .field("picked", &self.picked)
            .field("asked", &self.asked)
            .field("hidden", &self.hidden)
            .finish_non_exhaustive()
    }
}

/// `frame` after `by`: the box around where its corners go.
fn carried(frame: Frame, by: &Reshape) -> Frame {
    let corners = [
        (frame.x0, frame.y0),
        (frame.x1, frame.y0),
        (frame.x1, frame.y1),
        (frame.x0, frame.y1),
    ]
    .map(|corner| by.point(corner));
    let first = Frame::between(corners[0], corners[2]);
    let second = Frame::between(corners[1], corners[3]);
    Frame {
        x0: first.x0.min(second.x0),
        y0: first.y0.min(second.y0),
        x1: first.x1.max(second.x1),
        y1: first.y1.max(second.y1),
    }
}

/// `frame` with `grip` pulled by `(dx, dy)`.
fn pulled(frame: Frame, grip: Grip, (dx, dy): (f32, f32)) -> Frame {
    let Frame { x0, y0, x1, y1 } = frame;
    match grip {
        Grip::Whole => Frame {
            x0: x0 + dx,
            y0: y0 + dy,
            x1: x1 + dx,
            y1: y1 + dy,
        },
        Grip::Corner(index) => {
            let (held, across) = match index {
                0 => ((x0, y0), (x1, y1)),
                1 => ((x1, y0), (x0, y1)),
                2 => ((x1, y1), (x0, y0)),
                _ => ((x0, y1), (x1, y0)),
            };
            Frame::between((held.0 + dx, held.1 + dy), across).at_least()
        }
    }
}

const fn within(b: Bounds, x: f32, y: f32) -> bool {
    x >= b.0 && x <= b.2 && y >= b.1 && y <= b.3
}

impl Board {
    pub(super) fn set_point_source(&mut self, source: Option<AnchorSourceRef>) {
        self.places.source = source;
    }

    /// Whether places here have names, zones and citations: not over the
    /// pages of a document, which is what gets cited there.
    #[must_use]
    pub fn cites_places(&self) -> bool {
        self.background().attribution_mode() != AttributionMode::PerPage
    }

    /// Have the UI open `ask`.
    pub fn ask(&mut self, ask: Ask) {
        self.places.asked = Some(ask);
        self.notify();
    }

    /// What the UI should open, once.
    pub const fn take_asked(&mut self) -> Option<Ask> {
        self.places.asked.take()
    }

    /// Whether points and zones are hidden.
    #[must_use]
    pub const fn places_hidden(&self) -> bool {
        self.places.hidden
    }

    /// Hide points and zones, or show them again.
    pub fn set_places_hidden(&mut self, hidden: bool) {
        if self.places.hidden == hidden {
            return;
        }
        self.places.hidden = hidden;
        if hidden {
            self.unpick();
        }
        self.notify();
    }

    /// Whether there is any point or zone.
    #[must_use]
    pub fn has_places(&self) -> bool {
        self.doc.place_ids().next().is_some()
    }

    /// The place whose card and actions show.
    #[must_use]
    pub const fn picked_place(&self) -> Option<BookmarkId> {
        self.places.picked
    }

    /// The picked place and where it is, while nothing drags it.
    #[must_use]
    #[sismo::function("place::picked_on_screen")]
    pub fn picked_on_screen(&self) -> Option<Picked> {
        let id = self.places.picked?;
        if self.places.drag.is_some_and(|drag| drag.by.is_some()) {
            return None;
        }
        Some(Picked {
            id,
            bounds: self.place_screen_bounds(id)?,
        })
    }

    /// What place `id` takes of the surface.
    #[must_use]
    pub fn place_screen_bounds(&self, id: BookmarkId) -> Option<Bounds> {
        if let Some(zone) = self.doc.zone(id) {
            return Some(self.frame_on_screen(zone.frame));
        }
        let (x, y) = self.point_on_screen(self.doc.bookmark(id)?);
        Some(paint::point_bounds((x, y)))
    }

    fn frame_on_screen(&self, frame: Frame) -> Bounds {
        let (x0, y0) = self.world_to_screen(frame.x0, frame.y0);
        let (x1, y1) = self.world_to_screen(frame.x1, frame.y1);
        (x0, y0, x1, y1)
    }

    fn point_on_screen(&self, point: &Bookmark) -> (f32, f32) {
        let world = self.bookmark_world_position(point);
        self.world_to_screen(world.x, world.y)
    }

    /// Pick `id`, letting go of what was selected.
    #[sismo::function("place::pick")]
    pub fn pick_place(&mut self, id: BookmarkId) {
        if self.places.picked == Some(id) {
            return;
        }
        self.drop_selection();
        self.places.picked = Some(id);
        self.notify();
    }

    /// Let go of the picked place.
    pub(super) fn unpick(&mut self) {
        self.places.drag = None;
        if self.places.picked.take().is_some() {
            self.notify();
        }
    }

    /// Forget what is gone: an undo or another device may have removed it.
    pub(super) fn settle_places(&mut self) {
        let here = |id: BookmarkId| self.doc.bookmark(id).is_some() || self.doc.zone(id).is_some();
        if self.places.picked.is_some_and(|id| !here(id)) {
            self.places.picked = None;
            self.places.drag = None;
        }
    }

    pub(super) const fn forget_picked(&mut self) {
        self.places.picked = None;
        self.places.drag = None;
        self.places.arrival = None;
        self.places.described = None;
    }

    /// The point or zone at the surface point: a drop, a name or a corner.
    #[must_use]
    #[sismo::function("place::at")]
    pub fn place_at(&self, (x, y): (f32, f32)) -> Option<BookmarkId> {
        if self.places.hidden {
            return None;
        }
        let point = self
            .doc
            .bookmarks()
            .iter()
            .map(|point| {
                let (px, py) = self.point_on_screen(point);
                (paint::from_drop((x - px, y - py)), point.id)
            })
            .filter(|(away, _)| *away <= TAP_RADIUS)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, id)) = point {
            return Some(id);
        }
        let far = self.places_far();
        self.doc
            .zones()
            .iter()
            .rev()
            .find(|zone| {
                let b = self.frame_on_screen(zone.frame);
                (!far && within(paint::tab_bounds(b, &zone.name), x, y))
                    || paint::on_corners(b, (x, y), far)
            })
            .map(|zone| zone.id)
    }

    fn places_far(&self) -> bool {
        self.viewport.scale < FAR
    }

    /// Pick the place at the surface point, or ask for its note where
    /// places are not cited; `false` when there is none.
    pub(super) fn pick_place_at(&mut self, at: (f32, f32)) -> bool {
        let Some(id) = self.place_at(at) else {
            return false;
        };
        if self.cites_places() {
            self.pick_place(id);
        } else {
            self.places.asked = Some(Ask::Note(id));
        }
        self.notify();
        true
    }

    /// Where a press at the surface point holds the picked place.
    fn place_grip_at(&self, (x, y): (f32, f32)) -> Option<(BookmarkId, Grip)> {
        let id = self
            .places
            .picked
            .filter(|_| !self.is_read_only() && self.may_hold_place())?;
        if let Some(point) = self.doc.bookmark(id) {
            let (px, py) = self.point_on_screen(point);
            return (paint::from_drop((x - px, y - py)) <= TAP_RADIUS).then_some((id, Grip::Whole));
        }
        let b = self.frame_on_screen(self.doc.zone(id)?.frame);
        let corner = [(b.0, b.1), (b.2, b.1), (b.2, b.3), (b.0, b.3)]
            .into_iter()
            .enumerate()
            .map(|(index, (cx, cy))| ((x - cx).hypot(y - cy), index))
            .filter(|(away, _)| *away <= GRIP_REACH)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, index)) = corner {
            return Some((id, Grip::Corner(index)));
        }
        let outer = (
            b.0 - EDGE_REACH,
            b.1 - EDGE_REACH,
            b.2 + EDGE_REACH,
            b.3 + EDGE_REACH,
        );
        let inner = (
            b.0 + EDGE_REACH,
            b.1 + EDGE_REACH,
            b.2 - EDGE_REACH,
            b.3 - EDGE_REACH,
        );
        (within(outer, x, y) && !within(inner, x, y)).then_some((id, Grip::Whole))
    }

    /// Whether a press at the surface point holds the picked place.
    pub(super) fn holds_place(&self, at: (f32, f32)) -> bool {
        self.place_grip_at(at).is_some()
    }

    pub(super) fn place_down(&mut self, at: (f32, f32)) {
        self.places.drag = self.place_grip_at(at).map(|(id, grip)| Drag {
            id,
            grip,
            start: at,
            by: None,
        });
    }

    pub(super) fn place_move(&mut self, (x, y): (f32, f32)) {
        let scale = self.viewport.scale.max(f32::EPSILON);
        let Some(drag) = self.places.drag.as_mut() else {
            return;
        };
        let (dx, dy) = (x - drag.start.0, y - drag.start.1);
        if drag.by.is_none() && dx.hypot(dy) <= super::select::DRAG_SLOP {
            return;
        }
        drag.by = Some((dx / scale, dy / scale));
        self.notify();
    }

    /// The press on the picked place lifted: it stays where it was taken.
    #[sismo::function("place::up")]
    pub(super) fn place_up(&mut self) {
        let Some(Drag {
            id,
            grip,
            by: Some(by),
            ..
        }) = self.places.drag.take()
        else {
            return;
        };
        let now = crate::format::now();
        // Read again: another device may have changed it meanwhile.
        if let Some(zone) = self.doc.zone(id) {
            let zone = Zone {
                frame: pulled(zone.frame, grip, by),
                updated_at: now,
                ..zone.clone()
            };
            self.apply_ops_as_one(vec![DocOp::PutZone { zone }]);
        } else if let Some(point) = self.doc.bookmark(id) {
            let at = self.bookmark_world_position(point);
            let at = WorldPoint::new(at.x + by.0, at.y + by.1);
            let point = Bookmark {
                anchor: at,
                stuck_to: self.resolve_sticky(at, STICKY_RADIUS),
                updated_at: now,
                ..point.clone()
            };
            self.apply_ops_as_one(vec![
                DocOp::DeleteBookmark { id },
                DocOp::AddBookmark { bookmark: point },
            ]);
        }
        self.notify();
    }

    pub(super) fn place_cancel(&mut self) {
        if self.places.drag.take().is_some() {
            self.notify();
        }
    }

    /// Drop a point with its tip at `(wx, wy)` (world) and ask the UI to
    /// open it. The tool used before comes back once it is let go.
    #[sismo::function("place::drop_point")]
    pub fn drop_point(&mut self, (wx, wy): (f32, f32)) {
        if self.is_read_only() {
            return;
        }
        let refs = self
            .places
            .source
            .as_ref()
            .filter(|_| !self.cites_places())
            .and_then(|source| Some(vec![source(self.background().locate(wx, wy)?)]))
            .unwrap_or_default();
        let id = self.add_bookmark_with_refs(
            WorldPoint::new(wx, wy),
            STICKY_RADIUS,
            crate::format::now(),
            refs,
        );
        self.point_dropped();
        self.places.asked = Some(if self.cites_places() {
            self.made(id);
            Ask::Card(id)
        } else {
            Ask::Note(id)
        });
        self.set_places_hidden(false);
        self.settle_hand();
        self.notify();
    }

    /// Put a point with its tip at `at`, stuck to the stroke under it.
    pub(super) fn put_point(&mut self, at: WorldPoint) -> Option<BookmarkId> {
        (!self.is_read_only()).then(|| {
            self.add_bookmark_with_refs(at, STICKY_RADIUS, crate::format::now(), Vec::new())
        })
    }

    /// Add a place made on a copy of this canvas.
    #[sismo::function("place::add")]
    pub fn add_place(&mut self, op: DocOp) {
        if self.is_read_only() {
            return;
        }
        self.apply_ops_as_one(vec![op]);
        self.set_places_hidden(false);
        self.notify();
    }

    /// `id` was just made: it shows picked, and its first name undoes with
    /// it.
    fn made(&mut self, id: BookmarkId) {
        self.pick_place(id);
        self.places.described = Some((id, self.undo_depth()));
    }

    /// Make what is selected a zone, fitted to it and called like the text
    /// inside, and pick it. The zone it already is, if there is one.
    #[sismo::function("place::zone_from_selection")]
    pub fn zone_from_selection(&mut self) -> Option<BookmarkId> {
        let frame = Frame::from(self.selection()?.bounds);
        self.put_zone_around(frame.grown(ZONE_ROOM))
    }

    /// Make `frame` a zone and pick it.
    #[sismo::function("place::put_zone_around")]
    pub fn put_zone_around(&mut self, frame: Frame) -> Option<BookmarkId> {
        if !self.cites_places() {
            return None;
        }
        let frame = frame.checked()?.at_least();
        self.set_places_hidden(false);
        let same = self.doc.zones().iter().find(|zone| {
            let (a, b) = (zone.frame.bounds(), frame.bounds());
            [a.0 - b.0, a.1 - b.1, a.2 - b.2, a.3 - b.3]
                .iter()
                .all(|side| side.abs() < 1.0)
        });
        if let Some(id) = same.map(|zone| zone.id) {
            self.pick_place(id);
            return Some(id);
        }
        if self.is_read_only() {
            return None;
        }
        let now = crate::format::now();
        let id = BookmarkId::new_v4();
        let zone = Zone {
            id,
            frame,
            name: self.words_in(frame).unwrap_or_default(),
            note: String::new(),
            color: None,
            created_at: now,
            updated_at: now,
        };
        self.apply_ops_as_one(vec![DocOp::PutZone { zone }]);
        self.made(id);
        Some(id)
    }

    /// First words written inside `frame`, reading from the top.
    fn words_in(&self, frame: Frame) -> Option<String> {
        let words = self
            .doc
            .layers
            .iter()
            .filter(|layer| layer.visible)
            .flat_map(|layer| &layer.texts)
            .filter_map(|text| {
                let (x, y) = text.frame.center(self.text_height(text.id));
                let line = crate::plugins::builtin::canvas::first_line(&text.markdown)?;
                within(frame.bounds(), x, y).then_some((y, line))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))?
            .1;
        let plain: String = words
            .chars()
            .filter(|c| !matches!(c, '*' | '_' | '`' | '[' | ']'))
            .take(NAME_MAX)
            .collect();
        let plain = plain.trim();
        (!plain.is_empty()).then(|| plain.to_owned())
    }

    /// Name, note and colour of place `id`.
    #[must_use]
    pub fn place_face(&self, id: BookmarkId) -> Option<PlaceFace> {
        if let Some(zone) = self.doc.zone(id) {
            return Some(PlaceFace {
                name: zone.name.clone(),
                note: zone.note.clone(),
                color: zone.color,
                zone: true,
            });
        }
        let point = self.doc.bookmark(id)?;
        Some(PlaceFace {
            name: self.doc.point_name(id).unwrap_or_default().to_owned(),
            note: point.body.clone(),
            color: point.color,
            zone: false,
        })
    }

    /// Give place `id` the name, note and colour of `face`. Changes to the
    /// same place in a row undo together, and with it when it is new.
    #[sismo::function("place::describe")]
    pub fn describe_place(&mut self, id: BookmarkId, face: PlaceFace) {
        if self.is_read_only() || self.place_face(id).is_none_or(|now| now == face) {
            return;
        }
        let now = crate::format::now();
        let mut ops = Vec::new();
        if let Some(zone) = self.doc.zone(id) {
            ops.push(DocOp::PutZone {
                zone: Zone {
                    name: face.name,
                    note: face.note,
                    color: face.color,
                    updated_at: now,
                    ..zone.clone()
                },
            });
        } else if let Some(point) = self.doc.bookmark(id) {
            if self.doc.point_name(id).unwrap_or_default() != face.name {
                ops.push(DocOp::NamePoint {
                    id,
                    name: face.name,
                });
            }
            // Also when only the name changed, so it counts as recent.
            ops.push(DocOp::UpdateBookmark {
                id,
                body: face.note,
                refs: point.refs.clone(),
                color: face.color,
                updated_at: now,
            });
        }
        let going_on = self.redo_depth() == 0
            && self.undo_depth() > 0
            && self.places.described == Some((id, self.undo_depth()));
        if going_on {
            self.amend_with(ops);
        } else {
            self.apply_ops_as_one(ops);
        }
        self.places.described = Some((id, self.undo_depth()));
    }

    /// The card of a place closed: what comes next undoes apart.
    pub const fn end_describing(&mut self) {
        self.places.described = None;
    }

    /// Remove place `id`. What it was called and where it was stays, for
    /// the documents that cite it.
    #[sismo::function("place::delete")]
    pub fn delete_place(&mut self, id: BookmarkId) -> bool {
        if self.is_read_only() {
            return false;
        }
        let title = |name: &str, note: &str| {
            if name.is_empty() {
                crate::plugins::builtin::canvas::first_line(note).unwrap_or_default()
            } else {
                name.to_owned()
            }
        };
        let ops = if let Some(zone) = self.doc.zone(id) {
            let trace = Trace {
                name: title(&zone.name, &zone.note),
                frame: zone.frame,
            };
            vec![
                DocOp::SetTrace {
                    id,
                    trace: Some(trace),
                },
                DocOp::DeleteZone { id },
            ]
        } else if let Some(point) = self.doc.bookmark(id) {
            let at = self.bookmark_world_position(point);
            let name = self.doc.point_name(id).unwrap_or_default();
            let mut ops = vec![DocOp::SetTrace {
                id,
                trace: Some(Trace {
                    name: title(name, &point.body),
                    frame: Frame::between((at.x, at.y), (at.x, at.y)),
                }),
            }];
            if !name.is_empty() {
                ops.push(DocOp::NamePoint {
                    id,
                    name: String::new(),
                });
            }
            ops.push(DocOp::DeleteBookmark { id });
            ops
        } else {
            return false;
        };
        self.apply_ops_as_one(ops);
        self.settle_places();
        self.settle_hand();
        true
    }

    /// The view that shows place `id`, or where it was when it is gone.
    #[must_use]
    #[sismo::function("place::view_on")]
    pub fn view_on_place(&self, id: BookmarkId) -> Option<Viewport> {
        if let Some(zone) = self.doc.zone(id) {
            return self.view_of(zone.frame.bounds());
        }
        let (x, y) = if let Some(point) = self.doc.bookmark(id) {
            let at = self.bookmark_world_position(point);
            (at.x, at.y)
        } else if self.doc.trace(id).is_none() {
            // A search leads to texts too.
            return self.view_on_found(super::Found::Text(crate::text_box::TextBoxId(id.0)));
        } else {
            let frame = self.doc.trace(id)?.frame;
            if frame.x1 > frame.x0 && frame.y1 > frame.y0 {
                return self.view_of(frame.bounds());
            }
            (frame.x0, frame.y0)
        };
        if self.cites_places() {
            self.view_at(x, y, self.viewport.scale.max(NEAR))
        } else {
            self.view_centered_on(x, y)
        }
    }

    /// Something led to place `id`: it says so once, with a ring that
    /// opens, or that stays still when motion is reduced.
    pub fn arrive_at(&mut self, id: BookmarkId) {
        self.set_places_hidden(false);
        self.places.arrival = Some(Arrival {
            id,
            since: Instant::now(),
        });
        self.notify();
    }

    /// The place something led to last.
    #[cfg(test)]
    pub(crate) fn arrived(&self) -> Option<BookmarkId> {
        self.places.arrival.map(|arrival| arrival.id)
    }

    /// Ink is going down: names step back until it stops.
    pub(super) fn note_ink(&mut self) {
        self.places.inked = Some(Instant::now());
    }

    /// Zones that go where `selection` goes: everything in them is
    /// selected.
    #[sismo::function("place::zones_carried")]
    pub(super) fn zones_carried(&self, selection: &Selection) -> Vec<BookmarkId> {
        self.doc
            .zones()
            .iter()
            .filter(|zone| {
                let mut any = false;
                let all = self.items_centered_in(zone.frame.bounds()).all(|item| {
                    any = true;
                    selection.holds(item)
                });
                any && all
            })
            .map(|zone| zone.id)
            .collect()
    }

    /// Changes that take the places of what `selection` holds along with
    /// `by`. `strokes` are the reshaped ones.
    #[sismo::function("place::carry")]
    pub(super) fn carry_places(&self, selection: &Selection, by: &Reshape) -> Vec<DocOp> {
        let now = crate::format::now();
        let mut ops: Vec<DocOp> = self
            .zones_carried(selection)
            .into_iter()
            .filter_map(|id| self.doc.zone(id))
            .map(|zone| DocOp::PutZone {
                zone: Zone {
                    frame: carried(zone.frame, by).at_least(),
                    updated_at: now,
                    ..zone.clone()
                },
            })
            .collect();
        for point in self.doc.bookmarks() {
            let at = self.bookmark_world_position(point);
            let to = by.point((at.x, at.y));
            let stroke = point
                .stuck_to
                .and_then(|stuck| self.stroke(stuck.stroke))
                .filter(|stroke| selection.strokes.contains(&stroke.id));
            if let Some(stroke) = stroke {
                // A moved stroke takes its points with it; a turned or
                // scaled one changes where they are in it.
                if by.as_shift().is_some() {
                    continue;
                }
                let moved = by.stroke(stroke);
                let least = moved
                    .display_points()
                    .iter()
                    .fold((f32::INFINITY, f32::INFINITY), |(x, y), p| {
                        (x.min(p.x), y.min(p.y))
                    });
                ops.push(DocOp::StickBookmark {
                    id: point.id,
                    to: Some(StrokeAnchor {
                        stroke: stroke.id,
                        offset_in_bbox: (to.0 - least.0, to.1 - least.1),
                    }),
                });
            } else if point.stuck_to.is_none() && self.selected_box_at(selection, (at.x, at.y)) {
                ops.push(DocOp::DeleteBookmark { id: point.id });
                ops.push(DocOp::AddBookmark {
                    bookmark: Bookmark {
                        anchor: WorldPoint::new(to.0, to.1),
                        updated_at: now,
                        ..point.clone()
                    },
                });
            }
        }
        ops
    }
}

#[cfg(test)]
mod tests;
