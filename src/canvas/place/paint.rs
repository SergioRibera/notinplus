//! How points and zones look. Everything keeps its size whatever the zoom,
//! so it is drawn in surface pixels.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

use freya_engine::prelude::{
    Canvas, Color as SkColor, Font, FontMgr, FontStyle, Paint, PaintCap, PaintStyle, Path,
    PathBuilder, Rect, TextBlob, Typeface,
};

use super::{Board, carried, pulled, within};
use crate::canvas::Bounds;
use crate::ids::BookmarkId;
use crate::place::{Frame, PLACE_COLORS};

/// Radius of the round part of a drop, and how high its middle is over the
/// tip.
const DROP: f32 = 8.5;
const DROP_RISE: f32 = 15.0;
/// The hole.
const HOLE: f32 = 3.2;
const EDGE: f32 = 2.0;
/// How much a drop grows when picked, and shrinks from far.
const PICKED: f32 = 1.25;
const SMALL: f32 = 0.6;
const TEXT: f32 = 12.5;
const TAG_HEIGHT: f32 = 24.0;
const TAG_PAD: f32 = 8.0;
const TAG_GAP: f32 = 7.0;
const TAB_PAD: f32 = 10.0;
/// Between the name of a zone and its top.
const TAB_GAP: f32 = 7.0;
/// Reach and roundness of the corners of a zone.
const CORNER: f32 = 18.0;
const ROUND: f32 = 6.0;
const HANDLE: f32 = 5.0;
/// Longest name written whole.
const NAME_CHARS: usize = 32;
const INK: SkColor = SkColor::from_rgb(0x26, 0x25, 0x2A);
const TAG_LINE: SkColor = SkColor::from_rgb(0xD9, 0xD8, 0xD4);

/// How long an arrival shows.
const ARRIVAL: Duration = Duration::from_millis(1_300);
/// The moment of an arrival shown all along when motion is reduced.
const STILL: f32 = 0.35;
/// How long after writing names come back, and how much of them stays.
const WRITING: Duration = Duration::from_millis(700);
const STEPPED_BACK: f32 = 0.25;

/// Names laid out at most before the cache starts again.
const NAMES: usize = 512;

/// A name laid out.
#[derive(Clone)]
struct Name {
    blob: Option<TextBlob>,
    width: f32,
    /// From the top of a tag to the baseline.
    base: f32,
}

/// `text` laid out, from the cache of the thread when it was before.
fn name(text: &str) -> Name {
    thread_local! {
        static FACE: Option<Typeface> = FontMgr::new().legacy_make_typeface(None, FontStyle::bold());
        static LAID: RefCell<HashMap<String, Name>> = RefCell::new(HashMap::new());
    }
    if let Some(laid) = LAID.with(|laid| laid.borrow().get(text).cloned()) {
        return laid;
    }
    let shown = if text.chars().count() > NAME_CHARS {
        let head: String = text.chars().take(NAME_CHARS - 1).collect();
        format!("{}\u{2026}", head.trim_end())
    } else {
        text.to_owned()
    };
    let laid = FACE.with(Clone::clone).map_or(
        Name {
            blob: None,
            width: 0.0,
            base: 0.0,
        },
        |face| {
            let font = Font::from_typeface(face, TEXT);
            let (_, metrics) = font.metrics();
            Name {
                width: font.measure_str(&shown, None).0,
                base: (TAG_HEIGHT - metrics.ascent - metrics.descent) * 0.5,
                blob: TextBlob::from_str(&shown, &font),
            }
        },
    );
    LAID.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() >= NAMES {
            cache.clear();
        }
        cache.insert(text.to_owned(), laid.clone());
    });
    laid
}

/// Write `number` at a point in surface pixels: centred on it, or starting
/// there.
pub(in crate::canvas) fn paint_number(
    canvas: &Canvas,
    number: f32,
    (x, y): (f32, f32),
    centred: bool,
    color: SkColor,
) {
    let laid = name(&format!("{:.0}", number.round()));
    if let Some(blob) = &laid.blob {
        let left = if centred {
            laid.width.mul_add(-0.5, x)
        } else {
            x
        };
        let top = TAG_HEIGHT.mul_add(-0.5, y);
        canvas.draw_text_blob(blob, (left, top + laid.base), &fill(color));
    }
}

