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
/// The same for the handle of a row under a finger.
pub(super) const FINGER_HANDLE_RADIUS: f32 = 11.0;
/// How far from its centre the handle can be grabbed.
const HANDLE_REACH: f32 = 20.0;
/// How far from its centre a finger grabs the handle of a row.
const FINGER_REACH: f32 = 24.0;
/// How far from its centre the handle of a row that is only pointed at
/// can be grabbed: its card is there to be moved too.
const HOVER_REACH: f32 = 13.0;
/// How far from a dot it can be tapped.
const DOT_REACH: f32 = 16.0;
/// How far past its edge a line's label can be tapped.
const LABEL_SLACK: f32 = 5.0;
/// Widest the words over a line get, and half the height of what is
/// around them.
pub(super) const LABEL_WIDTH: f32 = 220.0;
pub(super) const LABEL_HALF: f32 = 13.0;
/// Smallest size of the words over a line.
const LABEL_LEAST: f32 = 0.75;
/// Where along its line a label may go, best first.
const LABEL_PLACES: [f32; 9] = [0.5, 0.42, 0.58, 0.34, 0.66, 0.26, 0.74, 0.18, 0.82];

/// How much of a card there is room to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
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
    /// Named parts of the card a line can start or end at, as many as
    /// it shows.
    pub(super) rows: Vec<(Key, String)>,
    /// Parts it only counts, after its rows.
    pub(super) more: usize,
    /// Lines can start here.
    pub(super) links: bool,
}

impl Card {
    /// Size of a card at rest that has `rows` rows.
    #[must_use]
    pub(super) fn size(rows: usize) -> (f32, f32) {
        Self::size_of(rows.min(MAX_ROWS) + usize::from(rows > MAX_ROWS))
    }

    /// Size of a card with room for `shown` rows.
    #[allow(clippy::cast_precision_loss)] // the topics of a collection
    fn size_of(shown: usize) -> (f32, f32) {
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
        let (w, h) = Self::size_of(self.rows.len() + usize::from(self.more > 0));
        Bounds::new(x, y, x + w, y + h)
    }

    /// The card as it is at rest, with its corner at `corner`: the same
    /// whether or not it is unfolded.
    #[must_use]
    pub(super) fn folded_at(&self, (x, y): (f32, f32)) -> Bounds {
        let (w, h) = Self::size(self.rows.len() + self.more);
        Bounds::new(x, y, x + w, y + h)
    }

    /// The row at `inside`, from the corner of the card. The space
    /// between two rows belongs to the nearest.
    fn row_at(&self, inside: (f32, f32)) -> Option<usize> {
        let down = inside.1 - (CARD_HEAD - ROW_GAP / 2.0);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "not negative, and far fewer rows than fit"
        )]
        let row = (down >= 0.0).then(|| (down / (ROW_HEIGHT + ROW_GAP)) as usize)?;
        (row < self.rows.len()).then_some(row)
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
    /// Several at once.
    Bundle,
    /// One of what is chosen.
    Opened,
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
    /// It touches its cards only on their left and right.
    pub(super) sideways: bool,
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
    /// The card that shows all its rows, over the others.
    pub(super) unfolded: Option<usize>,
}

/// A card, or one of its rows, by name: what the map holds may change
/// between one moment and the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Spot {
    pub(super) card: Key,
    pub(super) row: Option<Key>,
}

impl From<Key> for Spot {
    fn from(card: Key) -> Self {
        Self { card, row: None }
    }
}

/// What the pointer has to do with the map before it presses anything.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Pointing {
    /// The card or the row that is chosen.
    pub(super) selected: Option<End>,
    /// The row a mouse is over.
    pub(super) hover: Option<End>,
    /// It is a finger.
    pub(super) finger: bool,
    /// Widens the targets.
    pub(super) slack: f32,
}

/// What the selection lights; the rest is dimmed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Lit {
    pub(super) cards: HashSet<usize>,
    /// Lit rows of the lit cards, by where a line touches them; `None`
    /// for all of them.
    pub(super) rows: Option<HashSet<(usize, usize)>>,
    /// One per line.
    pub(super) lines: Vec<bool>,
}

