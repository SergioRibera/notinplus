//! What the eraser takes: ink is a line with a width, and a circle that
//! touches any of it cuts the line there, through its whole thickness.
//!
//! While the eraser is down the document stays as it is: the pieces left of
//! each stroke are kept, and drawn, apart, and those same pieces go into
//! the document when it lifts.

use std::collections::HashMap;
use std::sync::OnceLock;

use freya_engine::prelude::Path;

use super::{Board, interp};
use crate::brush::{BrushKind, BrushPreset, CapStyle, HighlighterTip, InkPoint, Stroke};
use crate::doc_op::DocOp;
use crate::ids::StrokeId;
use crate::image_box::ImageBoxId;
use crate::render::{BrushRegistry, straight_tip};
use crate::text_box::TextBoxId;

/// A piece shorter than this is what a cut right at a point leaves behind.
const CRUMB: f32 = 0.05;

/// More circles than these between two samples are a jump, not a rub.
const MAX_BETWEEN: u16 = 256;

/// A circle of the eraser, in world units.
#[derive(Clone, Copy, Debug)]
struct Rub {
    x: f32,
    y: f32,
    r: f32,
}

/// How the ink of a stroke lies across its line.
#[derive(Clone, Copy, Debug)]
enum Nib {
    /// Square to the line, as wide as the pressure says.
    Round(BrushPreset),
    /// Turned to one angle, whatever way the line goes: half of it.
    Slanted { half: f32, angle_deg: f32 },
}

impl Nib {
    fn half(&self, p: &InkPoint) -> f32 {
        match self {
            Self::Round(preset) => 0.5 * preset.width(p.pressure_f32(), p.tilt_f32()),
            Self::Slanted { half, .. } => *half,
        }
    }

    /// From the line from `a` to `b` to the edge of its ink. `alone` when
    /// that is the whole line.
    fn reach(&self, a: &InkPoint, b: &InkPoint, alone: bool) -> (f32, f32) {
        match self {
            Self::Slanted { half, .. } if alone => straight_tip(a, b, *half).unwrap_or_default(),
            Self::Slanted { half, angle_deg } => {
                let (sin, cos) = angle_deg.to_radians().sin_cos();
                (cos * half, sin * half)
            }
            Self::Round(_) => {
                let half = self.half(a).max(self.half(b));
                let (dx, dy) = (b.x - a.x, b.y - a.y);
                let length = dx.hypot(dy);
                if length > 0.0 {
                    (-dy / length * half, dx / length * half)
                } else {
                    (0.0, half)
                }
            }
        }
    }
}

/// The stretch of the line from `a` to `b`, as fractions of it, whose ink
/// reaches `edge` to each side and is touched by `rub`.
fn touched_stretch(a: &InkPoint, b: &InkPoint, edge: (f32, f32), rub: Rub) -> Option<(f32, f32)> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let (fx, fy) = (a.x - rub.x, a.y - rub.y);
    let (far_x, far_y) = (rub.r + edge.0.abs(), rub.r + edge.1.abs());
    if fx.min(fx + dx) > far_x
        || fx.max(fx + dx) < -far_x
        || fy.min(fy + dy) > far_y
        || fy.max(fy + dy) < -far_y
    {
        return None;
    }
    // Where the middle of the ink may be for its ends to reach the circle.
    let ends = [edge, (-edge.0, -edge.1)]
        .into_iter()
        .filter_map(|(ox, oy)| within_circle((fx - ox, fy - oy), (dx, dy), rub.r));
    // And for what is between them.
    let wide = edge.0.hypot(edge.1);
    let between = (wide > 0.0)
        .then(|| {
            let (ux, uy) = (edge.0 / wide, edge.1 / wide);
            let along = within_band(fx.mul_add(ux, fy * uy), dx.mul_add(ux, dy * uy), wide)?;
            let across = within_band(fy.mul_add(ux, -fx * uy), dy.mul_add(ux, -dx * uy), rub.r)?;
            let both = (along.0.max(across.0), along.1.min(across.1));
            (both.0 <= both.1).then_some(both)
        })
        .flatten();
    let (from, to) = ends
        .chain(between)
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
    (from <= 1.0 && to >= 0.0).then(|| (from.max(0.0), to.min(1.0)))
}

