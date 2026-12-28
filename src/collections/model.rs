//! What a collection holds: topics, pieces of other documents and
//! relations with other collections.
//!
//! Each of them is a record of the collection's document, merged by key
//! with every device and person: two people adding pieces at once both
//! keep theirs. A record this version cannot read is left where it is.

use notin_plugin::bookmark::SourceRef;
use wincode::{SchemaRead, SchemaWrite};

use crate::library::ItemId;

/// Longest text a piece keeps of its source, in characters.
pub const MAX_SAVED_CHARS: usize = 4_000;
/// Largest record read back; anything beyond is damage.
const MAX_RECORD: usize = 1 << 20;

macro_rules! record_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, SchemaWrite, SchemaRead)]
        pub struct $name(pub [u8; 16]);

        impl $name {
            /// An id nothing else has.
            #[must_use]
            pub fn fresh() -> Self {
                Self(*uuid::Uuid::new_v4().as_bytes())
            }

            fn key(self, prefix: char) -> String {
                format!("{prefix}/{}", uuid::Uuid::from_bytes(self.0).as_simple())
            }
        }
    };
}

record_id!(
    /// A topic of a collection.
    TopicId
);
record_id!(
    /// A piece of a collection.
    PieceId
);
record_id!(
    /// A relation, kept by the collection it starts at.
    RelationId
);

/// A named group of pieces inside a collection.
#[derive(Clone, PartialEq, Eq, Debug, SchemaWrite, SchemaRead)]
pub struct Topic {
    pub id: TopicId,
    pub name: String,
    pub created_at: u64,
}

/// What a piece held when it was saved, shown when its source is gone.
#[derive(Clone, PartialEq, Eq, Debug, Default, SchemaWrite, SchemaRead)]
pub struct Saved {
    /// Markdown.
    pub text: String,
    /// Where it was, as its document named it ("Çengel p. 71").
    pub source: String,
}

impl Saved {
    #[must_use]
    pub fn new(text: &str, source: impl Into<String>) -> Self {
        Self {
            text: text.trim().chars().take(MAX_SAVED_CHARS).collect(),
            source: source.into(),
        }
    }
}

/// A place of some document kept in a collection.
#[derive(Clone, PartialEq, Eq, Debug, SchemaWrite, SchemaRead)]
pub struct Piece {
    pub id: PieceId,
    pub source: SourceRef,
    /// The topic it is under; one that is gone counts as none.
    pub topic: Option<TopicId>,
    pub saved: Saved,
    /// Colour of the highlight it was saved from.
    pub color: Option<[u8; 3]>,
    /// Why it was kept, in the user's words.
    pub note: String,
    pub added_at: u64,
}

/// What a relation says from its start to its end.
#[derive(Clone, PartialEq, Eq, Debug, Default, SchemaWrite, SchemaRead)]
pub enum Phrase {
    /// They are related, nothing more.
    #[default]
    Plain,
    UsedIn,
    BasisOf,
    PartOf,
    Custom(String),
}

/// One end of a relation: a collection or one of its topics.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, SchemaWrite, SchemaRead)]
pub struct End {
    pub collection: [u8; 16],
    pub topic: Option<TopicId>,
}

impl End {
    #[must_use]
    pub const fn whole(collection: ItemId) -> Self {
        Self {
            collection: collection.0,
            topic: None,
        }
    }

    #[must_use]
    pub const fn item(self) -> ItemId {
        ItemId(self.collection)
    }
}

/// A line the user drew between two collections or topics.
#[derive(Clone, PartialEq, Eq, Debug, SchemaWrite, SchemaRead)]
pub struct Relation {
    pub id: RelationId,
    pub from: End,
    pub to: End,
    pub phrase: Phrase,
    /// Drawn with an arrow at its end.
    pub arrow: bool,
    pub created_at: u64,
}

impl Relation {
    /// Say `phrase`. One that only reads one way gets its arrow.
    pub fn say(&mut self, phrase: Phrase) {
        if self.phrase == Phrase::Plain {
            self.arrow = phrase != Phrase::Plain;
        } else if phrase == Phrase::Plain {
            self.arrow = false;
        }
        self.phrase = phrase;
    }
}

/// Everything a collection holds. Also what is stored beside the document
/// for search, export and devices that have no records of it yet.
#[derive(Clone, PartialEq, Eq, Debug, Default, SchemaWrite, SchemaRead)]
pub struct Collection {
    pub topics: Vec<Topic>,
    pub pieces: Vec<Piece>,
    pub relations: Vec<Relation>,
    /// Collections the user said this one has nothing to do with.
    pub dismissed: Vec<[u8; 16]>,
}

const TOPIC: char = 't';
const PIECE: char = 'p';
const RELATION: char = 'r';
const DISMISSED: char = 'd';

