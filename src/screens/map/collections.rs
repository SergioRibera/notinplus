//! The collections of the library as a map: their topics, the lines the
//! user drew between them and the ones the app proposes.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use freya::icons::lucide;
use freya::prelude::*;
use notin_i18n::tr;
use notin_plugin::services::Placement;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Button, EmptyState, IconButton, Leading, ListRow, ModalController, ScrollContent, SearchField,
    Section, Text, TextRole, Toast, Toasts, WidthClass, tokens, width_class,
};

use super::documents::{
    CARD_WIDTH, EDGE, EDGE_COMPACT, FOOT_COMPACT, area_at, area_bar, around_minimap, close_and,
    nothing_found, side_card,
};
use super::export::{self, AreaBar, Choosing, Material, use_area};
use super::layout::{self, Input};
use super::placing::{Placing, use_placing};
use super::scene::{self, Card, Key, Line, MAX_ROWS, Scene, Spot, Stroke};
use super::stage::{Aimed, Did, MINIMAP, Minimap, Navigator, Stage, ZoomBar, panel, use_navigator};
use super::{HEADER, HEADER_COMPACT, Left, LeftMap, MapTabs, Quiet};
use crate::collections::relations;
use crate::collections::suggest::{self, Proposal};
use crate::collections::{self, Collection, CollectionAnchor, End, TopicId};
use crate::library::places::{self, MapId};
use crate::library::{ItemId, LibraryData};
use crate::persist::Persisted;
use crate::screens::collections::prompt::Prompt;
use crate::screens::collections::relate::{self, Proposed};
use crate::screens::collections::{color_of, page};
use crate::state::LibraryView;

/// What a card or a line of the map was opened as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Chosen {
    /// A collection, or one of its topics.
    Place(End),
    /// The proposal whose line has this key.
    Proposal(Key),
}

/// The collection or the topic of a card.
const fn end_of(spot: Spot) -> End {
    End {
        collection: spot.card,
        topic: match spot.row {
            Some(row) => Some(TopicId(row)),
            None => None,
        },
    }
}

const fn spot_of(end: End) -> Spot {
    Spot {
        card: end.collection,
        row: match end.topic {
            Some(topic) => Some(topic.0),
            None => None,
        },
    }
}

/// The key of what joins two collections and has none of its own: a
/// proposal, or several relations at once.
fn pair_key(a: ItemId, b: ItemId) -> Key {
    std::array::from_fn(|i| a.0[i] ^ b.0[i])
}

fn proposal_key(proposal: &Proposal) -> Key {
    pair_key(proposal.a, proposal.b)
}

/// One collection on the map, whatever is chosen.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    /// Closed, without its rows.
    card: Card,
    /// Its topics, those with relations first.
    topics: Vec<(Key, String)>,
    /// It can be changed, and not only looked at.
    own: bool,
}

/// A relation between two entries, by topic when it is about one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Join {
    from: scene::End,
    to: scene::End,
}

impl Join {
    fn cards(self) -> (usize, usize) {
        let (a, b) = (self.from.card, self.to.card);
        (a.min(b), a.max(b))
    }
}

/// The collections set out, and what its lines stand for. What is chosen
/// only changes how they are drawn, see [`CollectionMap::scene`].
#[derive(Clone, Debug, Default, PartialEq)]
struct CollectionMap {
    entries: Vec<Entry>,
    corners: Vec<(Key, (f32, f32))>,
    lines: Vec<relations::Line>,
    /// One per line.
    joins: Vec<Join>,
    /// The lines of each pair of collections, in order.
    pairs: Vec<Vec<usize>>,
    proposals: Arc<Vec<Proposal>>,
}

impl CollectionMap {
    #[sismo::function("map::collections_of")]
    fn of(data: &Arc<LibraryData>) -> Self {
        let all = collections::all(data);
        let places = places::of(MapId::Collections).into_iter().collect();
        let own: Vec<bool> = all
            .iter()
            .map(|(id, _)| crate::sync::can_edit(*id))
            .collect();
        Self::build(data, &all, &own, &places, suggest::proposals(data))
    }

    fn build(
        data: &LibraryData,
        all: &[(ItemId, Arc<Collection>)],
        own: &[bool],
        places: &HashMap<Key, (f32, f32)>,
        proposals: Arc<Vec<Proposal>>,
    ) -> Self {
        let cards: HashMap<ItemId, usize> = all
            .iter()
            .enumerate()
            .map(|(i, (id, _))| (*id, i))
            .collect();
        let lines: Vec<relations::Line> = relations::lines(all)
            .into_iter()
            .filter(|line| {
                [line.relation.from, line.relation.to]
                    .iter()
                    .all(|end| cards.contains_key(&end.item()))
            })
            .collect();
        let related: HashSet<(Key, TopicId)> = lines
            .iter()
            .flat_map(|line| [line.relation.from, line.relation.to])
            .filter_map(|end| Some((end.collection, end.topic?)))
            .collect();
        let topics: Vec<Vec<(Key, String)>> = all
            .iter()
            .map(|(id, held)| {
                let (first, rest): (Vec<_>, Vec<_>) = held
                    .topics
                    .iter()
                    .partition(|topic| related.contains(&(id.0, topic.id)));
                first
                    .into_iter()
                    .chain(rest)
                    .map(|topic| (topic.id.0, topic.name.clone()))
                    .collect()
            })
            .collect();
        let place = |end: End| {
            let card = cards.get(&end.item()).copied().unwrap_or_default();
            let row = end
                .topic
                .and_then(|topic| topics[card].iter().position(|(key, _)| *key == topic.0));
            scene::End { card, row }
        };
        let joins: Vec<Join> = lines
            .iter()
            .map(|line| Join {
                from: place(line.relation.from),
                to: place(line.relation.to),
            })
            .collect();
        let mut pairs: Vec<Vec<usize>> = Vec::new();
        let mut known: HashMap<(usize, usize), usize> = HashMap::new();
        for (line, join) in joins.iter().enumerate() {
            let pair = *known.entry(join.cards()).or_insert_with(|| {
                pairs.push(Vec::new());
                pairs.len() - 1
            });
            pairs[pair].push(line);
        }
        let sizes: Vec<(f32, f32)> = topics.iter().map(|rows| Card::size(rows.len())).collect();
        let corners = layout::arrange(Input {
            sizes: &sizes,
            lines: &joins
                .iter()
                .map(|join| (join.from.card, join.to.card))
                .collect::<Vec<_>>(),
            placed: &all
                .iter()
                .map(|(id, _)| places.get(&id.0).copied())
                .collect::<Vec<_>>(),
            gaps: layout::Gaps::WORDED,
        })
        .corners;
        // Between two collections that can only be looked at there is
        // nowhere to keep a relation.
        let owned = own.iter().filter(|own| **own).count();
        let entries = all
            .iter()
            .zip(&corners)
            .zip(topics)
            .zip(own)
            .map(|((((id, held), corner), topics), own)| Entry {
                card: Card {
                    key: id.0,
                    corner: *corner,
                    title: data.item(*id).map(|i| i.name.clone()).unwrap_or_default(),
                    caption: tr!("collections-piece-count", "count" => held.pieces.len()),
                    detail: None,
                    icon: lucide::layers(),
                    tint: color_of(Some(data), *id),
                    rows: Vec::new(),
                    more: 0,
                    links: if *own { all.len() > 1 } else { owned > 0 },
                },
                topics,
                own: *own,
            })
            .collect();
        Self {
            entries,
            corners: all.iter().map(|(id, _)| id.0).zip(corners).collect(),
            lines,
            joins,
            pairs,
            proposals,
        }
    }