/// For which `t` in 0 to 1 `at + t * by` is within `r` of the origin.
fn within_circle(at: (f32, f32), by: (f32, f32), r: f32) -> Option<(f32, f32)> {
    let aa = by.0.mul_add(by.0, by.1 * by.1);
    let cc = r.mul_add(-r, at.0.mul_add(at.0, at.1 * at.1));
    if aa <= f32::EPSILON {
        return (cc <= 0.0).then_some((0.0, 1.0));
    }
    let bb = at.0.mul_add(by.0, at.1 * by.1);
    let root = bb.mul_add(bb, -aa * cc);
    if root < 0.0 {
        return None;
    }
    let root = root.sqrt();
    in_line((-bb - root) / aa, (-bb + root) / aa)
}

/// For which `t` in 0 to 1 `at + t * by` is within `half` of zero.
fn within_band(at: f32, by: f32, half: f32) -> Option<(f32, f32)> {
    if by.abs() <= f32::EPSILON {
        return (at.abs() <= half).then_some((0.0, 1.0));
    }
    let (s, t) = ((-half - at) / by, (half - at) / by);
    in_line(s.min(t), s.max(t))
}

fn in_line(from: f32, to: f32) -> Option<(f32, f32)> {
    (from <= 1.0 && to >= 0.0).then(|| (from.max(0.0), to.min(1.0)))
}

/// One line of ink, with how it ends.
#[derive(Clone, Debug)]
struct Line {
    points: Vec<InkPoint>,
    cap_start: CapStyle,
    cap_end: CapStyle,
}

impl Line {
    fn length(&self) -> f32 {
        self.points
            .windows(2)
            .map(|pair| (pair[1].x - pair[0].x).hypot(pair[1].y - pair[0].y))
            .sum()
    }

    /// Whether `rub` touches the ink round the end at `tip`, past the line,
    /// which came from `from`.
    fn round_end_touched(nib: &Nib, tip: &InkPoint, from: &InkPoint, rub: Rub) -> bool {
        let (dx, dy) = (rub.x - tip.x, rub.y - tip.y);
        let past = dx.mul_add(tip.x - from.x, dy * (tip.y - from.y)) >= 0.0;
        past && dx.hypot(dy) <= rub.r + nib.half(tip)
    }

    /// What `rub` leaves of the line, `None` when it does not touch it. A cut
    /// end is flat, so nothing bulges back into where the eraser was.
    fn cut(&self, nib: &Nib, rub: Rub) -> Option<Vec<Self>> {
        let points = self.points.as_slice();
        let (mut cap_start, mut cap_end) = (self.cap_start, self.cap_end);
        let mut touched = false;
        match points {
            [] => return None,
            [dot] => {
                let near = (rub.x - dot.x).hypot(rub.y - dot.y) <= rub.r + nib.half(dot);
                return near.then(Vec::new);
            }
            [first, second, ..] if matches!(nib, Nib::Round(_)) => {
                if cap_start == CapStyle::Round && Self::round_end_touched(nib, first, second, rub)
                {
                    touched = true;
                    cap_start = CapStyle::Flat;
                }
                if let [.., before, last] = points
                    && cap_end == CapStyle::Round
                    && Self::round_end_touched(nib, last, before, rub)
                {
                    touched = true;
                    cap_end = CapStyle::Flat;
                }
            }
            _ => {}
        }

        let alone = points.len() == 2;
        let stretch =
            |a: &InkPoint, b: &InkPoint| touched_stretch(a, b, nib.reach(a, b, alone), rub);
        touched |= points
            .windows(2)
            .any(|pair| stretch(&pair[0], &pair[1]).is_some());
        if !touched {
            return None;
        }

        let mut left: Vec<Self> = Vec::new();
        let mut open = Self {
            points: vec![points[0]],
            cap_start,
            cap_end: CapStyle::Flat,
        };
        for pair in points.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            let Some((from, to)) = stretch(a, b) else {
                if open.points.is_empty() {
                    open.points.push(*a);
                }
                open.points.push(*b);
                continue;
            };
            if from > 0.0 {
                if open.points.is_empty() {
                    open.points.push(*a);
                }
                open.points.push(interp(a, b, from));
            }
            let next = Self {
                points: Vec::new(),
                cap_start: CapStyle::Flat,
                cap_end: CapStyle::Flat,
            };
            left.push(std::mem::replace(&mut open, next));
            if to < 1.0 {
                open.points.extend([interp(a, b, to), *b]);
            }
        }
        open.cap_end = cap_end;
        left.push(open);
        left.retain(|line| line.points.len() > 1 && line.length() > CRUMB);
        Some(left)
    }

    /// Whether the ink of the line reaches into the box.
    fn in_box(&self, nib: &Nib, bounds: (f32, f32, f32, f32)) -> bool {
        let points = self.points.as_slice();
        let round = matches!(nib, Nib::Round(_));
        let ends = [points.first(), points.last()];
        if round
            && ends.into_iter().flatten().any(|p| {
                let (x, y) = (p.x.clamp(bounds.0, bounds.2), p.y.clamp(bounds.1, bounds.3));
                (x - p.x).hypot(y - p.y) <= nib.half(p)
            })
        {
            return true;
        }
        let alone = points.len() == 2;
        points.windows(2).any(|pair| {
            let (a, b) = (&pair[0], &pair[1]);
            let (ox, oy) = nib.reach(a, b, alone);
            let corners = [
                (a.x + ox, a.y + oy),
                (b.x + ox, b.y + oy),
                (b.x - ox, b.y - oy),
                (a.x - ox, a.y - oy),
            ];
            meets_box(&corners, [(b.x - a.x, b.y - a.y), (ox, oy)], bounds)
        })
    }
}

