//! A map as cards, lines and groups: where each one is, what is under
//! the pointer, and nothing about documents or collections.

use std::collections::HashSet;

use freya::prelude::{Bytes, Color};

use super::view::{Bounds, Content, View};

/// What a card stands for; the map only compares them.
pub(super) type Key = [u8; 16];

/// Width of a card.
pub(super) const CARD_WIDTH: f32 = 220.0;
/// Height of the head of a card: its icon, name and caption.
pub(super) const CARD_HEAD: f32 = 52.0;
/// Extra height of a card seen up close, for its detail line.
pub(super) const DETAIL_HEIGHT: f32 = 26.0;
/// Height of a row inside a card, and the space after it.
pub(super) const ROW_HEIGHT: f32 = 28.0;
pub(super) const ROW_GAP: f32 = 6.0;
/// Space between the rows and the edge of their card.
pub(super) const ROW_INSET: f32 = 10.0;
/// Rows a card shows before it says how many more there are.
pub(super) const MAX_ROWS: usize = 5;

/// Radius of a card seen from far away, in stage pixels.
pub(super) const DOT_RADIUS: f32 = 7.0;
/// Radius of the handle that starts a line, in stage pixels.
pub(super) const HANDLE_RADIUS: f32 = 7.0;
/// How far from its centre the handle can be grabbed.
const HANDLE_REACH: f32 = 20.0;
/// How far from a dot it can be tapped.
const DOT_REACH: f32 = 16.0;
/// How far from a line's label it can be tapped.
const LABEL_REACH: (f32, f32) = (60.0, 18.0);

/// How much of a card there is room to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Level {
    /// Dots and the names of the groups.
    Far,
    /// Cards with only their name, as large as it needs to be read.
    Small,
    /// Cards with name and caption.
    Medium,
    /// Cards with their detail, and words on the lines.
    Near,
}

impl Level {
    #[must_use]
    pub(super) fn of(scale: f32) -> Self {
        if scale < 0.4 {
            Self::Far
        } else if scale < 0.78 {
            Self::Small
        } else if scale < 1.2 {
            Self::Medium
        } else {
            Self::Near
        }
    }
}

/// One card.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Card {
    pub(super) key: Key,
    /// Top left corner, in map units.
    pub(super) corner: (f32, f32),
    pub(super) title: String,
    pub(super) caption: String,
    /// Shown up close.
    pub(super) detail: Option<String>,
    pub(super) icon: Bytes,
    pub(super) tint: Color,
    /// Named parts of the card a line can start or end at.
    pub(super) rows: Vec<(Key, String)>,
}

impl Card {
    /// Size of a card with `rows` rows.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // a handful of rows
    pub(super) fn size(rows: usize) -> (f32, f32) {
        let shown = rows.min(MAX_ROWS) + usize::from(rows > MAX_ROWS);
        let body = if shown == 0 {
            0.0
        } else {
            (shown as f32).mul_add(ROW_HEIGHT + ROW_GAP, ROW_INSET - ROW_GAP)
        };
        (CARD_WIDTH, CARD_HEAD + body)
    }

    #[must_use]
    pub(super) fn area(&self) -> Bounds {
        self.area_at(self.corner)
    }

    /// The card if its corner were at `corner`.
    #[must_use]
    pub(super) fn area_at(&self, (x, y): (f32, f32)) -> Bounds {
        let (w, h) = Self::size(self.rows.len());
        Bounds::new(x, y, x + w, y + h)
    }

    /// Area of row `row`, relative to the corner of the card.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // a handful of rows
    pub(super) fn row_area(row: usize) -> Bounds {
        let y = (row as f32).mul_add(ROW_HEIGHT + ROW_GAP, CARD_HEAD);
        Bounds::new(ROW_INSET, y, CARD_WIDTH - ROW_INSET, y + ROW_HEIGHT)
    }
}

/// How a line is drawn. Solid lines were made by the user, dashed ones
/// are only proposed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stroke {
    Strong,
    Plain,
    Thin,
    Proposed,
}