    fn position(&self, item: ItemId) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| entry.card.key == item.0)
    }

    /// Whether `item` can be changed from here.
    fn owns(&self, item: ItemId) -> bool {
        self.position(item).is_some_and(|at| self.entries[at].own)
    }

    fn proposal(&self, key: Key) -> Option<&Proposal> {
        self.proposals.iter().find(|p| proposal_key(p) == key)
    }

    /// The lines under one line of the summary, by its key.
    fn bundle(&self, key: Key) -> Option<&[usize]> {
        self.pairs.iter().map(Vec::as_slice).find(|lines| {
            let relation = &self.lines[lines[0]].relation;
            lines.len() > 1 && pair_key(relation.from.item(), relation.to.item()) == key
        })
    }

    /// `end` while the map has it: a topic that is gone is its
    /// collection.
    fn settled(&self, end: End) -> Option<End> {
        let entry = &self.entries[self.position(end.item())?];
        let topic = end
            .topic
            .filter(|topic| entry.topics.iter().any(|(key, _)| *key == topic.0));
        Some(End { topic, ..end })
    }

    /// The map as it is drawn with the collection `open` chosen: that
    /// one shows all its topics and each of its relations, the others
    /// five topics and one line per pair.
    #[sismo::function("map::collections_scene")]
    fn scene(&self, open: Option<ItemId>) -> Scene {
        let unfolded = open.and_then(|item| self.position(item));
        let cards = self
            .entries
            .iter()
            .enumerate()
            .map(|(i, entry)| {
                let shown = if unfolded == Some(i) {
                    entry.topics.len()
                } else {
                    entry.topics.len().min(MAX_ROWS)
                };
                Card {
                    rows: entry.topics[..shown].to_vec(),
                    more: entry.topics.len() - shown,
                    ..entry.card.clone()
                }
            })
            .collect();
        // The topics a closed card leaves out share its last row.
        let drawn = |end: scene::End| scene::End {
            row: end.row.map(|row| {
                if unfolded == Some(end.card) {
                    row
                } else {
                    row.min(MAX_ROWS)
                }
            }),
            ..end
        };
        let one = |line: usize, opened: bool| {
            let (held, join) = (&self.lines[line], self.joins[line]);
            let words = relate::over_line(&held.relation.phrase);
            let invite = words.is_none();
            Line {
                key: held.relation.id.0,
                from: drawn(join.from),
                to: drawn(join.to),
                stroke: if opened {
                    Stroke::Opened
                } else {
                    Stroke::Plain
                },
                arrow: held.relation.arrow,
                label: words
                    .or_else(|| self.owns(held.keeper).then(|| tr!("collections-over-none"))),
                labelled: true,
                invite,
                sideways: opened || join.from.row.is_some() || join.to.row.is_some(),
            }
        };
        let lines = self.pairs.iter().flat_map(|pair| {
            let (a, b) = self.joins[pair[0]].cards();
            let opened = unfolded.is_some_and(|card| card == a || card == b);
            if opened || pair.len() == 1 {
                return pair.iter().map(|&line| one(line, opened)).collect();
            }
            let relation = &self.lines[pair[0]].relation;
            vec![Line {
                key: pair_key(relation.from.item(), relation.to.item()),
                from: a.into(),
                to: b.into(),
                stroke: Stroke::Bundle,
                arrow: false,
                label: Some(tr!("collections-over-many", "count" => pair.len())),
                labelled: true,
                invite: false,
                sideways: false,
            }]
        });
        let proposed = self.proposals.iter().filter_map(|proposal| {
            Some(Line {
                key: proposal_key(proposal),
                from: self.position(proposal.a)?.into(),
                to: self.position(proposal.b)?.into(),
                stroke: Stroke::Proposed,
                arrow: false,
                label: Some(tr!(
                    "collections-over-proposed",
                    "why" => relate::in_short(proposal),
                )),
                labelled: true,
                invite: false,
                sideways: false,
            })
        });
        Scene {
            cards,
            lines: lines.chain(proposed).collect(),
            groups: Vec::new(),
            unfolded,
        }
    }

    /// What drawing a line from `from` to `to` would do.
    fn foresee(&self, data: &LibraryData, from: End, to: End) -> Option<Aimed> {
        let refused = |words| {
            Some(Aimed {
                words,
                lands: false,
            })
        };
        if from.collection == to.collection {
            return match (from.topic, to.topic) {
                (Some(a), Some(b)) if a != b => refused(tr!("collections-map-same-topics")),
                (Some(_), None) => refused(tr!("collections-map-own-collection")),
                _ => None,
            };
        }
        if !self.owns(from.item()) && !self.owns(to.item()) {
            return refused(tr!("collections-relate-read-only"));
        }
        let name = relate::short_name(data, to);
        let words = if relations::between(&self.lines, from, to).is_some() {
            tr!("collections-map-drop-existing", "name" => name)
        } else {
            tr!("collections-map-drop", "name" => name)
        };
        Some(Aimed { words, lands: true })
    }
}

/// How many of the pieces of a collection have what was searched. Its name
/// or one of its topics may have it too.
type Found = HashMap<ItemId, usize>;

/// The collections that have `query` in their name, their topics or their
/// pieces, or `None` without one.
#[sismo::function("map::collections_having")]
fn having(all: &[(ItemId, Arc<Collection>)], data: &LibraryData, query: &str) -> Option<Found> {
    let needle = notin_plugin::fold(query.trim());
    if needle.is_empty() {
        return None;
    }
    let has = |text: &str| notin_plugin::fold(text).contains(&needle);
    Some(
        all.iter()
            .filter_map(|(id, held)| {
                let pieces = held
                    .pieces
                    .iter()
                    .filter(|p| has(&p.saved.text) || has(&p.saved.source) || has(&p.note))
                    .count();
                let named = || {
                    data.item(*id).is_some_and(|item| has(&item.name))
                        || held.topics.iter().any(|topic| has(&topic.name))
                };
                (pieces > 0 || named()).then_some((*id, pieces))
            })
            .collect(),
    )
}

/// What of the map is drawn.
#[derive(Clone, Debug, Default)]
struct Seen {
    /// The collection chosen, see [`CollectionMap::scene`].
    open: Option<ItemId>,
    /// Only these, when something is searched.
    found: Option<Rc<Found>>,
    /// Without what the app would relate.
    quiet: bool,
}

