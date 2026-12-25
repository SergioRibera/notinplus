//! Lines and arrows that end on a figure hold on to it.
//!
//! Nothing says so in the document: a line holds a figure when one of its
//! ends is on a corner or on the middle of a side of it. Moving the figure
//! then takes that end along, and drawing a line near a figure shows where
//! it can hold.

use freya_engine::prelude::{Canvas, Color as SkColor, Paint, PaintStyle};
use notin_beautify::{Pt, ShapeGeom};

use super::select::{Reshape, Selection, figure_outline, hull};
use super::{Board, Bounds};
use crate::brush::{BrushKind, ShapeMode};
use crate::doc_op::DocOp;
use crate::ids::StrokeId;

/// An end this close to a hold takes it, in surface pixels.
const REACH: f32 = 14.0;
/// A figure this close to the end shows its holds, in surface pixels.
const NEAR: f32 = 26.0;
/// An end this close to a hold is on it, in world units.
const TOUCH: f32 = 0.75;
const HOLD_RADIUS: f32 = 5.0;

/// The middles of the sides of a closed figure; empty for a line.
pub(super) fn middles(geom: &ShapeGeom) -> Vec<Pt> {
    match geom {
        ShapeGeom::Line { .. } | ShapeGeom::Arrow { .. } => Vec::new(),
        ShapeGeom::Polygon { points } => points
            .iter()
            .zip(points.iter().cycle().skip(1))
            .map(|(a, b)| a.lerp(*b, 0.5))
            .collect(),
        ShapeGeom::Ellipse {
            center,
            rx,
            ry,
            rotation,
        } => {
            let (sin, cos) = rotation.sin_cos();
            [(*rx, 0.0), (0.0, *ry), (-*rx, 0.0), (0.0, -*ry)]
                .into_iter()
                .map(|(x, y): (f32, f32)| {
                    Pt::new(
                        x.mul_add(cos, -y * sin) + center.x,
                        x.mul_add(sin, y * cos) + center.y,
                    )
                })
                .collect()
        }
    }
}

/// Everywhere a line can hold a closed figure.
fn holds(geom: &ShapeGeom) -> Vec<Pt> {
    let mut all = middles(geom);
    match geom {
        ShapeGeom::Polygon { points } => all.extend(points),
        ShapeGeom::Ellipse { center, .. } => all.push(*center),
        ShapeGeom::Line { .. } | ShapeGeom::Arrow { .. } => {}
    }
    all
}

const fn ends(geom: &ShapeGeom) -> Option<(Pt, Pt)> {
    match geom {
        ShapeGeom::Line { a, b } | ShapeGeom::Arrow { a, b, .. } => Some((*a, *b)),
        ShapeGeom::Polygon { .. } | ShapeGeom::Ellipse { .. } => None,
    }
}

/// A line that goes where the figure it holds goes, by one end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Follower {
    pub(super) id: StrokeId,
    ends: (Pt, Pt),
    /// Which of the ends goes.
    goes: (bool, bool),
}

impl Follower {
    /// What happens to the line when its figure goes through `by`.
    pub(super) fn follow(&self, by: &Reshape) -> Reshape {
        let place = |end: Pt, goes: bool| {
            if goes {
                let (x, y) = by.point((end.x, end.y));
                Pt::new(x, y)
            } else {
                end
            }
        };
        Reshape::between(
            self.ends,
            (
                place(self.ends.0, self.goes.0),
                place(self.ends.1, self.goes.1),
            ),
        )
    }
}

/// The figures a line being drawn can hold.
#[derive(Debug, Default)]
pub(super) struct Connecting {
    figures: Vec<(Bounds, Vec<Pt>)>,
    /// The one showing its holds.
    near: Option<usize>,
}

