//! The page of a collection: its pieces by topic.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use freya::prelude::*;
use notin_i18n::tr;
use notin_plugin::face::FaceContext;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Action, ActionEntry, Button, EmptyState, Icon, IconButton, Lazy, Segmented, Tag, TapExt, Text,
    TextRole, press_point, tokens,
};

use super::piece::{PieceCard, Taken};
use super::prompt::Prompt;
use super::relate::{self, Related};
use crate::collections::{self, Collection, CollectionAnchor, End, PieceId, TopicId};
use crate::library::ItemId;
use crate::plugins::builtin::collection::CollectionKind;
use crate::state::LibraryView;

/// Narrower than this the page is laid out for a phone.
const COMPACT: f32 = 560.0;
/// Widest the pieces read well.
const MAX_WIDTH: f32 = 920.0;
/// Height a piece holds until it is measured.
const PIECE_HINT: f32 = 96.0;

/// Ask for the name of a topic: a new one, or another for `now`.
pub fn name_topic(now: Option<String>, answer: impl Fn(String) + 'static) {
    let renaming = now.is_some();
    // The menu this comes from closes first.
    spawn_in_window(async move {
        Prompt {
            title: if renaming {
                tr!("collections-rename-topic")
            } else {
                tr!("collections-new-topic")
            },
            placeholder: tr!("collections-topic-placeholder"),
            initial: now.unwrap_or_default(),
            submit: if renaming {
                tr!("common-save")
            } else {
                tr!("collections-create")
            },
            allow_empty: false,
        }
        .open(answer);
    });
}

/// The page.
#[derive(Clone)]
pub struct CollectionPage {
    pub ctx: FaceContext<CollectionKind>,
}

impl std::fmt::Debug for CollectionPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CollectionPage")
            .field("doc", &self.ctx.doc)
            .finish_non_exhaustive()
    }
}

impl PartialEq for CollectionPage {
    fn eq(&self, other: &Self) -> bool {
        self.ctx.doc == other.ctx.doc && self.ctx.pane == other.ctx.pane
    }
}

/// Where the sections and pieces of the page are, in window coordinates,
/// and the one to bring into view.
#[derive(Clone, Default)]
struct Places {
    areas: Rc<RefCell<HashMap<CollectionAnchor, f32>>>,
    view_top: Rc<Cell<f32>>,
    wanted: Rc<Cell<Option<CollectionAnchor>>>,
}

impl Places {
    /// Scroll to the wanted place once it is laid out.
    fn settle(&self, mut scroll: ScrollController) {
        let Some(wanted) = self.wanted.get() else {
            return;
        };
        let Some(top) = self.areas.borrow().get(&wanted).copied() else {
            return;
        };
        self.wanted.set(None);
        let (_, y): (i32, i32) = scroll.into();
        #[expect(clippy::cast_possible_truncation, reason = "pixel offsets")]
        let delta = (top - self.view_top.get() - 24.0) as i32;
        scroll.scroll_to_y((y - delta).min(0));
    }

    /// `content`, reporting where it is as `anchor`.
    fn watch(
        &self,
        anchor: CollectionAnchor,
        scroll: ScrollController,
        content: impl IntoElement,
    ) -> Rect {
        let places = self.clone();
        rect()
            .width(Size::fill())
            .on_sized(move |e: Event<SizedEventData>| {
                places.areas.borrow_mut().insert(anchor, e.area.min_y());
                places.settle(scroll);
            })
            .child(content)
    }
}

/// The header of a topic: folds it, and its menu.
#[derive(Clone, PartialEq)]
struct SectionHeader {
    item: ItemId,
    topic: Option<TopicId>,
    name: String,
    count: usize,
    folded: State<HashSet<Option<TopicId>>>,
    can_edit: bool,
}

