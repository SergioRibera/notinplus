//! Collections: pieces of any document kept together by topic, and how
//! collections relate to each other.
//!
//! A collection is a document whose content is records ([`model`]). What
//! every collection holds is kept in memory here, refreshed on each
//! change made on this device ([`edit`]) or elsewhere ([`arrived`]).

pub mod live;
pub mod model;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, PoisonError, RwLock};

use notin_plugin::Payload;
use notin_plugin::bookmark::SourceRef;
use notin_plugin::face::RawStore;
use notin_plugin::services::Records;

pub use model::{
    Collection, CollectionAnchor, End, Phrase, Piece, PieceId, Relation, RelationId, Saved, Topic,
    TopicId,
};

use crate::doc::Doc;
use crate::library::{ItemId, LibraryData, bodies};
use crate::plugins::body::SharedBody;
use crate::plugins::content::SnapshotStore;
use crate::pulse::Pulse;
use crate::sync::open_docs;

/// Kind id stored with every collection.
pub const KIND: &str = "io.notein.collection";

type Index = HashMap<ItemId, Arc<Collection>>;

static INDEX: LazyLock<RwLock<Index>> = LazyLock::new(RwLock::default);
static CHANGES: Pulse = Pulse::new();

/// Beats when any collection changes.
#[must_use]
pub fn changes() -> &'static Pulse {
    &CHANGES
}

/// What `item` holds; empty until it is read or when it holds nothing.
#[must_use]
pub fn get(item: ItemId) -> Arc<Collection> {
    INDEX
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&item)
        .cloned()
        .unwrap_or_default()
}

/// The live collections of the library with what they hold, by name.
#[must_use]
#[sismo::function("collections::all")]
pub fn all(data: &LibraryData) -> Vec<(ItemId, Arc<Collection>)> {
    let mut items: Vec<_> = data.live_items().filter(|i| i.kind.is(KIND)).collect();
    items.sort_by_cached_key(|i| (i.name.to_lowercase(), i.id));
    items.into_iter().map(|i| (i.id, get(i.id))).collect()
}

/// When `item` last changed, pieces included.
#[must_use]
pub fn touched_at(data: &LibraryData, item: ItemId) -> u64 {
    let own = data.item(item).map_or(0, |i| i.updated_at);
    get(item)
        .pieces
        .first()
        .map_or(own, |p| own.max(p.added_at))
}

/// Keep `now` as what `item` holds; `true` when that is news.
fn remember(item: ItemId, now: Collection) -> bool {
    let mut index = INDEX.write().unwrap_or_else(PoisonError::into_inner);
    if index.get(&item).is_some_and(|held| **held == now) {
        return false;
    }
    index.insert(item, Arc::new(now));
    drop(index);
    CHANGES.beat();
    true
}

/// `item` left the library.
pub fn forget(item: ItemId) {
    let gone = INDEX
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&item);
    if gone.is_some() {
        CHANGES.beat();
    }
}

/// Read `item` again from its document, or from `stored` (the copy kept
/// beside it) when the document holds nothing yet.
#[sismo::function("collections::refresh")]
pub fn refresh(item: ItemId, stored: &Collection) {
    let records = open_docs::get(item).map_or_else(
        || {
            bodies::read_doc_bytes(item)
                .and_then(|bytes| Doc::from_snapshot(&bytes).ok())
                .map(|doc| doc.records())
                .unwrap_or_default()
        },
        |doc| open_docs::lock(&doc).records(),
    );
    remember(
        item,
        if records.is_empty() {
            stored.clone()
        } else {
            Collection::from_records(&records)
        },
    );
}

/// Changes to `item` made elsewhere were merged into `doc`: show them and
/// bring the copy kept beside it up to date.
#[sismo::function("collections::arrived")]
pub fn arrived(item: ItemId, doc: &Doc) {
    let now = Collection::from_records(&doc.records());
    let bytes = now.to_bytes();
    crate::plugins::content::record_references(item, KIND, &bytes);
    if crate::plugins::content::read(item, KIND).as_deref() != Some(&*bytes) {
        crate::plugins::content::write(item, KIND, &bytes);
    }
    remember(item, now);
}

/// Change what `item` holds. Only what `change` touched is written, so
/// what others do at the same time stays. `false` when nothing changed or
/// this person may only look.
#[sismo::function("collections::edit")]
pub fn edit(item: ItemId, change: impl FnOnce(&mut Collection)) -> bool {
    if !crate::sync::can_edit(item) {
        return false;
    }
    let body = SharedBody::open(item);
    let records: &dyn Records = &*body;
    let held: BTreeMap<String, Vec<u8>> = records.entries().into_iter().collect();
    let mut now = if held.is_empty() {
        // Only its copy is here (an import, a duplicate): start from it.
        crate::plugins::content::read(item, KIND)
            .and_then(|bytes| Collection::from_bytes(&bytes).ok())
            .unwrap_or_default()
    } else {
        Collection::from_records(&held.clone().into_iter().collect::<Vec<_>>())
    };
    let before = now.to_records();
    change(&mut now);
    let after: BTreeMap<String, Vec<u8>> = now.to_records().into_iter().collect();
    let mut changed = false;
    for (key, _) in before {
        if !after.contains_key(&key) {
            changed = true;
            records.remove(&key);
        }
    }
    for (key, bytes) in &after {
        if held.get(key) != Some(bytes) {
            changed = true;
            records.set(key, bytes);
        }
    }
    drop(body);
    if changed {
        SnapshotStore::new(item, KIND).save(now.to_bytes());
        remember(item, now);
    }
    changed
}

