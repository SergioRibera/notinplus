//! The library as a graph: documents, and what connects them.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use notin_i18n::tr;
use notin_ui_kit::theme::Palette;

use super::layout::{self, Input};
use super::scene::{Card, Group, Key, Line, Scene, Stroke};
use crate::library::places::{self, MapId};
use crate::library::{ItemId, LibraryData, LinkKind, ROOT_FOLDER, refs};
use crate::references::kind_color;

/// How two documents are connected, strongest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum TieKind {
    /// `to` is a notebook of `from`.
    Notebook,
    /// Linked by the user.
    Link,
    /// `from` mentions `to`.
    Reference,
}

impl TieKind {
    pub(super) const ALL: [Self; 3] = [Self::Notebook, Self::Link, Self::Reference];

    #[must_use]
    pub(super) fn label(self) -> String {
        match self {
            Self::Notebook => tr!("map-edge-notebook"),
            Self::Link => tr!("map-edge-link"),
            Self::Reference => tr!("map-edge-reference"),
        }
    }

    /// Name of all of them together.
    #[must_use]
    pub(super) fn plural(self) -> String {
        match self {
            Self::Notebook => tr!("map-edges-notebook"),
            Self::Link => tr!("map-edges-link"),
            Self::Reference => tr!("map-edges-reference"),
        }
    }

    pub(super) const fn stroke(self) -> Stroke {
        match self {
            Self::Notebook => Stroke::Strong,
            Self::Link => Stroke::Plain,
            Self::Reference => Stroke::Thin,
        }
    }
}

/// A document of the map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Doc {
    pub(super) id: ItemId,
    pub(super) name: String,
    pub(super) kind: String,
    /// The folder it is in, unless that is the library itself.
    pub(super) folder: Option<String>,
    pub(super) updated_at: u64,
}

/// A connection between documents `from` and `to` (indices).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Tie {
    pub(super) from: usize,
    pub(super) to: usize,
    pub(super) kind: TieKind,
    /// How many times `from` mentions `to`; 1 for the rest.
    pub(super) count: usize,
}

impl Tie {
    /// The other document of the tie, seen from `doc`.
    #[must_use]
    pub(super) const fn other(&self, doc: usize) -> Option<usize> {
        if self.from == doc {
            Some(self.to)
        } else if self.to == doc {
            Some(self.from)
        } else {
            None
        }
    }
}

/// Every live document and its connections.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(super) struct Graph {
    pub(super) docs: Vec<Doc>,
    pub(super) ties: Vec<Tie>,
}

/// What the user chose to see.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Shown {
    pub(super) kinds_hidden: Vec<String>,
    pub(super) ties_hidden: Vec<TieKind>,
    /// Only this document and what it connects to.
    pub(super) only: Option<ItemId>,
}

/// The map of a graph.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct DocumentMap {
    pub(super) scene: Rc<Scene>,
    /// Documents nothing connects, as indices of the graph.
    pub(super) loose: Vec<usize>,
    /// Where every connected document is, hidden ones too.
    pub(super) corners: Vec<(Key, (f32, f32))>,
}

impl Graph {
    #[must_use]
    #[sismo::function("map::graph_of")]
    pub(super) fn of(data: &LibraryData) -> Self {
        let mut docs: Vec<Doc> = data
            .live_items()
            .map(|i| Doc {
                id: i.id,
                name: i.name.clone(),
                kind: i.kind.plugin_id.clone(),
                folder: (i.folder != ROOT_FOLDER)
                    .then(|| data.folder(i.folder).map(|f| f.name.clone()))
                    .flatten(),
                updated_at: i.updated_at,
            })
            .collect();
        docs.sort_by_cached_key(|d| (d.name.to_lowercase(), d.id.0));
        let links = data.links().links.iter().filter(|l| !l.deleted).map(|l| {
            let kind = match l.kind {
                LinkKind::Companion => TieKind::Notebook,
                LinkKind::Related => TieKind::Link,
            };
            (l.from, l.to, kind)
        });
        let mentions = refs::all()
            .into_iter()
            .map(|r| (r.from, r.to, TieKind::Reference));
        Self::build(docs, links.chain(mentions))
    }