impl Lit {
    #[must_use]
    pub(super) fn row(&self, card: usize, row: usize) -> bool {
        self.rows
            .as_ref()
            .is_none_or(|rows| rows.contains(&(card, row)))
    }
}

/// What is under a point of the stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hit {
    /// The handle of a card or of one of its rows.
    Handle(End),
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
    /// The point `t` of the way along the curve, from 0 to 1.
    #[must_use]
    fn point(&self, t: f32) -> (f32, f32) {
        let u = 1.0 - t;
        let mix = |a: f32, b: f32, c: f32, d: f32| {
            (u * u * u).mul_add(
                a,
                (3.0 * u * u * t).mul_add(b, (3.0 * u * t * t).mul_add(c, t * t * t * d)),
            )
        };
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

/// Sides two boxes face each other with. `sideways` when they may only
/// touch on their left and right.
fn facing(a: &Bounds, b: &Bounds, sideways: bool) -> (Side, Side) {
    if b.x0 >= a.x1 {
        (Side::Right, Side::Left)
    } else if b.x1 <= a.x0 {
        (Side::Left, Side::Right)
    } else if sideways {
        // One over the other: around the side that sticks out least.
        let right = (a.x1 - b.x1).abs() <= (a.x0 - b.x0).abs();
        let side = if right { Side::Right } else { Side::Left };
        (side, side)
    } else if b.center().1 >= a.center().1 {
        (Side::Bottom, Side::Top)
    } else {
        (Side::Top, Side::Bottom)
    }
}

/// Words over a line, on the stage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Label {
    pub(super) line: usize,
    /// Its middle.
    pub(super) at: (f32, f32),
    pub(super) size: f32,
    /// About what it takes up.
    pub(super) area: Bounds,
}

