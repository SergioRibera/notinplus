//! The select tool: a tap takes one thing, a drag encloses several, and
//! what is selected moves, grows and turns by its box.

mod actions;
mod clip;
mod reshape;

pub use clip::{Clip, Holds};

use std::time::{Duration, Instant};

use freya_engine::prelude::{Canvas, Color as SkColor, Paint, PaintStyle, PathBuilder, PathEffect};
use notin_beautify::ShapeGeom;

pub(super) use self::reshape::Reshape;
use super::Board;
use super::connect::Follower;
use super::erase::line_near;
use crate::brush::Stroke;
use crate::doc_op::DocOp;
use crate::ids::{BookmarkId, StrokeId};
use crate::image_box::ImageBoxId;
use crate::text_box::TextBoxId;

/// Movement (surface pixels) past which a press is a drag.
pub(super) const DRAG_SLOP: f32 = 6.0;
/// How far from ink a tap still takes it, in surface pixels.
const TAP_REACH: f32 = 10.0;
/// Two taps this close in time and place are a double tap.
const DOUBLE_TAP: Duration = Duration::from_millis(420);
const DOUBLE_TAP_SLOP: f32 = 24.0;
/// Room between what is selected and its box, in surface pixels.
const BOX_PAD: f32 = 8.0;
/// Reach of the handles, in surface pixels.
const HANDLE_REACH: f32 = 20.0;
const HANDLE_RADIUS: f32 = 5.5;
/// How far below the box the handle that turns it hangs.
const TURN_STEM: f32 = 26.0;
/// Surface pixels around the box that still grab it.
const GRAB_SLACK: f32 = 8.0;
/// Least distance between two samples of the loop, in surface pixels.
const LOOP_STEP: f32 = 2.0;
/// Smallest side a selection can be scaled to, in world units.
const MIN_SIDE: f32 = 8.0;
/// Turns stop at multiples of this, when they come this close.
const TURN_STEP: f32 = std::f32::consts::PI / 12.0;
const TURN_CATCH: f32 = std::f32::consts::PI / 60.0;
/// Nudges closer than this undo together.
const NUDGE_RUN: Duration = Duration::from_millis(900);
/// Share of a stroke's points that must fall inside the loop.
const INSIDE_SHARE: f32 = 0.6;
/// World distance from a text box's left edge to where its lines start.
const TEXT_START: f32 = 16.0;

/// World rectangle `(min_x, min_y, max_x, max_y)`.
pub type Bounds = (f32, f32, f32, f32);

/// Something on the canvas a tap can take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Stroke(StrokeId),
    Text(TextBoxId),
    Image(ImageBoxId),
}

/// What is selected.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub strokes: Vec<StrokeId>,
    pub texts: Vec<TextBoxId>,
    pub images: Vec<ImageBoxId>,
    /// Where it is, before the drag in progress.
    pub bounds: Bounds,
    /// What a drag in progress does to it.
    drag: Option<Reshape>,
    /// Zones the drag in progress takes along.
    pub(super) zones: Vec<BookmarkId>,
    /// Lines that hold on to what the drag in progress moves.
    followers: Vec<Follower>,
}

impl Selection {
    /// Strokes alone.
    #[cfg(test)]
    pub(super) fn strokes(strokes: Vec<StrokeId>) -> Self {
        Self {
            strokes,
            ..Self::default()
        }
    }

    /// One picture alone; its bounds are found when it is selected.
    pub(super) fn picture(id: ImageBoxId) -> Self {
        Self {
            images: vec![id],
            ..Self::default()
        }
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.strokes.is_empty() && self.texts.is_empty() && self.images.is_empty()
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.strokes.len() + self.texts.len() + self.images.len()
    }

    /// Strokes the drag in progress draws apart from the rest.
    pub(super) fn off_the_page(&self) -> impl Iterator<Item = StrokeId> + '_ {
        self.strokes
            .iter()
            .copied()
            .chain(self.followers.iter().map(|follower| follower.id))
    }

    pub(super) fn holds(&self, item: Item) -> bool {
        match item {
            Item::Stroke(id) => self.strokes.contains(&id),
            Item::Text(id) => self.texts.contains(&id),
            Item::Image(id) => self.images.contains(&id),
        }
    }

    fn add(&mut self, item: Item) {
        if self.holds(item) {
            return;
        }
        match item {
            Item::Stroke(id) => self.strokes.push(id),
            Item::Text(id) => self.texts.push(id),
            Item::Image(id) => self.images.push(id),
        }
    }

    fn drop_item(&mut self, item: Item) {
        match item {
            Item::Stroke(id) => self.strokes.retain(|s| *s != id),
            Item::Text(id) => self.texts.retain(|t| *t != id),
            Item::Image(id) => self.images.retain(|i| *i != id),
        }
    }

    fn join(&mut self, other: &Self) {
        for id in &other.strokes {
            self.add(Item::Stroke(*id));
        }
        for id in &other.texts {
            self.add(Item::Text(*id));
        }
        for id in &other.images {
            self.add(Item::Image(*id));
        }
    }
}