/// Whether a parallelogram with these `sides` and the box share a point: no
/// direction square to a side of either tells them apart.
fn meets_box(
    corners: &[(f32, f32); 4],
    sides: [(f32, f32); 2],
    (x0, y0, x1, y1): (f32, f32, f32, f32),
) -> bool {
    let of_box = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
    let span = |shape: &[(f32, f32); 4], (nx, ny): (f32, f32)| {
        shape
            .iter()
            .map(|(x, y)| x.mul_add(nx, y * ny))
            .fold((f32::MAX, f32::MIN), |(lo, hi), at| {
                (lo.min(at), hi.max(at))
            })
    };
    [(1.0, 0.0), (0.0, 1.0)]
        .into_iter()
        .chain(sides.map(|(x, y)| (-y, x)))
        .all(|axis| {
            let (a, b) = (span(corners, axis), span(&of_box, axis));
            a.0 <= b.1 && b.0 <= a.1
        })
}

/// A stroke as the lines it is shown with.
fn shown_lines(stroke: &Stroke) -> impl Iterator<Item = Line> {
    stroke.display().into_iter().map(|line| Line {
        points: line.into_owned(),
        cap_start: stroke.cap_start,
        cap_end: stroke.cap_end,
    })
}

/// Whether the bare line of `stroke` passes within `r` of a world point.
pub(super) fn line_near(stroke: &Stroke, x: f32, y: f32, r: f32) -> bool {
    let rub = Rub { x, y, r };
    stroke.display().iter().any(|line| match &**line {
        [] => false,
        [dot] => (x - dot.x).hypot(y - dot.y) <= r,
        points => points
            .windows(2)
            .any(|pair| touched_stretch(&pair[0], &pair[1], (0.0, 0.0), rub).is_some()),
    })
}

/// A piece left of a stroke.
#[derive(Debug)]
struct Piece {
    line: Line,
    /// Built when first drawn: several cuts may fall between two frames.
    path: OnceLock<Path>,
}

impl From<Line> for Piece {
    fn from(line: Line) -> Self {
        Self {
            line,
            path: OnceLock::new(),
        }
    }
}

/// A stroke the eraser has touched.
#[derive(Debug)]
pub(super) struct Rubbed {
    layer_id: u32,
    original: Stroke,
    nib: Nib,
    preset: BrushPreset,
    tip: Option<HighlighterTip>,
    pieces: Vec<Piece>,
}

impl Rubbed {
    /// How each piece looks.
    pub(super) fn paths<'a>(
        &'a self,
        registry: &'a BrushRegistry,
    ) -> impl Iterator<Item = &'a Path> {
        self.pieces.iter().map(|piece| {
            piece.path.get_or_init(|| {
                let stroke = self.stroke(self.original.id, piece.line.clone());
                registry.stroke_path(&self.preset, &stroke, self.tip)
            })
        })
    }

    /// Cut the pieces where `rub` touches them.
    fn rub(&mut self, rub: Rub) {
        let mut left = Vec::with_capacity(self.pieces.len() + 1);
        for piece in std::mem::take(&mut self.pieces) {
            let Some(cut) = piece.line.cut(&self.nib, rub) else {
                left.push(piece);
                continue;
            };
            // What is left of a highlight drawn by hand is not a straight
            // one, which is what two points are.
            let by_hand = self.preset.kind == BrushKind::Highlighter && piece.line.points.len() > 2;
            for mut line in cut {
                if by_hand && let [a, b] = line.points.as_slice() {
                    let between = interp(a, b, 0.5);
                    line.points.insert(1, between);
                }
                left.push(line.into());
            }
        }
        self.pieces = left;
    }

    /// The piece `line` as a stroke of its own. A beautified stroke or a
    /// figure is cut where it is shown, and stays as plain ink.
    fn stroke(&self, id: StrokeId, line: Line) -> Stroke {
        Stroke {
            id,
            brush: self.original.brush,
            color: self.original.color,
            cap_start: line.cap_start,
            cap_end: line.cap_end,
            points: line.points,
            fix: None,
            shape: None,
        }
    }
}

