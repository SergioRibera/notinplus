//! The collections of the library as a map: their topics, the lines the
//! user drew between them and the ones the app proposes.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use freya::icons::lucide;
use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Button, EmptyState, IconButton, ListRow, ModalController, ScrollContent, Section, Text,
    TextRole, WidthClass, tokens, width_class,
};

use super::documents::{
    CARD_WIDTH, EDGE, EDGE_COMPACT, FOOT_COMPACT, around_minimap, close_and, side_card,
};
use super::layout::{self, Input};
use super::placing::{Placing, use_placing};
use super::scene::{Card, End, Key, Line, Scene, Stroke};
use super::stage::{Did, MINIMAP, Minimap, Navigator, Stage, ZoomBar, panel, use_navigator};
use super::{HEADER, HEADER_COMPACT, Left, LeftMap, MapTabs};
use crate::collections::relations;
use crate::collections::suggest::{self, Proposal};
use crate::collections::{self, Collection, TopicId};
use crate::library::places::{self, MapId};
use crate::library::{ItemId, LibraryData};
use crate::screens::collections::prompt::Prompt;
use crate::screens::collections::relate::{self, Proposed};
use crate::screens::collections::{color_of, page};
use crate::state::LibraryView;

/// What a card or a line of the map was opened as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Chosen {
    Collection(ItemId),
    /// The proposal whose line has this key.
    Proposal(Key),
}

/// The key of the line that proposes joining two collections.
fn proposal_key(proposal: &Proposal) -> Key {
    std::array::from_fn(|i| proposal.a.0[i] ^ proposal.b.0[i])
}

/// The collections set out, and what its lines stand for.
#[derive(Clone, Debug, Default, PartialEq)]
struct CollectionMap {
    scene: Rc<Scene>,
    corners: Vec<(Key, (f32, f32))>,
    lines: Vec<relations::Line>,
    proposals: Arc<Vec<Proposal>>,
}

impl CollectionMap {
    #[sismo::function("map::collections_of")]
    fn of(data: &Arc<LibraryData>) -> Self {
        let all = collections::all(data);
        let places = places::of(MapId::Collections).into_iter().collect();
        Self::build(data, &all, &places, suggest::proposals(data))
    }

    fn build(
        data: &LibraryData,
        all: &[(ItemId, Arc<Collection>)],
        places: &HashMap<Key, (f32, f32)>,
        proposals: Arc<Vec<Proposal>>,
    ) -> Self {
        let lines = relations::lines(all);
        let end = |end: collections::End| {
            let card = all.iter().position(|(id, _)| *id == end.item())?;
            let row = end
                .topic
                .and_then(|topic| all[card].1.topics.iter().position(|t| t.id == topic));
            Some(End { card, row })
        };
        let drawn: Vec<Line> = lines
            .iter()
            .filter_map(|line| {
                let words = relate::over_line(&line.relation.phrase);
                let invite = words.is_none();
                Some(Line {
                    key: line.relation.id.0,
                    from: end(line.relation.from)?,
                    to: end(line.relation.to)?,
                    stroke: Stroke::Plain,
                    arrow: line.relation.arrow,
                    label: words.or_else(|| {
                        crate::sync::can_edit(line.keeper).then(|| tr!("collections-over-none"))
                    }),
                    labelled: true,
                    invite,
                })
            })
            .collect();
        let sizes: Vec<(f32, f32)> = all
            .iter()
            .map(|(_, held)| Card::size(held.topics.len()))
            .collect();
        let corners = layout::arrange(Input {
            sizes: &sizes,
            lines: &drawn
                .iter()
                .map(|line| (line.from.card, line.to.card))
                .collect::<Vec<_>>(),
            placed: &all
                .iter()
                .map(|(id, _)| places.get(&id.0).copied())
                .collect::<Vec<_>>(),
            gaps: layout::Gaps::WORDED,
        })
        .corners;
        let cards = all
            .iter()
            .zip(&corners)
            .map(|((id, held), corner)| Card {
                key: id.0,
                corner: *corner,
                title: data.item(*id).map(|i| i.name.clone()).unwrap_or_default(),
                caption: tr!("collections-piece-count", "count" => held.pieces.len()),
                detail: None,
                icon: lucide::layers(),
                tint: color_of(Some(data), *id),
                rows: held
                    .topics
                    .iter()
                    .map(|topic| (topic.id.0, topic.name.clone()))
                    .collect(),
            })
            .collect();
        let proposed = proposals.iter().filter_map(|proposal| {
            Some(Line {
                key: proposal_key(proposal),
                from: end(collections::End::whole(proposal.a))?,
                to: end(collections::End::whole(proposal.b))?,
                stroke: Stroke::Proposed,
                arrow: false,
                label: Some(tr!(
                    "collections-over-proposed",
                    "why" => relate::in_short(proposal),
                )),
                labelled: true,
                invite: false,
            })
        });
        Self {
            scene: Rc::new(Scene {
                cards,
                lines: drawn.iter().cloned().chain(proposed).collect(),
                groups: Vec::new(),
            }),
            corners: all.iter().map(|(id, _)| id.0).zip(corners).collect(),
            lines,
            proposals,
        }
    }

