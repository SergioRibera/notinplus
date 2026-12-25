//! The collections half of Home: a card per collection with its topics
//! and the piece kept last.

use std::sync::Arc;

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Button, EmptyState, Icon, IconButton, Tag, TapExt, Text, TextRole, press_point, tokens,
    use_press_gesture, width_class,
};

use super::library::{CRUMBS, TOOL, sort_button};
use super::tabs::Tabs;
use crate::collections::{self, Collection, live};
use crate::library::{ItemId, LibraryData, ROOT_FOLDER};
use crate::screens::collections::relate::Related;
use crate::screens::collections::{color_of, tile};
use crate::settings::{SettingsStore, SortOrder};
use crate::state::LibraryView;

/// Characters of topic names a card fits before "+N".
const TOPIC_CHARS: usize = 30;

/// How the cards fit the width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollectionColumns {
    pub count: usize,
    pub card: f32,
    pub gap: f32,
    pub compact: bool,
}

impl CollectionColumns {
    #[must_use]
    pub fn fit(width: f32, compact: bool) -> Self {
        let gap = if compact { 12.0 } else { 16.0 };
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a small positive count"
        )]
        let count = (((width + gap) / (320.0 + gap)).floor() as usize).max(1);
        #[expect(clippy::cast_precision_loss, reason = "a small count")]
        let card = (gap.mul_add(-(count as f32 - 1.0), width) / count as f32).floor();
        Self {
            count,
            card,
            gap,
            compact,
        }
    }

    const fn card_height(self) -> f32 {
        if self.compact { 164.0 } else { 226.0 }
    }

    /// Height of a row, with the gap under it.
    #[must_use]
    pub fn row_height(self) -> f32 {
        self.card_height() + self.gap
    }

    /// Rows `cards` take, the one that makes a new collection included.
    #[must_use]
    pub const fn rows(self, cards: usize) -> usize {
        (cards + 1).div_ceil(self.count)
    }
}

/// The live collections in `sort` order.
#[must_use]
#[sismo::function("home::collections_list")]
pub fn list(data: &LibraryData, sort: SortOrder) -> Arc<Vec<ItemId>> {
    let mut all: Vec<ItemId> = collections::all(data)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    match sort {
        SortOrder::Modified => {
            all.sort_by_key(|id| std::cmp::Reverse(collections::touched_at(data, *id)));
        }
        SortOrder::Created => {
            all.sort_by_key(|id| std::cmp::Reverse(data.item(*id).map(|i| i.created_at)));
        }
        SortOrder::Name | SortOrder::Kind => {}
    }
    Arc::new(all)
}

/// The tabs and what acts on every collection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CollectionsBar;

impl CollectionsBar {
    #[must_use]
    pub const fn height(compact: bool) -> f32 {
        if compact {
            CRUMBS + 12.0 + TOOL
        } else {
            CRUMBS
        }
    }
}

impl Component for CollectionsBar {
    #[sismo::function("home::collections_bar")]
    fn render(&self) -> impl IntoElement {
        let sort = SettingsStore::get().read().library.sort;
        let area = use_state(Area::default);
        let compact = width_class().is_compact();
        let any = LibraryView::get()
            .data()
            .is_some_and(|data| data.live_items().any(|i| i.kind.is(collections::KIND)));
        let tabs = rect().height(Size::px(CRUMBS)).child(Tabs);
        let tools = rect()
            .horizontal()
            .height(Size::px(TOOL))
            .cross_align(Alignment::Center)
            .content(Content::Flex)
            .spacing(8.0)
            .maybe(compact, |r| r.width(Size::fill()))
            .child(sort_button(sort, area))
            .maybe(compact, |r| r.child(rect().width(Size::flex(1.0))))
            .maybe_child(any.then(|| {
                Button::new(if compact {
                    tr!("collections-map-short")
                } else {
                    tr!("collections-map")
                })
                .tonal()
                .small()
                .icon(freya::icons::lucide::waypoints())
                .on_press(|_| crate::screens::map::open_collections())
            }));
        if compact {
            rect()
                .width(Size::fill())
                .spacing(12.0)
                .child(tabs)
                .child(tools)
        } else {
            rect()
                .width(Size::fill())
                .height(Size::px(CRUMBS))
                .horizontal()
                .cross_align(Alignment::Center)
                .content(Content::Flex)
                .child(rect().width(Size::flex(1.0)).child(tabs))
                .child(tools)
        }
    }
}

/// A row of cards, the `row`-th.
#[derive(Clone, PartialEq)]
pub struct CollectionRow {
    pub data: Arc<LibraryData>,
    pub list: Arc<Vec<ItemId>>,
    pub columns: CollectionColumns,
    pub row: usize,
}