/// An erase under way.
#[derive(Debug, Default)]
pub(super) struct EraseSession {
    last: Option<Rub>,
    rubbed: Vec<Rubbed>,
    /// Where each stroke is in `rubbed`.
    index: HashMap<StrokeId, usize>,
    /// What goes whole when the eraser lifts.
    texts: Vec<TextBoxId>,
    images: Vec<ImageBoxId>,
}

impl EraseSession {
    /// Whether no ink has been touched yet.
    pub(super) const fn is_blank(&self) -> bool {
        self.rubbed.is_empty()
    }

    /// What is left of stroke `id`, when the eraser touched it.
    pub(super) fn left_of(&self, id: StrokeId) -> Option<&Rubbed> {
        self.rubbed.get(*self.index.get(&id)?)
    }
}

impl Board {
    fn nib(&self, preset: &BrushPreset, tip: Option<HighlighterTip>) -> Nib {
        let tip = match preset.kind {
            BrushKind::Highlighter => tip.unwrap_or_else(|| self.highlighter_state.get()),
            _ => HighlighterTip::Round,
        };
        match tip {
            HighlighterTip::Round => Nib::Round(*preset),
            HighlighterTip::Bevel { angle_deg } => Nib::Slanted {
                half: 0.5 * preset.width(0.5, 0.0),
                angle_deg,
            },
        }
    }

    /// Strokes of the active layer the eraser may take whose ink could
    /// reach into the box: their place in the layer, and themselves.
    fn erasable_near(
        &self,
        (x0, y0, x1, y1): (f32, f32, f32, f32),
    ) -> impl Iterator<Item = (usize, &Stroke, Nib)> {
        // The index knows the lines, not how wide their ink is.
        let widest = 0.5
            * self
                .doc
                .brushes
                .iter()
                .map(|preset| preset.width(1.0, 0.0).max(preset.width(1.0, 1.0)))
                .fold(0.0, f32::max);
        let near = self
            .spatial
            .query_rect(x0 - widest, y0 - widest, x1 + widest, y1 + widest);
        sismo::counter!("canvas.erase_candidates", near.len());
        let layer = self
            .doc
            .layer(self.doc.active_layer)
            .filter(|layer| layer.visible && !layer.locked);
        near.into_iter().filter_map(move |id| {
            let layer = layer?;
            let &(layer_id, at) = self.stroke_index.get(&id)?;
            let stroke = layer.strokes.get(at).filter(|_| layer_id == layer.id)?;
            let preset = self.doc.preset(stroke.brush)?;
            Some((at, stroke, self.nib(preset, self.doc.tip(id))))
        })
    }