/// About half the width of a label that says `words`: whether two of
/// them meet is asked before any is laid out.
#[expect(clippy::cast_precision_loss, reason = "a few words")]
pub(super) fn label_half(words: &str) -> f32 {
    (words.chars().count() as f32 * 7.0).min(LABEL_WIDTH) / 2.0 + 14.0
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

    /// Area of card `card` as it is at rest.
    #[must_use]
    pub(super) fn folded(&self, card: usize, moved: Moved) -> Bounds {
        let Some(found) = self.cards.get(card) else {
            return Bounds::default();
        };
        match moved {
            Some((dragged, corner)) if dragged == card => found.folded_at(corner),
            _ => found.folded_at(found.corner),
        }
    }

    /// Where the scene has `spot`. A row that is gone, or that its card
    /// only counts, is the card.
    #[must_use]
    pub(super) fn end(&self, spot: Spot) -> Option<End> {
        let card = self.position(spot.card)?;
        let row = spot.row.and_then(|row| {
            self.cards[card]
                .rows
                .iter()
                .position(|(key, _)| *key == row)
        });
        Some(End { card, row })
    }

    /// The middle of `end`, in map units.
    #[must_use]
    pub(super) fn middle(&self, end: End) -> (f32, f32) {
        self.end_area(end, None).center()
    }

    /// The name of `end`.
    #[must_use]
    pub(super) fn spot(&self, end: End) -> Option<Spot> {
        let card = self.cards.get(end.card)?;
        Some(Spot {
            card: card.key,
            row: end.row.and_then(|row| Some(card.rows.get(row)?.0)),
        })
    }

    /// The area around every card at rest.
    #[must_use]
    pub(super) fn extent(&self) -> Bounds {
        self.cards
            .iter()
            .map(|card| card.folded_at(card.corner))
            .reduce(|a, b| a.union(&b))
            .unwrap_or_default()
    }

    /// Where every card is, and the shape they make: worked out once per
    /// map, not once per frame.
    #[must_use]
    pub(super) fn content(&self) -> Content {
        let now: Vec<Bounds> = self.cards.iter().map(Card::area).collect();
        Content::new(now).within(self.extent())
    }

    /// Area a line's end touches: its row, or the whole card.
    fn end_area(&self, end: End, moved: Moved) -> Bounds {
        let area = self.area(end.card, moved);
        end.row.map_or(area, |row| {
            let inner = Card::row_area(row);
            Bounds::new(area.x0, area.y0 + inner.y0, area.x1, area.y0 + inner.y1)
        })
    }

    /// Area a line's end touches on `side`. A line of a whole card with
    /// rows meets its head, so it does not seem to belong to a row.
    fn touched(&self, end: End, side: Side, moved: Moved) -> Bounds {
        let mut area = self.end_area(end, moved);
        let rows = self.cards.get(end.card).is_some_and(|c| !c.rows.is_empty());
        let rows = rows || self.unfolded == Some(end.card);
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
            let (side_a, side_b) = facing(&a, &b, line.sideways);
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

    /// What is at the stage point `at`.
    #[must_use]
    #[sismo::function("map::hit")]
    pub(super) fn hit(
        &self,
        at: (f32, f32),
        view: View,
        pointing: Pointing,
        lit: Option<&Lit>,
    ) -> Option<Hit> {
        if let Some(end) = self.grabbed(at, view, pointing) {
            return Some(Hit::Handle(end));
        }
        if let Some(end) = self.card_at(at, view, lit, pointing.slack) {
            return Some(Hit::Card {
                card: end.card,
                row: end.row,
            });
        }
        if Level::of(view.scale) == Level::Far {
            return None;
        }
        let slack = LABEL_SLACK + pointing.slack;
        self.labels(&self.routes(None), view, lit, None)
            .into_iter()
            .find(|label| label.area.grown(slack).contains(at))
            .map(|label| Hit::Line(label.line))
    }

    /// The handle at the stage point `at`.
    fn grabbed(&self, at: (f32, f32), view: View, pointing: Pointing) -> Option<End> {
        let within = |end: End, reach: f32| {
            let (x, y) = self.handle(end, view, None)?;
            ((at.0 - x).hypot(at.1 - y) <= reach).then_some(end)
        };
        let reach = match pointing.selected {
            Some(End { row: Some(_), .. }) if pointing.finger => FINGER_REACH,
            _ => HANDLE_REACH,
        };
        pointing
            .selected
            .and_then(|end| within(end, reach))
            .or_else(|| pointing.hover.and_then(|end| within(end, HOVER_REACH)))
    }

    /// The card at the stage point `at`, and its row there while rows
    /// can be read.
    #[must_use]
    pub(super) fn card_at(
        &self,
        at: (f32, f32),
        view: View,
        lit: Option<&Lit>,
        slack: f32,
    ) -> Option<End> {
        let level = Level::of(view.scale);
        if level == Level::Far {
            return self
                .cards
                .iter()
                .enumerate()
                .map(|(i, card)| {
                    let (x, y) = view.to_stage(card.folded_at(card.corner).center());
                    (i, (at.0 - x).hypot(at.1 - y))
                })
                .filter(|&(_, distance)| distance <= DOT_REACH + slack)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(card, _)| End::from(card));
        }
        let point = view.to_map(at);
        let over = |card: usize| self.cards[card].area().contains(point);
        // As painted: the unfolded card on top, then what is lit, and
        // among equals the last one.
        let card = self
            .unfolded
            .filter(|&card| card < self.cards.len() && over(card))
            .or_else(|| {
                let lit = &lit?.cards;
                (0..self.cards.len()).rfind(|card| lit.contains(card) && over(*card))
            })
            .or_else(|| (0..self.cards.len()).rfind(|&card| over(card)))?;
        let found = &self.cards[card];
        let inside = (point.0 - found.corner.0, point.1 - found.corner.1);
        let row = (level != Level::Small)
            .then(|| found.row_at(inside))
            .flatten();
        Some(End { card, row })
    }

    /// The row of a card that links a mouse at `at` is over, with `now`
    /// the one it was over: its handle is partly outside the card.
    #[must_use]
    pub(super) fn hovered(
        &self,
        at: (f32, f32),
        view: View,
        lit: Option<&Lit>,
        now: Option<End>,
    ) -> Option<End> {
        let pointing = Pointing {
            hover: now,
            ..Pointing::default()
        };
        self.grabbed(at, view, pointing).or_else(|| {
            self.card_at(at, view, lit, 0.0)
                .filter(|end| end.row.is_some() && self.cards[end.card].links)
        })
    }

    /// Where the handle of `end` is on the stage: the middle of the top
    /// edge of a card, the right edge of a row. A card nothing can be
    /// joined to has none, nor does a row too small to read.
    #[must_use]
    pub(super) fn handle(&self, end: End, view: View, moved: Moved) -> Option<(f32, f32)> {
        self.cards.get(end.card).filter(|card| card.links)?;
        Some(match (Level::of(view.scale), end.row) {
            (Level::Far, None) => {
                let (x, y) = view.to_stage(self.folded(end.card, moved).center());
                (x, HANDLE_RADIUS.mul_add(-2.0, y - DOT_RADIUS))
            }
            (_, None) => {
                let area = self.area(end.card, moved);
                view.to_stage((area.center().0, area.y0))
            }
            (Level::Far | Level::Small, Some(_)) => return None,
            (_, Some(_)) => {
                let area = self.end_area(end, moved);
                view.to_stage((area.x1, area.center().1))
            }
        })
    }

    /// What choosing `end` lights: the lines that touch it and what they
    /// join it to. What is only proposed stays dimmed.
    #[must_use]
    #[sismo::function("map::lit")]
    pub(super) fn lit(&self, end: End) -> Lit {
        let lines: Vec<bool> = self
            .lines
            .iter()
            .map(|line| {
                line.stroke != Stroke::Proposed
                    && [line.from, line.to].iter().any(|touched| {
                        touched.card == end.card && (end.row.is_none() || touched.row == end.row)
                    })
            })
            .collect();
        let ends = || {
            self.lines
                .iter()
                .zip(&lines)
                .filter(|(_, lit)| **lit)
                .flat_map(|(line, _)| [line.from, line.to])
        };
        let mut rows: HashSet<(usize, usize)> = ends()
            .filter_map(|touched| Some((touched.card, touched.row?)))
            .collect();
        match (end.row, self.cards.get(end.card)) {
            (Some(row), _) => {
                rows.insert((end.card, row));
            }
            (None, Some(card)) => rows.extend((0..=card.rows.len()).map(|row| (end.card, row))),
            (None, None) => {}
        }
        Lit {
            cards: ends()
                .map(|touched| touched.card)
                .chain([end.card])
                .collect(),
            rows: Some(rows),
            lines,
        }
    }

    /// `cards` lit, and the lines between them.
    #[must_use]
    pub(super) fn lit_among(&self, cards: &HashSet<usize>) -> Lit {
        Lit {
            cards: cards.clone(),
            rows: None,
            lines: self
                .lines
                .iter()
                .map(|line| cards.contains(&line.from.card) && cards.contains(&line.to.card))
                .collect(),
        }
    }

    /// The words that show over lines drawn along `routes`: those that
    /// are lit, but for the ones that find no room along their line that
    /// is off the cards and off the words before them. What is only
    /// proposed asks for no room but the middle of its line.
    #[must_use]
    pub(super) fn labels(
        &self,
        routes: &[Route],
        view: View,
        lit: Option<&Lit>,
        moved: Moved,
    ) -> Vec<Label> {
        let level = Level::of(view.scale);
        let cards: Vec<Bounds> = self
            .cards
            .iter()
            .enumerate()
            .map(|(i, card)| {
                let mut area = self.area(i, moved);
                if level == Level::Near && card.detail.is_some() {
                    area.y1 += DETAIL_HEIGHT;
                }
                let ((x0, y0), (x1, y1)) = (
                    view.to_stage((area.x0, area.y0)),
                    view.to_stage((area.x1, area.y1)),
                );
                Bounds::new(x0, y0, x1, y1)
            })
            .collect();
        let size = view.scale.clamp(LABEL_LEAST, 1.0);
        let mut shown: Vec<Label> = Vec::new();
        for (i, (line, route)) in self.lines.iter().zip(routes).enumerate() {
            let Some(words) = line.label.as_deref() else {
                continue;
            };
            let dimmed = lit.is_some_and(|lit| !lit.lines.get(i).copied().unwrap_or_default());
            if dimmed || !(line.labelled || level == Level::Near) {
                continue;
            }
            let (w, h) = (label_half(words) * size, LABEL_HALF * size);
            let places = if line.stroke == Stroke::Proposed {
                1
            } else {
                LABEL_PLACES.len()
            };
            let place = LABEL_PLACES[..places].iter().find_map(|&t| {
                let at = view.to_stage(route.point(t));
                let area = Bounds::new(at.0 - w, at.1 - h, at.0 + w, at.1 + h);
                let free = shown.iter().all(|other| !other.area.touches(&area))
                    && cards.iter().all(|card| !card.touches(&area));
                free.then_some((at, area))
            });
            if let Some((at, area)) = place {
                shown.push(Label {
                    line: i,
                    at,
                    size,
                    area,
                });
            }
        }
        shown
    }

    /// The scene with just `card` and what it is joined to, where they
    /// were.
    #[must_use]
    pub(super) fn only(&self, card: usize) -> Self {
        let mut only = self.keep(&self.around(card), |line| {
            line.from.card == card || line.to.card == card
        });
        only.groups.clear();
        only
    }

    /// The scene with just `cards` and the lines between them, where
    /// they were. A group is named while all of it is there.
    #[must_use]
    pub(super) fn among(&self, cards: &HashSet<usize>) -> Self {
        self.keep(cards, |_| true)
    }

    fn keep(&self, cards: &HashSet<usize>, line: impl Fn(&Line) -> bool) -> Self {
        let mut kept: Vec<usize> = cards.iter().copied().collect();
        kept.retain(|&card| card < self.cards.len());
        kept.sort_unstable();
        let place = |card: usize| kept.binary_search(&card).ok();
        let end = |end: End| {
            Some(End {
                card: place(end.card)?,
                row: end.row,
            })
        };
        Self {
            cards: kept.iter().map(|&c| self.cards[c].clone()).collect(),
            lines: self
                .lines
                .iter()
                .filter(|l| line(l))
                .filter_map(|l| {
                    Some(Line {
                        from: end(l.from)?,
                        to: end(l.to)?,
                        ..l.clone()
                    })
                })
                .collect(),
            groups: self
                .groups
                .iter()
                .filter_map(|group| {
                    Some(Group {
                        name: group.name.clone(),
                        cards: group
                            .cards
                            .iter()
                            .map(|&c| place(c))
                            .collect::<Option<_>>()?,
                    })
                })
                .collect(),
            unfolded: self.unfolded.and_then(place),
        }
    }

    /// The scene as it is without the app around it: no suggestions, and
    /// no words that only invite to write some.
    #[must_use]
    pub(super) fn plain(&self) -> Self {
        let mut plain = self.clone();
        plain.lines.retain(|l| l.stroke != Stroke::Proposed);
        for line in plain.lines.iter_mut().filter(|l| l.invite) {
            line.label = None;
        }
        plain
    }

    /// Make room for the unfolded card when it covers others: everything
    /// under where it ends at rest goes down by what it grew.
    pub(super) fn make_room(&mut self) {
        let Some(open) = self.unfolded.filter(|&card| card < self.cards.len()) else {
            return;
        };
        let (whole, rest) = (self.area(open, None), self.folded(open, None));
        let others = || (0..self.cards.len()).filter(|&card| card != open);
        if !others().any(|card| self.area(card, None).touches(&whole)) {
            return;
        }
        for card in &mut self.cards {
            if card.corner.1 >= rest.y1 {
                card.corner.1 += whole.y1 - rest.y1;
            }
        }
    }

    /// Cards whose middle is inside `outline`, in map units: a picture
    /// or a text of a canvas is caught the same way.
    #[must_use]
    pub(super) fn enclosed(&self, outline: &[(f32, f32)]) -> HashSet<Key> {
        self.cards
            .iter()
            .filter(|card| crate::lasso::inside(outline, card.folded_at(card.corner).center()))
            .map(|card| card.key)
            .collect()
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
    let reach = if side_a == side_b {
        // Out and back in, wider the farther it goes.
        ((to.1 - from.1).abs() * 0.25).clamp(40.0, 110.0) + reach
    } else {
        (reach / 2.0).max(24.0)
    };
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
    use std::collections::HashSet;

    use freya::prelude::{Bytes, Color};

    use super::{CARD_WIDTH, Card, End, Hit, Line, MAX_ROWS, Pointing, Scene, Stroke};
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
            more: 0,
            links: true,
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
            sideways: false,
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
            unfolded: None,
        }
    }

    fn chose(end: impl Into<End>) -> Pointing {
        Pointing {
            selected: Some(end.into()),
            ..Pointing::default()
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
        let top = scene.handle(0.into(), view, None).unwrap();
        assert_eq!(
            scene.hit(top, view, chose(0), None),
            Some(Hit::Handle(0.into()))
        );
        assert_eq!(
            scene.hit((10.0, 30.0), view, chose(0), None),
            Some(Hit::Card { card: 0, row: None })
        );
        assert_eq!(
            scene.hit((300.0, 400.0), view, Pointing::default(), None),
            None
        );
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
            scene.hit((x + 6.0, y), view, Pointing::default(), None),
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
            scene.hit(second, View::default(), Pointing::default(), None),
            Some(Hit::Card {
                card: 0,
                row: Some(1)
            })
        );
        assert!((scene.routes(None)[0].from.1 - second.1).abs() < f32::EPSILON);
    }

    /// A card of eight rows over a small one, and two more beside it.
    fn unfolded() -> Scene {
        let mut scene = scene();
        scene.cards.push(card(3, (0.0, 280.0)));
        scene.cards[0].rows = (10u8..18).map(|k| ([k; 16], format!("Row {k}"))).collect();
        scene.unfolded = Some(0);
        scene
    }

    #[test]
    fn an_unfolded_card_is_over_its_neighbours_and_changes_no_edge() {
        let open = unfolded();
        let mut rest = open.clone();
        rest.unfolded = None;
        rest.cards[0].rows.truncate(MAX_ROWS);
        rest.cards[0].more = 3;
        assert_eq!(open.extent(), rest.extent());
        assert_eq!(open.content().around(), rest.content().around());
        let shared = (30.0, 290.0);
        let hit = |scene: &Scene| scene.hit(shared, View::default(), Pointing::default(), None);
        assert_eq!(
            hit(&open),
            Some(Hit::Card {
                card: 0,
                row: Some(7)
            })
        );
        assert_eq!(hit(&rest), Some(Hit::Card { card: 3, row: None }));
        // Seen from far away it is the same dot.
        assert_eq!(open.folded(0, None), rest.area(0, None));
    }

    #[test]
    fn a_row_has_its_handle_while_it_can_be_read() {
        let mut scene = unfolded();
        let end = End {
            card: 0,
            row: Some(2),
        };
        let near = View::default();
        let at = scene.handle(end, near, None).unwrap();
        assert!((at.0 - CARD_WIDTH).abs() < f32::EPSILON);
        assert_eq!(
            scene.hit(at, near, chose(end), None),
            Some(Hit::Handle(end))
        );
        let beside = (at.0 + 10.0, at.1);
        assert_eq!(scene.hovered(beside, near, None, None), None);
        assert_eq!(scene.hovered(beside, near, None, Some(end)), Some(end));
        let far = View { scale: 0.6, ..near };
        assert_eq!(scene.handle(end, far, None), None);
        let inside = far.to_stage((40.0, at.1));
        assert_eq!(
            scene.hit(inside, far, chose(end), None),
            Some(Hit::Card { card: 0, row: None })
        );
        scene.cards[0].links = false;
        assert_eq!(scene.handle(end, near, None), None);
        assert_eq!(scene.hovered((40.0, at.1), near, None, None), None);
    }

    #[test]
    fn lines_of_rows_leave_by_the_sides_even_of_stacked_cards() {
        let mut scene = unfolded();
        scene.lines = vec![Line {
            from: End {
                card: 0,
                row: Some(1),
            },
            sideways: true,
            ..line(0, 3)
        }];
        let route = scene.routes(None)[0];
        let row = Card::row_area(1).center().1;
        assert!((route.from.1 - row).abs() < f32::EPSILON);
        assert!((route.from.0 - CARD_WIDTH).abs() < f32::EPSILON);
        assert!((route.to.0 - CARD_WIDTH).abs() < f32::EPSILON);
        assert!(route.point(0.5).0 > CARD_WIDTH + 20.0);
    }

    #[test]
    fn choosing_lights_its_lines_and_what_they_join() {
        let mut scene = unfolded();
        let row = |row| End {
            card: 0,
            row: Some(row),
        };
        scene.lines = vec![
            Line {
                from: row(1),
                ..line(0, 1)
            },
            Line {
                from: row(2),
                ..line(0, 2)
            },
            Line {
                stroke: Stroke::Proposed,
                ..line(0, 3)
            },
        ];
        let lit = scene.lit(row(1));
        assert_eq!(lit.lines, [true, false, false]);
        assert_eq!(lit.cards, HashSet::from([0, 1]));
        assert!(lit.row(0, 1) && !lit.row(0, 2));
        let lit = scene.lit(0.into());
        assert_eq!(lit.lines, [true, true, false]);
        assert_eq!(lit.cards, HashSet::from([0, 1, 2]));
        assert!((0..8).all(|row| lit.row(0, row)));
    }

    #[test]
    fn words_keep_off_the_cards_their_line_goes_under() {
        let mut scene = scene();
        scene.lines.truncate(1);
        scene.lines[0].label = Some("is used in".into());
        scene.lines[0].labelled = true;
        scene.cards[2].corner = (1200.0, 0.0);
        let shown = |scene: &Scene, moved| {
            let routes = scene.routes(moved);
            scene.labels(&routes, View::default(), None, moved)
        };
        let middle = shown(&scene, None)[0].at;
        // Over the middle of the line: the words go beside it.
        scene.cards[1].corner = (middle.0 - CARD_WIDTH / 2.0, middle.1 - 20.0);
        let aside = shown(&scene, None)[0];
        assert!(!aside.area.touches(&scene.area(1, None)));
        assert_ne!(aside.at, middle);
        // Also while the card is being dragged there.
        let corner = std::mem::replace(&mut scene.cards[1].corner, (0.0, 900.0));
        let moved = Some((1, corner));
        assert!(!shown(&scene, moved)[0].area.touches(&scene.area(1, moved)));
        // No room between two cards side by side.
        scene.cards[2].corner = (CARD_WIDTH + 10.0, 0.0);
        assert!(shown(&scene, None).is_empty());
    }

    #[test]
    fn words_that_would_cover_others_are_left_out() {
        let mut scene = scene();
        for line in &mut scene.lines {
            line.label = Some("is used in".into());
            line.labelled = true;
        }
        let routes = scene.routes(None);
        assert_eq!(scene.labels(&routes, View::default(), None, None).len(), 2);
        scene.cards[2].corner = (400.0, -70.0);
        let routes = scene.routes(None);
        let shown = scene.labels(&routes, View::default(), None, None);
        assert_eq!(shown.len(), 2, "one goes along its line");
        assert!(!shown[0].area.touches(&shown[1].area));
        for line in &mut scene.lines {
            line.stroke = Stroke::Proposed;
        }
        let shown = scene.labels(&routes, View::default(), None, None);
        assert_eq!(shown.len(), 1);
        assert_eq!(
            scene.hit(shown[0].at, View::default(), Pointing::default(), None),
            Some(Hit::Line(shown[0].line))
        );
    }
}
