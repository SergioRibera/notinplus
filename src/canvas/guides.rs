//! Lines that show up while something is moved, when it lines up with a
//! figure, a text or a picture near it.

use freya_engine::prelude::{Canvas, Color as SkColor, Paint, PaintStyle, PathEffect};

use super::select::{Selection, figure_outline, hull};
use super::{Board, Bounds};

/// How close to a line it jumps onto it, in surface pixels.
const CATCH: f32 = 6.0;
/// How far a line goes past what it lines up, in surface pixels.
const PAST: f32 = 20.0;
/// Things looked at when a move starts, nearest first.
const MOST: usize = 160;
const CORAL: SkColor = SkColor::from_rgb(0xE8, 0x73, 0x5E);

/// A direction things line up in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    /// Same x: the line goes down.
    X,
    /// Same y: the line goes across.
    Y,
}

impl Axis {
    /// Where `b` starts and ends along the axis.
    const fn span(self, b: Bounds) -> (f32, f32) {
        match self {
            Self::X => (b.0, b.2),
            Self::Y => (b.1, b.3),
        }
    }

    const fn other(self) -> Self {
        match self {
            Self::X => Self::Y,
            Self::Y => Self::X,
        }
    }

    /// The point at `along` this axis and `across` the other.
    const fn point(self, along: f32, across: f32) -> (f32, f32) {
        match self {
            Self::X => (along, across),
            Self::Y => (across, along),
        }
    }
}

/// Start, middle and end: what lines up with what.
const fn stops((low, high): (f32, f32)) -> [f32; 3] {
    [low, f32::midpoint(low, high), high]
}

/// A line shown, in world units.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Guide {
    axis: Axis,
    /// Where the line is along its axis.
    at: f32,
    /// From where to where it goes across it.
    from: f32,
    to: f32,
    /// The blank between the two things, if they do not overlap.
    gap: Option<(f32, f32)>,
}

/// What a move in progress lines up with.
#[derive(Debug, Default)]
pub(super) struct Guides {
    others: Vec<Bounds>,
    shown: [Option<Guide>; 2],
}

/// How far `a` and `b` are along `axis`, 0 when they overlap.
fn apart(axis: Axis, a: Bounds, b: Bounds) -> f32 {
    let ((a0, a1), (b0, b1)) = (axis.span(a), axis.span(b));
    (b0 - a1).max(a0 - b1).max(0.0)
}

impl Guides {
    /// How much more `moved` has to go along `axis` to line up with the
    /// closest thing within `catch`, and the line that shows it.
    fn line_up(&self, axis: Axis, moved: Bounds, catch: f32) -> Option<(f32, Guide)> {
        let across = axis.other();
        let mine = stops(axis.span(moved));
        let (off, at, with) = self
            .others
            .iter()
            .flat_map(|other| {
                stops(axis.span(*other))
                    .into_iter()
                    .zip(mine)
                    .map(move |(theirs, mine)| (theirs - mine, theirs, *other))
            })
            .filter(|(off, ..)| off.abs() <= catch)
            .min_by(|a, b| {
                // Of the same line, the thing that is closest.
                let near = |of: &(f32, f32, Bounds)| apart(across, moved, of.2);
                let same = (a.0.abs() - b.0.abs()).abs() < 0.01;
                if same {
                    near(a).total_cmp(&near(b))
                } else {
                    a.0.abs().total_cmp(&b.0.abs())
                }
            })?;
        let ((m0, m1), (w0, w1)) = (across.span(moved), across.span(with));
        let gap = if m1 < w0 {
            Some((m1, w0))
        } else if w1 < m0 {
            Some((w1, m0))
        } else {
            None
        };
        Some((
            off,
            Guide {
                axis,
                at,
                from: m0.min(w0),
                to: m1.max(w1),
                gap,
            },
        ))
    }
}

impl Board {
    /// The boxes of the figures, texts and pictures of `layers` that
    /// `selection` holds, or the ones it does not.
    fn boxes(&self, selection: &Selection, held: bool) -> Vec<Bounds> {
        let mut out = Vec::new();
        for layer in self.doc.layers.iter().filter(|l| l.visible) {
            let strokes = layer
                .strokes
                .iter()
                .filter(|s| s.shape.is_some() && selection.strokes.contains(&s.id) == held);
            out.extend(strokes.filter_map(|s| hull(figure_outline(s)?)));
            let texts = layer
                .texts
                .iter()
                .filter(|t| selection.texts.contains(&t.id) == held);
            out.extend(texts.map(|t| t.frame.bounds(self.text_height(t.id))));
            let images = layer
                .images
                .iter()
                .filter(|i| selection.images.contains(&i.id) == held);
            out.extend(images.map(|i| i.frame.bounds(i.height)));
        }
        out
    }

    /// `selection` starts to move: find what is on screen to line it up
    /// with. Handwriting lines up with nothing.
    pub(super) fn guides_begin(&mut self, selection: &Selection) {
        self.guides = Guides::default();
        if self.boxes(selection, true).is_empty() {
            return;
        }
        let (width, height) = self.last_surface_size;
        let (x0, y0) = self.screen_to_world(0.0, 0.0);
        let (x1, y1) = self.screen_to_world(width, height);
        let mut others = self.boxes(selection, false);
        others.retain(|b| b.2 >= x0 && b.0 <= x1 && b.3 >= y0 && b.1 <= y1);
        let away = |b: &Bounds| {
            apart(Axis::X, *b, selection.bounds).hypot(apart(Axis::Y, *b, selection.bounds))
        };
        others.sort_by(|a, b| away(a).total_cmp(&away(b)));
        others.truncate(MOST);
        self.guides.others = others;
    }