/// One end of a line: a card, or one of its rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct End {
    pub(super) card: usize,
    pub(super) row: Option<usize>,
}

impl From<usize> for End {
    fn from(card: usize) -> Self {
        Self { card, row: None }
    }
}

/// A line between two cards.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Line {
    pub(super) key: Key,
    pub(super) from: End,
    pub(super) to: End,
    pub(super) stroke: Stroke,
    /// The line points at `to`.
    pub(super) arrow: bool,
    pub(super) label: Option<String>,
    /// The label shows whenever cards do, and can be tapped.
    pub(super) labelled: bool,
    /// The label asks for words instead of saying them.
    pub(super) invite: bool,
}

/// Connected cards, under one name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Group {
    pub(super) name: String,
    pub(super) cards: Vec<usize>,
}

/// Everything a map draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Scene {
    pub(super) cards: Vec<Card>,
    pub(super) lines: Vec<Line>,
    pub(super) groups: Vec<Group>,
}

/// What is under a point of the stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hit {
    /// The handle of the selected card.
    Handle(usize),
    Card {
        card: usize,
        row: Option<usize>,
    },
    Line(usize),
}

/// A line as drawn: a curve that leaves and arrives square to the sides
/// it touches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Route {
    pub(super) from: (f32, f32),
    pub(super) bend: ((f32, f32), (f32, f32)),
    pub(super) to: (f32, f32),
}

impl Route {
    /// Halfway along the curve.
    #[must_use]
    pub(super) fn middle(&self) -> (f32, f32) {
        let mix = |a: f32, b: f32, c: f32, d: f32| 3.0f32.mul_add(b + c, a + d) / 8.0;
        let ((bx, by), (cx, cy)) = self.bend;
        (
            mix(self.from.0, bx, cx, self.to.0),
            mix(self.from.1, by, cy, self.to.1),
        )
    }

    /// Unit vector the curve arrives along.
    #[must_use]
    pub(super) fn arrival(&self) -> (f32, f32) {
        let (dx, dy) = (self.to.0 - self.bend.1.0, self.to.1 - self.bend.1.1);
        let length = dx.hypot(dy).max(0.001);
        (dx / length, dy / length)
    }
}

/// Side of a card a line touches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    const fn normal(self) -> (f32, f32) {
        match self {
            Self::Left => (-1.0, 0.0),
            Self::Right => (1.0, 0.0),
            Self::Top => (0.0, -1.0),
            Self::Bottom => (0.0, 1.0),
        }
    }

    const fn middle(self, area: &Bounds) -> (f32, f32) {
        let (cx, cy) = area.center();
        match self {
            Self::Left => (area.x0, cy),
            Self::Right => (area.x1, cy),
            Self::Top => (cx, area.y0),
            Self::Bottom => (cx, area.y1),
        }
    }
}

/// Sides two boxes face each other with.
fn facing(a: &Bounds, b: &Bounds) -> (Side, Side) {
    if b.x0 >= a.x1 {
        (Side::Right, Side::Left)
    } else if b.x1 <= a.x0 {
        (Side::Left, Side::Right)
    } else if b.center().1 >= a.center().1 {
        (Side::Bottom, Side::Top)
    } else {
        (Side::Top, Side::Bottom)
    }
}

/// Where a card being dragged is, over what the scene says.
pub(super) type Moved = Option<(usize, (f32, f32))>;

impl Scene {
    #[must_use]
    pub(super) fn position(&self, key: Key) -> Option<usize> {
        self.cards.iter().position(|c| c.key == key)
    }

    /// Area of card `card` now.
    #[must_use]
    pub(super) fn area(&self, card: usize, moved: Moved) -> Bounds {
        let Some(found) = self.cards.get(card) else {
            return Bounds::default();
        };
        match moved {
            Some((dragged, corner)) if dragged == card => found.area_at(corner),
            _ => found.area(),
        }
    }