impl Collection {
    /// Read the records of a collection's document.
    #[must_use]
    #[sismo::function("collections::from_records")]
    pub fn from_records(records: &[(String, Vec<u8>)]) -> Self {
        let mut out = Self::default();
        for (key, bytes) in records {
            let kind = key.split_once('/').map(|(kind, _)| kind);
            let read = match kind {
                Some("t") => read(bytes).map(|topic| out.topics.push(topic)),
                Some("p") => read(bytes).map(|piece| out.pieces.push(piece)),
                Some("r") => read(bytes).map(|relation| out.relations.push(relation)),
                Some("d") => read(bytes).map(|other| out.dismissed.push(other)),
                _ => None,
            };
            if read.is_none() {
                tracing::debug!("collection record {key}: not understood, left as it is");
            }
        }
        out.sort();
        out
    }

    /// One record per topic, piece, relation and dismissal.
    #[must_use]
    pub fn to_records(&self) -> Vec<(String, Vec<u8>)> {
        let topics = self.topics.iter().map(|t| (t.id.key(TOPIC), write(t)));
        let pieces = self.pieces.iter().map(|p| (p.id.key(PIECE), write(p)));
        let relations = self
            .relations
            .iter()
            .map(|r| (r.id.key(RELATION), write(r)));
        let dismissed = self
            .dismissed
            .iter()
            .map(|d| (TopicId(*d).key(DISMISSED), write(d)));
        topics
            .chain(pieces)
            .chain(relations)
            .chain(dismissed)
            .filter_map(|(key, bytes)| Some((key, bytes?)))
            .collect()
    }

    /// Topics in the order they were made, pieces newest first: the same
    /// everywhere, whatever order the records arrived in.
    fn sort(&mut self) {
        self.topics.sort_by_key(|t| (t.created_at, t.id));
        self.pieces
            .sort_by_key(|p| (std::cmp::Reverse(p.added_at), p.id));
        self.relations.sort_by_key(|r| (r.created_at, r.id));
        self.dismissed.sort_unstable();
        self.dismissed.dedup();
    }

    #[must_use]
    pub fn topic(&self, id: TopicId) -> Option<&Topic> {
        self.topics.iter().find(|t| t.id == id)
    }

    /// The topic `piece` is under, unless it is gone.
    #[must_use]
    pub fn topic_of(&self, piece: &Piece) -> Option<TopicId> {
        piece.topic.filter(|id| self.topic(*id).is_some())
    }

    #[must_use]
    pub fn piece(&self, id: PieceId) -> Option<&Piece> {
        self.pieces.iter().find(|p| p.id == id)
    }

    /// Pieces under `topic`; `None` for the ones under no topic.
    pub fn pieces_in(&self, topic: Option<TopicId>) -> impl Iterator<Item = &Piece> + '_ {
        self.pieces
            .iter()
            .filter(move |piece| self.topic_of(piece) == topic)
    }

    /// Whether `source` is kept under `topic` (`None`: under no topic).
    #[must_use]
    pub fn holds(&self, source: &SourceRef, topic: Option<TopicId>) -> bool {
        self.pieces_in(topic).any(|p| same_place(&p.source, source))
    }

    /// Whether `source` is kept anywhere in the collection.
    #[must_use]
    pub fn mentions(&self, source: &SourceRef) -> bool {
        self.pieces.iter().any(|p| same_place(&p.source, source))
    }

    /// Keep `piece`, unless its place is already under the same topic.
    pub fn add(&mut self, piece: Piece) -> bool {
        if self.holds(&piece.source, piece.topic) {
            return false;
        }
        self.pieces.push(piece);
        self.sort();
        true
    }

    /// Keep `piece` and say which one has its place: one that was there
    /// stays, and one under no topic goes under the topic of `piece`.
    pub fn keep(&mut self, piece: Piece) -> PieceId {
        let mut there = self
            .pieces
            .iter()
            .filter(|held| same_place(&held.source, &piece.source));
        let found = there
            .clone()
            .find(|held| self.topic_of(held) == piece.topic)
            .or_else(|| there.find(|held| self.topic_of(held).is_none()))
            .map(|held| held.id);
        let id = found.unwrap_or(piece.id);
        if let Some(held) = found.and_then(|id| self.piece_mut(id)) {
            held.topic = piece.topic;
        } else {
            self.add(piece);
        }
        id
    }

    /// Let go of `source` under `topic`.
    pub fn drop_place(&mut self, source: &SourceRef, topic: Option<TopicId>) {
        let gone: Vec<PieceId> = self
            .pieces_in(topic)
            .filter(|p| same_place(&p.source, source))
            .map(|p| p.id)
            .collect();
        self.pieces.retain(|p| !gone.contains(&p.id));
    }

    pub fn piece_mut(&mut self, id: PieceId) -> Option<&mut Piece> {
        self.pieces.iter_mut().find(|p| p.id == id)
    }

    /// Topic called `name`, made when there is none.
    pub fn topic_named(&mut self, name: &str, now: u64) -> TopicId {
        let folded = notin_plugin::fold(name.trim());
        if let Some(found) = self
            .topics
            .iter()
            .find(|t| notin_plugin::fold(&t.name) == folded)
        {
            return found.id;
        }
        let id = TopicId::fresh();
        self.topics.push(Topic {
            id,
            name: name.trim().to_owned(),
            created_at: now,
        });
        self.sort();
        id
    }

    /// Take a topic away; its pieces and relations stay, under no topic.
    pub fn remove_topic(&mut self, id: TopicId) {
        self.topics.retain(|t| t.id != id);
        for piece in &mut self.pieces {
            if piece.topic == Some(id) {
                piece.topic = None;
            }
        }
        // What was said about the topic is now said about the collection.
        for relation in &mut self.relations {
            for end in [&mut relation.from, &mut relation.to] {
                if end.topic == Some(id) {
                    end.topic = None;
                }
            }
        }
    }
}

