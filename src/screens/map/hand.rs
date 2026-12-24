//! What pressing, dragging and pinching a map means.
//!
//! A mouse that drags a card moves it at once; a finger holds it first,
//! since a finger that just moves is pushing the map. The background
//! pushes the map, the handle of the selected card draws a line.

use std::time::{Duration, Instant};

use super::scene::{Hit, Key, Scene};
use super::view::{Bounds, Frame, View};

/// Travel that turns a press into a drag, in stage pixels.
const SLOP: f32 = 6.0;
/// How long a finger rests on a card before it lifts it.
pub(super) const HOLD: Duration = Duration::from_millis(320);
/// Two presses this close on one card open it.
const DOUBLE: Duration = Duration::from_millis(380);
/// Id the mouse goes by among the fingers.
pub(super) const MOUSE: u64 = u64::MAX;

type Point = (f32, f32);

/// What the map does about it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Act {
    /// Show this view, past the edges as it may be.
    Look(View),
    /// Let go of the map: back inside its edges.
    Settle,
    Select(Option<Key>),
    Open(Key),
    /// A line's label was tapped.
    Line(Key),
    /// A card follows the pointer, its corner here.
    Carry(Key, Point),
    /// A card was dropped with its corner here.
    Drop(Key, Point),
    /// A line is being drawn up to this stage point.
    Draw(Key, Point),
    /// A line was let go at this stage point.
    Link(Key, Point),
    /// The gesture ended without doing anything.
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Press {
    /// Went down on something, or on nothing, and has not moved yet.
    Resting {
        hit: Option<Hit>,
        at: Point,
        view: View,
        since: Instant,
    },
    Pushing {
        at: Point,
        view: View,
    },
    Carrying {
        key: Key,
        /// From the corner of the card to the pointer, in map units.
        grip: Point,
    },
    Drawing {
        key: Key,
    },
    Pinching {
        middle: Point,
        spread: f32,
        view: View,
    },
    /// Fingers left over from a pinch; nothing until they lift.
    Spent,
}

/// The pointer, or the fingers, on a map.
#[derive(Debug, Default)]
pub(super) struct Hand {
    fingers: Vec<(u64, Point)>,
    press: Option<Press>,
    last_tap: Option<(Key, Instant)>,
}

fn distance(a: Point, b: Point) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

impl Hand {
    /// Whether anything is down on the map.
    #[must_use]
    pub(super) const fn busy(&self) -> bool {
        self.press.is_some()
    }

    /// Pointer `id` went down at `at`, over `hit`.
    pub(super) fn down(
        &mut self,
        id: u64,
        at: Point,
        hit: Option<Hit>,
        view: View,
        now: Instant,
    ) -> Option<Act> {
        self.fingers.retain(|(other, _)| *other != id);
        self.fingers.push((id, at));
        if self.fingers.len() == 1 {
            self.press = Some(Press::Resting {
                hit,
                at,
                view,
                since: now,
            });
            return None;
        }
        self.press = Some(self.pinch(view));
        Some(Act::Cancel)
    }

    fn pinch(&self, view: View) -> Press {
        match self.fingers.as_slice() {
            [(_, a), (_, b), ..] => Press::Pinching {
                middle: (f32::midpoint(a.0, b.0), f32::midpoint(a.1, b.1)),
                spread: distance(*a, *b).max(1.0),
                view,
            },
            _ => Press::Spent,
        }
    }

