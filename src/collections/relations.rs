//! Lines between collections: which there are, and drawing, changing and
//! erasing them.
//!
//! A line is a record of one of the two collections it joins (its
//! keeper): the one it starts at, or the other when that one can only be
//! looked at.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::{Collection, End, Phrase, Relation, RelationId, edit, get};
use crate::library::ItemId;
use crate::sync::can_edit;

/// Live collections with what they hold.
pub type Collections = [(ItemId, Arc<Collection>)];

/// A line with the collection that keeps it. Its ends are places that
/// exist: a topic that is gone counts as its whole collection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub keeper: ItemId,
    pub relation: Relation,
}

/// A line seen from one of its collections.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tie {
    pub line: Line,
    /// The end in the collection it is seen from.
    pub here: End,
    pub there: End,
    /// Seen from where it starts.
    pub outgoing: bool,
}

/// `end`, or its whole collection when its topic is gone.
#[must_use]
pub fn settled(end: End) -> End {
    if end.topic.is_none() {
        return end;
    }
    settled_in(end, Some(&get(end.item())))
}

/// The same, when its collection is at hand.
fn settled_in(end: End, held: Option<&Collection>) -> End {
    let there = end
        .topic
        .is_some_and(|topic| held.is_some_and(|held| held.topic(topic).is_some()));
    if there { end } else { End::whole(end.item()) }
}

/// The two ends of `relation`, whichever way it goes.
fn pair(relation: &Relation) -> (End, End) {
    joined(relation.from, relation.to)
}

/// Two ends in an order that does not depend on which comes first.
fn joined(a: End, b: End) -> (End, End) {
    let order = |end: &End| (end.collection, end.topic.map(|t| t.0));
    if order(&a) <= order(&b) {
        (a, b)
    } else {
        (b, a)
    }
}

/// Every line between two of `all`, one per pair of places.
#[must_use]
#[sismo::function("collections::lines")]
pub fn lines(all: &Collections) -> Vec<Line> {
    let live: HashMap<ItemId, &Collection> =
        all.iter().map(|(id, held)| (*id, held.as_ref())).collect();
    let settled = |end: End| settled_in(end, live.get(&end.item()).copied());
    let mut seen = HashSet::new();
    all.iter()
        .flat_map(|(keeper, held)| {
            held.relations.iter().map(|relation| Line {
                keeper: *keeper,
                relation: relation.clone(),
            })
        })
        .filter(|line| {
            let ends = [line.relation.from.item(), line.relation.to.item()];
            // A duplicate carries the lines of the collection it was
            // copied from.
            ends.contains(&line.keeper)
                && ends[0] != ends[1]
                && ends.iter().all(|end| live.contains_key(end))
        })
        .map(|line| Line {
            relation: Relation {
                from: settled(line.relation.from),
                to: settled(line.relation.to),
                ..line.relation
            },
            ..line
        })
        .filter(|line| seen.insert(pair(&line.relation)))
        .collect()
}

/// The lines of `item`.
#[must_use]
pub fn of(item: ItemId, all: &Collections) -> Vec<Tie> {
    lines(all)
        .into_iter()
        .filter_map(|line| {
            let (from, to) = (line.relation.from, line.relation.to);
            let outgoing = from.item() == item;
            (outgoing || to.item() == item).then_some(Tie {
                here: if outgoing { from } else { to },
                there: if outgoing { to } else { from },
                outgoing,
                line,
            })
        })
        .collect()
}

/// The line between `a` and `b`, two places that exist, among `lines`,
/// whichever way it goes.
#[must_use]
pub fn between(lines: &[Line], a: End, b: End) -> Option<&Line> {
    let wanted = joined(a, b);
    lines.iter().find(|line| pair(&line.relation) == wanted)
}

/// Whether a line between `a` and `b` can be drawn from here.
#[must_use]
pub fn can_relate(a: ItemId, b: ItemId) -> bool {
    a != b && (can_edit(a) || can_edit(b))
}