impl PartialEq for Seen {
    fn eq(&self, other: &Self) -> bool {
        self.open == other.open
            && self.quiet == other.quiet
            && match (&self.found, &other.found) {
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}

impl Seen {
    fn has(&self, item: ItemId) -> bool {
        self.found
            .as_ref()
            .is_none_or(|found| found.contains_key(&item))
    }

    /// The scene of `map` with only what is seen of it, where it was.
    fn of(&self, map: &CollectionMap) -> Scene {
        let mut scene = map.scene(self.open);
        if self.quiet {
            scene.lines.retain(|line| line.stroke != Stroke::Proposed);
        }
        let Some(found) = &self.found else {
            return scene;
        };
        for card in &mut scene.cards {
            if let Some(count) = found.get(&ItemId(card.key)).filter(|count| **count > 0) {
                card.caption = tr!("collections-map-found", "count" => *count);
            }
        }
        let cards: HashSet<usize> = (0..scene.cards.len())
            .filter(|&card| self.has(ItemId(scene.cards[card].key)))
            .collect();
        scene.among(&cards)
    }
}

/// The scenes of a map, each worked out once: it is asked for on every
/// render and changes only with the map and with what is seen of it.
#[derive(Debug, Default)]
struct Scenes(Option<(Rc<CollectionMap>, Seen, Rc<Scene>)>);

impl Scenes {
    fn of(&mut self, map: &Rc<CollectionMap>, seen: &Seen) -> Rc<Scene> {
        if let Some((of, was, scene)) = &self.0
            && Rc::ptr_eq(of, map)
            && was == seen
        {
            return Rc::clone(scene);
        }
        let scene = Rc::new(seen.of(map));
        self.0 = Some((Rc::clone(map), seen.clone(), Rc::clone(&scene)));
        scene
    }
}

/// Everything the parts of the screen share.
#[derive(Clone)]
struct Screen {
    map: Rc<CollectionMap>,
    scene: Rc<Scene>,
    compact: bool,
    nav: Navigator,
    placing: Placing,
    chosen: State<Option<Chosen>>,
    area: Choosing,
    card_height: State<f32>,
    /// What is searched.
    query: State<String>,
    /// The search takes the header of a phone.
    searching: State<bool>,
    /// The suggestions of the app are not drawn.
    quiet: State<bool>,
}

impl PartialEq for Screen {
    /// The map is worked out once per change, so the same one is the
    /// same place in memory; telling two apart by what they hold would
    /// walk every card.
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.map, &other.map)
            && Rc::ptr_eq(&self.scene, &other.scene)
            && self.compact == other.compact
            && self.nav == other.nav
            && self.placing == other.placing
            && self.chosen == other.chosen
            && self.area == other.area
    }
}

impl std::fmt::Debug for Screen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Screen")
            .field("collections", &self.map.entries.len())
            .finish_non_exhaustive()
    }
}

impl Screen {
    /// Choose `end`, and bring it to the middle. A search that leaves it
    /// out is over.
    fn go(&self, end: End) {
        if self.scene.position(end.item().0).is_none() {
            self.search_nothing();
        }
        self.choose(end);
        self.reveal(end);
    }

    fn choose(&self, end: End) {
        let mut chosen = self.chosen;
        chosen.set_if_modified(Some(Chosen::Place(end)));
    }

    /// Bring the card of `end`, or its topic, to the middle.
    fn reveal(&self, end: End) {
        // As it will be once it is unfolded.
        let scene = self.map.scene(Some(end.item()));
        if let Some(at) = scene.end(spot_of(end)) {
            self.nav.reveal(scene.middle(at));
        }
    }

    fn done(&self, did: Did) {
        let mut chosen = self.chosen;
        match did {
            Did::Select(None) => {
                chosen.set_if_modified(None);
            }
            Did::Select(Some(spot)) => {
                let end = end_of(spot);
                // The sheet of a phone covers half of the map.
                if self.compact {
                    self.go(end);
                } else {
                    self.choose(end);
                }
            }
            Did::Open(spot) => open(end_of(spot)),
            Did::Place(key, corner) => self.placing.place(&self.map.corners, key, corner),
            Did::Link(from, to) => self.link(end_of(from), end_of(to)),
            Did::Line(key) => {
                let line = self.map.lines.iter().find(|l| l.relation.id.0 == key);
                if let Some(line) = line {
                    if self.map.owns(line.keeper) {
                        relate::edit_line(line);
                    }
                } else if let Some(lines) = self.map.bundle(key) {
                    // Its relations are told apart in the card of the
                    // collection the first one starts at.
                    let from = self.map.lines[lines[0]].relation.from;
                    self.done(Did::Select(Some(from.collection.into())));
                } else if self.map.proposal(key).is_some() {
                    chosen.set_if_modified(Some(Chosen::Proposal(key)));
                }
            }
        }
    }

    /// Relate what a line was drawn between, or say why not.
    fn link(&self, from: End, to: End) {
        let Some(data) = LibraryView::get().peek_data() else {
            return;
        };
        match self.map.foresee(&data, from, to) {
            Some(Aimed { lands: true, .. }) => relate::draw(from, to),
            Some(Aimed { words, .. }) => {
                Toasts::get().show(Toast::new(words));
            }
            None => {}
        }
    }

    /// What is chosen, while the map still has it.
    fn current(&self) -> Option<Chosen> {
        self.held(*self.chosen.peek())
    }

    fn held(&self, chosen: Option<Chosen>) -> Option<Chosen> {
        match chosen? {
            Chosen::Place(end) => {
                self.scene.position(end.item().0)?;
                self.map.settled(end).map(Chosen::Place)
            }
            Chosen::Proposal(key) => {
                let drawn = self.scene.lines.iter().any(|line| line.key == key);
                drawn.then_some(Chosen::Proposal(key))
            }
        }
    }

    fn search_nothing(&self) {
        let (mut query, mut searching) = (self.query, self.searching);
        query.set_if_modified(String::new());
        searching.set_if_modified(false);
    }

    /// Draw what the app would relate, or stop drawing it, from now on.
    fn toggle_suggestions(&self) {
        let mut quiet = self.quiet;
        let suggestions = !*quiet.peek();
        quiet.set(suggestions);
        if cfg!(not(test))
            && let Err(err) = (Quiet { suggestions }).save()
        {
            tracing::warn!("suggestions of the map: {err}");
        }
    }

    /// Choose the collection `by` places after the chosen one.
    fn step_collection(&self, by: isize) {
        let now = match self.current() {
            Some(Chosen::Place(end)) => self.scene.position(end.item().0),
            _ => None,
        };
        if let Some(next) = stepped(now, by, self.scene.cards.len()) {
            self.go(End::whole(ItemId(self.scene.cards[next].key)));
        }
    }