/// Where the box is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grip {
    Inside,
    /// A corner, clockwise from the top left.
    Corner(usize),
    Turn,
}

/// A press of the select tool.
#[derive(Clone, Copy, Debug)]
struct SelectPress {
    start: (f32, f32),
    moved: bool,
    grip: Option<Grip>,
}

/// State of the select tool on the board.
#[derive(Debug, Default)]
pub(super) struct SelectState {
    path: Vec<(f32, f32)>,
    pub(super) selection: Option<Selection>,
    press: Option<SelectPress>,
    /// Taps and loops add to the selection instead of replacing it.
    adding: bool,
    last_tap: Option<(Instant, (f32, f32))>,
    /// Last nudge, and how deep the undo stack was after it.
    nudged: Option<(Instant, usize)>,
    /// Theme accent the loop and box are drawn in, once the host set it.
    accent: Option<SkColor>,
}

/// Room left around what a view is made to hold (surface pixels).
const VIEW_MARGIN: f32 = 72.0;

/// Even-odd point in polygon.
fn inside(polygon: &[(f32, f32)], (x, y): (f32, f32)) -> bool {
    let mut odd = false;
    let mut j = polygon.len().wrapping_sub(1);
    for (i, &(xi, yi)) in polygon.iter().enumerate() {
        let (xj, yj) = polygon[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            odd = !odd;
        }
        j = i;
    }
    odd
}