/// How far an offset from the tip of a drop is from the drop.
pub(super) fn from_drop((dx, dy): (f32, f32)) -> f32 {
    // Nearest of the line from the tip to the middle of the round part.
    dx.hypot(dy - dy.clamp(-DROP_RISE, 0.0))
}

/// Box of the drop whose tip is at `(x, y)`, picked.
pub(super) fn point_bounds((x, y): (f32, f32)) -> Bounds {
    let (half, high) = ((DROP + EDGE) * PICKED, (DROP_RISE + DROP + EDGE) * PICKED);
    (x - half, y - high, x + half, y)
}

/// Where the name of a zone goes; empty without one.
pub(super) fn tab_bounds((x0, y0, ..): Bounds, text: &str) -> Bounds {
    if text.is_empty() {
        return (x0, y0, x0 - 1.0, y0 - 1.0);
    }
    let width = 2.0f32.mul_add(TAB_PAD, name(text).width);
    (x0, y0 - TAB_GAP - TAG_HEIGHT, x0 + width, y0 - TAB_GAP)
}

/// How long the corners of a zone on screen are.
fn corner_reach(b: Bounds, far: bool) -> f32 {
    let reach = if far { CORNER * 0.5 } else { CORNER };
    reach.min((b.2 - b.0).min(b.3 - b.1) / 3.0).max(2.0)
}

/// Whether the point touches the corners of the zone on screen at `b`.
pub(super) fn on_corners(b: Bounds, (x, y): (f32, f32), far: bool) -> bool {
    const SLACK: f32 = 9.0;
    let reach = corner_reach(b, far);
    let near = |a: f32, b: f32| (a - b).abs() <= SLACK;
    let along = |v: f32, lo: f32, hi: f32| {
        (v >= lo - SLACK && v <= lo + reach) || (v <= hi + SLACK && v >= hi - reach)
    };
    ((near(x, b.0) || near(x, b.2)) && along(y, b.1, b.3))
        || ((near(y, b.1) || near(y, b.3)) && along(x, b.0, b.2))
}

/// Side of its point a name is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Side {
    #[default]
    Right,
    Left,
    Below,
    Above,
}

impl Side {
    const ALL: [Self; 4] = [Self::Right, Self::Left, Self::Below, Self::Above];

    /// Box of a tag `width` wide beside the drop at `(x, y)`.
    fn tag(self, (x, y): (f32, f32), width: f32, grown: f32) -> Bounds {
        let (gap, rise) = (DROP.mul_add(grown, TAG_GAP), DROP_RISE * grown);
        let (left, top) = match self {
            Self::Right => (x + gap, TAG_HEIGHT.mul_add(-0.5, y - rise)),
            Self::Left => (x - gap - width, TAG_HEIGHT.mul_add(-0.5, y - rise)),
            Self::Below => (width.mul_add(-0.5, x), y + 4.0),
            Self::Above => (
                width.mul_add(-0.5, x),
                DROP.mul_add(-grown, y - rise) - EDGE - 4.0 - TAG_HEIGHT,
            ),
        };
        (left, top, left + width, top + TAG_HEIGHT)
    }
}

/// The side chosen for each name, for one state of the ink and one zoom.
#[derive(Debug, Default)]
pub(super) struct Sides {
    key: Option<(u64, i32)>,
    pub(super) of: HashMap<BookmarkId, Side>,
}

fn fill(color: SkColor) -> Paint {
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(color);
    paint
}

fn line(color: SkColor, width: f32) -> Paint {
    let mut paint = fill(color);
    paint.set_style(PaintStyle::Stroke);
    paint.set_stroke_width(width);
    paint.set_stroke_cap(PaintCap::Round);
    paint
}

/// `color` with `part` of its opacity.
fn faded(color: SkColor, part: f32) -> SkColor {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to a byte"
    )]
    let alpha = (f32::from(color.a()) * part).round().clamp(0.0, 255.0) as u8;
    color.with_a(alpha)
}

fn tint(color: Option<[u8; 4]>) -> SkColor {
    let [r, g, b, _] = color.unwrap_or(PLACE_COLORS[0]);
    SkColor::from_rgb(r, g, b)
}

fn rect((x0, y0, x1, y1): Bounds) -> Rect {
    Rect::new(x0, y0, x1, y1)
}