    /// The move `by` of what was at `bounds`, on the lines it is near.
    pub(super) fn guided(&mut self, bounds: Bounds, by: (f32, f32)) -> (f32, f32) {
        if self.guides.others.is_empty() {
            return by;
        }
        let catch = CATCH / self.viewport.scale.max(f32::EPSILON);
        let moved =
            |(dx, dy): (f32, f32)| (bounds.0 + dx, bounds.1 + dy, bounds.2 + dx, bounds.3 + dy);
        let off = |axis| {
            self.guides
                .line_up(axis, moved(by), catch)
                .map_or(0.0, |(off, _)| off)
        };
        let by = (by.0 + off(Axis::X), by.1 + off(Axis::Y));
        // The lines are drawn for where it ends up.
        let shown = [Axis::X, Axis::Y].map(|axis| {
            self.guides
                .line_up(axis, moved(by), 0.05)
                .map(|(_, guide)| guide)
        });
        self.guides.shown = shown;
        by
    }

    pub(super) fn guides_end(&mut self) {
        self.guides = Guides::default();
    }

    /// The lines, in surface pixels.
    pub(super) fn paint_guides(&self, canvas: &Canvas) {
        for guide in self.guides.shown.iter().flatten() {
            let past = PAST / self.viewport.scale.max(f32::EPSILON);
            let at = |across: f32| {
                let (x, y) = guide.axis.point(guide.at, across);
                self.world_to_screen(x, y)
            };
            let mut line = Paint::default();
            line.set_anti_alias(true);
            line.set_style(PaintStyle::Stroke);
            line.set_color(CORAL);
            line.set_stroke_width(1.5);
            line.set_path_effect(PathEffect::dash(&[5.0, 4.0], 0.0));
            canvas.draw_line(at(guide.from - past), at(guide.to + past), &line);
            if let Some((from, to)) = guide.gap {
                line.set_path_effect(None);
                line.set_stroke_width(2.5);
                let (from_px, to_px) = (at(from), at(to));
                canvas.draw_line(from_px, to_px, &line);
                let middle = (
                    f32::midpoint(from_px.0, to_px.0),
                    f32::midpoint(from_px.1, to_px.1),
                );
                let beside = match guide.axis {
                    Axis::X => (middle.0 + 8.0, middle.1),
                    Axis::Y => (middle.0, middle.1 - 14.0),
                };
                super::place::paint_number(canvas, to - from, beside, guide.axis == Axis::Y, CORAL);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::InputMode;
    use super::*;
    use crate::brush::{BrushPreset, InkPoint, ShapeMode};

    fn box_at(board: &mut Board, (x, y): (f32, f32)) {
        board.choose_preset(BrushPreset::shape(ShapeMode::Rect));
        board.set_input_mode(InputMode::Draw);
        board.begin(InkPoint::new(x, y, 128, 0, 0));
        board.extend(InkPoint::new(x + 100.0, y + 50.0, 128, 0, 0));
        board.end();
    }

    /// A box at the top left and another taken from below.
    fn moving(to: (f32, f32)) -> Board {
        let mut board = Board::default();
        board.set_surface_size(1000.0, 800.0);
        box_at(&mut board, (100.0, 100.0));
        box_at(&mut board, (300.0, 400.0));
        board.set_input_mode(InputMode::Lasso);
        board.select_tap(300.0, 420.0);
        board.lasso_down(350.0, 425.0);
        board.lasso_move(360.0, 380.0);
        board.lasso_move(to.0, to.1);
        board
    }

    #[test]
    fn a_box_jumps_in_line_with_its_neighbour_and_shows_the_distance() {
        // Four away from the same height.
        let mut board = moving((400.0, 129.0));
        let [None, Some(guide)] = board.guides.shown else {
            panic!("one line across: {:?}", board.guides.shown);
        };
        assert_eq!(guide.gap, Some((200.0, 350.0)));
        board.lasso_up();
        let bounds = board.selection().expect("held").bounds;
        assert!((bounds.1 - 100.0).abs() < 0.01, "{bounds:?}");
        assert!((bounds.0 - 350.0).abs() < 0.01, "the other way is free");
        assert_eq!(board.guides.shown, [None, None]);
    }

    #[test]
    fn far_from_every_line_it_goes_where_it_is_taken() {
        let mut board = moving((420.0, 240.0));
        assert_eq!(board.guides.shown, [None, None]);
        board.lasso_up();
        let bounds = board.selection().expect("held").bounds;
        assert!((bounds.0 - 370.0).abs() < 0.01 && (bounds.1 - 215.0).abs() < 0.01);
    }

    #[test]
    fn letting_go_of_the_move_takes_the_lines_away() {
        let mut board = moving((400.0, 129.0));
        board.lasso_cancel();
        assert_eq!(board.guides.shown, [None, None]);
        let mut board = moving((400.0, 129.0));
        board.clear_selection();
        assert_eq!(board.guides.shown, [None, None]);
    }
}