    /// Choose the topic `by` places after the chosen one.
    fn step_topic(&self, by: isize) {
        let Some(Chosen::Place(end)) = self.current() else {
            return self.step_collection(by);
        };
        let Some(card) = self.map.position(end.item()) else {
            return;
        };
        let topics = &self.map.entries[card].topics;
        let now = end
            .topic
            .and_then(|topic| topics.iter().position(|(key, _)| *key == topic.0));
        if let Some(next) = stepped(now, by, topics.len()) {
            self.go(End {
                topic: Some(TopicId(topics[next].0)),
                ..end
            });
        }
    }

    /// Whether anything can be related to `item`.
    fn links(&self, item: ItemId) -> bool {
        self.map
            .position(item)
            .is_some_and(|card| self.map.entries[card].card.links)
    }

    /// The keys of what is chosen. Returns whether `e` was one of them.
    fn key(&self, e: &KeyboardEventData) -> bool {
        use freya::prelude::Key as Pressed;
        if e.modifiers.contains(Modifiers::ALT) {
            match &e.key {
                Pressed::Named(NamedKey::ArrowLeft) => self.step_collection(-1),
                Pressed::Named(NamedKey::ArrowRight) => self.step_collection(1),
                Pressed::Named(NamedKey::ArrowUp) => self.step_topic(-1),
                Pressed::Named(NamedKey::ArrowDown) => self.step_topic(1),
                _ => return false,
            }
            return true;
        }
        let Some(Chosen::Place(end)) = self.current() else {
            return false;
        };
        match &e.key {
            // A row or a button with the keyboard answers it by itself.
            Pressed::Named(NamedKey::Enter) if !on_a_control() => open(end),
            Pressed::Character(c) if c.eq_ignore_ascii_case("r") && e.modifiers.is_empty() => {
                if self.links(end.item()) {
                    relate::open(end);
                }
            }
            _ => return false,
        }
        true
    }

    /// How much of the stage the card of a phone covers.
    fn under_card(&self) -> f32 {
        if self.compact && self.current().is_some() {
            *self.card_height.peek()
        } else {
            0.0
        }
    }

    /// The map, to be exported.
    fn material(&self) -> Material {
        let related = match self.current() {
            Some(Chosen::Place(end)) => {
                let scene = self.map.scene(Some(end.item()));
                scene.unfolded.map(|card| {
                    let name = scene.cards[card].title.clone();
                    (Rc::new(scene), card, name)
                })
            }
            _ => None,
        };
        Material {
            name: tr!("map-export-collections"),
            whole: Rc::new(self.map.scene(None)),
            shown: (Rc::clone(&self.scene), self.nav.seen(self.under_card())),
            related,
        }
    }

    /// From picking part of the map out, a topic to its collection, from
    /// there to the whole map, and out of it.
    fn back(&self) {
        if self.area.is_on_now() {
            self.area.cancel();
            return;
        }
        let mut chosen = self.chosen;
        match self.current() {
            Some(Chosen::Place(end)) if end.topic.is_some() => {
                self.choose(End::whole(end.item()));
            }
            Some(_) => chosen.set(None),
            None if *self.searching.peek() || !self.query.peek().is_empty() => {
                self.search_nothing();
            }
            None => ModalController::get().close(),
        }
    }
}

/// Whether something that can be pressed has the keyboard.
pub(super) fn on_a_control() -> bool {
    let role = Platform::get()
        .current_window()
        .focused_accessibility_node
        .peek()
        .role();
    matches!(
        role,
        AccessibilityRole::Button | AccessibilityRole::Link | AccessibilityRole::Switch
    )
}

/// `by` places after `now` among `count`, around the ends.
fn stepped(now: Option<usize>, by: isize, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match now {
        None if by < 0 => last,
        None => 0,
        Some(at) => at.checked_add_signed(by).map_or(last, |next| next % count),
    })
}

/// Open a collection, at a topic when `end` is one.
fn open(end: End) {
    close_and(move || match end.topic {
        Some(topic) => crate::plugins::navigate::open(
            &collections::reference(end.item(), CollectionAnchor::Topic(topic)),
            Placement::Preferred,
        ),
        None => crate::flows::open(end.item()),
    });
}

/// Ask for a name and put a new collection on the map.
fn make() {
    Prompt {
        title: tr!("collections-new"),
        placeholder: tr!("collections-new-hint"),
        initial: String::new(),
        submit: tr!("collections-create"),
        allow_empty: false,
    }
    .open(|name| crate::screens::collections::create(name, |_| {}));
}

/// The screen.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Collections {
    pub(super) bottom_inset: f32,
    pub(super) left: Left,
    pub(super) tabs: MapTabs,
}

/// Width of the search in the header.
const SEARCH_WIDTH: f32 = 230.0;
/// Narrowest window whose header has room for the search and for the
/// names of its buttons.
const ROOMY: f32 = 1100.0;

impl Collections {
    /// Back, what this is, searching, tidying up and making a collection.
    fn header(&self, screen: &Screen, compact: bool, field: AccessibilityId) -> Rect {
        let placing = screen.placing.clone();
        let narrow = Platform::get().current_window().root_size.read().width < ROOMY;
        let mut searching = screen.searching;
        let nav = screen.nav.clone();
        let search = SearchField::new(screen.query, tr!("collections-map-search"))
            .a11y_id(field)
            .auto_focus(narrow)
            .on_change(move |_| nav.fit());
        let bar = rect()
            .width(Size::fill())
            .height(Size::px(if compact { HEADER_COMPACT } else { HEADER }))
            .padding((0.0, if compact { 8.0 } else { EDGE }))
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::Flex)
            .spacing(8.0);
        if narrow && *searching.read() {
            let screen = screen.clone();
            return bar
                .child(
                    IconButton::new(lucide::arrow_left(), tr!("map-search-close"))
                        .on_press(move |_| screen.search_nothing()),
                )
                .child(rect().width(Size::flex(1.0)).child(search));
        }
        bar.child(
            IconButton::new(lucide::arrow_left(), tr!("map-back"))
                .on_press(|_| ModalController::get().close()),
        )
        .child(
            rect()
                .width(Size::flex(1.0))
                .child(Text::new(tr!("map-title")).role(TextRole::Title))
                .child(
                    Text::new(tr!(
                        "collections-map-summary",
                        "collections" => screen.map.entries.len(),
                        "relations" => screen.map.lines.len(),
                    ))
                    .role(TextRole::Meta)
                    .lines(1),
                ),
        )
        .maybe_child((!compact).then(|| self.tabs.switch()).flatten())
        .maybe_child((!screen.map.entries.is_empty()).then(|| {
            if narrow {
                IconButton::new(lucide::search(), tr!("collections-map-search"))
                    .on_press(move |_| searching.set(true))
                    .into_element()
            } else {
                rect()
                    .width(Size::px(SEARCH_WIDTH))
                    .child(search)
                    .into_element()
            }
        }))
        .maybe_child((!screen.map.proposals.is_empty()).then(|| {
            let screen = screen.clone();
            let (icon, words) = if *screen.quiet.read() {
                (
                    lucide::lightbulb_off(),
                    tr!("collections-map-suggestions-show"),
                )
            } else {
                (lucide::lightbulb(), tr!("collections-map-suggestions-hide"))
            };
            IconButton::new(icon, words).on_press(move |_| screen.toggle_suggestions())
        }))
        .maybe_child((!screen.scene.cards.is_empty()).then(|| {
            let screen = screen.clone();
            IconButton::new(lucide::file_down(), tr!("map-export"))
                .enabled(!screen.area.is_on())
                .on_press(move |_| export::open(&screen.material(), screen.area))
        }))
        .child(if narrow {
            IconButton::new(lucide::layout_grid(), tr!("map-tidy"))
                .on_press(move |_| placing.tidy())
                .into_element()
        } else {
            Button::new(tr!("map-tidy"))
                .tonal()
                .icon(lucide::layout_grid())
                .on_press(move |_| placing.tidy())
                .into_element()
        })
        .child(if compact {
            IconButton::new(lucide::plus(), tr!("collections-new"))
                .on_press(|_| make())
                .into_element()
        } else {
            Button::new(tr!("collections-new"))
                .primary()
                .icon(lucide::plus())
                .on_press(|_| make())
                .into_element()
        })
    }
}