impl SectionHeader {
    fn menu(&self, topic: TopicId, at: CursorPoint) {
        use freya::icons::lucide;
        let (item, name) = (self.item, self.name.clone());
        let mut entries = vec![ActionEntry::Item(
            Action::closing(tr!("collections-cite-topic"), move || {
                let target = collections::reference(item, CollectionAnchor::Topic(topic));
                spawn_in_window(async move {
                    crate::cite::open(target, Area::new(at.to_f32(), Size2D::zero()));
                });
            })
            .icon(lucide::quote()),
        )];
        if self.can_edit {
            entries.extend([
                ActionEntry::Item(
                    Action::closing(tr!("collections-add"), move || {
                        spawn_in_window(async move { super::add::open(item, Some(topic)) });
                    })
                    .icon(lucide::plus()),
                ),
                ActionEntry::Item(
                    Action::closing(tr!("collections-relate-with"), move || {
                        let end = End {
                            topic: Some(topic),
                            ..End::whole(item)
                        };
                        spawn_in_window(async move { relate::open(end) });
                    })
                    .icon(lucide::waypoints()),
                ),
                ActionEntry::Item(
                    Action::closing(tr!("common-rename"), move || {
                        name_topic(Some(name.clone()), move |name| {
                            collections::edit(item, |c| {
                                if let Some(topic) = c.topics.iter_mut().find(|t| t.id == topic) {
                                    topic.name = name;
                                }
                            });
                        });
                    })
                    .icon(lucide::square_pen()),
                ),
                ActionEntry::Divider,
                ActionEntry::Item(
                    Action::closing(tr!("collections-remove-topic"), move || {
                        collections::edit(item, |c| c.remove_topic(topic));
                    })
                    .subtitle(tr!("collections-remove-topic-hint"))
                    .icon(lucide::trash_2())
                    .danger(),
                ),
            ]);
        }
        crate::actions::show(entries, at);
    }
}

impl Component for SectionHeader {
    #[sismo::function("collections::section_header")]
    fn render(&self) -> impl IntoElement {
        use freya::icons::lucide;
        let p = palette();
        let (topic, mut folded) = (self.topic, self.folded);
        let closed = folded.read().contains(&topic);
        let menu = self.clone();
        rect()
            .width(Size::fill())
            .height(Size::px(tokens::size::BUTTON))
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::Flex)
            .spacing(6.0)
            .child(
                rect()
                    .width(Size::flex(1.0))
                    .height(Size::fill())
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .content(Content::Flex)
                    .spacing(8.0)
                    .a11y_role(AccessibilityRole::Button)
                    .a11y_focusable(true)
                    .on_tap(move |_| {
                        let mut folded = folded.write();
                        if !folded.remove(&topic) {
                            folded.insert(topic);
                        }
                    })
                    .child(
                        Icon::new(if closed {
                            lucide::chevron_right()
                        } else {
                            lucide::chevron_down()
                        })
                        .size(tokens::size::ICON_SM)
                        .color(p.t2),
                    )
                    .child(
                        rect()
                            .width(Size::flex(1.0))
                            .child(Text::new(self.name.clone()).role(TextRole::Strong).lines(1)),
                    )
                    .child(Text::new(self.count.to_string()).role(TextRole::Meta)),
            )
            .maybe_child(topic.map(|topic| {
                IconButton::new(lucide::ellipsis(), tr!("collections-more"))
                    .size(tokens::size::BUTTON_SM)
                    .on_press(move |e: Event<PressEventData>| menu.menu(topic, press_point(&e)))
            }))
    }
}

/// The pieces of the page under the filter, by topic.
struct Pieces {
    item: ItemId,
    held: Arc<Collection>,
    filter: Option<Taken>,
    lit: Option<PieceId>,
    folded: State<HashSet<Option<TopicId>>>,
    can_edit: bool,
    places: Places,
    scroll: ScrollController,
}