    fn proposal(&self, key: Key) -> Option<&Proposal> {
        self.proposals.iter().find(|p| proposal_key(p) == key)
    }
}

/// Everything the parts of the screen share.
#[derive(Clone)]
struct Screen {
    map: Rc<CollectionMap>,
    nav: Navigator,
    placing: Placing,
    chosen: State<Option<Chosen>>,
}

impl PartialEq for Screen {
    /// The map is worked out once per change, so the same one is the
    /// same place in memory; telling two apart by what they hold would
    /// walk every card.
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.map, &other.map)
            && self.nav == other.nav
            && self.placing == other.placing
            && self.chosen == other.chosen
    }
}

impl std::fmt::Debug for Screen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Screen")
            .field("collections", &self.map.scene.cards.len())
            .finish_non_exhaustive()
    }
}

impl Screen {
    /// Show the card of `id`, and the map around it.
    fn go(&self, id: ItemId) {
        let mut chosen = self.chosen;
        chosen.set_if_modified(Some(Chosen::Collection(id)));
        if let Some(card) = self.map.scene.position(id.0) {
            self.nav.reveal(self.map.scene.cards[card].area().center());
        }
    }

    fn done(&self, did: Did) {
        let mut chosen = self.chosen;
        match did {
            Did::Select(None) => {
                chosen.set_if_modified(None);
            }
            Did::Select(Some(key)) => {
                chosen.set_if_modified(Some(Chosen::Collection(ItemId(key))));
            }
            Did::Open(key) => close_and(|| crate::flows::open(ItemId(key))),
            Did::Place(key, corner) => self.placing.place(&self.map.corners, key, corner),
            Did::Link(from, to, row) => relate::draw(
                collections::End::whole(ItemId(from)),
                collections::End {
                    collection: to,
                    topic: row.map(TopicId),
                },
            ),
            Did::Line(key) => {
                let line = self.map.lines.iter().find(|l| l.relation.id.0 == key);
                if let Some(line) = line {
                    if crate::sync::can_edit(line.keeper) {
                        relate::edit_line(line);
                    }
                } else if self.map.proposal(key).is_some() {
                    chosen.set_if_modified(Some(Chosen::Proposal(key)));
                }
            }
        }
    }

    /// What is chosen, while the map still has it.
    fn current(&self) -> Option<Chosen> {
        let chosen = *self.chosen.peek();
        chosen.filter(|chosen| match chosen {
            Chosen::Collection(id) => self.map.scene.position(id.0).is_some(),
            Chosen::Proposal(key) => self.map.proposal(*key).is_some(),
        })
    }