fn union(a: Option<Bounds>, b: Bounds) -> Bounds {
    a.map_or(b, |a| {
        (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
    })
}

const fn corners(b: Bounds) -> [(f32, f32); 4] {
    [(b.0, b.1), (b.2, b.1), (b.2, b.3), (b.0, b.3)]
}

pub(super) fn hull(points: impl IntoIterator<Item = (f32, f32)>) -> Option<Bounds> {
    points
        .into_iter()
        .fold(None, |acc, (x, y)| Some(union(acc, (x, y, x, y))))
}

/// Outline of the closed figure `stroke` is, if it is one.
pub(super) fn figure_outline(stroke: &Stroke) -> Option<Vec<(f32, f32)>> {
    let geom = &stroke.shape.as_ref()?.geom;
    matches!(geom, ShapeGeom::Polygon { .. } | ShapeGeom::Ellipse { .. })
        .then(|| geom.trace(8.0).iter().map(|p| (p.x, p.y)).collect())
}

/// What dragging `grip` from `from` to `to` (world) does to `bounds`.
fn reshape(grip: Grip, bounds: Bounds, from: (f32, f32), to: (f32, f32)) -> Reshape {
    match grip {
        Grip::Inside => Reshape::shift(to.0 - from.0, to.1 - from.1),
        Grip::Corner(index) => {
            let all = corners(bounds);
            let (held, pivot) = (all[index % 4], all[(index + 2) % 4]);
            let (vx, vy) = (held.0 - pivot.0, held.1 - pivot.1);
            let long = vx.mul_add(vx, vy * vy);
            if long < f32::EPSILON {
                return Reshape::default();
            }
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            let scale = dx.mul_add(vx, dy * vy) / long + 1.0;
            let least = (MIN_SIDE / vx.abs().max(vy.abs())).clamp(0.02, 1.0);
            Reshape::scaled(pivot, scale.clamp(least, 50.0))
        }
        Grip::Turn => {
            let center = (
                f32::midpoint(bounds.0, bounds.2),
                f32::midpoint(bounds.1, bounds.3),
            );
            let angle = |p: (f32, f32)| (p.1 - center.1).atan2(p.0 - center.0);
            let turn = angle(to) - angle(from);
            let step = (turn / TURN_STEP).round() * TURN_STEP;
            Reshape::turned(
                center,
                if (turn - step).abs() < TURN_CATCH {
                    step
                } else {
                    turn
                },
            )
        }
    }
}

impl Board {
    /// What is selected, if anything.
    #[must_use]
    pub const fn selection(&self) -> Option<&Selection> {
        self.select.selection.as_ref()
    }

    /// Box of the selection in surface pixels, for placing its action bar.
    #[must_use]
    #[sismo::function("select::screen_bounds")]
    pub fn selection_screen_bounds(&self) -> Option<Bounds> {
        let s = self.select.selection.as_ref()?;
        let by = s.drag.unwrap_or_default();
        let (x0, y0, x1, y1) = hull(
            corners(s.bounds)
                .into_iter()
                .map(|corner| by.point(corner))
                .map(|(x, y)| self.world_to_screen(x, y)),
        )?;
        Some((x0 - BOX_PAD, y0 - BOX_PAD, x1 + BOX_PAD, y1 + BOX_PAD))
    }

    /// Let go of what is selected.
    #[sismo::function("select::clear")]
    pub fn clear_selection(&mut self) {
        self.drop_selection();
        self.settle_hand();
    }

    /// Let go of what is selected to hold something else.
    pub(super) fn drop_selection(&mut self) {
        self.unpick();
        let held = self.select.selection.take();
        let looping = !std::mem::take(&mut self.select.path).is_empty();
        self.select.press = None;
        self.guides_end();
        if held.as_ref().is_some_and(|s| s.drag.is_some()) {
            self.ink_rev += 1;
            self.touch_text_scene();
        }
        if held.is_some() || looping {
            self.notify();
        }
    }

    /// Whether taps and loops add to the selection (Shift is down).
    pub const fn set_select_adds(&mut self, adding: bool) {
        self.select.adding = adding;
    }

    /// Part of the box at the surface point.
    fn grip_at(&self, sx: f32, sy: f32) -> Option<Grip> {
        if self.is_read_only() {
            return None;
        }
        let b = self.selection_screen_bounds()?;
        let (width, height) = (b.2 - b.0, b.3 - b.1);
        let within = sx >= b.0 && sx <= b.2 && sy >= b.1 && sy <= b.3;
        // The handles of a small box leave its middle free to move it.
        let reach = if within {
            HANDLE_REACH.min(width.min(height) / 3.0)
        } else {
            HANDLE_REACH
        };
        let turn = (f32::midpoint(b.0, b.2), b.3 + TURN_STEM);
        let handles = corners(b)
            .into_iter()
            .enumerate()
            .map(|(index, at)| (Grip::Corner(index), at))
            .chain([(Grip::Turn, turn)]);
        handles
            .map(|(grip, (x, y))| (grip, (sx - x).hypot(sy - y)))
            .filter(|(_, away)| *away <= reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(grip, _)| grip)
            .or_else(|| {
                (sx >= b.0 - GRAB_SLACK
                    && sx <= b.2 + GRAB_SLACK
                    && sy >= b.1 - GRAB_SLACK
                    && sy <= b.3 + GRAB_SLACK)
                    .then_some(Grip::Inside)
            })
    }

    /// Whether surface point `(sx, sy)` grabs the selection.
    #[must_use]
    #[sismo::function("select::hit")]
    pub fn selection_hit(&self, sx: f32, sy: f32) -> bool {
        self.grip_at(sx, sy).is_some()
    }

    /// The select tool touched the surface point.
    #[sismo::function("select::down")]
    pub fn lasso_down(&mut self, sx: f32, sy: f32) {
        let grip = if self.select.adding || self.is_choosing() {
            None
        } else {
            self.grip_at(sx, sy)
        };
        self.select.press = Some(SelectPress {
            start: (sx, sy),
            moved: false,
            grip,
        });
    }

    /// Find what a drag that starts takes along and lines up with.
    #[sismo::function("select::start_drag")]
    fn start_drag(&mut self, grip: Grip) {
        let Some(mut selection) = self.select.selection.take() else {
            return;
        };
        selection.zones = self.zones_carried(&selection);
        selection.followers = self.followers(&selection);
        if grip == Grip::Inside {
            self.guides_begin(&selection);
        }
        self.select.selection = Some(selection);
    }

    #[sismo::function("select::move")]
    pub fn lasso_move(&mut self, sx: f32, sy: f32) {
        let Some(mut press) = self.select.press else {
            return;
        };
        let first = !press.moved;
        if first {
            let (x, y) = press.start;
            if (sx - x).hypot(sy - y) <= DRAG_SLOP {
                return;
            }
            press.moved = true;
            self.select.press = Some(press);
        }
        let from = self.screen_to_world(press.start.0, press.start.1);
        let to = self.screen_to_world(sx, sy);
        if let Some(grip) = press.grip {
            if first {
                self.start_drag(grip);
            }
            let Some(bounds) = self.select.selection.as_ref().map(|s| s.bounds) else {
                return;
            };
            let by = if grip == Grip::Inside {
                let (dx, dy) = self.guided(bounds, (to.0 - from.0, to.1 - from.1));
                Reshape::shift(dx, dy)
            } else {
                reshape(grip, bounds, from, to)
            };
            let Some(selection) = self.select.selection.as_mut() else {
                return;
            };
            selection.drag = Some(by);
            if !selection.texts.is_empty() {
                // Text boxes are laid out by the UI from the scene.
                self.touch_text_scene();
            }
            if first {
                // What is dragged leaves the cached ink.
                self.ink_rev += 1;
            }
            self.notify();
            return;
        }
        if first {
            self.unpick();
            if !self.select.adding {
                self.select.selection = None;
            }
            self.select.path = vec![from];
        }
        let step = LOOP_STEP / self.viewport.scale.max(f32::EPSILON);
        if self
            .select
            .path
            .last()
            .is_none_or(|last| (to.0 - last.0).hypot(to.1 - last.1) >= step)
        {
            self.select.path.push(to);
            self.notify();
        }
    }

    /// The press of the select tool lifted: a tap takes what is under it, a
    /// loop what it encloses, and a drag leaves the selection where it is.
    #[sismo::function("select::up")]
    pub fn lasso_up(&mut self) {
        let Some(press) = self.select.press.take() else {
            return;
        };
        if !press.moved {
            self.select_tap(press.start.0, press.start.1);
            return;
        }
        if press.grip.is_some() {
            self.guides_end();
            let drag = self
                .select
                .selection
                .as_mut()
                .and_then(|selection| selection.drag.take());
            if let Some(by) = drag {
                self.ink_rev += 1;
                self.touch_text_scene();
                self.reshape_selection(by);
                self.notify();
            }
            return;
        }
        let path = std::mem::take(&mut self.select.path);
        if self.is_choosing() {
            self.choose_around(&path);
            return;
        }
        let mut caught = if path.len() >= 3 {
            self.enclosed_by(&path)
        } else {
            Selection::default()
        };
        if self.select.adding
            && let Some(before) = self.select.selection.take()
        {
            caught.join(&before);
        }
        self.set_selection(caught);
    }

    #[sismo::function("select::cancel")]
    pub fn lasso_cancel(&mut self) {
        self.guides_end();
        self.select.press = None;
        self.select.path.clear();
        if let Some(selection) = self.select.selection.as_mut()
            && selection.drag.take().is_some()
        {
            self.ink_rev += 1;
            self.touch_text_scene();
        }
        self.notify();
    }

    /// Hold `selection` from now on; an empty one holds nothing.
    pub(super) fn set_selection(&mut self, selection: Selection) {
        self.unpick();
        self.select.selection = (!selection.is_empty()).then_some(selection);
        self.settle_selection();
        self.settle_hand();
        self.notify();
    }

    /// A tap of the select tool: the second of two opens what is there for
    /// writing, one alone takes it, or lets go on blank paper.
    #[sismo::function("select::tap")]
    pub fn select_tap(&mut self, sx: f32, sy: f32) {
        if self.is_choosing() {
            self.choose_at((sx, sy));
            return;
        }
        let world = self.screen_to_world(sx, sy);
        if !self.select.adding && self.is_second_tap(sx, sy) && self.write_at(world) {
            return;
        }
        if !self.select.adding && self.pick_place_at((sx, sy)) {
            return;
        }
        let hit = self.item_at(world.0, world.1);
        let mut selection = Selection::default();
        if self.select.adding {
            selection = self.select.selection.clone().unwrap_or_default();
            match hit {
                Some(item) if selection.holds(item) => selection.drop_item(item),
                Some(item) => selection.add(item),
                None => return,
            }
        } else if let Some(item) = hit {
            selection.add(item);
            if let Item::Stroke(id) = item {
                // The text written in a figure goes where it goes.
                for text in self.texts_inside(id) {
                    selection.add(Item::Text(text));
                }
            }
        }
        self.set_selection(selection);
    }

    /// Whether taps and loops add to the selection: Shift is down.
    pub(super) const fn select_adds(&self) -> bool {
        self.select.adding
    }

    /// Whether this tap follows another one there. Keeps it for the next.
    pub(super) fn is_second_tap(&mut self, sx: f32, sy: f32) -> bool {
        let now = Instant::now();
        let second = self.select.last_tap.is_some_and(|(at, (x, y))| {
            now.duration_since(at) <= DOUBLE_TAP && (sx - x).hypot(sy - y) <= DOUBLE_TAP_SLOP
        });
        self.select.last_tap = (!second).then_some((now, (sx, sy)));
        second
    }

    /// Topmost thing at the world point, on a visible and unlocked layer:
    /// what is really there first, and only then the figure around it.
    #[must_use]
    #[sismo::function("select::item_at")]
    pub fn item_at(&self, wx: f32, wy: f32) -> Option<Item> {
        let reach = TAP_REACH / self.viewport.scale.max(f32::EPSILON);
        let near: std::collections::HashSet<StrokeId> =
            self.strokes_near(wx, wy, reach).into_iter().collect();
        for layer in self
            .doc
            .layers
            .iter()
            .rev()
            .filter(|l| l.visible && !l.locked)
        {
            let text = layer
                .texts
                .iter()
                .rev()
                .find(|text| text.frame.contains(self.text_height(text.id), wx, wy, 0.0));
            if let Some(text) = text {
                return Some(Item::Text(text.id));
            }
            let stroke = layer
                .strokes
                .iter()
                .rev()
                .filter(|s| near.contains(&s.id))
                .find(|s| {
                    let half = self
                        .doc
                        .preset(s.brush)
                        .map_or(0.0, |p| p.width(0.5, 0.0) * 0.5);
                    line_near(s, wx, wy, reach + half)
                });
            if let Some(stroke) = stroke {
                return Some(Item::Stroke(stroke.id));
            }
            let image = layer
                .images
                .iter()
                .rev()
                .find(|image| image.frame.contains(image.height, wx, wy, 0.0));
            if let Some(image) = image {
                return Some(Item::Image(image.id));
            }
        }
        self.figure_around(wx, wy).map(Item::Stroke)
    }

    /// Smallest closed figure around the world point.
    pub(super) fn figure_around(&self, wx: f32, wy: f32) -> Option<StrokeId> {
        self.doc
            .layers
            .iter()
            .filter(|l| l.visible && !l.locked)
            .flat_map(|l| &l.strokes)
            .filter_map(|s| {
                let outline = figure_outline(s)?;
                let b = hull(outline.iter().copied())?;
                inside(&outline, (wx, wy)).then_some((s.id, (b.2 - b.0) * (b.3 - b.1)))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }

    /// World box of the closed figure `id`.
    pub(super) fn figure_box(&self, id: StrokeId) -> Option<Bounds> {
        hull(figure_outline(self.stroke(id)?)?)
    }

    /// Text boxes written in the closed figure `id`.
    pub(super) fn texts_inside(&self, id: StrokeId) -> Vec<TextBoxId> {
        let Some(outline) = self.stroke(id).and_then(figure_outline) else {
            return Vec::new();
        };
        let Some(around) = hull(outline.iter().copied()) else {
            return Vec::new();
        };
        self.doc
            .layers
            .iter()
            .filter(|l| l.visible && !l.locked)
            .flat_map(|l| &l.texts)
            .filter(|text| {
                let height = self.text_height(text.id);
                let b = text.frame.bounds(height);
                inside(&outline, text.frame.center(height))
                    && b.2 - b.0 <= around.2 - around.0
                    && b.3 - b.1 <= around.3 - around.1
            })
            .map(|text| text.id)
            .collect()
    }

    /// What the loop `polygon` (world) goes around.
    #[sismo::function("select::enclosed_by")]
    fn enclosed_by(&self, polygon: &[(f32, f32)]) -> Selection {
        let mut selection = Selection::default();
        for layer in self.doc.layers.iter().filter(|l| l.visible && !l.locked) {
            for stroke in &layer.strokes {
                let points = stroke.display_points();
                #[expect(clippy::cast_precision_loss, reason = "point counts")]
                let (total, hits) = (
                    points.len().max(1) as f32,
                    points
                        .iter()
                        .filter(|p| inside(polygon, (p.x, p.y)))
                        .count() as f32,
                );
                if hits / total >= INSIDE_SHARE {
                    selection.strokes.push(stroke.id);
                }
            }
            // A box is caught when the loop goes around its centre or the
            // start of its lines: short text leaves the centre of a wide box
            // blank.
            for text in &layer.texts {
                let height = self.text_height(text.id);
                let start = TEXT_START.min(text.frame.width * 0.5);
                let line_start = text.frame.to_world(height, start, height * 0.5);
                if inside(polygon, text.frame.center(height)) || inside(polygon, line_start) {
                    selection.texts.push(text.id);
                }
            }
            for image in &layer.images {
                if inside(polygon, image.frame.center(image.height)) {
                    selection.images.push(image.id);
                }
            }
        }
        selection
    }

    /// Select everything on the layers that can be edited, with the select
    /// tool in hand.
    #[sismo::function("select::all")]
    pub fn select_all(&mut self) {
        let mut all = Selection::default();
        for layer in self.doc.layers.iter().filter(|l| l.visible && !l.locked) {
            all.strokes.extend(layer.strokes.iter().map(|s| s.id));
            all.texts.extend(layer.texts.iter().map(|t| t.id));
            all.images.extend(layer.images.iter().map(|i| i.id));
        }
        self.set_selection(all);
        self.select_for_now();
    }

    /// Move the selection by `(dx, dy)` surface pixels. Nudges in a row
    /// undo together.
    #[sismo::function("select::nudge")]
    pub fn nudge_selection(&mut self, dx: f32, dy: f32) {
        if self.is_read_only() || self.dragging_selection() {
            return;
        }
        let scale = self.viewport.scale.max(f32::EPSILON);
        let ops = self.reshape_ops(&Reshape::shift(dx / scale, dy / scale));
        if ops.is_empty() {
            return;
        }
        let run = self.select.nudged.is_some_and(|(at, depth)| {
            at.elapsed() <= NUDGE_RUN && depth == self.undo_depth() && self.redo_depth() == 0
        });
        if run {
            self.amend_with(ops);
        } else {
            self.apply_ops_as_one(ops);
        }
        self.select.nudged = Some((Instant::now(), self.undo_depth()));
    }

    /// Apply `ops` as part of the last change: both undo together.
    pub(super) fn amend_with(&mut self, ops: Vec<DocOp>) {
        let mut inverse = Vec::with_capacity(ops.len());
        for op in &ops {
            inverse.splice(0..0, self.doc.inverse_before_apply(op));
            self.apply_op_untracked(op.clone());
        }
        self.undo.amend_top(ops, inverse);
        self.notify_commit();
    }

    /// What is on the visible layers with its middle inside `b` (world).
    pub(super) fn items_centered_in(&self, b: Bounds) -> impl Iterator<Item = Item> {
        let near = self.spatial.query_rect(b.0, b.1, b.2, b.3);
        let has = move |(x, y): (f32, f32)| x >= b.0 && x <= b.2 && y >= b.1 && y <= b.3;
        let strokes = near.into_iter().filter(move |id| {
            let bounds = self
                .stroke(*id)
                .and_then(|s| hull(s.display_points().iter().map(|p| (p.x, p.y))));
            bounds.is_some_and(|b| has((f32::midpoint(b.0, b.2), f32::midpoint(b.1, b.3))))
        });
        let shown = || self.doc.layers.iter().filter(|l| l.visible);
        strokes
            .map(Item::Stroke)
            .chain(
                shown()
                    .flat_map(|l| &l.texts)
                    .filter(move |t| has(t.frame.center(self.text_height(t.id))))
                    .map(|t| Item::Text(t.id)),
            )
            .chain(
                shown()
                    .flat_map(|l| &l.images)
                    .filter(move |i| has(i.frame.center(i.height)))
                    .map(|i| Item::Image(i.id)),
            )
    }

    /// Whether a text or a picture of `selection` is at the world point.
    pub(super) fn selected_box_at(&self, selection: &Selection, (x, y): (f32, f32)) -> bool {
        selection.texts.iter().any(|id| {
            self.doc
                .text(*id)
                .is_some_and(|t| t.frame.contains(self.text_height(*id), x, y, 0.0))
        }) || selection.images.iter().any(|id| {
            self.doc
                .image(*id)
                .is_some_and(|i| i.frame.contains(i.height, x, y, 0.0))
        })
    }

    /// Changes that put `by` on everything selected.
    fn reshape_ops(&mut self, by: &Reshape) -> Vec<DocOp> {
        let Some(selection) = self.select.selection.clone() else {
            return Vec::new();
        };
        let followers = self.followers(&selection);
        let mut ops: Vec<DocOp> = Vec::with_capacity(selection.len() + followers.len());
        for id in &selection.strokes {
            if followers.iter().any(|follower| follower.id == *id) {
                continue;
            }
            if let Some((dx, dy)) = by.as_shift() {
                ops.push(DocOp::MoveStroke { id: *id, dx, dy });
                continue;
            }
            let Some(mut stroke) = self.stroke(*id).map(|s| by.stroke(s)) else {
                continue;
            };
            let brush = self.doc.preset(stroke.brush).map(|p| by.brush(p));
            if let Some(brush) = brush.and_then(|b| self.doc.register_brush(b)) {
                stroke.brush = brush;
            }
            ops.push(DocOp::SetStroke { stroke });
        }
        ops.extend(selection.texts.iter().filter_map(|id| {
            let text = self.doc.text(*id)?;
            Some(DocOp::SetTextFrame {
                id: *id,
                frame: by.text(text.frame, self.text_height(*id)),
            })
        }));
        ops.extend(selection.images.iter().filter_map(|id| {
            let image = self.doc.image(*id)?;
            let (frame, height) = by.image(image.frame, image.height);
            Some(DocOp::SetImageFrame {
                id: *id,
                frame,
                height,
            })
        }));
        ops.extend(self.follow_ops(&followers, by));
        // Worked out before anything moves.
        ops.extend(self.carry_places(&selection, by));
        ops
    }

    #[sismo::function("select::reshape")]
    fn reshape_selection(&mut self, by: Reshape) {
        if by.is_still() || self.is_read_only() {
            return;
        }
        let ops = self.reshape_ops(&by);
        self.apply_ops_as_one(ops);
    }

    /// Forget selected things that are gone or can no longer be edited, and
    /// fit the box to the rest: an undo, an erase or another device may have
    /// changed them.
    #[sismo::function("select::settle")]
    pub(super) fn settle_selection(&mut self) {
        let Some(mut selection) = self.select.selection.take() else {
            return;
        };
        let open: std::collections::HashSet<u32> = self
            .doc
            .layers
            .iter()
            .filter(|l| l.visible && !l.locked)
            .map(|l| l.id)
            .collect();
        selection.strokes.retain(|id| {
            self.stroke_index
                .get(id)
                .is_some_and(|(layer, _)| open.contains(layer))
        });
        selection.texts.retain(|id| {
            self.doc
                .locate_text(*id)
                .is_some_and(|(layer, _)| open.contains(&layer))
        });
        selection.images.retain(|id| {
            self.doc
                .locate_image(*id)
                .is_some_and(|(layer, _)| open.contains(&layer))
        });
        if let Some(bounds) = self.bounds_of(&selection) {
            selection.bounds = bounds;
            self.select.selection = Some(selection);
        }
    }

    /// World box around `selection` as it is stored.
    fn bounds_of(&self, selection: &Selection) -> Option<Bounds> {
        let strokes = selection.strokes.iter().filter_map(|id| {
            let stroke = self.stroke(*id)?;
            hull(stroke.display_points().iter().map(|p| (p.x, p.y)))
        });
        let texts = selection.texts.iter().filter_map(|id| {
            let text = self.doc.text(*id)?;
            Some(text.frame.bounds(self.text_height(*id)))
        });
        let images = selection.images.iter().filter_map(|id| {
            let image = self.doc.image(*id)?;
            Some(image.frame.bounds(image.height))
        });
        strokes
            .chain(texts)
            .chain(images)
            .fold(None, |acc, b| Some(union(acc, b)))
    }

    /// The box of what the closed line `path` (world) holds.
    pub(super) fn box_enclosed_by(&self, path: &[(f32, f32)]) -> Option<crate::place::Frame> {
        let caught = self.enclosed_by(path);
        self.bounds_of(&caught)
            .map(|bounds| crate::place::Frame::from(bounds).grown(super::place::ZONE_ROOM))
    }

    /// The surface measures `width` by `height`: the paint that tells it may
    /// not have happened yet.
    pub const fn set_surface_size(&mut self, width: f32, height: f32) {
        self.last_surface_size = (width, height);
    }

    /// Whether nothing visible is drawn, written or placed.
    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.doc
            .layers
            .iter()
            .filter(|l| l.visible)
            .all(|l| l.strokes.is_empty() && l.texts.is_empty() && l.images.is_empty())
    }

    /// The view that holds everything on the visible layers; `None` when
    /// there is nothing.
    #[must_use]
    #[sismo::function("select::view_of_all")]
    pub fn view_of_all(&self) -> Option<super::Viewport> {
        let mut all = Selection::default();
        for layer in self.doc.layers.iter().filter(|l| l.visible) {
            all.strokes.extend(layer.strokes.iter().map(|s| s.id));
            all.texts.extend(layer.texts.iter().map(|t| t.id));
            all.images.extend(layer.images.iter().map(|i| i.id));
        }
        self.view_of(self.bounds_of(&all)?)
    }

    /// The view that holds the selection.
    #[must_use]
    pub fn view_of_selection(&self) -> Option<super::Viewport> {
        self.view_of(self.select.selection.as_ref()?.bounds)
    }

    /// The view with the world box in the middle, as big as it fits up to
    /// its real size.
    #[must_use]
    pub fn view_of(&self, (x0, y0, x1, y1): Bounds) -> Option<super::Viewport> {
        let (sw, sh) = self.last_surface_size;
        let fit = |room: f32, size: f32| VIEW_MARGIN.mul_add(-2.0, room).max(1.0) / size.max(1.0);
        let scale = fit(sw, x1 - x0).min(fit(sh, y1 - y0)).min(1.0);
        self.view_at(f32::midpoint(x0, x1), f32::midpoint(y0, y1), scale)
    }

    /// Whether the selection is being moved, scaled or turned.
    #[must_use]
    pub fn dragging_selection(&self) -> bool {
        self.dragged().is_some()
    }

    /// The selection a drag holds off the page, and what it does to it.
    pub(super) fn dragged(&self) -> Option<(&Selection, Reshape)> {
        let selection = self.select.selection.as_ref()?;
        Some((selection, selection.drag?))
    }

    /// What a drag in progress does to `item`.
    pub(super) fn drag_of(&self, item: Item) -> Option<Reshape> {
        self.dragged()
            .filter(|(selection, _)| selection.holds(item))
            .map(|(_, by)| by)
    }

    /// Draw the selection in the theme accent `[r, g, b]`.
    pub const fn set_lasso_accent(&mut self, [r, g, b]: [u8; 3]) {
        self.select.accent = Some(SkColor::from_rgb(r, g, b));
    }

    pub(super) fn accent(&self) -> SkColor {
        self.select
            .accent
            .unwrap_or_else(|| SkColor::from_rgb(0x55, 0x66, 0xE0))
    }

    /// The loop being drawn, in surface pixels.
    fn paint_loop(&self, canvas: &Canvas, accent: SkColor) {
        let Some((&first, rest)) = self.select.path.split_first() else {
            return;
        };
        if rest.is_empty() {
            return;
        }
        let mut builder = PathBuilder::new();
        builder.move_to(self.world_to_screen(first.0, first.1));
        for &(x, y) in rest {
            builder.line_to(self.world_to_screen(x, y));
        }
        let open = builder.snapshot();
        builder.close();
        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(accent.with_a(18));
        canvas.draw_path(&builder.detach(), &fill);
        let mut line = Paint::default();
        line.set_anti_alias(true);
        line.set_style(PaintStyle::Stroke);
        line.set_stroke_width(1.5);
        line.set_color(accent);
        line.set_path_effect(PathEffect::dash(&[6.0, 5.0], 0.0));
        canvas.draw_path(&open, &line);
    }

    /// The loop, or the box around the selection with its handles, in
    /// surface pixels.
    #[sismo::function("select::paint")]
    pub(super) fn paint_selection(&self, canvas: &Canvas) {
        let accent = self.accent();
        self.paint_loop(canvas, accent);
        let Some(selection) = &self.select.selection else {
            return;
        };
        let by = selection.drag.unwrap_or_default();
        // The box turns with what it holds: corners in order, pushed out by
        // the padding along the sides.
        let [a, b, c, d] = corners(selection.bounds).map(|corner| {
            let (x, y) = by.point(corner);
            self.world_to_screen(x, y)
        });
        let along = |from: (f32, f32), to: (f32, f32)| {
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            let long = dx.hypot(dy);
            (long > 0.01).then(|| (dx / long, dy / long))
        };
        let across = along(a, b).or_else(|| along(a, d).map(|(x, y)| (y, -x)));
        let (ux, uy) = across.unwrap_or((1.0, 0.0));
        let (vx, vy) = (-uy, ux);
        let push = |(x, y): (f32, f32), across: f32, down: f32| {
            (
                across.mul_add(ux, down * vx).mul_add(BOX_PAD, x),
                across.mul_add(uy, down * vy).mul_add(BOX_PAD, y),
            )
        };
        let [a, b, c, d] = [
            push(a, -1.0, -1.0),
            push(b, 1.0, -1.0),
            push(c, 1.0, 1.0),
            push(d, -1.0, 1.0),
        ];
        let mut line = Paint::default();
        line.set_anti_alias(true);
        line.set_style(PaintStyle::Stroke);
        line.set_stroke_width(1.5);
        line.set_color(accent);
        let mut builder = PathBuilder::new();
        builder.move_to(a);
        for corner in [b, c, d] {
            builder.line_to(corner);
        }
        builder.close();
        canvas.draw_path(&builder.detach(), &line);
        if self.is_read_only() {
            return;
        }
        let bottom = (f32::midpoint(c.0, d.0), f32::midpoint(c.1, d.1));
        let turn = (
            vx.mul_add(TURN_STEM, bottom.0),
            vy.mul_add(TURN_STEM, bottom.1),
        );
        canvas.draw_line(bottom, turn, &line);
        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(SkColor::WHITE);
        for handle in [a, b, c, d, turn] {
            canvas.draw_circle(handle, HANDLE_RADIUS, &fill);
            canvas.draw_circle(handle, HANDLE_RADIUS, &line);
        }
    }

    /// What is being dragged of the layers at `range`, over the rest of
    /// them.
    #[sismo::function("select::paint_dragged")]
    pub(super) fn paint_dragged(&self, canvas: &Canvas, range: std::ops::Range<usize>) {
        let Some((selection, by)) = self.dragged() else {
            return;
        };
        let Some(layers) = self.doc.layers.get(range) else {
            return;
        };
        let mut strokes: Vec<(u32, usize)> = selection
            .strokes
            .iter()
            .filter(|id| !selection.followers.iter().any(|f| f.id == **id))
            .filter_map(|id| self.stroke_index.get(id).copied())
            .collect();
        strokes.sort_unstable();
        canvas.save();
        canvas.concat(&by.matrix());
        for layer in layers.iter().filter(|l| l.visible) {
            let opacity = layer.opacity.clamp(0.0, 1.0);
            let images = layer
                .images
                .iter()
                .filter(|image| selection.images.contains(&image.id));
            self.pictures.paint(
                canvas,
                images,
                (f32::MIN, f32::MIN, f32::MAX, f32::MAX),
                opacity,
                &self.redraw_handle,
            );
            let first = strokes.partition_point(|(id, _)| *id < layer.id);
            for (_, index) in strokes[first..]
                .iter()
                .take_while(|(id, _)| *id == layer.id)
            {
                if let Some((path, paint)) = layer
                    .strokes
                    .get(*index)
                    .and_then(|stroke| self.stroke_look(stroke, opacity))
                {
                    canvas.draw_path(path, &paint);
                }
            }
        }
        canvas.restore();
        // Drawn again as they will be: only their ends move.
        for layer in layers.iter().filter(|l| l.visible) {
            for follower in &selection.followers {
                let Some(stroke) = self
                    .stroke_index
                    .get(&follower.id)
                    .filter(|(id, _)| *id == layer.id)
                    .and_then(|(_, index)| layer.strokes.get(*index))
                else {
                    continue;
                };
                let moved = follower.follow(&by).stroke(stroke);
                if let (Some((_, paint)), Some(preset)) = (
                    self.stroke_look(stroke, layer.opacity.clamp(0.0, 1.0)),
                    self.doc.preset(stroke.brush),
                ) {
                    let tip = self.doc.tip(stroke.id);
                    canvas.draw_path(
                        &self.brush_registry.stroke_path(preset, &moved, tip),
                        &paint,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