/// A drop with its tip at the origin.
fn drop_path() -> Path {
    // Where the straight sides leave the circle: tangents from the tip.
    let sin = DROP / DROP_RISE;
    let start = sin.asin().to_degrees();
    let mut path = PathBuilder::new();
    path.move_to((0.0, 0.0));
    path.arc_to(
        Rect::new(-DROP, -DROP_RISE - DROP, DROP, DROP - DROP_RISE),
        180.0 - start,
        2.0f32.mul_add(start, 180.0),
        false,
    );
    path.close();
    path.detach()
}

fn draw_name(canvas: &Canvas, name: &Name, (x, y): (f32, f32), color: SkColor) {
    if let Some(blob) = &name.blob {
        canvas.draw_text_blob(blob, (x, y + name.base), &fill(color));
    }
}

/// A point as it is painted.
#[derive(Clone, Copy)]
struct Drop {
    at: (f32, f32),
    color: SkColor,
    grown: f32,
}

impl Drop {
    fn paint(self, canvas: &Canvas) {
        thread_local! {
            static DROP_PATH: Path = drop_path();
        }
        canvas.save();
        canvas.translate(self.at);
        canvas.scale((self.grown, self.grown));
        DROP_PATH.with(|path| {
            canvas.draw_path(path, &line(SkColor::WHITE, 2.0 * EDGE));
            canvas.draw_path(path, &fill(self.color));
        });
        canvas.draw_circle((0.0, -DROP_RISE), HOLE, &fill(SkColor::WHITE));
        canvas.restore();
    }

    /// The ring that opens around it on arrival, `t` of the way.
    fn paint_ring(self, canvas: &Canvas, t: f32) {
        let middle = (self.at.0, DROP_RISE.mul_add(-0.6, self.at.1));
        let open = 1.0 - (1.0 - t).powi(3);
        let left = 1.0 - t;
        canvas.draw_circle(
            middle,
            open.mul_add(16.0, 12.0),
            &fill(faded(self.color, 0.2 * left)),
        );
        canvas.draw_circle(
            middle,
            open.mul_add(16.0, 12.0),
            &line(faded(self.color, 0.6 * left), 2.0),
        );
        canvas.draw_circle(
            middle,
            open.mul_add(30.0, 12.0),
            &line(faded(self.color, 0.35 * left), 3.0),
        );
    }
}

/// The four corners of a zone.
fn corners(b: Bounds, reach: f32) -> Path {
    let round = ROUND.min(reach * 0.5);
    let mut path = PathBuilder::new();
    for (x, y, right, down) in [
        (b.0, b.1, 1.0_f32, 1.0_f32),
        (b.2, b.1, -1.0, 1.0),
        (b.2, b.3, -1.0, -1.0),
        (b.0, b.3, 1.0, -1.0),
    ] {
        path.move_to((x, down.mul_add(reach, y)));
        path.line_to((x, down.mul_add(round, y)));
        path.quad_to((x, y), (right.mul_add(round, x), y));
        path.line_to((right.mul_add(reach, x), y));
    }
    path.detach()
}

impl Board {
    /// Where a point is painted: a drag takes it along before it is
    /// stored.
    fn point_shown(&self, point: &crate::bookmark::Bookmark) -> (f32, f32) {
        let world = self.bookmark_world_position(point);
        let mut at = (world.x, world.y);
        if let Some(by) = self
            .places
            .drag
            .filter(|drag| drag.id == point.id)
            .and_then(|drag| drag.by)
        {
            at = (at.0 + by.0, at.1 + by.1);
        } else if let Some((selection, by)) = self.dragged() {
            let goes = point.stuck_to.map_or_else(
                || self.selected_box_at(selection, at),
                |stuck| selection.strokes.contains(&stuck.stroke),
            );
            if goes {
                at = by.point(at);
            }
        }
        self.world_to_screen(at.0, at.1)
    }

    fn zone_shown(&self, zone: &crate::place::Zone) -> Bounds {
        let mut frame: Frame = zone.frame;
        if let Some((grip, by)) = self
            .places
            .drag
            .filter(|drag| drag.id == zone.id)
            .and_then(|drag| Some((drag.grip, drag.by?)))
        {
            frame = pulled(frame, grip, by);
        } else if let Some((selection, by)) = self.dragged()
            && selection.zones.contains(&zone.id)
        {
            frame = carried(frame, &by);
        }
        self.frame_on_screen(frame)
    }