/// A reference to `item` or to a place in it.
#[must_use]
pub fn reference(item: ItemId, anchor: CollectionAnchor) -> SourceRef {
    SourceRef::Plugin {
        plugin_id: KIND.to_owned(),
        item: item.0,
        anchor: match anchor {
            CollectionAnchor::Whole => Vec::new(),
            CollectionAnchor::Topic(_) | CollectionAnchor::Piece(_) => anchor.to_bytes(),
        },
        selection: None,
    }
}

/// Every relation between live collections with the collection that keeps
/// it, each pair once.
#[must_use]
#[sismo::function("collections::relations")]
pub fn relations(all: &[(ItemId, Arc<Collection>)]) -> Vec<(ItemId, Relation)> {
    let live = |end: End| all.iter().any(|(id, _)| *id == end.item());
    all.iter()
        .flat_map(|(id, held)| held.relations.iter().map(|r| (*id, r.clone())))
        // A duplicate carries the relations of the collection it came from.
        .filter(|(id, r)| [r.from, r.to].iter().any(|end| end.item() == *id))
        .filter(|(_, r)| live(r.from) && live(r.to))
        .collect()
}

/// Draw a line from `from` to `to`, unless they are already related.
#[sismo::function("collections::relate")]
pub fn relate(from: End, to: End, phrase: Phrase, arrow: bool) -> Option<RelationId> {
    let same = |r: &Relation| (r.from, r.to) == (from, to) || (r.from, r.to) == (to, from);
    if from == to
        || [from, to]
            .iter()
            .any(|end| get(end.item()).relations.iter().any(same))
    {
        return None;
    }
    let id = RelationId::fresh();
    edit(from.item(), |held| {
        held.relations.push(Relation {
            id,
            from,
            to,
            phrase,
            arrow,
            created_at: crate::format::now(),
        });
    })
    .then_some(id)
}

/// Change the relation `id` kept by `keeper`; `None` takes it away.
#[expect(
    clippy::must_use_candidate,
    reason = "whether anything changed is rarely of interest"
)]
pub fn set_relation(keeper: ItemId, id: RelationId, to: Option<(Phrase, bool)>) -> bool {
    edit(keeper, |held| match to {
        None => held.relations.retain(|r| r.id != id),
        Some((phrase, arrow)) => {
            if let Some(relation) = held.relations.iter_mut().find(|r| r.id == id) {
                relation.phrase = phrase;
                relation.arrow = arrow;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(anchor: u8) -> Piece {
        Piece {
            id: PieceId::fresh(),
            source: SourceRef::Plugin {
                plugin_id: "io.notein.pdf".into(),
                item: [1; 16],
                anchor: vec![anchor],
                selection: None,
            },
            topic: None,
            saved: Saved::new("texto", "Libro p. 1"),
            color: None,
            note: String::new(),
            added_at: u64::from(anchor),
        }
    }

    #[test]
    fn edits_reach_the_document_and_read_back() {
        let item = ItemId::new_v4();
        assert!(edit(item, |held| {
            held.add(piece(1));
        }));
        assert!(!edit(item, |_| {}));
        forget(item);
        assert_eq!(get(item).pieces, []);
        refresh(item, &Collection::default());
        assert_eq!(get(item).pieces.len(), 1);
    }

    #[test]
    fn an_edit_leaves_records_it_does_not_understand() {
        let item = ItemId::new_v4();
        {
            let body = SharedBody::open(item);
            let records: &dyn Records = &*body;
            records.set("z/future", &[1, 2, 3]);
        }
        edit(item, |held| {
            held.add(piece(1));
        });
        edit(item, |held| held.pieces.clear());
        let body = SharedBody::open(item);
        let records: &dyn Records = &*body;
        assert_eq!(records.entries(), [("z/future".to_owned(), vec![1, 2, 3])]);
    }

    #[test]
    fn two_devices_adding_at_once_keep_both_pieces() {
        let item = ItemId::new_v4();
        edit(item, |held| {
            held.add(piece(1));
        });
        let bytes = bodies::read_doc_bytes(item).unwrap();
        let mut other = Doc::from_snapshot(&bytes).unwrap();
        let theirs = Collection {
            pieces: vec![piece(2)],
            ..Collection::default()
        };
        for (key, bytes) in theirs.to_records() {
            other.set_record(&key, &bytes);
        }
        edit(item, |held| {
            held.add(piece(3));
        });
        let mut mine = Doc::from_snapshot(&bodies::read_doc_bytes(item).unwrap()).unwrap();
        mine.import_updates(&other.snapshot_bytes().unwrap())
            .unwrap();
        arrived(item, &mine);
        assert_eq!(get(item).pieces.len(), 3);
        let copy = crate::plugins::content::read(item, KIND).unwrap();
        assert_eq!(Collection::from_bytes(&copy).unwrap(), *get(item));
    }

    #[test]
    fn a_pair_is_related_once_whichever_side_starts() {
        let (a, b) = (ItemId::new_v4(), ItemId::new_v4());
        let id = relate(End::whole(a), End::whole(b), Phrase::UsedIn, true).unwrap();
        assert!(relate(End::whole(b), End::whole(a), Phrase::Plain, false).is_none());
        assert!(relate(End::whole(a), End::whole(a), Phrase::Plain, false).is_none());
        assert!(set_relation(a, id, None));
        assert!(relate(End::whole(b), End::whole(a), Phrase::Plain, false).is_some());
    }
}