    /// The area around every card.
    #[must_use]
    pub(super) fn extent(&self) -> Bounds {
        self.cards
            .iter()
            .map(Card::area)
            .reduce(|a, b| a.union(&b))
            .unwrap_or_default()
    }

    /// Where every card is, and the shape they make: worked out once per
    /// map, not once per frame.
    #[must_use]
    pub(super) fn content(&self) -> Content {
        Content::new(self.cards.iter().map(Card::area).collect())
    }

    /// Area a line's end touches: its row, or the whole card.
    fn end_area(&self, end: End, moved: Moved) -> Bounds {
        let area = self.area(end.card, moved);
        end.row.map_or(area, |row| {
            let inner = Card::row_area(row.min(MAX_ROWS));
            Bounds::new(area.x0, area.y0 + inner.y0, area.x1, area.y0 + inner.y1)
        })
    }

    /// Area a line's end touches on `side`. A line of a whole card with
    /// rows meets its head, so it does not seem to belong to a row.
    fn touched(&self, end: End, side: Side, moved: Moved) -> Bounds {
        let mut area = self.end_area(end, moved);
        let rows = self.cards.get(end.card).is_some_and(|c| !c.rows.is_empty());
        if end.row.is_none() && rows && matches!(side, Side::Left | Side::Right) {
            area.y1 = area.y0 + CARD_HEAD;
        }
        area
    }

    /// The curve of every line. Lines that share a side of a card leave
    /// a little apart, in the order of where they go.
    #[must_use]
    #[sismo::function("map::routes")]
    pub(super) fn routes(&self, moved: Moved) -> Vec<Route> {
        struct Touch {
            line: usize,
            /// Which end of the line.
            last: bool,
            /// Where the other end is, along this side.
            toward: f32,
        }
        let mut sides = Vec::with_capacity(self.lines.len());
        let mut touches: std::collections::BTreeMap<(usize, Option<usize>, Side), Vec<Touch>> =
            std::collections::BTreeMap::new();
        for (i, line) in self.lines.iter().enumerate() {
            let (a, b) = (
                self.end_area(line.from, moved),
                self.end_area(line.to, moved),
            );
            let (side_a, side_b) = facing(&a, &b);
            sides.push((
                self.touched(line.from, side_a, moved),
                side_a,
                self.touched(line.to, side_b, moved),
                side_b,
            ));
            for (end, side, other, last) in
                [(line.from, side_a, &b, false), (line.to, side_b, &a, true)]
            {
                let toward = match side {
                    Side::Left | Side::Right => other.center().1,
                    Side::Top | Side::Bottom => other.center().0,
                };
                touches
                    .entry((end.card, end.row, side))
                    .or_default()
                    .push(Touch {
                        line: i,
                        last,
                        toward,
                    });
            }
        }
        let mut offsets = vec![(0.0f32, 0.0f32); self.lines.len()];
        for ((card, row, side), mut list) in touches {
            list.sort_by(|a, b| a.toward.total_cmp(&b.toward).then(a.line.cmp(&b.line)));
            let area = self.touched(End { card, row }, side, moved);
            let length = match side {
                Side::Left | Side::Right => area.height(),
                Side::Top | Side::Bottom => area.width(),
            };
            #[allow(clippy::cast_precision_loss)] // lines at one side of a card
            let last = (list.len() - 1) as f32;
            let step = if last > 0.0 {
                (length * 0.7 / last).min(14.0)
            } else {
                0.0
            };
            for (i, touch) in list.iter().enumerate() {
                #[allow(clippy::cast_precision_loss)] // as above
                let offset = (i as f32 - last / 2.0) * step;
                if touch.last {
                    offsets[touch.line].1 = offset;
                } else {
                    offsets[touch.line].0 = offset;
                }
            }
        }
        sides
            .iter()
            .zip(&offsets)
            .map(|((a, side_a, b, side_b), &(oa, ob))| route(a, *side_a, oa, b, *side_b, ob))
            .collect()
    }