impl Board {
    /// The lines that hold on to what `selection` moves and do not simply
    /// move with it.
    pub(super) fn followers(&self, selection: &Selection) -> Vec<Follower> {
        let mut moving = Vec::new();
        let mut still = Vec::new();
        let mut lines = Vec::new();
        for layer in &self.doc.layers {
            for stroke in &layer.strokes {
                let Some(shape) = &stroke.shape else {
                    continue;
                };
                let taken = selection.strokes.contains(&stroke.id);
                if let Some(ends) = ends(&shape.geom) {
                    if !layer.locked {
                        lines.push((stroke.id, ends, taken));
                    }
                } else if taken {
                    moving.extend(holds(&shape.geom));
                } else if layer.visible {
                    still.extend(holds(&shape.geom));
                }
            }
        }
        if moving.is_empty() {
            return Vec::new();
        }
        let on = |all: &[Pt], end: Pt| all.iter().any(|hold| hold.distance(end) <= TOUCH);
        lines
            .into_iter()
            .filter_map(|(id, ends, taken)| {
                let held = (on(&moving, ends.0), on(&moving, ends.1));
                if !held.0 && !held.1 {
                    return None;
                }
                // One that is taken too lets go only of blank paper.
                let goes = |held: bool, end: Pt| held || (taken && !on(&still, end));
                let goes = (goes(held.0, ends.0), goes(held.1, ends.1));
                (!(taken && goes.0 && goes.1)).then_some(Follower { id, ends, goes })
            })
            .collect()
    }

    /// Changes that make `followers` go along with `by`.
    pub(super) fn follow_ops(&self, followers: &[Follower], by: &Reshape) -> Vec<DocOp> {
        followers
            .iter()
            .filter_map(|follower| {
                let stroke = follower.follow(by).stroke(self.stroke(follower.id)?);
                Some(DocOp::SetStroke { stroke })
            })
            .collect()
    }

    /// A line of the figures tool starts: find what it can hold.
    pub(super) fn connect_begin(&mut self) {
        self.connecting = Connecting::default();
        let BrushKind::Shape(ShapeMode::Line | ShapeMode::Dashed | ShapeMode::Arrow) =
            self.current_kind()
        else {
            return;
        };
        self.connecting.figures = self
            .doc
            .layers
            .iter()
            .filter(|layer| layer.visible)
            .flat_map(|layer| &layer.strokes)
            .filter_map(|stroke| {
                let bounds = hull(figure_outline(stroke)?)?;
                Some((bounds, middles(&stroke.shape.as_ref()?.geom)))
            })
            .collect();
    }

    /// The ends of the line from `a` to `b`, on the holds they are near.
    pub(super) fn connect(&mut self, a: Pt, b: Pt) -> (Pt, Pt) {
        let scale = self.viewport.scale.max(f32::EPSILON);
        let reach = REACH / scale;
        let nearest = |end: Pt| {
            self.connecting
                .figures
                .iter()
                .flat_map(|(_, holds)| holds)
                .map(|hold| (hold.distance(end), *hold))
                .filter(|(away, _)| *away <= reach)
                .min_by(|x, y| x.0.total_cmp(&y.0))
                .map_or(end, |(_, hold)| hold)
        };
        let ends = (nearest(a), nearest(b));
        let room = NEAR / scale;
        let away = |holds: &[Pt]| {
            holds
                .iter()
                .map(|hold| hold.distance(b))
                .fold(f32::MAX, f32::min)
        };
        self.connecting.near = self
            .connecting
            .figures
            .iter()
            .enumerate()
            .filter(|(_, ((x0, y0, x1, y1), _))| {
                b.x >= x0 - room && b.x <= x1 + room && b.y >= y0 - room && b.y <= y1 + room
            })
            .min_by(|(_, x), (_, y)| away(&x.1).total_cmp(&away(&y.1)))
            .map(|(index, _)| index);
        ends
    }

    pub(super) fn connect_end(&mut self) {
        self.connecting = Connecting::default();
    }