    /// Pointer `id` moved to `at`.
    pub(super) fn moved(
        &mut self,
        id: u64,
        at: Point,
        scene: &Scene,
        view: View,
        (content, frame): (&Bounds, &Frame),
        now: Instant,
    ) -> Option<Act> {
        self.fingers.iter_mut().find(|(other, _)| *other == id)?.1 = at;
        match self.press? {
            Press::Resting {
                hit,
                at: from,
                view: start,
                since,
            } => {
                if distance(from, at) < SLOP {
                    return None;
                }
                let held = id == MOUSE || now.duration_since(since) >= HOLD;
                self.press = Some(match hit {
                    Some(Hit::Handle(card)) => Press::Drawing {
                        key: scene.cards.get(card)?.key,
                    },
                    Some(Hit::Card { card, .. }) if held => {
                        let card = scene.cards.get(card)?;
                        let (x, y) = start.to_map(from);
                        Press::Carrying {
                            key: card.key,
                            grip: (x - card.corner.0, y - card.corner.1),
                        }
                    }
                    _ => Press::Pushing {
                        at: from,
                        view: start,
                    },
                });
                self.moved(id, at, scene, view, (content, frame), now)
            }
            Press::Pushing { at: from, view } => Some(Act::Look(View {
                tx: view.tx + at.0 - from.0,
                ty: view.ty + at.1 - from.1,
                scale: view.scale,
            })),
            Press::Carrying { key, grip } => {
                let (x, y) = view.to_map(at);
                Some(Act::Carry(key, (x - grip.0, y - grip.1)))
            }
            Press::Drawing { key } => Some(Act::Draw(key, at)),
            Press::Pinching {
                middle,
                spread,
                view: start,
            } => {
                let Press::Pinching {
                    middle: now_middle,
                    spread: now_spread,
                    ..
                } = self.pinch(start)
                else {
                    return None;
                };
                let zoomed = start.zoomed(middle, now_spread / spread, content, frame);
                // Zooming settles the view; the fingers still hold the
                // point they took.
                let (x, y) = start.to_map(middle);
                Some(Act::Look(View {
                    tx: x.mul_add(-zoomed.scale, now_middle.0),
                    ty: y.mul_add(-zoomed.scale, now_middle.1),
                    scale: zoomed.scale,
                }))
            }
            Press::Spent => None,
        }
    }

    /// The finger has rested for [`HOLD`]: lift the card under it, if
    /// there is one and it is still there.
    pub(super) fn hold(&mut self, scene: &Scene) -> Option<Act> {
        let Some(Press::Resting {
            hit: Some(Hit::Card { card, .. }),
            at,
            view,
            ..
        }) = self.press
        else {
            return None;
        };
        let card = scene.cards.get(card)?;
        let (x, y) = view.to_map(at);
        self.press = Some(Press::Carrying {
            key: card.key,
            grip: (x - card.corner.0, y - card.corner.1),
        });
        Some(Act::Carry(card.key, card.corner))
    }

    /// Pointer `id` lifted.
    pub(super) fn up(&mut self, id: u64, scene: &Scene, view: View, now: Instant) -> Option<Act> {
        let slot = self.fingers.iter().position(|(other, _)| *other == id)?;
        let (_, at) = self.fingers.remove(slot);
        let press = self.press?;
        if !self.fingers.is_empty() {
            self.press = Some(Press::Spent);
            return matches!(press, Press::Pinching { .. }).then_some(Act::Settle);
        }
        self.press = None;
        match press {
            Press::Resting { hit, .. } => Some(self.tap(hit, scene, now)),
            Press::Pushing { .. } | Press::Pinching { .. } | Press::Spent => Some(Act::Settle),
            Press::Carrying { key, grip } => {
                let (x, y) = view.to_map(at);
                Some(Act::Drop(key, (x - grip.0, y - grip.1)))
            }
            Press::Drawing { key } => Some(Act::Link(key, at)),
        }
    }

    fn tap(&mut self, hit: Option<Hit>, scene: &Scene, now: Instant) -> Act {
        let last = self.last_tap.take();
        match hit {
            Some(Hit::Card { card, .. } | Hit::Handle(card)) => {
                let Some(key) = scene.cards.get(card).map(|c| c.key) else {
                    return Act::Cancel;
                };
                if last.is_some_and(|(k, at)| k == key && now.duration_since(at) <= DOUBLE) {
                    return Act::Open(key);
                }
                self.last_tap = Some((key, now));
                Act::Select(Some(key))
            }
            Some(Hit::Line(line)) => scene
                .lines
                .get(line)
                .map_or(Act::Cancel, |l| Act::Line(l.key)),
            None => Act::Select(None),
        }
    }

