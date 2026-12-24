//! What part of a map is on screen, and how far it may go.
//!
//! A map ends a little past its last card: it can be pushed around and
//! zoomed, never lost. Everything here is plain arithmetic in stage
//! pixels and map units, so the rules are tested without a window.

/// Closest the map gets.
pub(super) const MAX_SCALE: f32 = 2.0;
/// Farthest it gets when even that does not fit everything.
const MIN_SCALE: f32 = 0.02;
/// Smallest scale at which names read well.
const READABLE: f32 = 0.7;
/// Space kept past the last card, in stage pixels.
const MARGIN: f32 = 48.0;
/// How much of a push past the edge shows, and at most how far.
const GIVE: f32 = 0.35;
const GIVE_MAX: f32 = 56.0;

/// A rectangle in map units or stage pixels.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(super) struct Bounds {
    pub(super) x0: f32,
    pub(super) y0: f32,
    pub(super) x1: f32,
    pub(super) y1: f32,
}

impl Bounds {
    #[must_use]
    pub(super) const fn new(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        Self { x0, y0, x1, y1 }
    }

    #[must_use]
    pub(super) fn width(&self) -> f32 {
        self.x1 - self.x0
    }

    #[must_use]
    pub(super) fn height(&self) -> f32 {
        self.y1 - self.y0
    }

    #[must_use]
    pub(super) const fn center(&self) -> (f32, f32) {
        (
            f32::midpoint(self.x0, self.x1),
            f32::midpoint(self.y0, self.y1),
        )
    }

    #[must_use]
    pub(super) fn contains(&self, (x, y): (f32, f32)) -> bool {
        x >= self.x0 && x <= self.x1 && y >= self.y0 && y <= self.y1
    }

    #[must_use]
    pub(super) fn touches(&self, other: &Self) -> bool {
        self.x0 <= other.x1 && self.x1 >= other.x0 && self.y0 <= other.y1 && self.y1 >= other.y0
    }

    #[must_use]
    pub(super) const fn union(&self, other: &Self) -> Self {
        Self {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    /// Grown by `by` on every side.
    #[must_use]
    pub(super) fn grown(&self, by: f32) -> Self {
        Self::new(self.x0 - by, self.y0 - by, self.x1 + by, self.y1 + by)
    }
}

/// The stage a map is seen through: its size and the edges other things
/// (a card, the tray, a bar) sit over.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(super) struct Frame {
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) left: f32,
    pub(super) top: f32,
    pub(super) right: f32,
    pub(super) bottom: f32,
}

impl Frame {
    /// The part nothing covers, with the margin taken off.
    fn open(&self) -> Bounds {
        let mut open = Bounds::new(
            self.left + MARGIN,
            self.top + MARGIN,
            self.width - self.right - MARGIN,
            self.height - self.bottom - MARGIN,
        );
        // A window too small for its own bars still shows something.
        if open.width() < 1.0 {
            open.x1 = open.x0 + 1.0;
        }
        if open.height() < 1.0 {
            open.y1 = open.y0 + 1.0;
        }
        open
    }

    /// Middle of the part nothing covers.
    #[must_use]
    pub(super) fn center(&self) -> (f32, f32) {
        self.open().center()
    }
}

/// Where the map is: stage = map × `scale` + (`tx`, `ty`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct View {
    pub(super) tx: f32,
    pub(super) ty: f32,
    pub(super) scale: f32,
}

impl Default for View {
    fn default() -> Self {
        Self {
            tx: 0.0,
            ty: 0.0,
            scale: 1.0,
        }
    }
}

impl View {
    #[must_use]
    pub(super) fn to_stage(self, (x, y): (f32, f32)) -> (f32, f32) {
        (
            x.mul_add(self.scale, self.tx),
            y.mul_add(self.scale, self.ty),
        )
    }

    #[must_use]
    pub(super) fn to_map(self, (x, y): (f32, f32)) -> (f32, f32) {
        ((x - self.tx) / self.scale, (y - self.ty) / self.scale)
    }

    /// What of the map shows on a stage of `frame`'s size.
    #[must_use]
    pub(super) fn visible(self, frame: &Frame) -> Bounds {
        let (x0, y0) = self.to_map((0.0, 0.0));
        let (x1, y1) = self.to_map((frame.width, frame.height));
        Bounds::new(x0, y0, x1, y1)
    }

    /// The view with all of `content` on screen, never larger than life.
    #[must_use]
    pub(super) fn fit(content: &Bounds, frame: &Frame) -> Self {
        let open = frame.open();
        let scale = (open.width() / content.width().max(1.0))
            .min(open.height() / content.height().max(1.0))
            .clamp(MIN_SCALE, 1.0);
        Self::centered(content.center(), scale, frame)
    }

    /// The view a map opens with: everything, or its start when all of
    /// it at once would be too small to read.
    #[must_use]
    pub(super) fn first(content: &Bounds, frame: &Frame) -> Self {
        let fit = Self::fit(content, frame);
        if fit.scale >= READABLE {
            return fit;
        }
        let open = frame.open();
        Self {
            tx: content.x0.mul_add(-READABLE, open.x0),
            ty: content.y0.mul_add(-READABLE, open.y0),
            scale: READABLE,
        }
        .settled(content, frame)
    }

    /// The view at `scale` with the map point `at` in the middle.
    #[must_use]
    pub(super) fn centered(at: (f32, f32), scale: f32, frame: &Frame) -> Self {
        let (cx, cy) = frame.center();
        Self {
            tx: at.0.mul_add(-scale, cx),
            ty: at.1.mul_add(-scale, cy),
            scale,
        }
    }