    /// The holds of the figure near the end of the line being drawn, in
    /// surface pixels.
    pub(super) fn paint_holds(&self, canvas: &Canvas) {
        let Some((_, holds)) = self
            .connecting
            .near
            .and_then(|index| self.connecting.figures.get(index))
        else {
            return;
        };
        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(SkColor::WHITE);
        let mut line = Paint::default();
        line.set_anti_alias(true);
        line.set_style(PaintStyle::Stroke);
        line.set_stroke_width(1.5);
        line.set_color(self.accent());
        for hold in holds {
            let at = self.world_to_screen(hold.x, hold.y);
            canvas.draw_circle(at, HOLD_RADIUS, &fill);
            canvas.draw_circle(at, HOLD_RADIUS, &line);
        }
    }
}

#[cfg(test)]
mod tests {
    use notin_beautify::ShapeGeom;

    use super::super::{HeldTool, InputMode, Pointer};
    use super::*;
    use crate::brush::{BrushPreset, InkPoint};

    fn draw(board: &mut Board, mode: ShapeMode, from: (f32, f32), to: (f32, f32)) -> StrokeId {
        board.choose_preset(BrushPreset::shape(mode));
        board.set_input_mode(InputMode::Draw);
        let at = |(x, y): (f32, f32)| InkPoint::new(x, y, 128, 0, 0);
        board.press_down(Pointer::Mouse, HeldTool::Own, at(from));
        board.press_move(Pointer::Mouse, at(to));
        board.press_up(Pointer::Mouse, to);
        board.doc().layers[0].strokes.last().expect("drawn").id
    }

    fn drag(board: &mut Board, from: (f32, f32), to: (f32, f32)) {
        board.lasso_down(from.0, from.1);
        board.lasso_move(from.0 + 20.0, from.1);
        board.lasso_move(to.0, to.1);
        board.lasso_up();
    }

    fn line(board: &Board, id: StrokeId) -> ((f32, f32), (f32, f32)) {
        let geom = &board
            .stroke(id)
            .expect("there")
            .shape
            .as_ref()
            .expect("a figure")
            .geom;
        let (a, b) = ends(geom).expect("a line");
        ((a.x, a.y), (b.x, b.y))
    }

    fn close(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 0.1 && (a.1 - b.1).abs() < 0.1
    }

    /// Two boxes far apart and an arrow from one to the other.
    fn connected() -> (Board, [StrokeId; 3]) {
        let mut board = Board::default();
        board.set_surface_size(1200.0, 900.0);
        let left = draw(&mut board, ShapeMode::Rect, (100.0, 100.0), (200.0, 160.0));
        let right = draw(&mut board, ShapeMode::Rect, (500.0, 300.0), (600.0, 360.0));
        // Near the middle of the right side, and of the top.
        let arrow = draw(&mut board, ShapeMode::Arrow, (206.0, 125.0), (546.0, 293.0));
        (board, [left, right, arrow])
    }

    #[test]
    fn an_arrow_drawn_near_two_figures_ends_on_them() {
        let (board, [_, _, arrow]) = connected();
        let (a, b) = line(&board, arrow);
        assert!(close(a, (200.0, 130.0)), "{a:?}");
        assert!(close(b, (550.0, 300.0)), "{b:?}");
        assert!(board.connecting.near.is_none(), "nothing shown afterwards");
    }

    #[test]
    fn the_holds_show_only_near_a_figure() {
        let (mut board, _) = connected();
        board.choose_preset(BrushPreset::shape(ShapeMode::Arrow));
        board.begin(InkPoint::new(300.0, 600.0, 128, 0, 0));
        board.extend(InkPoint::new(320.0, 600.0, 128, 0, 0));
        assert!(board.connecting.near.is_none());
        board.extend(InkPoint::new(540.0, 380.0, 128, 0, 0));
        assert!(board.connecting.near.is_some());
        board.cancel();
        assert!(board.connecting.near.is_none());
    }

