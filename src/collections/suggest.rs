//! Lines the app proposes between collections, and why: pieces both
//! keep, documents of one that cite the other's, and uncommon words they
//! share. Everything is worked out on this device.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use super::model::same_place;
use super::relations::{self, Collections};
use super::{Collection, edit, live};
use crate::library::{ItemId, LibraryData, refs};
use crate::sync::can_edit;

/// Shared words needed when nothing else ties two collections.
const ENOUGH_WORDS: usize = 3;
/// Shared words worth naming.
const WORDS_SHOWN: usize = 4;
/// Shortest word that says something about a subject.
const WORD: usize = 5;
/// Characters of a piece that are read.
const READ: usize = 2_000;

/// Words of five letters or more that say nothing about a subject,
/// without accents.
const COMMON: &[&str] = &[
    // Spanish
    "ademas",
    "ahora",
    "algun",
    "alguna",
    "algunas",
    "alguno",
    "algunos",
    "antes",
    "aquel",
    "aquella",
    "aquellas",
    "aquello",
    "aquellos",
    "asimismo",
    "aunque",
    "cada",
    "capitulo",
    "cierto",
    "contra",
    "cosas",
    "cual",
    "cuales",
    "cualquier",
    "cuando",
    "cuanto",
    "debajo",
    "decir",
    "dentro",
    "desde",
    "despues",
    "donde",
    "durante",
    "ejemplo",
    "ellas",
    "ellos",
    "encima",
    "entonces",
    "entre",
    "estaba",
    "estan",
    "estar",
    "estas",
    "estos",
    "forma",
    "fueron",
    "general",
    "habia",
    "hacen",
    "hacer",
    "hacia",
    "hasta",
    "igual",
    "luego",
    "manera",
    "mayor",
    "medio",
    "mejor",
    "menor",
    "menos",
    "mientras",
    "misma",
    "mismas",
    "mismo",
    "mismos",
    "mucha",
    "muchas",
    "mucho",
    "muchos",
    "nada",
    "nosotros",
    "nuestra",
    "nuestro",
    "nuestros",
    "nunca",
    "otras",
    "otros",
    "pagina",
    "parte",
    "partes",
    "pero",
    "poder",
    "porque",
    "primer",
    "primera",
    "primero",
    "puede",
    "pueden",
    "puesto",
    "quien",
    "quienes",
    "segun",
    "segunda",
    "segundo",
    "seran",
    "siempre",
    "siendo",
    "siguiente",
    "sobre",
    "solamente",
    "tambien",
    "tanto",
    "tener",
    "tenia",
    "tiene",
    "tienen",
    "todas",
    "todavia",
    "todos",
    "traves",
    "ustedes",
    "varias",
    "varios",
    "veces",
    "vosotros",
    // English
    "about",
    "above",
    "after",
    "again",
    "against",
    "almost",
    "along",
    "already",
    "although",
    "always",
    "among",
    "another",
    "because",
    "been",
    "before",
    "being",
    "below",
    "between",
    "cannot",
    "chapter",
    "could",
    "during",
    "either",
    "every",
    "example",
    "first",
    "found",
    "further",
    "given",
    "great",
    "having",
    "however",
    "itself",
    "least",
    "might",
    "never",
    "often",
    "other",
    "others",
    "ought",
    "rather",
    "second",
    "shall",
    "should",
    "since",
    "still",
    "their",
    "themselves",
    "there",
    "therefore",
    "these",
    "thing",
    "things",
    "third",
    "those",
    "though",
    "three",
    "through",
    "toward",
    "towards",
    "under",
    "until",
    "using",
    "where",
    "whether",
    "which",
    "while",
    "whole",
    "whose",
    "within",
    "without",
    "would",
    "yourself",
    // Portuguese
    "agora",
    "ainda",
    "alem",
    "alguem",
    "apenas",
    "aquela",
    "aquele",
    "aquilo",
    "assim",
    "cujos",
    "depois",
    "deste",
    "disso",
    "enquanto",
    "entao",
    "esses",
    "estao",
    "foram",
    "maior",
    "mesma",
    "mesmo",
    "muita",
    "muitas",
    "muito",
    "muitos",
    "nossa",
    "nosso",
    "outra",
    "outras",
    "outro",
    "outros",
    "podem",
    "porem",
    "quais",
    "qualquer",
    "quando",
    "quanto",
    "sempre",
    "seria",
    "tambem",
    "todos",
    "voces",
];