    /// What is at the stage point `at`. `slack` widens the targets for
    /// fingers.
    #[must_use]
    #[sismo::function("map::hit")]
    pub(super) fn hit(
        &self,
        at: (f32, f32),
        view: View,
        selected: Option<usize>,
        slack: f32,
    ) -> Option<Hit> {
        if let Some(card) = selected.filter(|&c| c < self.cards.len()) {
            let (hx, hy) = self.handle(card, view, None);
            if (at.0 - hx).hypot(at.1 - hy) <= HANDLE_REACH {
                return Some(Hit::Handle(card));
            }
        }
        let point = view.to_map(at);
        if Level::of(view.scale) == Level::Far {
            return self
                .cards
                .iter()
                .enumerate()
                .map(|(i, card)| {
                    let (x, y) = view.to_stage(card.area().center());
                    (i, (at.0 - x).hypot(at.1 - y))
                })
                .filter(|&(_, distance)| distance <= DOT_REACH + slack)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(card, _)| Hit::Card { card, row: None });
        }
        // The last card is painted on top.
        let over = self
            .cards
            .iter()
            .rposition(|card| card.area().contains(point));
        if let Some(card) = over {
            let corner = self.cards[card].corner;
            let inside = (point.0 - corner.0, point.1 - corner.1);
            let row = (0..self.cards[card].rows.len().min(MAX_ROWS))
                .find(|&row| Card::row_area(row).contains(inside));
            return Some(Hit::Card { card, row });
        }
        self.lines
            .iter()
            .zip(self.routes(None))
            .position(|(line, route)| {
                let (x, y) = view.to_stage(route.middle());
                line.labelled
                    && (at.0 - x).abs() <= LABEL_REACH.0
                    && (at.1 - y).abs() <= LABEL_REACH.1
            })
            .map(Hit::Line)
    }

    /// Where the handle of card `card` is on the stage: the middle of
    /// its top edge.
    #[must_use]
    pub(super) fn handle(&self, card: usize, view: View, moved: Moved) -> (f32, f32) {
        let area = self.area(card, moved);
        if Level::of(view.scale) == Level::Far {
            let (x, y) = view.to_stage(area.center());
            return (x, HANDLE_RADIUS.mul_add(-2.0, y - DOT_RADIUS));
        }
        view.to_stage((area.center().0, area.y0))
    }

    /// The scene with just `card` and what it is joined to, where they
    /// were.
    #[must_use]
    pub(super) fn only(&self, card: usize) -> Self {
        let near = self.around(card);
        let mut kept: Vec<usize> = near.into_iter().collect();
        kept.sort_unstable();
        let place = |end: End| {
            Some(End {
                card: kept.binary_search(&end.card).ok()?,
                row: end.row,
            })
        };
        Self {
            cards: kept.iter().map(|&c| self.cards[c].clone()).collect(),
            lines: self
                .lines
                .iter()
                .filter(|l| l.from.card == card || l.to.card == card)
                .filter_map(|l| {
                    Some(Line {
                        from: place(l.from)?,
                        to: place(l.to)?,
                        ..l.clone()
                    })
                })
                .collect(),
            groups: Vec::new(),
        }
    }

    /// `card` and everything a line joins it to.
    #[must_use]
    pub(super) fn around(&self, card: usize) -> HashSet<usize> {
        let mut near = HashSet::from([card]);
        for line in &self.lines {
            if line.from.card == card {
                near.insert(line.to.card);
            } else if line.to.card == card {
                near.insert(line.from.card);
            }
        }
        near
    }
}