/// Whether both point at the same place, whatever text was selected when
/// each was taken.
#[must_use]
pub fn same_place(a: &SourceRef, b: &SourceRef) -> bool {
    // A point has two links: one names its canvas and the other does not.
    if let (Some(a), Some(b)) = (
        crate::references::place_of(a),
        crate::references::place_of(b),
    ) {
        return a == b;
    }
    match (a, b) {
        (
            SourceRef::Plugin {
                plugin_id,
                item,
                anchor,
                ..
            },
            SourceRef::Plugin {
                plugin_id: other_plugin,
                item: other_item,
                anchor: other_anchor,
                ..
            },
        ) => plugin_id == other_plugin && item == other_item && anchor == other_anchor,
        _ => a == b,
    }
}

fn read<T>(bytes: &[u8]) -> Option<T>
where
    T: notin_plugin::Payload,
{
    notin_plugin::decode_bounded(bytes, MAX_RECORD).ok()
}

fn write<T: notin_plugin::Payload>(value: &T) -> Option<Vec<u8>> {
    notin_plugin::encode(value)
        .inspect_err(|err| tracing::error!("collection record: {err}"))
        .ok()
}

/// Where a reference into a collection points.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, SchemaWrite, SchemaRead)]
pub enum CollectionAnchor {
    #[default]
    Whole,
    Topic(TopicId),
    Piece(PieceId),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(anchor: u8) -> SourceRef {
        SourceRef::Plugin {
            plugin_id: "io.notein.pdf".into(),
            item: [1; 16],
            anchor: vec![anchor],
            selection: None,
        }
    }

    fn piece(anchor: u8, topic: Option<TopicId>, added_at: u64) -> Piece {
        Piece {
            id: PieceId::fresh(),
            source: place(anchor),
            topic,
            saved: Saved::new("texto", "Libro p. 1"),
            color: Some([1, 2, 3]),
            note: String::new(),
            added_at,
        }
    }

    fn filled() -> Collection {
        let mut out = Collection::default();
        let topic = out.topic_named("Primera ley", 1);
        assert!(out.add(piece(1, Some(topic), 10)));
        assert!(out.add(piece(2, None, 20)));
        out.relations.push(Relation {
            id: RelationId::fresh(),
            from: End::whole(ItemId([5; 16])),
            to: End {
                collection: [6; 16],
                topic: Some(topic),
            },
            phrase: Phrase::Custom("la usa".into()),
            arrow: true,
            created_at: 3,
        });
        out.dismissed.push([7; 16]);
        out
    }

    #[test]
    fn records_read_back_as_the_same_collection_in_any_order() {
        let collection = filled();
        let mut records = collection.to_records();
        assert_eq!(Collection::from_records(&records), collection);
        records.reverse();
        assert_eq!(Collection::from_records(&records), collection);
    }

    #[test]
    fn records_nobody_understands_do_not_hide_the_rest() {
        let collection = filled();
        let mut records = collection.to_records();
        records.push(("z/future".into(), vec![1, 2, 3]));
        records.push(("p/damaged".into(), vec![255; 40]));
        records.push(("plain".into(), Vec::new()));
        assert_eq!(Collection::from_records(&records), collection);
    }

    #[test]
    fn a_place_is_kept_once_per_topic() {
        let mut collection = filled();
        let topic = collection.topics[0].id;
        assert!(!collection.add(piece(1, Some(topic), 30)));
        assert!(collection.add(piece(1, None, 30)));
        collection.drop_place(&place(1), Some(topic));
        assert!(collection.mentions(&place(1)));
        assert!(!collection.holds(&place(1), Some(topic)));
    }

    #[test]
    fn a_topic_that_goes_leaves_its_pieces() {
        let mut collection = filled();
        let topic = collection.topic_named(" primera LEY ", 9);
        assert_eq!(collection.topics.len(), 1);
        collection.remove_topic(topic);
        assert_eq!(collection.pieces_in(None).count(), 2);
    }
}