impl std::fmt::Debug for CollectionRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CollectionRow")
            .field("row", &self.row)
            .finish_non_exhaustive()
    }
}

impl Component for CollectionRow {
    #[sismo::function("home::collection_row")]
    fn render(&self) -> impl IntoElement {
        let columns = self.columns;
        let start = self.row * columns.count;
        let cards = (start..start + columns.count)
            .take_while(|i| *i <= self.list.len())
            .map(|i| {
                self.list.get(i).map_or_else(
                    || new_card(columns).key("new").into_element(),
                    |id| {
                        rect()
                            .key(id)
                            .child(CollectionCard {
                                data: Arc::clone(&self.data),
                                item: *id,
                                columns,
                            })
                            .into_element()
                    },
                )
            });
        rect().horizontal().spacing(columns.gap).children(cards)
    }
}

/// The dashed card that makes a collection.
fn new_card(columns: CollectionColumns) -> Rect {
    let p = palette();
    rect()
        .width(Size::px(columns.card))
        .height(Size::px(columns.card_height()))
        .corner_radius(tokens::radius::XL)
        .border(
            Border::new()
                .fill(p.line_strong)
                .width(1.0)
                .alignment(BorderAlignment::Inner),
        )
        .center()
        .spacing(6.0)
        .padding(16.0)
        .a11y_role(AccessibilityRole::Button)
        .a11y_focusable(true)
        .a11y_alt(tr!("collections-new"))
        .on_tap(|_| new_collection())
        .child(
            Icon::new(freya::icons::lucide::plus())
                .size(22.0)
                .color(p.t2),
        )
        .child(
            Text::new(tr!("collections-new"))
                .role(TextRole::Strong)
                .color(p.t2),
        )
        .child(
            Text::new(tr!("collections-new-card-hint"))
                .role(TextRole::Hint)
                .align(TextAlign::Center),
        )
}

/// Ask for a name, a colour and a place, and make it.
pub fn new_collection() {
    let entry = crate::plugins::catalog()
        .entries()
        .into_iter()
        .find(|e| e.kind == collections::KIND);
    if let Some(entry) = entry {
        crate::flows::create::run(
            entry,
            crate::flows::create::Context {
                folder: ROOT_FOLDER,
                ..crate::flows::create::Context::default()
            },
        );
    }
}

#[derive(Clone, PartialEq)]
struct CollectionCard {
    data: Arc<LibraryData>,
    item: ItemId,
    columns: CollectionColumns,
}

impl CollectionCard {
    /// The first topics, and how many more there are.
    fn topics(held: &Collection) -> Rect {
        let mut room = TOPIC_CHARS;
        let fits = held
            .topics
            .iter()
            .take_while(|topic| {
                let left = room.checked_sub(topic.name.chars().count());
                room = left.unwrap_or(0);
                left.is_some()
            })
            .count()
            .max(1);
        let more = held.topics.len().saturating_sub(fits);
        rect()
            .width(Size::fill())
            .height(Size::px(28.0))
            .horizontal()
            .cross_align(Alignment::Center)
            .overflow(Overflow::Clip)
            .spacing(6.0)
            .children(
                held.topics
                    .iter()
                    .take(fits)
                    .map(|topic| Tag::new(topic.name.clone()).key(topic.id).into_element()),
            )
            .maybe_child((more > 0).then(|| Text::new(format!("+{more}")).role(TextRole::Meta)))
            .maybe_child(
                held.topics
                    .is_empty()
                    .then(|| Text::new(tr!("collections-no-topics")).role(TextRole::Meta)),
            )
    }

    /// The piece kept last.
    fn latest(&self, held: &Collection) -> Rect {
        let p = palette();
        let compact = self.columns.compact;
        let Some(piece) = held.pieces.first() else {
            return rect()
                .width(Size::fill())
                .child(Text::new(tr!("collections-empty-title")).role(TextRole::Hint));
        };
        let shown = live::show(piece, Some(&self.data));
        let color = piece.color.map_or_else(
            || shown.color.resolve(&p),
            |[r, g, b]| Color::from_rgb(r, g, b),
        );
        let text = rect()
            .width(Size::flex(1.0))
            .spacing(4.0)
            .child(Text::new(live::plain(&shown.text)).lines(if compact { 1 } else { 2 }))
            .child(
                rect()
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .content(Content::Flex)
                    .width(Size::fill())
                    .spacing(6.0)
                    .child(
                        rect()
                            .width(Size::px(7.0))
                            .height(Size::px(7.0))
                            .corner_radius(4.0)
                            .background(shown.color.resolve(&p)),
                    )
                    .child(
                        rect()
                            .width(Size::flex(1.0))
                            .child(Text::new(shown.source).role(TextRole::Meta).lines(1)),
                    ),
            );
        if compact {
            return rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::Flex)
                .child(text);
        }
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::Flex)
            .corner_radius(tokens::radius::MD)
            .background(p.s3)
            .padding((10.0, 12.0))
            .spacing(10.0)
            .child(
                rect()
                    .width(Size::px(3.0))
                    .height(Size::px(52.0))
                    .corner_radius(2.0)
                    .background(color),
            )
            .child(text)
    }
}