impl Component for Collections {
    #[sismo::function("map::collections_screen")]
    #[allow(clippy::too_many_lines, reason = "one screen, laid out in one place")]
    fn render(&self) -> impl IntoElement {
        let compact = width_class().is_compact();
        // Room for the minimap beside the map.
        let wide = width_class() == WidthClass::Expanded;
        let window = *Platform::get().current_window().root_size.read();
        let beats = crate::pulse::use_pulse(collections::changes());
        let left = Rc::clone(&self.left.0);
        let nav = use_navigator(left.borrow().collections.view());
        let placing = use_placing(MapId::Collections, &nav);
        let chosen = use_state(|| None::<Chosen>);
        let area = use_area();
        let picking = area.picking();
        let choosing = picking.is_some();
        let incoming = use_state(|| None);
        let card_height = use_state(|| 0.0f32);
        let query = use_state(String::new);
        let searching = use_state(|| false);
        // Tests run at once over one scratch folder.
        let quiet = use_state(|| cfg!(not(test)) && Quiet::load().suggestions);
        let field = use_a11y();
        let typing = use_focus(field);
        {
            let nav = nav.clone();
            use_side_effect(move || {
                left.borrow_mut().collections = LeftMap::of(&nav);
            });
        }
        let beats = use_reactive(&beats);
        let places = placing.clone();
        // What can be changed: asked again when a share is.
        let shares = crate::sync::use_sync();
        let looked_at = use_memo(move || {
            let shares = shares.read();
            let mut docs: Vec<ItemId> = shares
                .shares
                .iter()
                .filter(|share| !share.can_edit)
                .flat_map(|share| share.docs.iter().copied())
                .collect();
            docs.sort_unstable();
            docs
        });
        let map = use_memo(move || {
            beats.read();
            looked_at.read();
            places.watch();
            Rc::new(
                LibraryView::get()
                    .data()
                    .map(|data| CollectionMap::of(&data))
                    .unwrap_or_default(),
            )
        });
        let found = use_memo(move || {
            map.read();
            let data = LibraryView::get().data()?;
            having(&collections::all(&data), &data, &query.read()).map(Rc::new)
        });
        let map = Rc::clone(&map.read());
        let mut seen = Seen {
            open: None,
            found: found.read().clone(),
            quiet: *quiet.read(),
        };
        // What was chosen may have left the map since.
        let selected = match *chosen.read() {
            _ if choosing => None,
            Some(Chosen::Place(end)) if seen.has(end.item()) => map.settled(end),
            _ => None,
        };
        seen.open = selected.map(End::item);
        let scenes = use_hook(|| Rc::new(RefCell::new(Scenes::default())));
        let scene = scenes.borrow_mut().of(&map, &seen);
        let screen = Screen {
            map,
            scene,
            compact,
            nav: nav.clone(),
            placing,
            chosen,
            area,
            card_height,
            query,
            searching,
            quiet,
        };
        let scene = &screen.scene;
        let now = *chosen.read();
        let proposal = match now {
            Some(Chosen::Proposal(_)) if !choosing => match screen.held(now) {
                Some(Chosen::Proposal(key)) => screen.map.proposal(key).cloned(),
                _ => None,
            },
            _ => None,
        };
        let lit = proposal.as_ref().map(|proposal| {
            Rc::new(
                [proposal.a, proposal.b]
                    .iter()
                    .filter_map(|id| scene.position(id.0))
                    .collect::<HashSet<usize>>(),
            )
        });
        let carded = selected.is_some() || proposal.is_some();

        let edge = if compact { EDGE_COMPACT } else { EDGE };
        let bottom = edge + self.bottom_inset;
        let covered = match (compact, carded) {
            _ if choosing => (0.0, 0.0, 0.0, bottom + area_bar(compact)),
            (true, true) => (0.0, 0.0, 0.0, *card_height.read()),
            (_, false) if !wide => (0.0, 0.0, 0.0, bottom + FOOT_COMPACT),
            (false, true) if !wide => (0.0, 0.0, CARD_WIDTH + edge, 0.0),
            (_, card) => around_minimap(
                &scene.extent(),
                window,
                if card { CARD_WIDTH + edge } else { 0.0 },
                edge,
            ),
        };
        let empty = screen.map.entries.is_empty();
        let body: Element = if empty {
            EmptyState::new(lucide::layers(), tr!("collections-none-title"))
                .body(tr!("collections-none-body"))
                .action(
                    Button::new(tr!("collections-new"))
                        .primary()
                        .icon(lucide::plus())
                        .on_press(|_| make()),
                )
                .into_element()
        } else {
            let done = screen.clone();
            let aimed = Rc::clone(&screen.map);
            Stage {
                scene: Rc::clone(scene),
                nav: nav.clone(),
                selected: selected.map(spot_of),
                lit,
                covered,
                incoming,
                handle_hint: tr!("collections-map-handle-hint"),
                row_hint: if compact {
                    String::new()
                } else {
                    tr!("collections-map-row-hint")
                },
                on_aim: Some(Callback::new(move |(from, to)| {
                    let data = LibraryView::get().peek_data()?;
                    aimed.foresee(&data, end_of(from), end_of(to))
                })),
                picking,
                on_do: EventHandler::new(move |did| done.done(did)),
            }
            .into_element()
        };
        let over = || rect().layer(Layer::Relative(10));
        let card: Option<Element> = proposal
            .map(|proposal| {
                ProposalCard {
                    screen: screen.clone(),
                    proposal,
                    bottom_inset: self.bottom_inset,
                    height: card_height,
                }
                .into_element()
            })
            .or_else(|| {
                selected.map(|end| {
                    Details {
                        screen: screen.clone(),
                        end,
                        bottom_inset: self.bottom_inset,
                        height: card_height,
                    }
                    .into_element()
                })
            });

        // A sheet or a menu over the map has the keys, also the one that
        // is closing it: by the time the map hears it, it is gone.
        let covered = ModalController::get().depth() > 1;
        let keys = screen.clone();
        let fit = nav.clone();
        rect()
            .expanded()
            .content(Content::Flex)
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                if covered || ModalController::get().depth() > 1 {
                    return;
                }
                match &e.key {
                    freya::prelude::Key::Named(NamedKey::Escape | NamedKey::BrowserBack) => {
                        e.stop_propagation();
                        keys.back();
                    }
                    freya::prelude::Key::Named(NamedKey::Enter)
                        if keys.area.is_on_now() && !on_a_control() =>
                    {
                        keys.area.finish(|| keys.material());
                    }
                    _ if typing.peek().is_focused() => {}
                    key => {
                        if keys.area.is_on_now() || !keys.key(&e) {
                            keys.nav.key(key);
                        }
                    }
                }
            })
            .child(self.header(&screen, compact, field))
            .maybe_child(compact.then(|| self.tabs.row()).flatten())
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::flex(1.0))
                    .overflow(Overflow::Clip)
                    .child(rect().expanded().child(body))
                    .maybe_child((!empty && scene.cards.is_empty()).then(|| {
                        nothing_found(window.width, tr!("collections-map-search-nothing"))
                            .layer(Layer::Relative(10))
                    }))
                    .maybe_child((!empty && wide).then(|| {
                        over()
                            .position(Position::new_absolute().left(edge).bottom(bottom))
                            .spacing(12.0)
                            .width(Size::px(MINIMAP.0))
                            .child(Minimap {
                                scene: Rc::clone(scene),
                                nav: nav.clone(),
                            })
                            .child(ZoomBar { nav: nav.clone() })
                    }))
                    .maybe_child((!empty && choosing).then(|| {
                        let screen = screen.clone();
                        area_at(compact, window.width, edge, bottom)
                            .layer(Layer::Relative(10))
                            .child(AreaBar {
                                area,
                                compact,
                                on_done: EventHandler::new(move |()| {
                                    area.finish(|| screen.material());
                                }),
                            })
                    }))
                    .maybe_child((!empty && !wide && !carded && !choosing).then(|| {
                        over()
                            .position(Position::new_absolute().right(edge).bottom(bottom))
                            .child(
                                panel().child(
                                    IconButton::new(lucide::maximize(), tr!("map-fit"))
                                        .size(FOOT_COMPACT)
                                        .on_press(move |_| fit.fit()),
                                ),
                            )
                    }))
                    .maybe_child(card.map(|card| {
                        over()
                            .maybe(compact, |r| r.width(Size::px(window.width)))
                            .position(if compact {
                                Position::new_absolute().left(0.0).bottom(0.0)
                            } else {
                                Position::new_absolute().right(edge).top(12.0)
                            })
                            .child(card)
                    })),
            )
    }
}