impl Pieces {
    fn section(&self, topic: Option<TopicId>, name: Option<String>) -> Option<Element> {
        let pieces: Vec<_> = self
            .held
            .pieces_in(topic)
            .filter(|piece| self.filter.is_none_or(|taken| Taken::of(piece) == taken))
            .collect();
        if pieces.is_empty() && (topic.is_none() || self.filter.is_some()) {
            return None;
        }
        let count = pieces.len();
        let open = name.is_none() || !self.folded.read().contains(&topic);
        let cards = pieces.into_iter().filter(|_| open).map(|piece| {
            let lit = self.lit == Some(piece.id);
            self.places
                .watch(
                    CollectionAnchor::Piece(piece.id),
                    self.scroll,
                    Lazy::new(PieceCard {
                        item: self.item,
                        piece: piece.clone(),
                        lit,
                        can_edit: self.can_edit,
                    })
                    .height_hint(PIECE_HINT)
                    .recycle(true),
                )
                .key(piece.id)
                .into_element()
        });
        let section = rect()
            .width(Size::fill())
            .spacing(8.0)
            .maybe_child(name.map(|name| SectionHeader {
                item: self.item,
                topic,
                name,
                count,
                folded: self.folded,
                can_edit: self.can_edit,
            }))
            .children(cards)
            .maybe_child((count == 0).then(|| {
                rect()
                    .padding((0.0, 24.0, 8.0, 24.0))
                    .child(Text::new(tr!("collections-topic-empty")).role(TextRole::Hint))
            }));
        Some(match topic {
            Some(id) => self
                .places
                .watch(CollectionAnchor::Topic(id), self.scroll, section)
                .key(id)
                .into_element(),
            None => section.key("loose").into_element(),
        })
    }

    fn sections(&self) -> Vec<Element> {
        let named = !self.held.topics.is_empty();
        self.section(None, named.then(|| tr!("collections-no-topic")))
            .into_iter()
            .chain(
                self.held
                    .topics
                    .iter()
                    .filter_map(|topic| self.section(Some(topic.id), Some(topic.name.clone()))),
            )
            .collect()
    }
}

/// Todo and one chip per way of keeping the collection has.
fn filters(held: &Collection, mut filter: State<Option<Taken>>) -> Option<Element> {
    let present: Vec<Taken> = Taken::ALL
        .into_iter()
        .filter(|taken| held.pieces.iter().any(|p| Taken::of(p) == *taken))
        .collect();
    if present.len() < 2 {
        return None;
    }
    let now = *filter.read();
    Some(
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::wrap_spacing(6.0))
            .spacing(6.0)
            .child(
                Tag::new(tr!("collections-filter-all"))
                    .active(now.is_none())
                    .on_press(move |_| filter.set(None)),
            )
            .children(present.into_iter().map(|taken| {
                Tag::new(taken.label())
                    .active(now == Some(taken))
                    .on_press(move |_| filter.set(Some(taken)))
                    .into_element()
            }))
            .into_element(),
    )
}

/// "18 piezas, 2 temas".
#[must_use]
pub fn counts(held: &Collection) -> String {
    let pieces = tr!("collections-piece-count", "count" => held.pieces.len());
    if held.topics.is_empty() {
        return pieces;
    }
    format!(
        "{pieces}, {}",
        tr!("collections-topic-count", "count" => held.topics.len())
    )
}

/// Colour, name, what it holds and «Agregar».
fn header(item: ItemId, held: &Collection, compact: bool, can_edit: bool) -> Rect {
    let data = LibraryView::get().data();
    let name = data
        .as_ref()
        .and_then(|d| d.item(item).map(|i| i.name.clone()))
        .unwrap_or_default();
    let size = if compact { 40.0 } else { 52.0 };
    rect()
        .width(Size::fill())
        .horizontal()
        .cross_align(Alignment::Center)
        .content(Content::Flex)
        .spacing(14.0)
        .child(super::tile(super::color_of(data.as_deref(), item), size))
        .child(
            rect()
                .width(Size::flex(1.0))
                .spacing(2.0)
                .child(
                    Text::new(name)
                        .role(if compact {
                            TextRole::Title
                        } else {
                            TextRole::Heading
                        })
                        .lines(1),
                )
                .child(Text::new(counts(held)).role(TextRole::Meta)),
        )
        .maybe_child(can_edit.then(|| {
            Button::new(tr!("collections-add"))
                .primary()
                .icon(freya::icons::lucide::plus())
                .on_press(move |_| super::add::open(item, None))
        }))
}