fn route(a: &Bounds, side_a: Side, oa: f32, b: &Bounds, side_b: Side, ob: f32) -> Route {
    let along = |side: Side, (x, y): (f32, f32), offset: f32| match side {
        Side::Left | Side::Right => (x, y + offset),
        Side::Top | Side::Bottom => (x + offset, y),
    };
    let from = along(side_a, side_a.middle(a), oa);
    let to = along(side_b, side_b.middle(b), ob);
    let reach = match side_a {
        Side::Left | Side::Right => (to.0 - from.0).abs(),
        Side::Top | Side::Bottom => (to.1 - from.1).abs(),
    };
    let reach = (reach / 2.0).max(24.0);
    let out = |(x, y): (f32, f32), side: Side| {
        let (nx, ny) = side.normal();
        (nx.mul_add(reach, x), ny.mul_add(reach, y))
    };
    Route {
        from,
        bend: (out(from, side_a), out(to, side_b)),
        to,
    }
}

#[cfg(test)]
pub(super) mod tests {
    use freya::prelude::{Bytes, Color};

    use super::{CARD_WIDTH, Card, End, Hit, Line, Scene, Stroke};
    use crate::screens::map::view::View;

    pub(in crate::screens::map) fn card(seed: u8, corner: (f32, f32)) -> Card {
        Card {
            key: [seed; 16],
            corner,
            title: format!("Card {seed}"),
            caption: String::new(),
            detail: None,
            icon: Bytes::new(),
            tint: Color::WHITE,
            rows: Vec::new(),
        }
    }

    pub(in crate::screens::map) fn line(from: usize, to: usize) -> Line {
        Line {
            key: [0; 16],
            from: from.into(),
            to: to.into(),
            stroke: Stroke::Plain,
            arrow: false,
            label: None,
            labelled: false,
            invite: false,
        }
    }

    fn scene() -> Scene {
        Scene {
            cards: vec![
                card(0, (0.0, 0.0)),
                card(1, (400.0, -80.0)),
                card(2, (400.0, 80.0)),
            ],
            lines: vec![line(0, 2), line(0, 1)],
            groups: Vec::new(),
        }
    }

    #[test]
    fn lines_leave_a_side_in_the_order_they_go() {
        let routes = scene().routes(None);
        assert!(routes[1].from.1 < routes[0].from.1);
        assert!((routes[0].from.0 - CARD_WIDTH).abs() < f32::EPSILON);
        assert!((routes[0].to.0 - 400.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_dragged_card_takes_its_lines_with_it() {
        let scene = scene();
        let routes = scene.routes(Some((1, (-900.0, 0.0))));
        assert!(routes[1].from.0.abs() < f32::EPSILON, "leaves by the left");
        assert!(routes[1].to.0 < 0.0);
    }

    #[test]
    fn the_handle_wins_over_the_card_under_it() {
        let scene = scene();
        let view = View::default();
        let top = scene.handle(0, view, None);
        assert_eq!(scene.hit(top, view, Some(0), 0.0), Some(Hit::Handle(0)));
        assert_eq!(
            scene.hit((10.0, 30.0), view, Some(0), 0.0),
            Some(Hit::Card { card: 0, row: None })
        );
        assert_eq!(scene.hit((300.0, 400.0), view, None, 0.0), None);
    }

    #[test]
    fn dots_are_found_from_far_away() {
        let scene = scene();
        let view = View {
            scale: 0.1,
            ..View::default()
        };
        let (x, y) = view.to_stage(scene.cards[1].area().center());
        assert_eq!(
            scene.hit((x + 6.0, y), view, None, 0.0),
            Some(Hit::Card { card: 1, row: None })
        );
    }

    #[test]
    fn a_row_is_found_inside_its_card() {
        let mut scene = scene();
        scene.cards[0].rows = vec![([7; 16], "A".into()), ([8; 16], "B".into())];
        scene.lines[0].from = End {
            card: 0,
            row: Some(1),
        };
        let second = Card::row_area(1).center();
        assert_eq!(
            scene.hit(second, View::default(), None, 0.0),
            Some(Hit::Card {
                card: 0,
                row: Some(1)
            })
        );
        assert!((scene.routes(None)[0].from.1 - second.1).abs() < f32::EPSILON);
    }
}