/// The head of a card: what it is about, and closing it.
fn card_head(title: String, caption: Option<String>, mut chosen: State<Option<Chosen>>) -> Rect {
    rect()
        .width(Size::fill())
        .horizontal()
        .content(Content::Flex)
        .child(
            rect()
                .width(Size::flex(1.0))
                .spacing(2.0)
                .child(Text::new(title).role(TextRole::Title).lines(2))
                .maybe_child(caption.map(|words| Text::new(words).role(TextRole::Meta).lines(1))),
        )
        .child(
            IconButton::new(lucide::x(), tr!("common-close"))
                .size(32.0)
                .on_press(move |_| chosen.set(None)),
        )
}

/// Two collections the app would join.
#[derive(Clone, PartialEq)]
struct ProposalCard {
    screen: Screen,
    proposal: Proposal,
    bottom_inset: f32,
    height: State<f32>,
}

impl Component for ProposalCard {
    #[sismo::function("map::proposal")]
    fn render(&self) -> impl IntoElement {
        side_card(self.bottom_inset, self.height)
            .child(card_head(
                tr!("collections-proposed-title"),
                None,
                self.screen.chosen,
            ))
            .child(Proposed {
                proposal: self.proposal.clone(),
                from: None,
            })
    }
}

/// The card of the chosen collection or topic.
#[derive(Clone, PartialEq)]
struct Details {
    screen: Screen,
    end: End,
    bottom_inset: f32,
    height: State<f32>,
}

impl Details {
    /// `line` in words; pressing it changes it, or goes to its other end
    /// when it can only be read.
    fn line(&self, data: &LibraryData, line: &relations::Line, words: String) -> ListRow {
        let relation = &line.relation;
        let there = if relation.from.item() == self.end.item() {
            relation.to
        } else {
            relation.from
        };
        let own = self.screen.map.owns(line.keeper);
        let (screen, line) = (self.screen.clone(), line.clone());
        let row = if self.end.topic.is_some() {
            ListRow::new(relate::full_name(data, there))
                .subtitle(words)
                .kind(lucide::layers(), color_of(Some(data), there.item()))
        } else {
            ListRow::new(words).dense(true)
        };
        row.chevron().on_press(move |_| {
            if own {
                relate::edit_line(&line);
            } else {
                screen.go(there);
            }
        })
    }

    fn boxed(line: &relations::Line, row: ListRow) -> Element {
        rect()
            .key(line.relation.id)
            .width(Size::fill())
            .corner_radius(tokens::radius::MD)
            .background(palette().s2)
            .child(row)
            .into_element()
    }

    /// The relations of a topic.
    fn of_topic(&self, data: &LibraryData) -> Vec<Element> {
        self.screen
            .map
            .lines
            .iter()
            .filter(|line| [line.relation.from, line.relation.to].contains(&self.end))
            .map(|line| {
                let words = relate::sentence(data, &line.relation);
                Self::boxed(line, self.line(data, line, words))
            })
            .collect()
    }

    /// The relations of a collection, by the one they join it to; the
    /// most related first.
    fn by_collection(&self, data: &LibraryData) -> Vec<Element> {
        let map = &self.screen.map;
        let item = self.end.item();
        let mut groups: Vec<(ItemId, &[usize])> = map
            .pairs
            .iter()
            .filter_map(|pair| {
                let relation = &map.lines[pair[0]].relation;
                let ends = (relation.from.item(), relation.to.item());
                let there = match ends {
                    (a, b) if a == item => b,
                    (a, b) if b == item => a,
                    _ => return None,
                };
                Some((there, pair.as_slice()))
            })
            .collect();
        groups.sort_by_key(|(_, lines)| std::cmp::Reverse(lines.len()));
        groups
            .into_iter()
            .map(|(there, lines)| {
                let screen = self.screen.clone();
                let head = ListRow::new(relate::name_of(data, there))
                    .dense(true)
                    .leading(Leading::Element(dot(color_of(Some(data), there))))
                    .meta(lines.len().to_string())
                    .on_press(move |_| screen.go(End::whole(there)));
                let rows = lines.iter().map(|&line| {
                    let line = &map.lines[line];
                    let words = relate::sentence_seen(data, &line.relation, item);
                    Self::boxed(line, self.line(data, line, words))
                });
                rect()
                    .key(there)
                    .width(Size::fill())
                    .spacing(6.0)
                    .child(head)
                    .children(rows)
                    .into_element()
            })
            .collect()
    }