    /// Rub from the last sample to this one.
    #[sismo::function("canvas::apply_erase")]
    pub(super) fn apply_erase(&mut self, sample: InkPoint) {
        let radius = 0.5
            * self
                .current_preset
                .width(sample.pressure_f32(), sample.tilt_f32());
        if radius <= 0.0 {
            return;
        }
        let Some(mut session) = self.erase_session.take() else {
            return;
        };
        let to = Rub {
            x: sample.x,
            y: sample.y,
            r: radius,
        };
        let from = session.last.replace(to).unwrap_or(to);
        let far = (to.x - from.x).hypot(to.y - from.y);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a whole number clamped to the u16 range"
        )]
        let steps = (far / radius).ceil().clamp(1.0, f32::from(MAX_BETWEEN)) as u16;
        for step in 1..=steps {
            let t = f32::from(step) / f32::from(steps);
            self.rub(
                &mut session,
                Rub {
                    x: (to.x - from.x).mul_add(t, from.x),
                    y: (to.y - from.y).mul_add(t, from.y),
                    r: (to.r - from.r).mul_add(t, from.r),
                },
            );
        }
        self.erase_session = Some(session);
    }

    fn rub(&self, session: &mut EraseSession, rub: Rub) {
        let Rub { x, y, r } = rub;
        for id in self.texts_touching_circle(x, y, r) {
            if !session.texts.contains(&id) {
                session.texts.push(id);
            }
        }
        for id in self.images_touching_circle(x, y, r) {
            if !session.images.contains(&id) {
                session.images.push(id);
            }
        }
        for (_, stroke, nib) in self.erasable_near((x - r, y - r, x + r, y + r)) {
            if let Some(&at) = session.index.get(&stroke.id) {
                session.rubbed[at].rub(rub);
                continue;
            }
            if !shown_lines(stroke).any(|line| line.cut(&nib, rub).is_some()) {
                continue;
            }
            let Some(preset) = self.doc.preset(stroke.brush) else {
                continue;
            };
            let mut rubbed = Rubbed {
                layer_id: self.doc.active_layer,
                original: stroke.clone(),
                nib,
                preset: *preset,
                tip: self.doc.tip(stroke.id),
                pieces: shown_lines(stroke).map(Piece::from).collect(),
            };
            rubbed.rub(rub);
            session.index.insert(stroke.id, session.rubbed.len());
            session.rubbed.push(rubbed);
        }
    }

    /// Put what is left of everything touched in the place of the originals.
    /// The caller wraps this in one undo step.
    #[sismo::function("canvas::finalize_erase_session")]
    pub(super) fn finalize_erase(&mut self, session: EraseSession) {
        sismo::counter!("canvas.erase_originals", session.rubbed.len());
        self.erase_texts(&session.texts);
        self.erase_images(&session.images);
        for mut rubbed in session.rubbed {
            self.apply_op(DocOp::RemoveStroke {
                id: rubbed.original.id,
            });
            for piece in std::mem::take(&mut rubbed.pieces) {
                let stroke = rubbed.stroke(self.doc.allocate_stroke_id(), piece.line);
                for op in DocOp::push_stroke(rubbed.layer_id, stroke, rubbed.tip) {
                    self.apply_op(op);
                }
            }
        }
    }

    /// Delete the topmost thing of the active layer under a tap.
    #[sismo::function("canvas::erase_stroke_at")]
    pub(super) fn erase_stroke_at(&mut self, x: f32, y: f32) {
        // The size at half pressure, with some room for small ones.
        let r = (0.5 * self.current_preset.width(0.5, 0.0)).max(4.0);
        let rub = Rub { x, y, r };
        let top = self
            .erasable_near((x - r, y - r, x + r, y + r))
            .filter(|(_, stroke, nib)| shown_lines(stroke).any(|l| l.cut(nib, rub).is_some()))
            .max_by_key(|(at, ..)| *at)
            .map(|(_, stroke, _)| stroke.id);
        if let Some(id) = top {
            self.apply_op(DocOp::RemoveStroke { id });
        } else if let Some(&text) = self.texts_touching_circle(x, y, r).last() {
            self.erase_texts(&[text]);
        } else if let Some(&image) = self.images_touching_circle(x, y, r).last() {
            self.erase_images(&[image]);
        }
    }

    /// Delete everything of the active layer that reaches into the world
    /// box, in one undo step. Nothing there leaves no undo step.
    #[sismo::function("canvas::erase_strokes_in_rect")]
    pub(super) fn erase_strokes_in_rect(&mut self, min_x: f32, min_y: f32, max_x: f32, max_y: f32) {
        if (max_x - min_x).abs() < f32::EPSILON || (max_y - min_y).abs() < f32::EPSILON {
            return;
        }
        let bounds = (min_x, min_y, max_x, max_y);
        let strokes: Vec<StrokeId> = self
            .erasable_near(bounds)
            .filter(|(_, stroke, nib)| shown_lines(stroke).any(|line| line.in_box(nib, bounds)))
            .map(|(_, stroke, _)| stroke.id)
            .collect();
        let texts = self.texts_in_rect(min_x, min_y, max_x, max_y);
        let images = self.images_in_rect(min_x, min_y, max_x, max_y);
        if strokes.is_empty() && texts.is_empty() && images.is_empty() {
            return;
        }
        self.undo.begin();
        for id in strokes {
            self.apply_op(DocOp::RemoveStroke { id });
        }
        self.erase_texts(&texts);
        self.erase_images(&images);
        self.undo.commit();
    }
}
