//! What part of a map is on screen, and how far it may go.
//!
//! A map can be pushed almost all the way off the stage, in any
//! direction and at any zoom, but never lost: there is always a card in
//! sight, or cards on every side of what is. Everything here is plain arithmetic in
//! stage pixels and map units, so the rules are tested without a window.

/// Closest the map gets.
pub(super) const MAX_SCALE: f32 = 2.0;
/// Farthest it gets when even that does not fit everything.
const MIN_SCALE: f32 = 0.02;
/// Smallest scale at which names read well.
const READABLE: f32 = 0.7;
/// Space around a map that is shown whole, in stage pixels.
const MARGIN: f32 = 48.0;
/// How much of a map pushed to the edge of the stage stays on it, in
/// stage pixels.
const KEPT: f32 = 96.0;
/// The same for the card that stays in sight.
const CARD_KEPT: f32 = 48.0;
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

    /// Whether all of `other` is inside.
    #[must_use]
    pub(super) fn holds(&self, other: &Self) -> bool {
        self.x0 <= other.x0 && self.x1 >= other.x1 && self.y0 <= other.y0 && self.y1 >= other.y1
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
    /// The part nothing covers.
    #[must_use]
    pub(super) fn open(&self) -> Bounds {
        self.inside(0.0)
    }

    /// The part nothing covers, with `margin` taken off.
    fn inside(&self, margin: f32) -> Bounds {
        let mut open = Bounds::new(
            self.left + margin,
            self.top + margin,
            self.width - self.right - margin,
            self.height - self.bottom - margin,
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
        self.inside(MARGIN).center()
    }
}

/// What a map holds: the area around its cards, and each of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Content {
    /// The area shown when everything is.
    whole: Bounds,
    /// The area around every card, whatever it shows now.
    around: Bounds,
    cards: Vec<Bounds>,
    /// Corners of the smallest shape with straight sides and no dents
    /// that has every card inside, in order around it.
    hull: Vec<(f32, f32)>,
}

impl Content {
    #[must_use]
    pub(super) fn new(cards: Vec<Bounds>) -> Self {
        let around = cards
            .iter()
            .copied()
            .reduce(|a, b| a.union(&b))
            .unwrap_or_default();
        let hull = hull(&cards);
        Self {
            whole: around,
            around,
            cards,
            hull,
        }
    }

    /// The same cards, with `whole` as what "everything" is: a card that
    /// is unfolded for a while can be looked at, but changes nothing
    /// else.
    #[must_use]
    pub(super) const fn within(mut self, whole: Bounds) -> Self {
        self.whole = whole;
        self
    }

    /// The point nearest to `at` that is among the cards: `at` itself
    /// when it is between some of them.
    fn among(&self, at: (f32, f32)) -> (f32, f32) {
        let sides = || self.hull.iter().zip(self.hull.iter().cycle().skip(1));
        if self.hull.len() > 2 && sides().all(|(&a, &b)| turn(a, b, at) >= 0.0) {
            return at;
        }
        sides()
            .map(|(&a, &b)| on_side(a, b, at))
            .min_by(|&a, &b| apart(a, at).total_cmp(&apart(b, at)))
            .unwrap_or(at)
    }

    /// The area to show when everything is asked for.
    #[must_use]
    pub(super) const fn around(&self) -> &Bounds {
        &self.whole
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
        let open = frame.inside(MARGIN);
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
        let open = frame.inside(MARGIN);
        Self {
            tx: content.x0.mul_add(-READABLE, open.x0),
            ty: content.y0.mul_add(-READABLE, open.y0),
            scale: READABLE,
        }
        .framed(content, frame)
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
        content: &Content,
        frame: &Frame,
    ) -> Self {
        // A map seen from farther away than that, since the stage got
        // room, only gets closer when asked to.
        let least = Self::fit(&content.whole, frame).scale.min(self.scale);
        let scale = (self.scale * factor).clamp(least, MAX_SCALE);
        let (x, y) = self.to_map(at);
        Self {
            tx: x.mul_add(-scale, at.0),
            ty: y.mul_add(-scale, at.1),
            scale,
        }
        .settled(content, frame)
    }

    /// The nearest view that shows the map from edge to edge: centred
    /// on an axis where it fits, otherwise no further than its ends.
    fn framed(self, content: &Bounds, frame: &Frame) -> Self {
        let open = frame.inside(MARGIN);
        let scale = self.scale.clamp(MIN_SCALE, MAX_SCALE);
        Self {
            tx: framed(self.tx, scale, (content.x0, content.x1), (open.x0, open.x1)),
            ty: framed(self.ty, scale, (content.y0, content.y1), (open.y0, open.y1)),
            scale,
        }
    }