/// A document of one collection that points at one of the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cite {
    pub from: ItemId,
    pub to: ItemId,
    /// Linked by the user, rather than mentioned in its text.
    pub linked: bool,
}

/// Two collections that may belong together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    pub a: ItemId,
    pub b: ItemId,
    /// Pieces both keep.
    pub shared: usize,
    pub cites: Vec<Cite>,
    /// The longest uncommon words both have.
    pub words: Vec<String>,
}

impl Proposal {
    #[must_use]
    pub fn joins(&self, item: ItemId) -> bool {
        self.a == item || self.b == item
    }

    /// The collection that is not `item`.
    #[must_use]
    pub fn other(&self, item: ItemId) -> ItemId {
        if self.a == item { self.b } else { self.a }
    }

    const fn weight(&self) -> usize {
        self.shared * 4 + self.cites.len() * 3 + self.words.len()
    }

    /// Never propose these two again.
    #[sismo::function("collections::dismiss")]
    pub fn dismiss(&self) -> bool {
        self.keeper().is_some_and(|(keeper, other)| {
            edit(keeper, |held| {
                if !held.dismissed.contains(&other.0) {
                    held.dismissed.push(other.0);
                }
            })
        })
    }

    /// Take a dismissal back.
    pub fn recall(&self) {
        for (keeper, other) in [(self.a, self.b), (self.b, self.a)] {
            edit(keeper, |held| held.dismissed.retain(|d| *d != other.0));
        }
    }

    fn keeper(&self) -> Option<(ItemId, ItemId)> {
        [(self.a, self.b), (self.b, self.a)]
            .into_iter()
            .find(|(keeper, _)| can_edit(*keeper))
    }
}

/// Subject words of `text`: folded, with the first way each was written.
fn words_of<'a>(texts: impl IntoIterator<Item = &'a str>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for text in texts {
        let read = text
            .char_indices()
            .nth(READ)
            .map_or(text, |(at, _)| &text[..at]);
        for word in read.split(|c: char| !c.is_alphabetic()) {
            if word.chars().count() < WORD {
                continue;
            }
            let folded = notin_plugin::fold(word);
            if COMMON.contains(&folded.as_str()) {
                continue;
            }
            out.entry(folded).or_insert_with(|| word.to_lowercase());
        }
    }
    out
}

/// What is compared of a collection.
struct Side {
    id: ItemId,
    held: Arc<Collection>,
    docs: HashSet<ItemId>,
    words: BTreeMap<String, String>,
}

impl Side {
    fn new(id: ItemId, held: &Arc<Collection>, data: &LibraryData) -> Self {
        let name = data.item(id).map_or("", |i| i.name.as_str());
        let topics = held.topics.iter().map(|t| t.name.as_str());
        let pieces = held
            .pieces
            .iter()
            .flat_map(|p| [p.saved.text.as_str(), p.note.as_str()]);
        Self {
            id,
            docs: held
                .pieces
                .iter()
                .filter_map(|p| live::document_of(&p.source))
                .collect(),
            words: words_of(std::iter::once(name).chain(topics).chain(pieces)),
            held: Arc::clone(held),
        }
    }

    /// Pieces kept by both.
    fn shared(&self, other: &Self) -> usize {
        let mut counted: Vec<&super::Piece> = Vec::new();
        for piece in &self.held.pieces {
            if other.held.mentions(&piece.source)
                && !counted.iter().any(|c| same_place(&c.source, &piece.source))
            {
                counted.push(piece);
            }
        }
        counted.len()
    }