    /// The system took the pointers away.
    pub(super) fn cancel(&mut self) -> Act {
        self.fingers.clear();
        self.press = None;
        Act::Cancel
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::{Act, HOLD, Hand, MOUSE};
    use crate::screens::map::scene::tests::card;
    use crate::screens::map::scene::{Hit, Scene};
    use crate::screens::map::view::{Bounds, Frame, View};

    const FRAME: Frame = Frame {
        width: 800.0,
        height: 600.0,
        left: 0.0,
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
    };
    const CONTENT: Bounds = Bounds::new(0.0, 0.0, 3000.0, 2000.0);
    const ON_CARD: Option<Hit> = Some(Hit::Card { card: 0, row: None });

    fn scene() -> Scene {
        Scene {
            cards: vec![card(1, (100.0, 100.0))],
            ..Scene::default()
        }
    }

    fn slide(hand: &mut Hand, id: u64, to: (f32, f32), now: Instant) -> Option<Act> {
        hand.moved(id, to, &scene(), View::default(), (&CONTENT, &FRAME), now)
    }

    #[test]
    fn a_mouse_moves_a_card_and_a_finger_pushes_the_map() {
        let now = Instant::now();
        let mut hand = Hand::default();
        hand.down(MOUSE, (110.0, 120.0), ON_CARD, View::default(), now);
        assert_eq!(
            slide(&mut hand, MOUSE, (160.0, 120.0), now),
            Some(Act::Carry([1; 16], (150.0, 100.0)))
        );
        assert_eq!(
            hand.up(MOUSE, &scene(), View::default(), now),
            Some(Act::Drop([1; 16], (150.0, 100.0)))
        );

        hand.down(1, (110.0, 120.0), ON_CARD, View::default(), now);
        assert!(matches!(
            slide(&mut hand, 1, (160.0, 120.0), now),
            Some(Act::Look(view)) if (view.tx - 50.0).abs() < 0.01
        ));
        assert_eq!(
            hand.up(1, &scene(), View::default(), now),
            Some(Act::Settle)
        );
    }

    #[test]
    fn a_finger_that_holds_lifts_the_card() {
        let now = Instant::now();
        let mut hand = Hand::default();
        hand.down(1, (110.0, 120.0), ON_CARD, View::default(), now);
        assert_eq!(
            hand.hold(&scene()),
            Some(Act::Carry([1; 16], (100.0, 100.0)))
        );
        assert!(matches!(
            slide(&mut hand, 1, (111.0, 140.0), now + HOLD),
            Some(Act::Carry(..))
        ));
    }

    #[test]
    fn one_tap_selects_and_two_open() {
        let now = Instant::now();
        let mut hand = Hand::default();
        let mut tap = |hit| {
            hand.down(1, (110.0, 120.0), hit, View::default(), now);
            hand.up(1, &scene(), View::default(), now)
        };
        assert_eq!(tap(ON_CARD), Some(Act::Select(Some([1; 16]))));
        assert_eq!(tap(ON_CARD), Some(Act::Open([1; 16])));
        assert_eq!(tap(None), Some(Act::Select(None)));
        assert_eq!(tap(ON_CARD), Some(Act::Select(Some([1; 16]))));
    }

    #[test]
    fn the_handle_draws_a_line() {
        let now = Instant::now();
        let mut hand = Hand::default();
        hand.down(
            1,
            (210.0, 100.0),
            Some(Hit::Handle(0)),
            View::default(),
            now,
        );
        assert_eq!(
            slide(&mut hand, 1, (300.0, 200.0), now),
            Some(Act::Draw([1; 16], (300.0, 200.0)))
        );
        assert_eq!(
            hand.up(1, &scene(), View::default(), now),
            Some(Act::Link([1; 16], (300.0, 200.0)))
        );
    }

    #[test]
    fn two_fingers_zoom_and_never_move_a_card() {
        let now = Instant::now();
        let mut hand = Hand::default();
        hand.down(1, (300.0, 300.0), ON_CARD, View::default(), now);
        assert_eq!(
            hand.down(2, (400.0, 300.0), None, View::default(), now),
            Some(Act::Cancel)
        );
        let Some(Act::Look(view)) = slide(&mut hand, 2, (450.0, 300.0), now) else {
            panic!("a pinch zooms");
        };
        assert!((view.scale - 1.5).abs() < 0.01);
        assert_eq!(
            hand.up(1, &scene(), View::default(), now),
            Some(Act::Settle)
        );
        assert_eq!(slide(&mut hand, 2, (700.0, 500.0), now), None);
        assert_eq!(
            hand.up(2, &scene(), View::default(), now),
            Some(Act::Settle)
        );
        assert!(!hand.busy());
    }
}
