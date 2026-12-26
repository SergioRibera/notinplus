//! Drawing around things to pick them out: how the outline looks, how
//! close together its points go, and what is inside it.

use freya_engine::prelude::{Canvas, Color, Paint, PaintStyle, PathBuilder, PathEffect};

/// A point of an outline, in whatever units its owner uses.
pub(crate) type Point = (f32, f32);

/// Space between two points of an outline, in screen pixels.
pub(crate) const STEP: f32 = 2.0;
/// Fewest points that go around something.
pub(crate) const LEAST: usize = 3;

/// Whether `at` is inside `outline`, closed from its last point to the
/// first; where it crosses itself, inside and outside take turns.
#[must_use]
pub(crate) fn inside(outline: &[Point], (x, y): Point) -> bool {
    let sides = outline
        .iter()
        .zip(outline.iter().cycle().skip(outline.len().saturating_sub(1)));
    let crossed = sides
        .filter(|&(&(xi, yi), &(xj, yj))| {
            (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi
        })
        .count();
    crossed % 2 == 1
}

/// Draw `outline`, in the pixels of `canvas`, while it is being drawn.
#[sismo::function("lasso::paint")]
pub(crate) fn paint(canvas: &Canvas, outline: impl IntoIterator<Item = Point>, accent: Color) {
    let mut points = outline.into_iter();
    let Some(first) = points.next() else {
        return;
    };
    let mut path = PathBuilder::new();
    path.move_to(first);
    for point in points {
        path.line_to(point);
    }
    let open = path.snapshot();
    path.close();
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(accent.with_a(18));
    canvas.draw_path(&path.detach(), &paint);
    paint.set_style(PaintStyle::Stroke);
    paint.set_stroke_width(1.5);
    paint.set_color(accent);
    paint.set_path_effect(PathEffect::dash(&[6.0, 5.0], 0.0));
    canvas.draw_path(&open, &paint);
}