impl Component for CollectionCard {
    #[sismo::function("home::collection_card")]
    fn render(&self) -> impl IntoElement {
        crate::pulse::use_pulse(crate::plugins::content::changes());
        let p = palette();
        let gesture = use_press_gesture();
        let mut hover = use_state(|| false);
        let item = self.item;
        let held = collections::get(item);
        let name = self
            .data
            .item(item)
            .map_or_else(String::new, |i| i.name.clone());
        let pieces = tr!("collections-piece-count", "count" => held.pieces.len());
        let related = Related::of(item, &self.data).summary();
        let caption = match &related {
            Some((words, _)) if self.columns.compact => format!("{pieces}, {words}"),
            _ => pieces,
        };
        let data = Arc::clone(&self.data);
        let menu = move |at: CursorPoint| {
            crate::actions::show(
                crate::actions::for_item(&data, item, crate::actions::Origin::Library),
                at,
            );
        };
        let more = menu.clone();
        let head = rect()
            .width(Size::fill())
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::Flex)
            .spacing(12.0)
            .child(tile(color_of(Some(&self.data), item), 38.0))
            .child(
                rect()
                    .width(Size::flex(1.0))
                    .spacing(2.0)
                    .child(Text::new(name.clone()).role(TextRole::Strong).lines(1))
                    .child(Text::new(caption).role(TextRole::Meta).lines(1)),
            )
            .child(
                IconButton::new(freya::icons::lucide::ellipsis(), tr!("collections-more"))
                    .size(tokens::size::BUTTON_SM)
                    .on_press(move |e: Event<PressEventData>| {
                        e.stop_propagation();
                        more(press_point(&e));
                    }),
            );
        let card = rect()
            .width(Size::px(self.columns.card))
            .height(Size::px(self.columns.card_height()))
            .corner_radius(tokens::radius::XL)
            .background(p.s2)
            .border(
                Border::new()
                    .fill(if hover() { p.line_strong } else { p.line })
                    .width(1.0)
                    .alignment(BorderAlignment::Inner),
            )
            .overflow(Overflow::Clip)
            .padding(14.0)
            .spacing(12.0)
            .a11y_role(AccessibilityRole::Button)
            .a11y_focusable(true)
            .a11y_alt(name)
            .on_pointer_enter(move |e: Event<PointerEventData>| {
                hover.set(notin_ui_kit::is_mouse(&e));
            })
            .on_pointer_leave(move |_| hover.set(false))
            .child(head)
            .child(Self::topics(&held))
            .content(Content::Flex)
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::flex(1.0))
                    .child(self.latest(&held)),
            )
            .maybe_child(
                related
                    .filter(|_| !self.columns.compact)
                    .map(|(words, proposed)| related_line(&words, proposed)),
            );
        gesture.apply(card, move || crate::flows::open(item), menu)
    }
}

/// What a collection is related to, at the foot of its card.
fn related_line(words: &str, proposed: bool) -> Rect {
    let p = palette();
    let color = if proposed { p.accent_text } else { p.t2 };
    rect()
        .width(Size::fill())
        .horizontal()
        .cross_align(Alignment::Center)
        .spacing(6.0)
        .child(
            Icon::new(freya::icons::lucide::waypoints())
                .size(14.0)
                .color(color),
        )
        .child(
            Text::new(crate::format::capitalized(words))
                .role(TextRole::Meta)
                .color(color)
                .lines(1),
        )
}

/// Nothing gathered yet.
#[must_use]
pub fn empty() -> Element {
    EmptyState::new(
        freya::icons::lucide::layers(),
        tr!("collections-none-title"),
    )
    .body(tr!("collections-none-body"))
    .action(
        Button::new(tr!("collections-new"))
            .primary()
            .icon(freya::icons::lucide::plus())
            .on_press(|_| new_collection()),
    )
    .into_element()
}