/// Draw a line from `from` to `to`. `None` when they already have one or
/// both can only be looked at.
#[sismo::function("collections::relate")]
pub fn relate(from: End, to: End, phrase: Phrase, arrow: bool) -> Option<Line> {
    if !can_relate(from.item(), to.item()) {
        return None;
    }
    // A topic may have gone while the line was being drawn.
    let (from, to) = (settled(from), settled(to));
    let relation = Relation {
        id: RelationId::fresh(),
        from,
        to,
        phrase,
        arrow,
        created_at: crate::format::now(),
    };
    let wanted = pair(&relation);
    let related = [from, to].iter().any(|end| {
        get(end.item())
            .relations
            .iter()
            .any(|held| joined(settled(held.from), settled(held.to)) == wanted)
    });
    if related {
        return None;
    }
    let keeper = if can_edit(from.item()) {
        from.item()
    } else {
        to.item()
    };
    let line = Line { keeper, relation };
    edit(keeper, |held| held.relations.push(line.relation.clone())).then_some(line)
}

/// Change the line `id` kept by `keeper`.
#[sismo::function("collections::change_line")]
pub fn change(keeper: ItemId, id: RelationId, change: impl FnOnce(&mut Relation)) -> bool {
    edit(keeper, |held| {
        if let Some(relation) = held.relations.iter_mut().find(|r| r.id == id) {
            change(relation);
        }
    })
}

/// Erase the line `id` kept by `keeper`.
#[sismo::function("collections::erase_line")]
pub fn erase(keeper: ItemId, id: RelationId) -> bool {
    edit(keeper, |held| held.relations.retain(|r| r.id != id))
}

/// Put back a line that was erased.
#[expect(
    clippy::must_use_candidate,
    reason = "undoing is done whether or not the line is back"
)]
pub fn restore(line: &Line) -> bool {
    edit(line.keeper, |held| {
        if held.relations.iter().all(|r| r.id != line.relation.id) {
            held.relations.push(line.relation.clone());
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(items: &[ItemId]) -> Vec<(ItemId, Arc<Collection>)> {
        items.iter().map(|id| (*id, get(*id))).collect()
    }

    #[test]
    fn a_pair_has_one_line_whichever_way_it_is_drawn() {
        let (a, b) = (ItemId::new_v4(), ItemId::new_v4());
        let line = relate(End::whole(a), End::whole(b), Phrase::UsedIn, true).unwrap();
        assert_eq!(line.keeper, a);
        assert_eq!(
            relate(End::whole(b), End::whole(a), Phrase::Plain, false),
            None
        );
        assert_eq!(
            relate(End::whole(a), End::whole(a), Phrase::Plain, false),
            None
        );
        let all = all(&[a, b]);
        assert_eq!(lines(&all).len(), 1);
        assert!(of(a, &all)[0].outgoing);
        let seen = &of(b, &all)[0];
        assert!(!seen.outgoing);
        assert_eq!(seen.there, End::whole(a));
        let found = between(&lines(&all), End::whole(b), End::whole(a)).cloned();
        assert_eq!(found, Some(line));
    }

    #[test]
    fn a_line_of_a_topic_that_is_gone_stays_with_its_collection() {
        let (a, b) = (ItemId::new_v4(), ItemId::new_v4());
        let mut topic = None;
        edit(b, |held| topic = Some(held.topic_named("Entropía", 1)));
        let end = End {
            topic,
            ..End::whole(b)
        };
        relate(End::whole(a), end, Phrase::Plain, false).unwrap();
        assert_eq!(lines(&all(&[a, b]))[0].relation.to, end);
        edit(b, |held| held.remove_topic(topic.unwrap()));
        assert_eq!(lines(&all(&[a, b]))[0].relation.to, End::whole(b));
    }

    #[test]
    fn lines_go_with_the_collections_they_join() {
        let (a, b, copy) = (ItemId::new_v4(), ItemId::new_v4(), ItemId::new_v4());
        let line = relate(End::whole(a), End::whole(b), Phrase::Plain, false).unwrap();
        assert_eq!(lines(&all(&[a])), [], "the other one is in the trash");
        edit(copy, |held| held.relations.clone_from(&get(a).relations));
        assert_eq!(lines(&all(&[a, b, copy])).len(), 1);

        assert!(change(line.keeper, line.relation.id, |r| r.arrow = true));
        assert!(lines(&all(&[a, b]))[0].relation.arrow);
        assert!(erase(line.keeper, line.relation.id));
        assert_eq!(lines(&all(&[a, b])), []);
        assert!(restore(&line));
        assert_eq!(lines(&all(&[a, b])).len(), 1);
    }
}