    /// The nearest view that does not lose the map.
    #[must_use]
    pub(super) fn settled(self, content: &Content, frame: &Frame) -> Self {
        let around = &content.around;
        let open = frame.open();
        let scale = self.scale.clamp(MIN_SCALE, MAX_SCALE);
        let kept = Self {
            tx: kept(self.tx, scale, (around.x0, around.x1), (open.x0, open.x1)),
            ty: kept(self.ty, scale, (around.y0, around.y1), (open.y0, open.y1)),
            scale,
        };
        kept.among_cards(content, &open).unwrap_or(kept)
    }

    /// The nearest view with a card in sight or its middle between cards;
    /// nothing when this one is.
    fn among_cards(self, content: &Content, open: &Bounds) -> Option<Self> {
        if self.shows_a_card(content, open) {
            return None;
        }
        let middle = open.center();
        let at = self.to_map(middle);
        let among = content.among(at);
        if among == at {
            return None;
        }
        let between = ((at.0 - among.0) * self.scale, (at.1 - among.1) * self.scale);
        let (dx, dy) = content
            .cards
            .iter()
            .map(|card| {
                let (x0, y0) = self.to_stage((card.x0, card.y0));
                let (x1, y1) = self.to_stage((card.x1, card.y1));
                (
                    into_sight((x0, x1), (open.x0, open.x1)),
                    into_sight((y0, y1), (open.y0, open.y1)),
                )
            })
            .chain([between])
            .min_by(|&a, &b| apart(a, (0.0, 0.0)).total_cmp(&apart(b, (0.0, 0.0))))?;
        Some(Self {
            tx: self.tx + dx,
            ty: self.ty + dy,
            ..self
        })
    }

    /// Whether enough of some card to find it is inside `open`.
    fn shows_a_card(self, content: &Content, open: &Bounds) -> bool {
        // Large maps round to about this.
        let seen = |card, open| into_sight(card, open).abs() < 0.5;
        content.cards.iter().any(|card| {
            let (x0, y0) = self.to_stage((card.x0, card.y0));
            let (x1, y1) = self.to_stage((card.x1, card.y1));
            seen((x0, x1), (open.x0, open.x1)) && seen((y0, y1), (open.y0, open.y1))
        })
    }