    #[test]
    fn moving_a_figure_takes_the_end_of_its_arrow_and_undoes_as_one() {
        let (mut board, [_, right, arrow]) = connected();
        let before = board.doc().layers.clone();
        board.set_input_mode(InputMode::Lasso);
        board.select_tap(500.0, 330.0);
        assert_eq!(
            board.selection().map(|s| s.strokes.clone()),
            Some(vec![right])
        );
        drag(&mut board, (550.0, 330.0), (643.0, 477.0));
        let (a, b) = line(&board, arrow);
        assert!(close(a, (200.0, 130.0)), "the other end stays: {a:?}");
        assert!(close(b, (643.0, 447.0)), "{b:?}");
        // And again: it still holds.
        board.nudge_selection(0.0, 10.0);
        assert!(close(line(&board, arrow).1, (643.0, 457.0)));
        board.undo();
        board.undo();
        assert_eq!(board.doc().layers, before);
    }

    #[test]
    fn an_arrow_alone_lets_go_and_one_taken_with_a_figure_keeps_the_other() {
        let (mut board, [left, right, arrow]) = connected();
        let take = |board: &mut Board, strokes: Vec<StrokeId>| {
            board.set_selection(Selection::strokes(strokes));
        };
        take(&mut board, vec![left, arrow]);
        board.nudge_selection(-30.0, 0.0);
        let (a, b) = line(&board, arrow);
        assert!(
            close(a, (170.0, 130.0)) && close(b, (550.0, 300.0)),
            "{a:?} {b:?}"
        );
        take(&mut board, vec![left, right, arrow]);
        board.nudge_selection(0.0, 25.0);
        let (a, b) = line(&board, arrow);
        assert!(
            close(a, (170.0, 155.0)) && close(b, (550.0, 325.0)),
            "{a:?} {b:?}"
        );
        take(&mut board, vec![arrow]);
        board.nudge_selection(0.0, 40.0);
        let (a, b) = line(&board, arrow);
        assert!(
            close(a, (170.0, 195.0)) && close(b, (550.0, 365.0)),
            "{a:?} {b:?}"
        );
        take(&mut board, vec![left]);
        board.nudge_selection(100.0, 0.0);
        assert!(
            close(line(&board, arrow).0, (170.0, 195.0)),
            "it no longer holds"
        );
    }

    #[test]
    fn an_arrow_survives_a_figure_dropped_on_its_other_end() {
        let (mut board, [left, _, arrow]) = connected();
        board.set_selection(Selection::strokes(vec![left]));
        // The right side lands on the top of the other box.
        board.nudge_selection(350.0, 170.0);
        board.nudge_selection(-350.0, -170.0);
        let (a, b) = line(&board, arrow);
        assert!(a.0.is_finite() && b.0.is_finite());
        assert!(
            (a.0 - 200.0).abs() < 2.0 && (b.0 - 550.0).abs() < 2.0,
            "{a:?} {b:?}"
        );
    }

    #[test]
    fn a_figure_deleted_elsewhere_while_it_moves_is_fine() {
        let (mut board, [_, right, arrow]) = connected();
        board.set_input_mode(InputMode::Lasso);
        board.select_tap(500.0, 330.0);
        board.lasso_down(550.0, 330.0);
        board.lasso_move(600.0, 400.0);
        board.apply_op_untracked(DocOp::RemoveStroke { id: arrow });
        board.apply_op_untracked(DocOp::RemoveStroke { id: right });
        board.lasso_move(620.0, 420.0);
        board.lasso_up();
        assert_eq!(board.doc().layers[0].strokes.len(), 1);
    }

    #[test]
    fn round_figures_hold_by_their_four_sides() {
        let all = middles(&ShapeGeom::Ellipse {
            center: Pt::new(10.0, 10.0),
            rx: 4.0,
            ry: 2.0,
            rotation: 0.0,
        });
        let at: Vec<(f32, f32)> = all.iter().map(|p| (p.x, p.y)).collect();
        assert_eq!(at, [(14.0, 10.0), (10.0, 12.0), (6.0, 10.0), (10.0, 8.0)]);
    }
}