    fn back(&self) {
        let mut chosen = self.chosen;
        if self.current().is_some() {
            chosen.set(None);
        } else {
            ModalController::get().close();
        }
    }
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

impl Collections {
    /// Back, what this is, tidying up and making a collection.
    fn header(&self, screen: &Screen, compact: bool) -> Rect {
        let placing = screen.placing.clone();
        let scene = &screen.map.scene;
        rect()
            .width(Size::fill())
            .height(Size::px(if compact { HEADER_COMPACT } else { HEADER }))
            .padding((0.0, if compact { 8.0 } else { EDGE }))
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::Flex)
            .spacing(8.0)
            .child(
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
                            "collections" => scene.cards.len(),
                            "relations" => screen.map.lines.len(),
                        ))
                        .role(TextRole::Meta)
                        .lines(1),
                    ),
            )
            .maybe_child((!compact).then(|| self.tabs.switch()).flatten())
            .child(if compact {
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
        let incoming = use_state(|| None);
        let card_height = use_state(|| 0.0f32);
        {
            let nav = nav.clone();
            use_side_effect(move || {
                left.borrow_mut().collections = LeftMap::of(&nav);
            });
        }
        let beats = use_reactive(&beats);
        let places = placing.clone();
        let map = use_memo(move || {
            beats.read();
            places.watch();
            Rc::new(
                LibraryView::get()
                    .data()
                    .map(|data| CollectionMap::of(&data))
                    .unwrap_or_default(),
            )
        });
        let screen = Screen {
            map: Rc::clone(&map.read()),
            nav: nav.clone(),
            placing,
            chosen,
        };
        let scene = &screen.map.scene;

        // What was chosen may have left the map since.
        let now = *chosen.read();
        let selected = match now {
            Some(Chosen::Collection(id)) => scene.position(id.0).map(|_| id),
            _ => None,
        };
        let proposal = match now {
            Some(Chosen::Proposal(key)) => screen.map.proposal(key).cloned(),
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
        let empty = scene.cards.is_empty();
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
            Stage {
                scene: Rc::clone(scene),
                nav: nav.clone(),
                selected: selected.map(|id| id.0),
                lit,
                covered,
                incoming,
                handle_hint: tr!("collections-map-handle-hint"),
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
                selected.map(|item| {
                    Details {
                        screen: screen.clone(),
                        item,
                        bottom_inset: self.bottom_inset,
                        height: card_height,
                    }
                    .into_element()
                })
            });

        let keys = screen.clone();
        let fit = nav.clone();
        rect()
            .expanded()
            .content(Content::Flex)
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                // A sheet or a menu over the map has the keys.
                if ModalController::get().depth() > 1 {
                    return;
                }
                match &e.key {
                    freya::prelude::Key::Named(NamedKey::Escape | NamedKey::BrowserBack) => {
                        e.stop_propagation();
                        keys.back();
                    }
                    freya::prelude::Key::Named(NamedKey::Enter) => {
                        if let Some(Chosen::Collection(id)) = keys.current() {
                            close_and(|| crate::flows::open(id));
                        }
                    }
                    key => {
                        keys.nav.key(key);
                    }
                }
            })
            .child(self.header(&screen, compact))
            .maybe_child(compact.then(|| self.tabs.row()).flatten())
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::flex(1.0))
                    .overflow(Overflow::Clip)
                    .child(rect().expanded().child(body))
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
                    .maybe_child((!empty && !wide && !carded).then(|| {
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

/// The card of the selected collection.
#[derive(Clone, PartialEq)]
struct Details {
    screen: Screen,
    item: ItemId,
    bottom_inset: f32,
    height: State<f32>,
}

impl Component for Details {
    #[sismo::function("map::collection_details")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let window = *Platform::get().current_window().root_size.read();
        let mut content = use_state(|| 0.0f32);
        let item = self.item;
        let Some(data) = LibraryView::get().data() else {
            return rect();
        };
        let name = data.item(item).map(|i| i.name.clone()).unwrap_or_default();
        let ties = relations::of(item, &collections::all(&data));
        let rows: Vec<Element> = ties
            .iter()
            .map(|tie| {
                let there = tie.there.item();
                let screen = self.screen.clone();
                rect()
                    .key(tie.line.relation.id)
                    .width(Size::fill())
                    .corner_radius(tokens::radius::MD)
                    .background(p.s2)
                    .child(
                        ListRow::new(data.item(there).map(|i| i.name.clone()).unwrap_or_default())
                            .subtitle(relate::sentence(&data, &tie.line.relation))
                            .kind(lucide::layers(), color_of(Some(&data), there))
                            .chevron()
                            .on_press(move |_| screen.go(there)),
                    )
                    .into_element()
            })
            .collect();
        let most = if width_class().is_compact() {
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
        side_card(self.bottom_inset, self.height)
            .child(card_head(
                name,
                Some(page::counts(&collections::get(item))),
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
                        Box::new(move || close_and(|| crate::flows::open(item))),
                    ))
                    .child(button(
                        Button::new(tr!("collections-relate-with")).tonal(),
                        Box::new(move || relate::open(collections::End::whole(item))),
                    )),
            )
            .child(if rows.is_empty() {
                Text::new(tr!("collections-unrelated-title"))
                    .role(TextRole::Meta)
                    .into_element()
            } else {
                ScrollView::new()
                    .width(Size::fill())
                    .height(Size::px(shown))
                    .child(ScrollContent::new(
                        rect()
                            .width(Size::fill())
                            .on_sized(move |e: Event<SizedEventData>| {
                                content.set_if_modified(e.area.height());
                            })
                            .child(
                                Section::new(tr!("collections-relations"))
                                    .child(rect().width(Size::fill()).spacing(8.0).children(rows)),
                            ),
                    ))
                    .into_element()
            })
    }
}