    /// How much of the names shows: they step back while ink goes down.
    fn names_shown(&self) -> f32 {
        if self.active.is_some() {
            return STEPPED_BACK;
        }
        let Some(since) = self.places.inked.map(|at| at.elapsed()) else {
            return 1.0;
        };
        if since >= WRITING {
            return 1.0;
        }
        let t = since.as_secs_f32() / WRITING.as_secs_f32();
        // Still for the pause between two letters, then back.
        (1.0 - STEPPED_BACK).mul_add(((t - 0.6) / 0.4).clamp(0.0, 1.0), STEPPED_BACK)
    }

    /// Points and zones, over the ink.
    #[sismo::function("place::paint")]
    pub(in crate::canvas) fn paint_places(&self, canvas: &Canvas) {
        if self.places.hidden || !self.has_places() {
            return;
        }
        let shown = self.names_shown();
        let arrival = self.places.arrival.and_then(|arrival| {
            let t = arrival.since.elapsed().as_secs_f32() / ARRIVAL.as_secs_f32();
            let shown = if self.beautify_options().animate {
                t
            } else {
                STILL
            };
            (t < 1.0).then_some((arrival.id, shown))
        });
        let (width, height) = self.last_surface_size;
        let screen = (-80.0, -80.0, width + 80.0, height + 80.0);
        for zone in self.doc.zones() {
            let b = self.zone_shown(zone);
            if b.0 > screen.2 || b.2 < screen.0 || b.1 > screen.3 || b.3 < screen.1 {
                continue;
            }
            let flash = arrival.filter(|(id, _)| *id == zone.id).map(|(_, t)| t);
            self.paint_zone(canvas, zone, b, shown, flash);
        }
        let far = self.places_far();
        if !far {
            self.choose_sides();
        }
        let points = self.doc.bookmarks();
        // The picked one goes over the rest.
        let picked = self.places.picked;
        let last = points.iter().filter(|p| Some(p.id) == picked);
        for point in points.iter().filter(|p| Some(p.id) != picked).chain(last) {
            let at = self.point_shown(point);
            if !within(screen, at.0, at.1) {
                continue;
            }
            let is_picked = Some(point.id) == picked;
            let drop = Drop {
                at,
                color: tint(point.color),
                grown: match (is_picked, far) {
                    (true, _) => PICKED,
                    (false, true) => SMALL,
                    (false, false) => 1.0,
                },
            };
            if let Some((_, t)) = arrival.filter(|(id, _)| *id == point.id) {
                drop.paint_ring(canvas, t);
            }
            drop.paint(canvas);
            if (!far || is_picked)
                && let Some(text) = self.doc.point_name(point.id)
            {
                let side = self.places.sides.borrow().of.get(&point.id).copied();
                self.paint_tag(
                    canvas,
                    drop,
                    text,
                    side.unwrap_or_default(),
                    is_picked,
                    shown,
                );
            }
        }
        if (arrival.is_some() || shown < 1.0 && self.active.is_none())
            && let Some(notifier) = &self.notifier
        {
            notifier.ping();
        }
    }

    fn paint_tag(
        &self,
        canvas: &Canvas,
        drop: Drop,
        text: &str,
        side: Side,
        picked: bool,
        shown: f32,
    ) {
        let name = name(text);
        let b = side.tag(drop.at, 2.0f32.mul_add(TAG_PAD, name.width), drop.grown);
        let shown = if picked { 1.0 } else { shown };
        let edge = if picked { self.accent() } else { TAG_LINE };
        canvas.draw_round_rect(rect(b), ROUND, ROUND, &fill(faded(SkColor::WHITE, shown)));
        canvas.draw_round_rect(rect(b), ROUND, ROUND, &line(faded(edge, shown), 1.0));
        draw_name(canvas, &name, (b.0 + TAG_PAD, b.1), faded(INK, shown));
    }