    /// `docs` joined by `ties` (by item id). Repeated ones are counted.
    #[must_use]
    pub(super) fn build(
        docs: Vec<Doc>,
        ties: impl IntoIterator<Item = (ItemId, ItemId, TieKind)>,
    ) -> Self {
        let index: HashMap<ItemId, usize> =
            docs.iter().enumerate().map(|(i, d)| (d.id, i)).collect();
        let mut at: HashMap<(usize, usize, TieKind), usize> = HashMap::new();
        let mut out: Vec<Tie> = Vec::new();
        for (from, to, kind) in ties {
            let (Some(&from), Some(&to)) = (index.get(&from), index.get(&to)) else {
                continue;
            };
            if from == to {
                continue;
            }
            let slot = *at.entry((from, to, kind)).or_insert_with(|| {
                out.push(Tie {
                    from,
                    to,
                    kind,
                    count: 0,
                });
                out.len() - 1
            });
            out[slot].count += 1;
        }
        out.sort_by_key(|t| (t.kind, t.from, t.to));
        Self { docs, ties: out }
    }

    #[must_use]
    pub(super) fn position(&self, id: ItemId) -> Option<usize> {
        self.docs.iter().position(|d| d.id == id)
    }

    /// Pairs of documents that are connected, however many ways.
    #[must_use]
    pub(super) fn connections(&self) -> usize {
        self.ties
            .iter()
            .map(|t| (t.from.min(t.to), t.from.max(t.to)))
            .collect::<HashSet<_>>()
            .len()
    }

    /// Ties of `doc`, strongest first.
    pub(super) fn ties_of(&self, doc: usize) -> impl Iterator<Item = (&Tie, usize)> {
        self.ties
            .iter()
            .filter_map(move |tie| Some((tie, tie.other(doc)?)))
    }

    /// Set the graph out as a map.
    #[must_use]
    #[sismo::function("map::documents")]
    pub(super) fn map(&self, shown: &Shown, palette: &Palette) -> DocumentMap {
        let places: HashMap<Key, (f32, f32)> = places::of(MapId::Documents).into_iter().collect();
        self.map_with(shown, &places, crate::format::now(), palette)
    }