    /// How a view pushed past the edge shows: it gives a little, then
    /// stops.
    #[must_use]
    pub(super) fn resisted(self, content: &Content, frame: &Frame) -> Self {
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

/// How far a card from `a` to `b` has to move for enough of it to be
/// between `start` and `end`.
fn into_sight((a, b): (f32, f32), (start, end): (f32, f32)) -> f32 {
    let kept = CARD_KEPT.min(b - a).min(end - start);
    if b < start + kept {
        start + kept - b
    } else if a > end - kept {
        end - kept - a
    } else {
        0.0
    }
}

/// Square of the distance between two points.
fn apart(a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (a.0 - b.0, a.1 - b.1);
    dx.mul_add(dx, dy * dy)
}

/// Positive when going from `a` to `b` and then to `c` turns one way,
/// negative when it turns the other.
fn turn(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    (b.0 - a.0).mul_add(c.1 - a.1, -((b.1 - a.1) * (c.0 - a.0)))
}

/// The point nearest to `at` on the line from `a` to `b`.
fn on_side(a: (f32, f32), b: (f32, f32), at: (f32, f32)) -> (f32, f32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = apart(a, b);
    if length <= f32::EPSILON {
        return a;
    }
    let t = ((at.0 - a.0).mul_add(dx, (at.1 - a.1) * dy) / length).clamp(0.0, 1.0);
    (dx.mul_add(t, a.0), dy.mul_add(t, a.1))
}

/// One side of the hull of `corners`, up to where the other starts.
fn side(corners: impl Iterator<Item = (f32, f32)>) -> Vec<(f32, f32)> {
    let mut side: Vec<(f32, f32)> = Vec::new();
    for corner in corners {
        while let [.., a, b] = side[..]
            && turn(a, b, corner) <= 0.0
        {
            side.pop();
        }
        side.push(corner);
    }
    side.pop();
    side
}

/// The hull of the corners of `cards`: from left to right along one side
/// and back along the other, dropping every dent.
fn hull(cards: &[Bounds]) -> Vec<(f32, f32)> {
    let mut corners: Vec<(f32, f32)> = cards
        .iter()
        .flat_map(|c| [(c.x0, c.y0), (c.x1, c.y0), (c.x1, c.y1), (c.x0, c.y1)])
        .collect();
    corners.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    corners.dedup();
    if corners.len() < 3 {
        return corners;
    }
    let mut hull = side(corners.iter().copied());
    hull.extend(side(corners.iter().rev().copied()));
    hull
}

/// One axis of [`View::framed`].
fn framed(t: f32, scale: f32, (from, to): (f32, f32), (start, end): (f32, f32)) -> f32 {
    let length = (to - from) * scale;
    let room = end - start;
    if length <= room {
        return from.mul_add(-scale, (room - length).mul_add(0.5, start));
    }
    t.clamp(to.mul_add(-scale, end), from.mul_add(-scale, start))
}

/// One axis of [`View::settled`]: some of the content stays between
/// `start` and `end`.
fn kept(t: f32, scale: f32, (from, to): (f32, f32), (start, end): (f32, f32)) -> f32 {
    let kept = KEPT.min((to - from) * scale).min(end - start);
    let least = to.mul_add(-scale, start + kept);
    // Never under `least`, whatever the rounding of large maps.
    let most = from.mul_add(-scale, end - kept).max(least);
    t.clamp(least, most)
}

#[cfg(test)]
mod tests {
    use super::{Bounds, Content, Frame, GIVE_MAX, KEPT, MAX_SCALE, View};

    const FRAME: Frame = Frame {
        width: 1000.0,
        height: 600.0,
        left: 0.0,
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
    };
    const BIG: Bounds = Bounds::new(0.0, 0.0, 4000.0, 3000.0);

    /// Cards of 220 by 52 with their corners at `corners`.
    fn cards(corners: &[(f32, f32)]) -> Content {
        Content::new(
            corners
                .iter()
                .map(|&(x, y)| Bounds::new(x, y, x + 220.0, y + 52.0))
                .collect(),
        )
    }

    /// A map as large as [`BIG`], with a card in each corner but the
    /// last, and one in the middle.
    fn big() -> Content {
        let content = cards(&[(0.0, 0.0), (3780.0, 0.0), (0.0, 2948.0), (1900.0, 1500.0)]);
        assert_eq!(*content.around(), BIG);
        content
    }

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
        assert_eq!(view.settled(&big(), &FRAME), view);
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

    const ALL_WAYS: [(f32, f32); 8] = [
        (1.0, 0.0),
        (1.0, 1.0),
        (0.0, 1.0),
        (-1.0, 1.0),
        (-1.0, 0.0),
        (-1.0, -1.0),
        (0.0, -1.0),
        (1.0, -1.0),
    ];

    /// The view after pushing `view` as far as it goes toward `way`.
    fn pushed(view: View, way: (f32, f32), content: &Content, frame: &Frame) -> View {
        View {
            tx: way.0.mul_add(1e6, view.tx),
            ty: way.1.mul_add(1e6, view.ty),
            ..view
        }
        .settled(content, frame)
    }

    /// A card is in sight, or there are cards on every side.
    fn found(view: View, content: &Content, frame: &Frame) -> bool {
        let at = view.to_map(frame.open().center());
        let (x, y) = content.among(at);
        view.shows_a_card(content, &frame.open())
            || ((x - at.0) * view.scale).hypot((y - at.1) * view.scale) < 1.0
    }

    #[test]
    fn no_push_loses_the_map() {
        let one = cards(&[(0.0, 0.0)]);
        let huge = cards(&[(-90_000.0, 40.0), (0.0, 0.0), (120_000.0, 70_000.0)]);
        let covered = Frame {
            left: 246.0,
            right: 360.0,
            ..FRAME
        };
        let tiny = Frame {
            width: 40.0,
            height: 30.0,
            ..FRAME
        };
        for content in [&one, &big(), &huge] {
            for frame in [FRAME, covered, tiny] {
                let far = View::fit(content.around(), &frame);
                for scale in [far.scale, 0.3, 1.0, MAX_SCALE] {
                    for way in ALL_WAYS {
                        let from = View { scale, ..far };
                        let end = pushed(from, way, content, &frame);
                        assert!(
                            found(end, content, &frame),
                            "lost at {scale} toward {way:?}: {end:?}"
                        );
                        let again = end.settled(content, &frame);
                        assert!(
                            (again.tx - end.tx).abs() < 1.0 && (again.ty - end.ty).abs() < 1.0,
                            "it rests where it was left"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_map_goes_almost_all_the_way_off_the_stage() {
        let one = cards(&[(0.0, 0.0)]);
        let view = View::fit(one.around(), &FRAME);
        let right = pushed(view, (1.0, 0.0), &one, &FRAME);
        assert!(near(right.to_stage((0.0, 0.0)).0, FRAME.width - KEPT));
        let left = pushed(view, (-1.0, 0.0), &one, &FRAME);
        assert!(near(left.to_stage((220.0, 0.0)).0, KEPT));
        // The first card of a large one, too.
        let near_by = View {
            scale: 1.0,
            ..View::default()
        };
        let down = pushed(near_by, (0.0, 1.0), &big(), &FRAME);
        let top = down.to_stage((0.0, 0.0)).1;
        assert!(near(top, FRAME.height - KEPT), "{top}");
    }

    #[test]
    fn an_empty_corner_is_not_a_place_to_rest() {
        let view = View {
            scale: 1.0,
            ..View::default()
        };
        // Nothing is in the last corner of the map: the middle of the
        // stage stays between the cards nearest to it.
        let end = pushed(view, (-1.0, -1.0), &big(), &FRAME);
        assert!(found(end, &big(), &FRAME));
        let (x, y) = end.to_map(FRAME.center());
        assert!(x < 3000.0 || y < 2000.0, "{x} {y}");
    }

    #[test]
    fn the_hull_has_every_card_and_no_dents() {
        let content = big();
        assert_eq!(content.among((1000.0, 1000.0)), (1000.0, 1000.0));
        assert_ne!(content.among((3990.0, 2990.0)), (3990.0, 2990.0));
        let (x, y) = content.among((-50.0, 20.0));
        assert!(near(x, 0.0) && near(y, 20.0), "{x} {y}");
        // One of the card in the middle, which reaches past the line
        // between the two corners that have one.
        assert_eq!(content.hull.len(), 6);
        assert_eq!(Content::default().among((3.0, 4.0)), (3.0, 4.0));
    }

    #[test]
    fn the_empty_middle_of_a_map_can_be_crossed() {
        let apart = cards(&[(0.0, 0.0), (9000.0, 0.0)]);
        let middle = View::centered((4500.0, 26.0), 1.0, &FRAME);
        assert_eq!(middle.settled(&apart, &FRAME), middle);
    }

    #[test]
    fn a_push_past_the_end_gives_a_little() {
        let lost = View {
            tx: 90_000.0,
            ty: 0.0,
            scale: 1.0,
        };
        let back = lost.settled(&big(), &FRAME);
        let pushed = lost.resisted(&big(), &FRAME);
        assert!(near(pushed.tx - back.tx, GIVE_MAX));
    }

    #[test]
    fn zoom_survives_any_turn_of_the_wheel() {
        for factor in [0.0, f32::MIN_POSITIVE, f32::MAX, f32::INFINITY] {
            let view = View::default().zoomed((300.0, 200.0), factor, &big(), &FRAME);
            assert!(view.scale > 0.0 && view.scale <= MAX_SCALE, "{view:?}");
            assert!(view.tx.is_finite() && view.ty.is_finite(), "{view:?}");
        }
        let empty = Content::default();
        let view = View::default().zoomed((300.0, 200.0), 1.5, &empty, &FRAME);
        assert!(view.scale > 0.0 && view.tx.is_finite());
    }

    #[test]
    fn zooming_out_never_comes_closer() {
        let far = View {
            tx: 400.0,
            ty: 300.0,
            scale: 0.05,
        };
        let out = far.zoomed((500.0, 300.0), 0.8, &big(), &FRAME);
        assert!(near(out.scale, far.scale));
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
        let after = view.zoomed(at, 1.3, &big(), &FRAME).to_map(at);
        assert!(near(before.0, after.0) && near(before.1, after.1));
    }

    #[test]
    fn zoom_goes_from_everything_to_twice_the_size() {
        let view = View::fit(&BIG, &FRAME);
        let out = view.zoomed((500.0, 300.0), 0.01, &big(), &FRAME);
        assert!(near(out.scale, view.scale));
        let mut close = view;
        for _ in 0..40 {
            close = close.zoomed((500.0, 300.0), 1.5, &big(), &FRAME);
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