    fn paint_zone(
        &self,
        canvas: &Canvas,
        zone: &crate::place::Zone,
        b: Bounds,
        shown: f32,
        flash: Option<f32>,
    ) {
        let color = tint(zone.color);
        if let Some(t) = flash {
            // Up at once, then slowly away.
            let part = if t < 0.15 { t / 0.15 } else { (1.0 - t) / 0.85 };
            canvas.draw_rect(rect(b), &fill(faded(color, 0.2 * part)));
        }
        if self.places.picked == Some(zone.id) {
            canvas.draw_rect(rect(b), &fill(faded(color, 0.08)));
            canvas.draw_rect(rect(b), &line(color, 1.75));
            if !self.is_read_only() {
                for at in [(b.0, b.1), (b.2, b.1), (b.2, b.3), (b.0, b.3)] {
                    canvas.draw_circle(at, HANDLE, &fill(SkColor::WHITE));
                    canvas.draw_circle(at, HANDLE, &line(color, 1.75));
                }
            }
            return;
        }
        let far = self.places_far();
        let width = if far { 1.5 } else { 2.5 };
        canvas.draw_path(&corners(b, corner_reach(b, far)), &line(color, width));
        if !far && !zone.name.is_empty() {
            let name = name(&zone.name);
            let tab = tab_bounds(b, &zone.name);
            canvas.draw_round_rect(rect(tab), ROUND, ROUND, &fill(faded(color, shown)));
            draw_name(
                canvas,
                &name,
                (tab.0 + TAB_PAD, tab.1),
                faded(SkColor::WHITE, shown),
            );
        }
    }

    /// Put every name where it covers no ink, if there is such a side. Kept
    /// until the ink or the zoom changes.
    #[sismo::function("place::choose_sides")]
    fn choose_sides(&self) {
        // Not under a finger or a pen: it would jump about, and costs.
        if self.active.is_some() || self.gesture_active || self.dragging_selection() {
            return;
        }
        #[expect(clippy::cast_possible_truncation, reason = "a small logarithm")]
        let zoom = (self.viewport.scale.max(f32::EPSILON).log2() * 4.0).round() as i32;
        let key = Some((self.ink_rev, zoom));
        if self.places.sides.borrow().key == key {
            return;
        }
        let of = self
            .doc
            .bookmarks()
            .iter()
            .filter_map(|point| {
                let text = self.doc.point_name(point.id)?;
                let at = self.point_on_screen(point);
                let width = 2.0f32.mul_add(TAG_PAD, name(text).width);
                let side = Side::ALL
                    .into_iter()
                    .find(|side| !self.is_inked(side.tag(at, width, 1.0)))
                    .unwrap_or_default();
                Some((point.id, side))
            })
            .collect();
        *self.places.sides.borrow_mut() = Sides { key, of };
    }

    /// Whether ink, text or a picture shows inside the surface box.
    fn is_inked(&self, (x0, y0, x1, y1): Bounds) -> bool {
        let (wx0, wy0) = self.screen_to_world(x0, y0);
        let (wx1, wy1) = self.screen_to_world(x1, y1);
        let b = (wx0, wy0, wx1, wy1);
        let ink = self
            .spatial
            .query_rect(wx0, wy0, wx1, wy1)
            .into_iter()
            .filter_map(|id| self.stroke(id))
            .any(|stroke| crosses(&stroke.display_points(), b));
        ink || self.doc.layers.iter().filter(|l| l.visible).any(|layer| {
            layer
                .texts
                .iter()
                .any(|text| overlap(text.frame.bounds(self.text_height(text.id)), b))
                || layer
                    .images
                    .iter()
                    .any(|image| overlap(image.frame.bounds(image.height), b))
        })
    }
}

fn overlap(a: Bounds, b: Bounds) -> bool {
    a.0 < b.2 && a.2 > b.0 && a.1 < b.3 && a.3 > b.1
}

/// Whether the line through `points` enters `b`.
fn crosses(points: &[crate::brush::InkPoint], b: Bounds) -> bool {
    points.iter().any(|p| within(b, p.x, p.y))
        || points.windows(2).any(|pair| {
            // Long straight sides have no point inside.
            let (a, z) = ((pair[0].x, pair[0].y), (pair[1].x, pair[1].y));
            let (dx, dy) = (z.0 - a.0, z.1 - a.1);
            let mut enter = 0.0_f32;
            let mut leave = 1.0_f32;
            for (from, by, lo, hi) in [(a.0, dx, b.0, b.2), (a.1, dy, b.1, b.3)] {
                if by.abs() < f32::EPSILON {
                    if from < lo || from > hi {
                        return false;
                    }
                    continue;
                }
                let (one, two) = ((lo - from) / by, (hi - from) / by);
                enter = enter.max(one.min(two));
                leave = leave.min(one.max(two));
            }
            enter <= leave
        })
}
