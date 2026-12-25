//! Moving, turning and scaling what is selected, as one transform.

use freya_engine::prelude::Matrix;
use notin_beautify::{Affine, Pt};

use crate::brush::{BrushPreset, InkPoint, Stroke};
use crate::text_box::{TEXT_MIN_WIDTH, TextFrame};

/// Steps per doubling a scaled brush rounds to, so resizing over and over
/// reuses a few entries of the document's brush list.
const BRUSH_STEPS: f32 = 16.0;
/// Thinnest and thickest a scaled brush gets.
const BRUSH_SCALE: (f32, f32) = (0.03, 32.0);

/// A move, a turn and a uniform scaling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::canvas) struct Reshape {
    scale: f32,
    /// Radians, clockwise on screen.
    turn: f32,
    map: Affine,
}

impl Default for Reshape {
    fn default() -> Self {
        Self::shift(0.0, 0.0)
    }
}

impl Reshape {
    pub(in crate::canvas) const fn shift(dx: f32, dy: f32) -> Self {
        Self {
            scale: 1.0,
            turn: 0.0,
            map: Affine::translation(dx, dy),
        }
    }

    /// Scale by `scale` keeping `pivot` in place.
    pub(in crate::canvas) fn scaled((px, py): (f32, f32), scale: f32) -> Self {
        Self {
            scale,
            turn: 0.0,
            map: Affine {
                a: scale,
                b: 0.0,
                c: 0.0,
                d: scale,
                tx: scale.mul_add(-px, px),
                ty: scale.mul_add(-py, py),
            },
        }
    }

    /// Turn by `turn` radians around `pivot`.
    pub(in crate::canvas) fn turned((px, py): (f32, f32), turn: f32) -> Self {
        let (sin, cos) = turn.sin_cos();
        Self {
            scale: 1.0,
            turn,
            map: Affine {
                a: cos,
                b: sin,
                c: -sin,
                d: cos,
                tx: sin.mul_add(py, cos.mul_add(-px, px)),
                ty: (-sin).mul_add(px, cos.mul_add(-py, py)),
            },
        }
    }

    /// The move, turn and scaling that takes one line onto another.
    pub(in crate::canvas) fn between((a, b): (Pt, Pt), (to_a, to_b): (Pt, Pt)) -> Self {
        /// Shortest line it makes, so it can always grow back.
        const LEAST: f32 = 1.0;
        let (long, next) = (a.distance(b), to_a.distance(to_b));
        if long < f32::EPSILON {
            return Self::shift(to_a.x - a.x, to_a.y - a.y);
        }
        let angle = |a: Pt, b: Pt| (b.y - a.y).atan2(b.x - a.x);
        let turn = if next < LEAST {
            0.0
        } else {
            angle(to_a, to_b) - angle(a, b)
        };
        let scale = next.max(LEAST) / long;
        let (sin, cos) = turn.sin_cos();
        let (sin, cos) = (sin * scale, cos * scale);
        Self {
            scale,
            turn,
            map: Affine {
                a: cos,
                b: sin,
                c: -sin,
                d: cos,
                tx: sin.mul_add(a.y, cos.mul_add(-a.x, to_a.x)),
                ty: (-sin).mul_add(a.x, cos.mul_add(-a.y, to_a.y)),
            },
        }
    }

    /// The offset, when this only moves.
    pub(in crate::canvas) fn as_shift(&self) -> Option<(f32, f32)> {
        (self.turn == 0.0 && (self.scale - 1.0).abs() < f32::EPSILON)
            .then_some((self.map.tx, self.map.ty))
    }

    /// Whether it changes nothing anyone could see.
    pub(in crate::canvas) fn is_still(&self) -> bool {
        self.as_shift()
            .is_some_and(|(dx, dy)| dx.abs() <= f32::EPSILON && dy.abs() <= f32::EPSILON)
    }

    pub(in crate::canvas) fn point(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let p = self.map.apply(Pt::new(x, y));
        (p.x, p.y)
    }

    pub(in crate::canvas) fn matrix(&self) -> Matrix {
        let m = &self.map;
        Matrix::new_all(m.a, m.c, m.tx, m.b, m.d, m.ty, 0.0, 0.0, 1.0)
    }

    /// `frame` of a box `height` tall that ends up `width` × `next` big,
    /// its top left corner going where the transform takes it.
    fn boxed(&self, frame: TextFrame, height: f32, width: f32, next: f32) -> TextFrame {
        let rotation = frame.rotation + self.turn.to_degrees();
        let (left, top) = self.point(frame.to_world(height, 0.0, 0.0));
        let (sin, cos) = rotation.to_radians().sin_cos();
        let (hw, hh) = (width * 0.5, next * 0.5);
        TextFrame {
            x: hw.mul_add(cos, -hh * sin) + left - hw,
            y: hw.mul_add(sin, hh * cos) + top - hh,
            width,
            rotation,
        }
    }

    /// A text box: scaling it changes where its lines wrap, never the size
    /// of its letters.
    pub(in crate::canvas) fn text(&self, frame: TextFrame, height: f32) -> TextFrame {
        if let Some((dx, dy)) = self.as_shift() {
            return TextFrame {
                x: frame.x + dx,
                y: frame.y + dy,
                ..frame
            };
        }
        let width = (frame.width * self.scale).max(TEXT_MIN_WIDTH);
        self.boxed(frame, height, width, height)
    }