    /// Zoomed by `factor` around the stage point `at`, from "everything
    /// fits" up to [`MAX_SCALE`].
    #[must_use]
    pub(super) fn zoomed(
        self,
        at: (f32, f32),
        factor: f32,
        content: &Bounds,
        frame: &Frame,
    ) -> Self {
        let least = Self::fit(content, frame).scale;
        let scale = (self.scale * factor).clamp(least, MAX_SCALE);
        let (x, y) = self.to_map(at);
        Self {
            tx: x.mul_add(-scale, at.0),
            ty: y.mul_add(-scale, at.1),
            scale,
        }
        .settled(content, frame)
    }

    /// The nearest view that keeps to the edges of the map.
    #[must_use]
    pub(super) fn settled(self, content: &Bounds, frame: &Frame) -> Self {
        let open = frame.open();
        let scale = self.scale.clamp(MIN_SCALE, MAX_SCALE);
        Self {
            tx: settle(self.tx, scale, (content.x0, content.x1), (open.x0, open.x1)),
            ty: settle(self.ty, scale, (content.y0, content.y1), (open.y0, open.y1)),
            scale,
        }
    }

    /// How a view pushed past the edge shows: it gives a little, then
    /// stops.
    #[must_use]
    pub(super) fn resisted(self, content: &Bounds, frame: &Frame) -> Self {
        let edge = self.settled(content, frame);
        let give = |over: f32| (over * GIVE).clamp(-GIVE_MAX, GIVE_MAX);
        Self {
            tx: edge.tx + give(self.tx - edge.tx),
            ty: edge.ty + give(self.ty - edge.ty),
            scale: edge.scale,
        }
    }

    /// The view a fraction `t` of the way to `to`.
    #[must_use]
    pub(super) fn toward(self, to: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| (b - a).mul_add(t, a);
        Self {
            tx: mix(self.tx, to.tx),
            ty: mix(self.ty, to.ty),
            scale: mix(self.scale, to.scale),
        }
    }
}

/// One axis of [`View::settled`]: centred when the content fits in the
/// open part, otherwise no further than its ends.
fn settle(t: f32, scale: f32, (from, to): (f32, f32), (start, end): (f32, f32)) -> f32 {
    let length = (to - from) * scale;
    let room = end - start;
    if length <= room {
        return from.mul_add(-scale, (room - length).mul_add(0.5, start));
    }
    t.clamp(to.mul_add(-scale, end), from.mul_add(-scale, start))
}

#[cfg(test)]
mod tests {
    use super::{Bounds, Frame, GIVE_MAX, MAX_SCALE, View};

    const FRAME: Frame = Frame {
        width: 1000.0,
        height: 600.0,
        left: 0.0,
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
    };
    const BIG: Bounds = Bounds::new(0.0, 0.0, 4000.0, 3000.0);

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn everything_fits_and_stays_centred() {
        let view = View::fit(&BIG, &FRAME);
        let (x0, y0) = view.to_stage((BIG.x0, BIG.y0));
        let (x1, y1) = view.to_stage((BIG.x1, BIG.y1));
        assert!(x0 >= 0.0 && y0 >= 0.0 && x1 <= FRAME.width && y1 <= FRAME.height);
        assert!(near(f32::midpoint(x0, x1), 500.0));
        let settled = view.settled(&BIG, &FRAME);
        assert!(near(settled.tx, view.tx) && near(settled.ty, view.ty));
    }

    #[test]
    fn a_big_map_opens_at_its_start_and_readable() {
        let view = View::first(&BIG, &FRAME);
        assert!(near(view.scale, super::READABLE));
        assert!(near(view.to_stage((BIG.x0, BIG.y0)).0, super::MARGIN));
    }

    #[test]
    fn a_few_cards_are_not_blown_up() {
        let small = Bounds::new(0.0, 0.0, 200.0, 50.0);
        assert!(near(View::fit(&small, &FRAME).scale, 1.0));
    }

    #[test]
    fn the_map_cannot_be_pushed_out_of_sight() {
        let lost = View {
            tx: 90_000.0,
            ty: -90_000.0,
            scale: 1.0,
        };
        let back = lost.settled(&BIG, &FRAME);
        assert!(back.visible(&FRAME).touches(&BIG));
        let pushed = lost.resisted(&BIG, &FRAME);
        assert!(near(pushed.tx - back.tx, GIVE_MAX));
    }

    #[test]
    fn zoom_holds_the_point_under_the_pointer() {
        let view = View {
            tx: -1000.0,
            ty: -900.0,
            scale: 0.8,
        };
        let at = (420.0, 310.0);
        let before = view.to_map(at);
        let after = view.zoomed(at, 1.3, &BIG, &FRAME).to_map(at);
        assert!(near(before.0, after.0) && near(before.1, after.1));
    }

    #[test]
    fn zoom_goes_from_everything_to_twice_the_size() {
        let view = View::fit(&BIG, &FRAME);
        let out = view.zoomed((500.0, 300.0), 0.01, &BIG, &FRAME);
        assert!(near(out.scale, view.scale));
        let mut close = view;
        for _ in 0..40 {
            close = close.zoomed((500.0, 300.0), 1.5, &BIG, &FRAME);
        }
        assert!(near(close.scale, MAX_SCALE));
    }

    #[test]
    fn what_covers_the_stage_is_not_used() {
        let covered = Frame {
            right: 400.0,
            ..FRAME
        };
        let view = View::fit(&BIG, &covered);
        assert!(view.to_stage((BIG.x1, 0.0)).0 <= 600.0);
    }

    #[test]
    fn a_stage_smaller_than_its_bars_still_has_a_view() {
        let tiny = Frame {
            width: 20.0,
            height: 10.0,
            ..FRAME
        };
        let view = View::fit(&BIG, &tiny);
        assert!(view.scale > 0.0 && view.tx.is_finite() && view.ty.is_finite());
    }
}