impl Component for CollectionPage {
    #[sismo::function("collections::page")]
    fn render(&self) -> impl IntoElement {
        crate::pulse::use_pulse(collections::changes());
        let item = ItemId(self.ctx.doc.0);
        let held = collections::get(item);
        let can_edit = crate::sync::can_edit(item);
        let mut width = use_state(|| 0.0_f32);
        let filter = use_state(|| Option::<Taken>::None);
        let folded = use_state(HashSet::<Option<TopicId>>::new);
        let mut lit = use_state(|| Option::<PieceId>::None);
        // On a phone the relations take the place of the pieces.
        let mut relations = use_state(|| false);
        let scroll = use_scroll_controller(ScrollConfig::default);
        let places = use_hook(Places::default);
        self.ctx.use_jumps({
            let places = places.clone();
            let (mut filter, mut folded) = (filter, folded);
            move |anchor| {
                let topic = match anchor {
                    CollectionAnchor::Whole => return,
                    CollectionAnchor::Topic(id) => Some(id),
                    CollectionAnchor::Piece(id) => {
                        lit.set(Some(id));
                        let held = collections::get(item);
                        held.piece(id).and_then(|piece| held.topic_of(piece))
                    }
                };
                filter.set_if_modified(None);
                relations.set_if_modified(false);
                folded.write().remove(&topic);
                places.wanted.set(Some(anchor));
                places.settle(scroll);
            }
        });
        let compact = *width.read() < COMPACT;
        let pad = if compact { 16.0 } else { 32.0 };
        let sections = Pieces {
            item,
            held: Arc::clone(&held),
            filter: *filter.read(),
            lit: *lit.read(),
            folded,
            can_edit,
            places: places.clone(),
            scroll,
        }
        .sections();
        let empty = held.pieces.is_empty() && held.topics.is_empty();
        let related = LibraryView::get()
            .data()
            .map(|data| Related::of(item, &data));
        let on_relations = compact && *relations.read();
        let wide = related.as_ref().filter(|_| !compact);
        let content = rect()
            .width(Size::fill())
            .max_width(Size::px(MAX_WIDTH))
            .padding((if compact { 12.0 } else { 24.0 }, pad, 48.0, pad))
            .spacing(16.0)
            .child(header(item, &held, compact, can_edit))
            .maybe_child(wide.and_then(|related| related.chips(can_edit)))
            .maybe_child(wide.and_then(Related::banner))
            .maybe_child(compact.then(|| {
                Segmented::new(
                    [tr!("collections-pieces"), tr!("collections-relations")],
                    usize::from(on_relations),
                )
                .full_width()
                .on_select(move |i| relations.set(i == 1))
            }))
            .map(
                related.as_ref().filter(|_| on_relations),
                |content, related| content.child(related.column(can_edit)),
            )
            .maybe(!on_relations, |content| {
                content
                    .maybe_child(filters(&held, filter))
                    .children(sections)
                    .maybe_child(empty.then(|| {
                        EmptyState::new(
                            freya::icons::lucide::layers(),
                            tr!("collections-empty-title"),
                        )
                        .body(tr!("collections-empty-body"))
                    }))
                    .maybe_child((can_edit && !empty).then(|| {
                        Button::new(tr!("collections-new-topic"))
                            .ghost()
                            .icon(freya::icons::lucide::plus())
                            .on_press(move |_| {
                                name_topic(None, move |name| {
                                    collections::edit(item, |c| {
                                        c.topic_named(&name, crate::format::now());
                                    });
                                });
                            })
                    }))
            });
        rect()
            .expanded()
            .background(palette().bg)
            .on_sized(move |e: Event<SizedEventData>| {
                width.set_if_modified(e.area.width());
                places.view_top.set(e.area.min_y());
            })
            .child(
                ScrollView::new_controlled(scroll).expanded().child(
                    notin_ui_kit::ScrollContent::new(
                        rect()
                            .width(Size::fill())
                            .cross_align(Alignment::Center)
                            .child(content),
                    ),
                ),
            )
    }
}