    /// Whether `doc` is this collection, or a document only it keeps.
    fn has_alone(&self, doc: ItemId, other: &Self) -> bool {
        doc == self.id || (self.docs.contains(&doc) && !other.docs.contains(&doc))
    }

    /// Mentions and links from a document only here to one only there.
    fn cites(&self, other: &Self, ties: &[Cite]) -> Vec<Cite> {
        // A collection mentions everything it keeps.
        ties.iter()
            .filter(|c| self.has_alone(c.from, other) && other.has_alone(c.to, self))
            .filter(|c| c.from != self.id || c.to == other.id)
            .copied()
            .collect()
    }
}

/// Lines worth proposing between two of `all`, best first.
fn propose(all: &Collections, data: &LibraryData, ties: &[Cite]) -> Vec<Proposal> {
    let sides: Vec<Side> = all
        .iter()
        .map(|(id, held)| Side::new(*id, held, data))
        .collect();
    let mut related: HashSet<(ItemId, ItemId)> = HashSet::new();
    let both = |a: ItemId, b: ItemId| [(a, b), (b, a)];
    for line in relations::lines(all) {
        related.extend(both(line.relation.from.item(), line.relation.to.item()));
    }
    for (id, held) in all {
        for other in &held.dismissed {
            related.extend(both(*id, ItemId(*other)));
        }
    }
    // A word most collections have says nothing about two of them.
    let most = (all.len() / 3).max(2);
    let mut having: HashMap<&str, usize> = HashMap::new();
    for word in sides.iter().flat_map(|s| s.words.keys()) {
        *having.entry(word).or_default() += 1;
    }
    let mut out = Vec::new();
    for (i, a) in sides.iter().enumerate() {
        for b in &sides[i + 1..] {
            if related.contains(&(a.id, b.id)) || !relations::can_relate(a.id, b.id) {
                continue;
            }
            let mut words: Vec<&str> = a
                .words
                .iter()
                .filter(|(word, _)| b.words.contains_key(*word) && having[word.as_str()] <= most)
                .map(|(_, written)| written.as_str())
                .collect();
            let shared = a.shared(b);
            let cites: BTreeSet<Cite> = a
                .cites(b, ties)
                .into_iter()
                .chain(b.cites(a, ties))
                .collect();
            if shared == 0 && cites.is_empty() && words.len() < ENOUGH_WORDS {
                continue;
            }
            words.sort_by_key(|w| (std::cmp::Reverse(w.chars().count()), *w));
            out.push(Proposal {
                a: a.id,
                b: b.id,
                shared,
                cites: cites.into_iter().collect(),
                words: words
                    .into_iter()
                    .take(WORDS_SHOWN)
                    .map(str::to_owned)
                    .collect(),
            });
        }
    }
    out.sort_by_key(|p| (std::cmp::Reverse(p.weight()), p.a, p.b));
    out
}

struct Known {
    data: Arc<LibraryData>,
    all: Vec<(ItemId, Arc<Collection>)>,
    proposals: Arc<Vec<Proposal>>,
}

/// What the app proposes for the collections of `data`, best first.
/// Worked out again only when the library or a collection changed.
#[must_use]
#[sismo::function("collections::proposals")]
pub fn proposals(data: &Arc<LibraryData>) -> Arc<Vec<Proposal>> {
    static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
    let all = super::all(data);
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(known) = &*known
        && Arc::ptr_eq(&known.data, data)
        && known.all.len() == all.len()
        && known
            .all
            .iter()
            .zip(&all)
            .all(|(a, b)| a.0 == b.0 && Arc::ptr_eq(&a.1, &b.1))
    {
        return Arc::clone(&known.proposals);
    }
    let links = data
        .links()
        .links
        .iter()
        .filter(|l| !l.deleted)
        .map(|l| (l.from, l.to, true));
    let mentions = refs::all().into_iter().map(|r| (r.from, r.to, false));
    let ties: Vec<Cite> = links
        .chain(mentions)
        // Named in the reasons, so both have to be there.
        .filter(|(from, to, _)| {
            [from, to]
                .iter()
                .all(|id| data.item(**id).is_some_and(|i| i.trashed.is_none()))
        })
        .map(|(from, to, linked)| Cite { from, to, linked })
        .collect();
    let proposals = Arc::new(propose(&all, data, &ties));
    *known = Some(Known {
        data: Arc::clone(data),
        all,
        proposals: Arc::clone(&proposals),
    });
    proposals
}