    #[allow(clippy::too_many_lines, reason = "one map, put together in one place")]
    fn map_with(
        &self,
        shown: &Shown,
        places: &HashMap<Key, (f32, f32)>,
        now: u64,
        palette: &Palette,
    ) -> DocumentMap {
        // Every connected document has its place, seen or not: hiding
        // some never moves the others.
        let every = self.lines(&vec![true; self.docs.len()], &[]);
        let settled = self.joined(&every);
        let mut slot = vec![0; self.docs.len()];
        for (i, &doc) in settled.iter().enumerate() {
            slot[doc] = i;
        }
        let dropped: Vec<Option<(f32, f32)>> = settled
            .iter()
            .map(|&d| places.get(&self.docs[d].id.0).copied())
            .collect();
        let corners = layout::arrange(Input {
            sizes: &vec![Card::size(0); settled.len()],
            lines: &every
                .iter()
                .map(|t| (slot[t.from], slot[t.to]))
                .collect::<Vec<_>>(),
            placed: &dropped,
            gaps: layout::Gaps::PLAIN,
        })
        .corners;

        let visible: Vec<bool> = self
            .docs
            .iter()
            .map(|d| !shown.kinds_hidden.contains(&d.kind))
            .collect();
        let ties = self.lines(&visible, &shown.ties_hidden);
        let on_map = self.joined(&ties);
        let loose = (0..self.docs.len())
            .filter(|d| visible[*d] && on_map.binary_search(d).is_err())
            .collect();
        let mut card = vec![0; self.docs.len()];
        for (i, &doc) in on_map.iter().enumerate() {
            card[doc] = i;
        }
        let pairs: Vec<(usize, usize)> = ties.iter().map(|t| (card[t.from], card[t.to])).collect();
        let cards = on_map
            .iter()
            .map(|&d| {
                let doc = &self.docs[d];
                let info = crate::plugins::kind_info(&doc.kind);
                Card {
                    key: doc.id.0,
                    corner: corners[slot[d]],
                    title: doc.name.clone(),
                    caption: info.as_ref().map_or_else(
                        || tr!("map-node-document"),
                        |k| k.label.clone().into_owned(),
                    ),
                    detail: Some(doc.folder.clone().map_or_else(
                        || tr!("map-card-edited", "when" => crate::format::day(doc.updated_at, now)),
                        |folder| tr!("map-card-folder", "folder" => folder),
                    )),
                    tint: info
                        .as_ref()
                        .map_or(palette.t3, |k| kind_color(palette, k.color)),
                    icon: info.map_or_else(freya::icons::lucide::file, |k| k.icon),
                    rows: Vec::new(),
                    more: 0,
                    links: true,
                }
            })
            .collect();
        let lines = ties
            .iter()
            .zip(&pairs)
            .map(|(tie, &(from, to))| Line {
                key: Key::default(),
                from: from.into(),
                to: to.into(),
                stroke: tie.kind.stroke(),
                arrow: tie.kind == TieKind::Reference,
                label: Some(match tie.kind {
                    TieKind::Notebook => tr!("map-line-notebook"),
                    TieKind::Link => tr!("map-line-link"),
                    TieKind::Reference => tr!("map-line-reference", "count" => tie.count),
                }),
                labelled: false,
                invite: false,
                sideways: false,
            })
            .collect();
        let groups = layout::groups(on_map.len(), &pairs)
            .into_iter()
            .map(|cards| Group {
                name: self.group_name(cards.iter().map(|&c| on_map[c])),
                cards,
            })
            .collect();
        let mut map = DocumentMap {
            scene: Rc::new(Scene {
                cards,
                lines,
                groups,
                unfolded: None,
            }),
            loose,
            corners: settled
                .iter()
                .map(|&d| self.docs[d].id.0)
                .zip(corners)
                .collect(),
        };
        if let Some(centre) = shown.only.and_then(|id| map.scene.position(id.0)) {
            map.scene = Rc::new(map.scene.only(centre));
            map.loose.clear();
        }
        map
    }

    /// Documents one of `ties` reaches, in order.
    fn joined(&self, ties: &[Tie]) -> Vec<usize> {
        let mut joined = vec![false; self.docs.len()];
        for tie in ties {
            joined[tie.from] = true;
            joined[tie.to] = true;
        }
        (0..self.docs.len()).filter(|&d| joined[d]).collect()
    }

    /// The line of each connected pair that shows: only the strongest
    /// tie, or a line each way when they mention each other.
    fn lines(&self, visible: &[bool], hidden: &[TieKind]) -> Vec<Tie> {
        let mut strongest: HashMap<(usize, usize), TieKind> = HashMap::new();
        let shown = |t: &&Tie| visible[t.from] && visible[t.to] && !hidden.contains(&t.kind);
        for tie in self.ties.iter().filter(shown) {
            let pair = (tie.from.min(tie.to), tie.from.max(tie.to));
            let best = strongest.entry(pair).or_insert(tie.kind);
            *best = (*best).min(tie.kind);
        }
        self.ties
            .iter()
            .filter(shown)
            .filter(|t| strongest[&(t.from.min(t.to), t.from.max(t.to))] == t.kind)
            .copied()
            .collect()
    }