    /// The topics of the collection, to choose one without the map.
    fn topics(&self) -> Vec<Element> {
        let map = &self.screen.map;
        let Some(card) = map.position(self.end.item()) else {
            return Vec::new();
        };
        map.entries[card]
            .topics
            .iter()
            .enumerate()
            .map(|(row, (key, name))| {
                let at = scene::End {
                    card,
                    row: Some(row),
                };
                let count = map
                    .joins
                    .iter()
                    .filter(|join| join.from == at || join.to == at)
                    .count();
                let screen = self.screen.clone();
                let end = End {
                    topic: Some(TopicId(*key)),
                    ..self.end
                };
                let row = ListRow::new(name.clone()).key(*key).dense(true);
                let row = if count > 0 {
                    row.meta(count.to_string())
                } else {
                    row
                };
                row.on_press(move |_| screen.go(end)).into_element()
            })
            .collect()
    }
}

/// The colour of a collection beside its name.
fn dot(color: Color) -> Element {
    rect()
        .width(Size::px(10.0))
        .height(Size::px(10.0))
        .corner_radius(5.0)
        .background(color)
        .into_element()
}

impl Component for Details {
    #[sismo::function("map::collection_details")]
    fn render(&self) -> impl IntoElement {
        let window = *Platform::get().current_window().root_size.read();
        let mut content = use_state(|| 0.0f32);
        let (end, item) = (self.end, self.end.item());
        let Some(data) = LibraryView::get().data() else {
            return rect();
        };
        let held = collections::get(item);
        let caption = end.topic.map_or_else(
            || page::counts(&held),
            |topic| {
                tr!(
                    "collections-map-topic-of",
                    "name" => relate::name_of(&data, item),
                    "pieces" => held.pieces_in(Some(topic)).count(),
                )
            },
        );
        let (rows, topics) = if end.topic.is_some() {
            (self.of_topic(&data), Vec::new())
        } else {
            (self.by_collection(&data), self.topics())
        };
        let compact = width_class().is_compact();
        let most = if compact {
            window.height * 0.3
        } else {
            (window.height - 420.0).max(120.0)
        };
        let shown = (*content.read()).min(most);
        let button = |button: Button, run: Box<dyn Fn()>| {
            rect().width(Size::flex(1.0)).child(
                button
                    .full_width()
                    .on_press(move |_: Event<PressEventData>| run()),
            )
        };
        let none = rows.is_empty();
        let relations = if none {
            Text::new(tr!("collections-unrelated-title"))
                .role(TextRole::Meta)
                .into_element()
        } else {
            Section::new(tr!("collections-relations"))
                .child(rect().width(Size::fill()).spacing(8.0).children(rows))
                .into_element()
        };
        let whole = self.screen.clone();
        side_card(self.bottom_inset, self.height)
            .child(card_head(
                relate::short_name(&data, end),
                Some(caption),
                self.screen.chosen,
            ))
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::Flex)
                    .spacing(8.0)
                    .child(button(
                        Button::new(tr!("common-open")).primary(),
                        Box::new(move || open(end)),
                    ))
                    .maybe_child(self.screen.links(item).then(|| {
                        button(
                            Button::new(tr!("collections-relate-with")).tonal(),
                            Box::new(move || relate::open(end)),
                        )
                    })),
            )
            .child(
                ScrollView::new()
                    .width(Size::fill())
                    .height(Size::px(shown))
                    .child(ScrollContent::new(
                        rect()
                            .width(Size::fill())
                            .spacing(16.0)
                            .on_sized(move |e: Event<SizedEventData>| {
                                content.set_if_modified(e.area.height());
                            })
                            .child(relations)
                            .maybe_child((!topics.is_empty()).then(|| {
                                Section::new(tr!("collections-map-topics"))
                                    .child(rect().width(Size::fill()).children(topics))
                            })),
                    )),
            )
            .maybe_child(end.topic.is_some().then(|| {
                ListRow::new(tr!("collections-map-whole"))
                    .dense(true)
                    .icon(lucide::chevron_left())
                    .on_press(move |_| whole.choose(End::whole(item)))
            }))
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::collections::{Phrase, Relation, RelationId};

    const fn id(n: u16) -> ItemId {
        let [a, b] = n.to_be_bytes();
        ItemId([a, b, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7])
    }

    /// `count` collections of `topics` topics each.
    fn many(count: u16, topics: usize) -> Vec<(ItemId, Collection)> {
        (0..count)
            .map(|n| {
                let mut held = Collection::default();
                for t in 0..topics {
                    held.topic_named(&format!("Topic {t}"), 0);
                }
                (id(n), held)
            })
            .collect()
    }

    fn end(all: &[(ItemId, Collection)], card: usize, topic: Option<usize>) -> End {
        End {
            topic: topic.map(|t| all[card].1.topics[t].id),
            ..End::whole(all[card].0)
        }
    }

    fn join(all: &mut [(ItemId, Collection)], from: End, to: End) {
        let made: usize = all.iter().map(|(_, held)| held.relations.len()).sum();
        let mut key = [9; 16];
        key[..8].copy_from_slice(&(made as u64).to_be_bytes());
        let keeper = all.iter_mut().find(|(id, _)| *id == from.item());
        keeper.expect("its keeper").1.relations.push(Relation {
            id: RelationId(key),
            from,
            to,
            phrase: Phrase::UsedIn,
            arrow: true,
            created_at: made as u64,
        });
    }

    fn built(
        all: &[(ItemId, Collection)],
        own: &[bool],
        proposals: Vec<Proposal>,
    ) -> CollectionMap {
        let all: Vec<_> = all
            .iter()
            .map(|(id, held)| (*id, Arc::new(held.clone())))
            .collect();
        CollectionMap::build(
            &LibraryData::default(),
            &all,
            own,
            &HashMap::new(),
            Arc::new(proposals),
        )
    }

    #[test]
    fn a_pair_is_one_line_until_one_of_its_ends_is_chosen() {
        let mut all = many(3, 7);
        let (whole, last) = (end(&all, 0, None), end(&all, 0, Some(6)));
        let (other, first) = (end(&all, 1, None), end(&all, 1, Some(0)));
        // Both ways, whole and by topic, are counted together.
        join(&mut all, whole, other);
        join(&mut all, first, last);
        let third = end(&all, 2, Some(3));
        join(&mut all, first, third);
        let map = built(&all, &[true; 3], Vec::new());

        let rest = map.scene(None);
        assert_eq!(rest.lines.len(), 2);
        let line = &rest.lines[0];
        assert_eq!((line.stroke, line.arrow), (Stroke::Bundle, false));
        assert_eq!(
            line.label.as_deref(),
            Some(&*tr!("collections-over-many", "count" => 2))
        );
        assert_eq!((line.from.row, line.to.row), (None, None));
        assert_eq!(map.bundle(line.key).map(<[usize]>::len), Some(2));
        // The one with a single relation keeps what it says and its rows.
        let single = &rest.lines[1];
        assert_eq!((single.stroke, single.arrow), (Stroke::Plain, true));
        assert_eq!((single.from.row, single.to.row), (Some(0), Some(0)));

        // Of the one that is not chosen, only the pair is opened.
        let opened = map.scene(Some(all[0].0));
        let strokes: Vec<_> = opened.lines.iter().map(|l| l.stroke).collect();
        assert_eq!(strokes, [Stroke::Opened, Stroke::Opened, Stroke::Plain]);
        assert!(opened.lines.iter().all(|line| line.sideways));
        assert_eq!(opened.unfolded, Some(0));
        assert_eq!(opened.cards[0].rows.len(), 7);
        assert_eq!((opened.cards[1].rows.len(), opened.cards[1].more), (5, 2));
        // No card moves, and the map takes the same room.
        for (a, b) in rest.cards.iter().zip(&opened.cards) {
            assert_eq!(a.corner, b.corner);
        }
        assert_eq!(rest.extent(), opened.extent());
    }

    #[test]
    fn lines_of_topics_out_of_sight_end_at_the_last_row() {
        let mut all = many(2, 8);
        for topic in 0..7 {
            let (from, to) = (end(&all, 0, Some(topic)), end(&all, 1, Some(7)));
            join(&mut all, from, to);
        }
        let map = built(&all, &[true; 2], Vec::new());
        // From the other side, the first card stays closed.
        let scene = map.scene(Some(all[1].0));
        let rows: Vec<_> = scene.lines.iter().map(|line| line.from.row).collect();
        assert_eq!(rows, [0, 1, 2, 3, 4, 5, 5].map(Some));
        assert_eq!(scene.cards[0].more, 3);
        // The related topic comes first there, whatever its order was.
        assert_eq!(scene.lines[0].to.row, Some(0));
        assert_eq!(scene.cards[1].rows[0].0, all[1].1.topics[7].id.0);
    }

    #[test]
    fn a_search_leaves_what_has_it_where_it_was() {
        let mut all = many(3, 2);
        let (from, to) = (end(&all, 0, None), end(&all, 2, None));
        join(&mut all, from, to);
        all[1].1.topic_named("Perdón", 0);
        let map = built(&all, &[true; 3], Vec::new());
        let held: Vec<_> = all
            .iter()
            .map(|(id, held)| (*id, Arc::new(held.clone())))
            .collect();
        let found = |query: &str| having(&held, &LibraryData::default(), query);
        assert!(found("  ").is_none());
        assert_eq!(found("topic 1").map(|found| found.len()), Some(3));
        assert_eq!(found("nada").map(|found| found.len()), Some(0));

        let found = found("PERDON").expect("a search");
        assert_eq!(found, Found::from([(id(1), 0)]));
        let seen = Seen {
            found: Some(Rc::new(found)),
            ..Seen::default()
        };
        let (scene, whole) = (seen.of(&map), map.scene(None));
        assert_eq!(scene.cards.len(), 1);
        assert_eq!(scene.cards[0], whole.cards[1]);
        assert!(scene.lines.is_empty());
    }

    #[test]
    fn what_goes_is_no_longer_chosen() {
        let all = many(2, 2);
        let map = built(&all, &[true; 2], Vec::new());
        let topic = end(&all, 0, Some(1));
        assert_eq!(map.settled(topic), Some(topic));
        let mut less = all.clone();
        less[0].1.topics.pop();
        let whole = Some(End::whole(all[0].0));
        assert_eq!(built(&less, &[true; 2], Vec::new()).settled(topic), whole);
        assert_eq!(built(&all[1..], &[true], Vec::new()).settled(topic), None);
    }

    #[test]
    fn what_a_line_would_do_is_said_before_letting_go() {
        let mut all = many(3, 2);
        let (a, b) = (end(&all, 0, Some(0)), end(&all, 1, Some(0)));
        join(&mut all, a, b);
        let map = built(&all, &[true, false, false], Vec::new());
        let data = LibraryData::default();
        let lands = |from, to| map.foresee(&data, from, to).map(|aimed| aimed.lands);
        assert_eq!(lands(a, end(&all, 1, Some(1))), Some(true));
        // There already, drawn from either side: it opens.
        let words = map.foresee(&data, b, a).map(|aimed| aimed.words);
        assert_eq!(
            words,
            Some(tr!("collections-map-drop-existing", "name" => relate::short_name(&data, a)))
        );
        assert_eq!(lands(a, end(&all, 0, Some(1))), Some(false));
        assert_eq!(lands(a, end(&all, 0, None)), Some(false));
        assert_eq!(lands(end(&all, 0, None), a), None);
        // Between two that can only be read there is nowhere to keep it.
        assert_eq!(lands(b, end(&all, 2, None)), Some(false));
        assert!(map.entries.iter().all(|entry| entry.card.links));
        let read_only = built(&all, &[false; 3], Vec::new());
        assert!(read_only.entries.iter().all(|entry| !entry.card.links));
    }

    /// Generous: a frame is drawn from what this leaves worked out.
    #[test]
    fn a_large_map_is_set_out_once_and_drawn_cheaply() {
        let mut all = many(200, 12);
        for n in 0..800 {
            let (a, b) = (n % 200, (n * 7 + 1 + n / 200) % 200);
            if a != b {
                let (from, to) = (end(&all, a, Some(n % 12)), end(&all, b, Some(n % 5)));
                join(&mut all, from, to);
            }
        }
        let start = Instant::now();
        let map = Rc::new(built(&all, &[true; 200], Vec::new()));
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
        let mut scenes = Scenes::default();
        let start = Instant::now();
        let rest = scenes.of(&map, &Seen::default());
        let open = scenes.of(
            &map,
            &Seen {
                open: Some(all[3].0),
                ..Seen::default()
            },
        );
        assert!(
            start.elapsed() < Duration::from_millis(500),
            "{:?}",
            start.elapsed()
        );
        assert!(rest.lines.len() <= open.lines.len());
        // Asked again on every render, it is the same one.
        assert!(Rc::ptr_eq(
            &open,
            &scenes.of(
                &map,
                &Seen {
                    open: Some(all[3].0),
                    ..Seen::default()
                }
            )
        ));
    }

    #[test]
    fn stepping_goes_around() {
        assert_eq!(stepped(None, 1, 3), Some(0));
        assert_eq!(stepped(None, -1, 3), Some(2));
        assert_eq!(stepped(Some(2), 1, 3), Some(0));
        assert_eq!(stepped(Some(0), -1, 3), Some(2));
        assert_eq!(stepped(None, 1, 0), None);
    }
}