#[cfg(test)]
mod tests {
    use notin_plugin::bookmark::SourceRef;

    use super::*;
    use crate::collections::{End, Phrase, Piece, PieceId, Saved, get};

    fn piece(item: u8, text: &str) -> Piece {
        Piece {
            id: PieceId::fresh(),
            source: SourceRef::Plugin {
                plugin_id: "io.notein.pdf".into(),
                item: [item; 16],
                anchor: vec![1],
                selection: None,
            },
            topic: None,
            saved: Saved::new(text, "Libro"),
            color: None,
            note: String::new(),
            added_at: 0,
        }
    }

    fn collection(pieces: &[(u8, &str)]) -> ItemId {
        let id = ItemId::new_v4();
        edit(id, |held| {
            for (item, text) in pieces {
                held.add(piece(*item, text));
            }
        });
        id
    }

    fn of(ids: &[ItemId], ties: &[Cite]) -> Vec<Proposal> {
        let all: Vec<_> = ids.iter().map(|id| (*id, get(*id))).collect();
        propose(&all, &LibraryData::default(), ties)
    }

    #[test]
    fn a_piece_in_both_is_a_reason() {
        let (a, b) = (
            collection(&[(1, "uno"), (2, "dos")]),
            collection(&[(1, "uno")]),
        );
        let found = of(&[a, b, collection(&[(3, "tres")])], &[]);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].a, found[0].b, found[0].shared), (a, b, 1));
    }

    #[test]
    fn documents_that_cite_each_other_are_a_reason() {
        let (a, b) = (collection(&[(1, "uno")]), collection(&[(2, "dos")]));
        let cite = Cite {
            from: ItemId([2; 16]),
            to: ItemId([1; 16]),
            linked: false,
        };
        // What a collection keeps is not a mention of its own.
        let own = Cite {
            from: a,
            to: ItemId([1; 16]),
            linked: false,
        };
        assert_eq!(of(&[a, b], &[cite, own])[0].cites, [cite]);
        assert_eq!(of(&[a, b], &[own]), []);
    }

    #[test]
    fn it_takes_several_uncommon_words() {
        let a = collection(&[(1, "El gradiente y la entropía sobre todos")]);
        let b = collection(&[(2, "Entropia, gradiente, siempre sobre todos")]);
        assert_eq!(of(&[a, b], &[]), [], "two words are a coincidence");
        edit(b, |held| {
            held.add(piece(3, "Conservación"));
        });
        edit(a, |held| {
            held.add(piece(4, "conservacion"));
        });
        let found = of(&[a, b], &[]);
        assert_eq!(found[0].words, ["conservacion", "gradiente", "entropía"]);
    }

    #[test]
    fn related_or_dismissed_pairs_are_left_alone() {
        let (a, b) = (collection(&[(1, "uno")]), collection(&[(1, "uno")]));
        let found = of(&[a, b], &[]);
        assert!(found[0].dismiss());
        assert_eq!(of(&[a, b], &[]), []);
        found[0].recall();
        assert_eq!(of(&[a, b], &[]).len(), 1);
        relations::relate(End::whole(b), End::whole(a), Phrase::Plain, false).unwrap();
        assert_eq!(of(&[a, b], &[]), []);
    }
}