    /// The folder most of `docs` are in; without one, the name of the
    /// most connected.
    fn group_name(&self, docs: impl Iterator<Item = usize>) -> String {
        let docs: Vec<usize> = docs.collect();
        let mut folders: HashMap<&str, usize> = HashMap::new();
        for folder in docs.iter().filter_map(|&d| self.docs[d].folder.as_deref()) {
            *folders.entry(folder).or_default() += 1;
        }
        if let Some((folder, _)) = folders
            .into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0)))
        {
            return folder.to_owned();
        }
        docs.iter()
            .max_by_key(|&&d| (self.ties_of(d).count(), std::cmp::Reverse(d)))
            .map_or_else(String::new, |&d| self.docs[d].name.clone())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use notin_ui_kit::theme::ThemeKind;

    use super::{Doc, Graph, Shown, TieKind};
    use crate::library::ItemId;

    fn doc(seed: u8, folder: Option<&str>) -> Doc {
        Doc {
            id: ItemId([seed; 16]),
            name: format!("Doc {seed}"),
            kind: "none".into(),
            folder: folder.map(str::to_owned),
            updated_at: 0,
        }
    }

    const fn id(seed: u8) -> ItemId {
        ItemId([seed; 16])
    }

    fn graph() -> Graph {
        Graph::build(
            vec![
                doc(0, Some("Física")),
                doc(1, Some("Física")),
                doc(2, None),
                doc(3, None),
            ],
            [
                (id(0), id(1), TieKind::Reference),
                (id(0), id(1), TieKind::Reference),
                (id(1), id(0), TieKind::Notebook),
                (id(2), id(1), TieKind::Reference),
                (id(1), id(2), TieKind::Reference),
                (id(3), id(3), TieKind::Link),
                (id(3), id(9), TieKind::Link),
            ],
        )
    }

    #[test]
    fn mentions_add_up_and_keep_their_direction() {
        let graph = graph();
        let mention = graph
            .ties
            .iter()
            .find(|t| t.kind == TieKind::Reference && t.from == 0)
            .expect("a mention");
        assert_eq!((mention.to, mention.count), (1, 2));
        assert_eq!(graph.connections(), 2);
    }

    #[test]
    fn a_pair_shows_its_strongest_tie() {
        let map = graph().map_with(
            &Shown::default(),
            &HashMap::new(),
            0,
            &ThemeKind::Noche.base(),
        );
        // One line for the notebook, one each way for the mentions.
        assert_eq!(map.scene.lines.len(), 3);
        assert_eq!(map.loose, [3]);
        assert_eq!(map.scene.groups.len(), 1);
        assert_eq!(map.scene.groups[0].name, "Física");

        let shown = Shown {
            ties_hidden: vec![TieKind::Notebook],
            ..Shown::default()
        };
        let map = graph().map_with(&shown, &HashMap::new(), 0, &ThemeKind::Noche.base());
        assert_eq!(map.scene.lines.len(), 3, "the mention takes its place");
    }

    #[test]
    fn a_document_can_be_seen_alone_with_its_neighbours() {
        let shown = Shown {
            only: Some(id(0)),
            ..Shown::default()
        };
        let map = graph().map_with(&shown, &HashMap::new(), 0, &ThemeKind::Noche.base());
        assert_eq!(map.scene.cards.len(), 2);
        assert_eq!(map.scene.lines.len(), 1);
        assert_eq!(map.loose, Vec::<usize>::new());
    }

    #[test]
    fn hiding_a_kind_moves_nothing() {
        let mut graph = graph();
        graph.docs[2].kind = "other".into();
        let all = graph.map_with(
            &Shown::default(),
            &HashMap::new(),
            0,
            &ThemeKind::Noche.base(),
        );
        let shown = Shown {
            kinds_hidden: vec!["other".into()],
            ..Shown::default()
        };
        let some = graph.map_with(&shown, &HashMap::new(), 0, &ThemeKind::Noche.base());
        assert_eq!(some.scene.cards.len(), 2);
        assert_eq!(some.scene.cards[..], all.scene.cards[..2]);
        assert_eq!(some.corners, all.corners);
    }

    #[test]
    fn a_card_stays_where_it_was_put() {
        let places = HashMap::from([([1; 16], (900.0, -40.0))]);
        let map = graph().map_with(&Shown::default(), &places, 0, &ThemeKind::Noche.base());
        let card = map.scene.position([1; 16]).expect("on the map");
        assert_eq!(map.scene.cards[card].corner, (900.0, -40.0));
    }
}