    /// An image and its height.
    pub(in crate::canvas) fn image(&self, frame: TextFrame, height: f32) -> (TextFrame, f32) {
        let next = height * self.scale;
        (
            self.boxed(frame, height, frame.width * self.scale, next),
            next,
        )
    }

    /// Everything a stroke holds: its samples, its figure and its fix, so
    /// going back to the original lands in the same place.
    pub(in crate::canvas) fn stroke(&self, stroke: &Stroke) -> Stroke {
        let mut next = stroke.clone();
        for p in &mut next.points {
            let (x, y) = self.point((p.x, p.y));
            *p = InkPoint { x, y, ..*p };
        }
        if let Some(shape) = &mut next.shape {
            shape.geom = shape.geom.transformed(&self.map);
        }
        if let (Some(fix), Some(back)) = (&mut next.fix, self.inverse()) {
            fix.affine = back.then(&fix.affine).then(&self.map);
        }
        next
    }

    /// `preset` as thick as the scaling asks for.
    pub(in crate::canvas) fn brush(&self, preset: &BrushPreset) -> BrushPreset {
        if (self.scale - 1.0).abs() < f32::EPSILON {
            return *preset;
        }
        let wanted = (preset.size_scale * self.scale).clamp(BRUSH_SCALE.0, BRUSH_SCALE.1);
        BrushPreset {
            size_scale: ((wanted.log2() * BRUSH_STEPS).round() / BRUSH_STEPS).exp2(),
            ..*preset
        }
    }

    fn inverse(&self) -> Option<Affine> {
        let m = &self.map;
        let det = m.a.mul_add(m.d, -(m.b * m.c));
        if det.abs() < f32::EPSILON {
            return None;
        }
        Some(Affine {
            a: m.d / det,
            b: -m.b / det,
            c: -m.c / det,
            d: m.a / det,
            tx: m.c.mul_add(m.ty, -(m.d * m.tx)) / det,
            ty: m.b.mul_add(m.tx, -(m.a * m.ty)) / det,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush::BrushId;
    use crate::ids::StrokeId;
    use notin_beautify::{Smooth, StrokeFix};

    fn close(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 1e-2 && (a.1 - b.1).abs() < 1e-2
    }

    #[test]
    fn the_pivot_stays_and_the_rest_follows() {
        let grown = Reshape::scaled((10.0, 20.0), 2.0);
        assert!(close(grown.point((10.0, 20.0)), (10.0, 20.0)));
        assert!(close(grown.point((15.0, 20.0)), (20.0, 20.0)));
        let turned = Reshape::turned((10.0, 20.0), std::f32::consts::FRAC_PI_2);
        assert!(close(turned.point((10.0, 20.0)), (10.0, 20.0)));
        assert!(close(turned.point((20.0, 20.0)), (10.0, 30.0)));
    }

    #[test]
    fn a_box_keeps_its_corner_through_a_turn_and_a_scaling() {
        let frame = TextFrame {
            rotation: 30.0,
            ..TextFrame::at(40.0, 60.0)
        };
        for by in [
            Reshape::turned((5.0, 5.0), 0.7),
            Reshape::scaled((5.0, 5.0), 1.6),
        ] {
            let corner = by.point(frame.to_world(80.0, 0.0, 0.0));
            assert!(close(by.text(frame, 80.0).to_world(80.0, 0.0, 0.0), corner));
            let (image, height) = by.image(frame, 80.0);
            assert!(close(image.to_world(height, 0.0, 0.0), corner));
            assert!(close(
                image.to_world(height, image.width, height),
                by.point(frame.to_world(80.0, frame.width, 80.0))
            ));
        }
    }

    #[test]
    fn a_corrected_stroke_shows_the_same_correction() {
        let mut stroke = Stroke::new(
            StrokeId::new_v4(),
            BrushId(0),
            [0; 4],
            InkPoint::new(10.0, 10.0, 128, 0, 0),
        );
        for i in 1_u8..12 {
            let x = f32::from(i).mul_add(6.0, 10.0);
            stroke
                .points
                .push(InkPoint::new(x, 10.0 + f32::from(i % 3), 128, 0, 0));
        }
        stroke.fix = Some(StrokeFix {
            affine: Affine {
                a: 1.1,
                b: 0.2,
                c: -0.1,
                d: 0.9,
                tx: 4.0,
                ty: -3.0,
            },
            smooth: Smooth::Normal,
        });
        for by in [
            Reshape::shift(9.0, -4.0),
            Reshape::turned((30.0, 12.0), 1.1),
            Reshape::scaled((0.0, 0.0), 0.5),
        ] {
            let moved = by.stroke(&stroke);
            for (before, after) in stroke
                .display_points()
                .iter()
                .zip(moved.display_points().iter())
            {
                assert!(close(by.point((before.x, before.y)), (after.x, after.y)));
            }
        }
    }

    #[test]
    fn resizing_again_and_again_reuses_brushes() {
        let mut seen = std::collections::HashSet::new();
        for step in 0_u16..2000 {
            let scale = 0.0007f32.mul_add(f32::from(step), 0.6);
            let brush = Reshape::scaled((0.0, 0.0), scale).brush(&BrushPreset::pen());
            assert!((brush.size_scale / scale - 1.0).abs() < 0.03);
            seen.insert(brush.size_scale.to_bits());
        }
        assert!(seen.len() < 32, "{} brushes", seen.len());
    }
}
