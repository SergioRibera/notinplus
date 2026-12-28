//! The documents of the library as a map: header, stage, tray of
//! documents nothing connects, and the card of the selected one.

use std::collections::HashSet;
use std::rc::Rc;

use freya::icons::lucide;
use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::{Palette, palette};
use notin_ui_kit::{
    Action, ActionList, Button, EmptyState, Icon, IconButton, Lazy, ListRow, ModalController,
    Popover, PopoverAlign, ScrollContent, SearchField, Section, TapExt, Text, TextRole, Toast,
    Toasts, WidthClass, tokens, width_class,
};

use super::collections::on_a_control;
use super::export::{self, AreaBar, Choosing, Material, use_area};
use super::graph::{Doc, DocumentMap, Graph, Shown, Tie, TieKind};
use super::placing::{Placing, use_placing};
use super::scene::Stroke;
use super::stage::{
    Did, Incoming, MINIMAP, Minimap, Navigator, Stage, ZoomBar, panel, use_navigator,
};
use super::view::{Bounds, Frame, View};
use super::{HEADER, HEADER_COMPACT, Left, LeftMap, MapTabs};
use crate::library::places::MapId;
use crate::library::{ItemId, LinkKind};
use crate::references::kind_color;
use crate::state::LibraryView;

/// Space between the edges and what sits over the map.
pub(super) const EDGE: f32 = 20.0;
/// The same on a phone.
pub(super) const EDGE_COMPACT: f32 = 16.0;
pub(super) const CARD_WIDTH: f32 = 340.0;
const TRAY_WIDTH: f32 = 260.0;
/// Height of the "no connections" row and the expand button on a phone.
pub(super) const FOOT_COMPACT: f32 = 52.0;
/// Height of the bar that picks part of a map out, and on a phone.
pub(super) const AREA_BAR: f32 = 60.0;
pub(super) const AREA_BAR_COMPACT: f32 = 112.0;

/// Everything the parts of the screen share.
#[derive(Clone)]
struct Screen {
    graph: Rc<Graph>,
    map: Rc<DocumentMap>,
    nav: Navigator,
    shown: State<Shown>,
    selected: State<Option<ItemId>>,
    list: State<bool>,
    placing: Placing,
    incoming: State<Option<Incoming>>,
    area: Choosing,
    compact: bool,
    card_height: State<f32>,
}

impl PartialEq for Screen {
    /// The graph and its map are worked out once per change, so the same
    /// one is the same place in memory; telling two apart by what they
    /// hold would walk the whole library.
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.graph, &other.graph)
            && Rc::ptr_eq(&self.map, &other.map)
            && self.nav == other.nav
            && self.shown == other.shown
            && self.selected == other.selected
            && self.list == other.list
            && self.placing == other.placing
            && self.incoming == other.incoming
            && self.area == other.area
            && self.compact == other.compact
    }
}

impl std::fmt::Debug for Screen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Screen")
            .field("documents", &self.graph.docs.len())
            .finish_non_exhaustive()
    }
}

pub(super) fn close_and(run: impl FnOnce()) {
    ModalController::get().close();
    run();
}

/// Icon and colour of the kind of `doc`.
fn look(doc: &Doc, p: &Palette) -> (Bytes, Color, String) {
    crate::plugins::kind_info(&doc.kind).map_or_else(
        || (lucide::file(), p.t3, tr!("map-node-document")),
        |k| (k.icon, kind_color(p, k.color), k.label.into_owned()),
    )
}

impl Screen {
    /// Show `id`: its card, and the map around it.
    fn go(&self, id: ItemId) {
        let mut selected = self.selected;
        selected.set_if_modified(Some(id));
        if let Some(card) = self.map.scene.position(id.0) {
            self.nav.reveal(self.map.scene.cards[card].area().center());
        }
    }

    fn done(&self, did: Did) {
        let mut selected = self.selected;
        match did {
            Did::Select(None) => {
                selected.set_if_modified(None);
            }
            Did::Select(Some(spot)) => self.go(ItemId(spot.card)),
            Did::Open(spot) => close_and(move || crate::flows::open(ItemId(spot.card))),
            Did::Place(key, corner) => self.placing.place(&self.map.corners, key, corner),
            Did::Link(from, to) => self.link(ItemId(from.card), ItemId(to.card)),
            Did::Line(_) => {}
        }
    }

    #[sismo::function("map::link")]
    fn link(&self, from: ItemId, to: ItemId) {
        let linked = self.graph.position(from).is_some_and(|from| {
            self.graph
                .ties_of(from)
                .any(|(tie, other)| tie.kind == TieKind::Link && self.graph.docs[other].id == to)
        });
        if linked {
            Toasts::get().show(Toast::new(tr!("map-already-linked")));
            return;
        }
        crate::state::edit(crate::state::LibraryEdit::Link, async move |lib| {
            let link = lib.create_link(from, to, LinkKind::Related).await?;
            Toasts::get().show(
                Toast::new(tr!("map-linked")).action(tr!("map-undo"), move |()| {
                    crate::state::edit(crate::state::LibraryEdit::Link, async move |lib| {
                        lib.delete_link(link).await
                    });
                }),
            );
            Ok(())
        });
    }

    /// The selected document, while the library still has it.
    fn current(&self) -> Option<ItemId> {
        let selected = *self.selected.peek();
        selected.filter(|&id| self.graph.position(id).is_some())
    }

    fn isolate(&self, only: Option<ItemId>) {
        let mut shown = self.shown;
        shown.write().only = only;
        self.nav.fit();
    }

    /// The map, to be exported.
    fn material(&self) -> Material {
        let scene = &self.map.scene;
        let under_card = if self.compact && self.current().is_some() {
            *self.card_height.peek()
        } else {
            0.0
        };
        Material {
            name: tr!("map-export-documents"),
            whole: Rc::clone(scene),
            shown: (Rc::clone(scene), self.nav.seen(under_card)),
            related: None,
        }
    }

    /// Leave the innermost thing open: picking part of the map out, the
    /// isolated view, the card, or the map.
    fn back(&self) {
        if self.area.is_on_now() {
            self.area.cancel();
            return;
        }
        let mut selected = self.selected;
        let only = self.shown.peek().only.is_some();
        let card = self.current().is_some();
        if only {
            self.isolate(None);
        } else if card {
            selected.set(None);
        } else {
            ModalController::get().close();
        }
    }
}

/// The screen.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Documents {
    pub(super) bottom_inset: f32,
    pub(super) left: Left,
    pub(super) tabs: MapTabs,
}

impl Component for Documents {
    #[sismo::function("map::documents_screen")]
    #[allow(clippy::too_many_lines, reason = "one screen, laid out in one place")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let compact = width_class().is_compact();
        // Room for the minimap and the tray beside the map.
        let wide = width_class() == WidthClass::Expanded;
        let window = *Platform::get().current_window().root_size.read();
        let left = Rc::clone(&self.left.0);
        let LeftMap { list, .. } = left.borrow().documents.clone();
        let nav = use_navigator(left.borrow().documents.view());
        let list = use_state(move || list);
        let shown = use_state(Shown::default);
        let selected = use_state(|| None::<ItemId>);
        let placing = use_placing(MapId::Documents, &nav);
        let incoming = use_state(|| None::<Incoming>);
        let area = use_area();
        let query = use_state(String::new);
        let searching = use_state(|| false);
        let found = use_state(|| 0usize);
        let card_height = use_state(|| 0.0f32);
        let mut stage_height = use_state(|| 0.0f32);
        let field = use_a11y();
        let typing = use_focus(field);

        let data = LibraryView::get().data();
        let graph = use_reactive(&GraphOf(data));
        let graph = use_memo(move || {
            let of = graph.read().clone();
            Rc::new(of.build())
        });
        let places = placing.clone();
        let map = use_memo(move || {
            places.watch();
            let graph = Rc::clone(&graph.read());
            Rc::new(graph.map(&shown.read(), &p))
        });
        let screen = Screen {
            graph: Rc::clone(&graph.read()),
            map: Rc::clone(&map.read()),
            nav: nav.clone(),
            shown,
            selected,
            list,
            placing,
            incoming,
            area,
            compact,
            card_height,
        };
        let picking = area.picking().filter(|_| !*list.read());
        let choosing = picking.is_some();

        {
            let nav = nav.clone();
            use_side_effect(move || {
                left.borrow_mut().documents = LeftMap {
                    list: *list.read(),
                    ..LeftMap::of(&nav)
                };
            });
        }

        let matches = matching(&screen.graph, &query.read());
        let lit = matches.as_ref().map(|matches| {
            Rc::new(
                matches
                    .iter()
                    .filter_map(|&d| screen.map.scene.position(screen.graph.docs[d].id.0))
                    .collect::<HashSet<usize>>(),
            )
        });
        let current = selected
            .read()
            .filter(|_| !choosing)
            .and_then(|id| screen.graph.position(id));

        let edge = if compact { EDGE_COMPACT } else { EDGE };
        let bottom = edge + self.bottom_inset;
        let has_loose = !screen.map.loose.is_empty();
        let covered = match (compact, current.is_some()) {
            _ if choosing => (0.0, 0.0, 0.0, bottom + area_bar(compact)),
            (true, true) => (0.0, 0.0, 0.0, *card_height.read()),
            (_, false) if !wide => (0.0, 0.0, 0.0, bottom + FOOT_COMPACT),
            (false, true) if !wide => (0.0, 0.0, CARD_WIDTH + edge, 0.0),
            (_, card) => {
                let right = if card {
                    CARD_WIDTH + edge
                } else if has_loose {
                    TRAY_WIDTH + edge
                } else {
                    0.0
                };
                around_minimap(&screen.map.scene.extent(), window, right, edge)
            }
        };

        let body: Element = if screen.graph.docs.is_empty() {
            EmptyState::new(lucide::waypoints(), tr!("map-empty-title"))
                .body(tr!("map-empty-body"))
                .into_element()
        } else if *list.read() {
            DocumentList {
                screen: screen.clone(),
                matches: matches.clone(),
                bottom,
            }
            .into_element()
        } else {
            let done = screen.clone();
            rect()
                .expanded()
                .child(Stage {
                    scene: Rc::clone(&screen.map.scene),
                    nav,
                    selected: current.map(|doc| screen.graph.docs[doc].id.0.into()),
                    lit: lit.filter(|_| !choosing),
                    covered,
                    incoming,
                    handle_hint: tr!("map-handle-hint"),
                    row_hint: String::new(),
                    on_aim: None,
                    picking,
                    on_do: EventHandler::new(move |did| done.done(did)),
                })
                .into_element()
        };
        let on_map = !*list.read() && !screen.graph.docs.is_empty();
        let over = |r: Rect| r.layer(Layer::Relative(10));

        // A sheet or a menu over the map has the keys, also the one that
        // is closing it: by the time the map hears it, it is gone.
        let covered = ModalController::get().depth() > 1;
        let keys = screen.clone();
        rect()
            .expanded()
            .content(Content::Flex)
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                if covered || ModalController::get().depth() > 1 {
                    return;
                }
                let back = matches!(
                    e.key,
                    freya::prelude::Key::Named(NamedKey::Escape | NamedKey::BrowserBack)
                );
                if back {
                    e.stop_propagation();
                    keys.back();
                } else if !typing.peek().is_focused() && !*keys.list.peek() {
                    let enter = e.key == freya::prelude::Key::Named(NamedKey::Enter);
                    if keys.area.is_on_now() {
                        if enter && !on_a_control() {
                            keys.area.finish(|| keys.material());
                        } else {
                            keys.nav.key(&e.key);
                        }
                    } else if enter && let Some(id) = keys.current() {
                        close_and(|| crate::flows::open(id));
                    } else {
                        keys.nav.key(&e.key);
                    }
                }
            })
            .child(Header {
                screen: screen.clone(),
                query,
                searching,
                found,
                field,
                tabs: self.tabs,
            })
            .maybe_child(compact.then(|| self.tabs.row()).flatten())
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::flex(1.0))
                    .overflow(Overflow::Clip)
                    .on_sized(move |e: Event<SizedEventData>| {
                        stage_height.set_if_modified(e.area.height());
                    })
                    .child(body)
                    .maybe_child(
                        matches
                            .as_ref()
                            .is_some_and(Vec::is_empty)
                            .then(|| over(nothing_found(window.width, tr!("map-search-nothing")))),
                    )
                    .maybe_child(
                        (on_map && !choosing && shown.read().only.is_some()).then(|| {
                            let screen = screen.clone();
                            over(rect())
                                .position(Position::new_absolute().top(8.0).left(edge))
                                .child(
                                    Button::new(tr!("map-see-all-documents"))
                                        .tonal()
                                        .small()
                                        .icon(lucide::arrow_left())
                                        .on_press(move |_| screen.isolate(None)),
                                )
                        }),
                    )
                    .maybe_child((on_map && wide).then(|| {
                        over(rect())
                            .position(Position::new_absolute().left(edge).bottom(bottom))
                            .spacing(12.0)
                            .width(Size::px(MINIMAP.0))
                            .child(Minimap {
                                scene: Rc::clone(&screen.map.scene),
                                nav: screen.nav.clone(),
                            })
                            .child(ZoomBar {
                                nav: screen.nav.clone(),
                            })
                    }))
                    .maybe_child((on_map && wide && !choosing && current.is_none()).then(|| {
                        over(legend()).position(Position::new_absolute().right(edge).bottom(bottom))
                    }))
                    .maybe_child(
                        (on_map && wide && !choosing && current.is_none() && has_loose).then(
                            || {
                                over(rect())
                                    .position(Position::new_absolute().right(edge).top(12.0))
                                    .child(Tray {
                                        screen: screen.clone(),
                                        matches: matches.clone(),
                                        most: stage_height.read().max(0.0) - 12.0 - bottom - 72.0,
                                    })
                            },
                        ),
                    )
                    .maybe_child((on_map && choosing).then(|| {
                        let screen = screen.clone();
                        over(area_at(compact, window.width, edge, bottom)).child(AreaBar {
                            area,
                            compact,
                            on_done: EventHandler::new(move |()| {
                                area.finish(|| screen.material());
                            }),
                        })
                    }))
                    .maybe_child(
                        (on_map && !wide && !choosing && current.is_none()).then(|| {
                            over(foot(&screen, has_loose))
                                .width(Size::px(2.0f32.mul_add(-edge, window.width)))
                                .position(Position::new_absolute().left(edge).bottom(bottom))
                        }),
                    )
                    .maybe_child(current.map(|doc| {
                        over(rect())
                            .maybe(compact, |r| r.width(Size::px(window.width)))
                            .position(if compact {
                                Position::new_absolute().left(0.0).bottom(0.0)
                            } else {
                                Position::new_absolute().right(edge).top(12.0)
                            })
                            .child(Details {
                                screen: screen.clone(),
                                doc,
                                bottom_inset: self.bottom_inset,
                                height: card_height,
                            })
                    })),
            )
    }
}

pub(super) const fn area_bar(compact: bool) -> f32 {
    if compact { AREA_BAR_COMPACT } else { AREA_BAR }
}

/// Where the bar that picks part of a map out goes: the middle of the
/// bottom.
pub(super) fn area_at(compact: bool, width: f32, edge: f32, bottom: f32) -> Rect {
    rect()
        .width(Size::px(2.0f32.mul_add(-edge, width)))
        .position(Position::new_absolute().left(edge).bottom(bottom))
        .maybe(!compact, |r| r.cross_align(Alignment::Center))
}

/// What covers the stage when the minimap sits in its corner: its column
/// or its row, whichever leaves the map larger.
pub(super) fn around_minimap(
    content: &Bounds,
    window: Size2D,
    right: f32,
    edge: f32,
) -> (f32, f32, f32, f32) {
    let column = (MINIMAP.0 + edge, 0.0, right, 0.0);
    let row = (0.0, 0.0, right, MINIMAP.1 + 56.0 + edge);
    let scale = |(left, top, right, bottom): (f32, f32, f32, f32)| {
        View::fit(
            content,
            &Frame {
                width: window.width,
                height: window.height - HEADER,
                left,
                top,
                right,
                bottom,
            },
        )
        .scale
    };
    if scale(column) >= scale(row) {
        column
    } else {
        row
    }
}

/// The library a graph is made of; two are the same only when nothing
/// was edited in between.
#[derive(Clone)]
struct GraphOf(Option<std::sync::Arc<crate::library::LibraryData>>);

impl PartialEq for GraphOf {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl GraphOf {
    fn build(&self) -> Graph {
        self.0.as_deref().map(Graph::of).unwrap_or_default()
    }
}

/// Documents whose name has `query`, or `None` without one.
fn matching(graph: &Graph, query: &str) -> Option<Vec<usize>> {
    let needle = query.trim().to_lowercase();
    (!needle.is_empty()).then(|| {
        graph
            .docs
            .iter()
            .enumerate()
            .filter(|(_, d)| d.name.to_lowercase().contains(&needle))
            .map(|(i, _)| i)
            .collect()
    })
}

/// Whether document `d` is one of `matches`, which go in order; without a
/// search, all are.
fn is_match(matches: Option<&[usize]>, d: usize) -> bool {
    matches.is_none_or(|m| m.binary_search(&d).is_ok())
}

pub(super) fn nothing_found(width: f32, words: String) -> Rect {
    rect()
        .position(Position::new_absolute().top(12.0).left(0.0))
        .width(Size::px(width))
        .cross_align(Alignment::Center)
        .child(
            panel()
                .padding((10.0, 16.0))
                .child(Text::new(words).role(TextRole::Meta)),
        )
}

/// Icon of a kind on its colour, as the cards of the map show it.
fn tile(icon: Bytes, color: Color) -> Rect {
    rect()
        .width(Size::px(32.0))
        .height(Size::px(32.0))
        .corner_radius(tokens::radius::SM)
        .background(color)
        .center()
        .child(
            Icon::new(icon)
                .size(18.0)
                .color(notin_ui_kit::theme::on_color(color)),
        )
}

/// What each line means.
#[sismo::function("map::legend")]
fn legend() -> Rect {
    let p = palette();
    panel()
        .horizontal()
        .cross_align(Alignment::Center)
        .padding((12.0, 16.0))
        .spacing(22.0)
        .children(TieKind::ALL.into_iter().map(|kind| {
            let (color, width) = match kind.stroke() {
                Stroke::Strong | Stroke::Proposed | Stroke::Opened => (p.accent, 3.0),
                Stroke::Plain | Stroke::Bundle => (p.t2, 2.0),
                Stroke::Thin => (p.t3, 1.0),
            };
            rect()
                .horizontal()
                .cross_align(Alignment::Center)
                .spacing(8.0)
                .child(
                    rect()
                        .width(Size::px(24.0))
                        .height(Size::px(width))
                        .background(color),
                )
                .child(Text::new(kind.label()).role(TextRole::Meta).color(p.t1))
                .into_element()
        }))
}

/// The bottom of the map on a phone: documents nothing connects, and
/// the button that shows everything.
#[sismo::function("map::foot")]
fn foot(screen: &Screen, has_loose: bool) -> Rect {
    let p = palette();
    let nav = screen.nav.clone();
    let tray = screen.clone();
    rect()
        .height(Size::px(FOOT_COMPACT))
        .horizontal()
        .content(Content::Flex)
        .spacing(12.0)
        .child(if has_loose {
            panel()
                .width(Size::flex(1.0))
                .height(Size::px(FOOT_COMPACT))
                .padding((0.0, 14.0))
                .horizontal()
                .content(Content::Flex)
                .cross_align(Alignment::Center)
                .spacing(8.0)
                .a11y_role(AccessibilityRole::Button)
                .on_tap(move |_| loose_sheet(&tray))
                .child(
                    rect()
                        .width(Size::flex(1.0))
                        .child(Text::new(tr!("map-loose")).lines(1)),
                )
                .child(Text::new(screen.map.loose.len().to_string()).role(TextRole::Meta))
                .child(Icon::new(lucide::chevron_right()).size(18.0).color(p.t2))
        } else {
            rect().width(Size::flex(1.0))
        })
        .child(
            panel().child(
                IconButton::new(lucide::maximize(), tr!("map-fit"))
                    .size(FOOT_COMPACT)
                    .on_press(move |_| nav.fit()),
            ),
        )
}

/// The documents nothing connects, in a sheet; each can be linked.
fn loose_sheet(screen: &Screen) {
    let p = palette();
    let rows = screen.map.loose.iter().map(|&d| {
        let doc = &screen.graph.docs[d];
        let (icon, color, kind) = look(doc, &p);
        let screen = screen.clone();
        let id = doc.id;
        Lazy::new(
            ListRow::new(doc.name.clone())
                .subtitle(kind)
                .kind(icon, color)
                .chevron()
                .on_press(move |_| {
                    ModalController::get().close();
                    screen.go(id);
                }),
        )
        .height_hint(tokens::size::ROW)
        .key(id.0)
        .into_element()
    });
    notin_ui_kit::Sheet::titled(tr!("map-loose"))
        .child(rect().width(Size::fill()).spacing(4.0).children(rows))
        .push();
}

/// Back, what this is, search and what to show.
#[derive(Clone, PartialEq)]
struct Header {
    screen: Screen,
    query: State<String>,
    /// The search takes the header of a phone.
    searching: State<bool>,
    /// Which match Enter shows next.
    found: State<usize>,
    field: AccessibilityId,
    tabs: MapTabs,
}

impl Component for Header {
    #[sismo::function("map::header")]
    fn render(&self) -> impl IntoElement {
        let compact = width_class().is_compact();
        let mut anchor = use_state(Area::default);
        let mut searching = self.searching;
        let mut query = self.query;
        let mut found = self.found;
        let screen = self.screen.clone();
        let next = self.screen.clone();
        let search = SearchField::new(query, tr!("map-search"))
            .a11y_id(self.field)
            .auto_focus(compact)
            .on_change(move |_| found.set(0))
            .on_submit(move |text: String| {
                let matches = matching(&next.graph, &text).unwrap_or_default();
                if matches.is_empty() {
                    return;
                }
                let turn = *found.peek();
                next.go(next.graph.docs[matches[turn % matches.len()]].id);
                found.set(turn + 1);
            });
        let bar = rect()
            .width(Size::fill())
            .height(Size::px(if compact { HEADER_COMPACT } else { HEADER }))
            .padding((0.0, if compact { 8.0 } else { EDGE }))
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::Flex)
            .spacing(8.0);
        if compact && *searching.read() {
            return bar
                .child(
                    IconButton::new(lucide::arrow_left(), tr!("map-search-close")).on_press(
                        move |_| {
                            query.set(String::new());
                            searching.set(false);
                        },
                    ),
                )
                .child(rect().width(Size::flex(1.0)).child(search));
        }
        let menu = {
            let screen = screen.clone();
            move |_: Event<PressEventData>| {
                Popover::new(
                    *anchor.peek(),
                    ShowMenu {
                        screen: screen.clone(),
                    },
                )
                .width(300.0)
                .estimated_height(460.0)
                .align(PopoverAlign::End)
                .sheet_title(tr!("map-show"))
                .open();
            }
        };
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
                        "map-summary",
                        "documents" => screen.graph.docs.len(),
                        "connections" => screen.graph.connections(),
                    ))
                    .role(TextRole::Meta)
                    .lines(1),
                ),
        )
        .maybe_child((!compact).then(|| self.tabs.switch()).flatten())
        .child(if compact {
            IconButton::new(lucide::search(), tr!("map-search"))
                .on_press(move |_| searching.set(true))
                .into_element()
        } else {
            rect().width(Size::px(270.0)).child(search).into_element()
        })
        .maybe_child(
            (!*screen.list.read() && !screen.map.scene.cards.is_empty()).then(|| {
                let screen = screen.clone();
                IconButton::new(lucide::file_down(), tr!("map-export"))
                    .enabled(!screen.area.is_on())
                    .on_press(move |_| export::open(&screen.material(), screen.area))
            }),
        )
        .child(
            rect()
                .on_sized(move |e: Event<SizedEventData>| anchor.set_if_modified(e.area))
                .child(if compact {
                    IconButton::new(lucide::ellipsis(), tr!("map-show"))
                        .on_press(menu)
                        .into_element()
                } else {
                    Button::new(tr!("map-show"))
                        .tonal()
                        .on_press(menu)
                        .into_element()
                }),
        )
    }
}

/// Add `value` to `list`, or take it out when it is there.
fn toggle<T: PartialEq>(list: &mut Vec<T>, value: T) {
    match list.iter().position(|v| *v == value) {
        Some(at) => {
            list.remove(at);
        }
        None => list.push(value),
    }
}

/// What the map shows, and what can be done with all of it.
#[derive(Clone, PartialEq)]
struct ShowMenu {
    screen: Screen,
}

impl Component for ShowMenu {
    #[sismo::function("map::show_menu")]
    fn render(&self) -> impl IntoElement {
        use notin_ui_kit::Trailing;
        let p = palette();
        let mut shown = self.screen.shown;
        let list = self.screen.list;
        let now = shown.read().clone();
        let present: HashSet<&str> = self
            .screen
            .graph
            .docs
            .iter()
            .map(|d| d.kind.as_str())
            .collect();
        let kinds = crate::plugins::catalog()
            .kinds()
            .iter()
            .map(|k| k.info())
            .filter(|k| present.contains(k.id.as_ref()))
            .map(|info| {
                let id = info.id.to_string();
                ListRow::new(info.plural.clone())
                    .kind(info.icon.clone(), kind_color(&p, info.color))
                    .dense(true)
                    .trailing(Trailing::Switch {
                        on: !now.kinds_hidden.contains(&id),
                        on_toggle: EventHandler::new(move |_: bool| {
                            toggle(&mut shown.write().kinds_hidden, id.clone());
                        }),
                    })
                    .into_element()
            })
            .collect::<Vec<_>>();
        let ties = TieKind::ALL.into_iter().map(|kind| {
            ListRow::new(kind.plural())
                .dense(true)
                .trailing(Trailing::Switch {
                    on: !now.ties_hidden.contains(&kind),
                    on_toggle: EventHandler::new(move |_: bool| {
                        toggle(&mut shown.write().ties_hidden, kind);
                    }),
                })
                .into_element()
        });
        let as_list = *list.read();
        let tidy = self.screen.clone();
        let close = |run: Box<dyn Fn()>| {
            move |()| {
                ModalController::get().close();
                run();
            }
        };
        rect()
            .width(Size::fill())
            .padding(8.0)
            .spacing(12.0)
            .child(Section::new(tr!("map-show-documents")).children(kinds))
            .child(Section::new(tr!("map-show-connections")).children(ties))
            .child(ActionList::new(
                [
                    Action::new(
                        if as_list {
                            tr!("map-see-map")
                        } else {
                            tr!("map-see-list")
                        },
                        close(Box::new(move || {
                            let mut list = list;
                            let next = !*list.peek();
                            list.set(next);
                        })),
                    )
                    .icon(if as_list {
                        lucide::waypoints()
                    } else {
                        lucide::list()
                    }),
                    Action::new(
                        tr!("map-tidy"),
                        close(Box::new(move || tidy.placing.tidy())),
                    )
                    .icon(lucide::layout_grid()),
                ]
                .into_iter()
                .map(notin_ui_kit::ActionEntry::Item),
            ))
    }
}

/// Documents nothing connects. Dragging one onto a document links them.
#[derive(Clone, PartialEq)]
struct Tray {
    screen: Screen,
    matches: Option<Vec<usize>>,
    /// Tallest it may be.
    most: f32,
}

/// Height of a row of the tray, and the space after it.
const TRAY_ROW: f32 = 52.0;
const TRAY_GAP: f32 = 8.0;
/// Space around what is in the tray.
const TRAY_PAD: (f32, f32) = (14.0, 12.0);

/// The rows of the tray, built as they scroll into view.
#[derive(Clone, PartialEq)]
struct TrayRows {
    screen: Screen,
    docs: Vec<usize>,
    /// The one on its way to the map.
    dragged: Option<super::scene::Key>,
}

impl TrayRows {
    fn row(&self, at: usize) -> Element {
        let Some(doc) = self
            .docs
            .get(at)
            .and_then(|&d| self.screen.graph.docs.get(d))
        else {
            return rect().into_element();
        };
        let p = palette();
        let (icon, color, kind) = look(doc, &p);
        let id = doc.id;
        let screen = self.screen.clone();
        let mut incoming = self.screen.incoming;
        rect()
            .key(id.0)
            .width(Size::fill())
            .height(Size::px(TRAY_ROW + TRAY_GAP))
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::px(TRAY_ROW))
                    .corner_radius(tokens::radius::MD)
                    .background(p.s1)
                    .border(
                        Border::new()
                            .fill(if self.dragged == Some(id.0) {
                                p.accent
                            } else {
                                p.line
                            })
                            .width(1.0)
                            .alignment(BorderAlignment::Inner),
                    )
                    .padding((0.0, 10.0))
                    .horizontal()
                    .content(Content::Flex)
                    .cross_align(Alignment::Center)
                    .spacing(10.0)
                    .a11y_role(AccessibilityRole::Button)
                    .a11y_alt(doc.name.clone())
                    .on_mouse_down(move |e: Event<MouseEventData>| {
                        if e.button == Some(MouseButton::Left) {
                            incoming.set(Some(Incoming {
                                key: id.0,
                                from: e.global_location,
                                at: e.global_location,
                            }));
                        }
                    })
                    .on_tap(move |_| screen.go(id))
                    .child(tile(icon, color))
                    .child(
                        rect()
                            .width(Size::flex(1.0))
                            .child(Text::new(doc.name.clone()).role(TextRole::Strong).lines(1))
                            .child(Text::new(kind).role(TextRole::Meta).lines(1)),
                    ),
            )
            .into_element()
    }
}

impl Component for Tray {
    #[sismo::function("map::tray")]
    fn render(&self) -> impl IntoElement {
        let mut head = use_state(|| 0.0f32);
        let incoming = self.screen.incoming;
        // Only which one, not where it is: that changes with each move.
        let dragged = use_memo(move || incoming.read().as_ref().map(|i| i.key));
        let docs: Vec<usize> = self
            .screen
            .map
            .loose
            .iter()
            .copied()
            .filter(|&d| is_match(self.matches.as_deref(), d))
            .collect();
        let length = docs.len();
        let (pad_y, pad_x) = TRAY_PAD;
        #[allow(clippy::cast_precision_loss)] // documents of one library
        let wanted = length as f32 * (TRAY_ROW + TRAY_GAP);
        let room = 2.0f32.mul_add(-pad_y, self.most - *head.read());
        let list = VirtualScrollView::new_with_data(
            TrayRows {
                screen: self.screen.clone(),
                docs,
                dragged: *dragged.read(),
            },
            |at, rows: &TrayRows| rows.row(at.index),
        )
        .length(length)
        .item_size(TRAY_ROW + TRAY_GAP)
        .width(Size::fill())
        .height(Size::fill());
        panel()
            .width(Size::px(TRAY_WIDTH))
            .padding((pad_y, pad_x))
            .child(
                rect()
                    .width(Size::fill())
                    .padding((0.0, 0.0, 12.0, 0.0))
                    .spacing(4.0)
                    .on_sized(move |e: Event<SizedEventData>| {
                        head.set_if_modified(e.area.height());
                    })
                    .child(
                        rect()
                            .width(Size::fill())
                            .horizontal()
                            .content(Content::Flex)
                            .spacing(8.0)
                            .child(
                                rect().width(Size::flex(1.0)).child(
                                    Text::new(tr!("map-loose")).role(TextRole::Strong).lines(1),
                                ),
                            )
                            .child(Text::new(length.to_string()).role(TextRole::Meta)),
                    )
                    .child(Text::new(tr!("map-loose-hint")).role(TextRole::Meta)),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::px(wanted.min(room.max(TRAY_ROW + TRAY_GAP))))
                    .child(ScrollContent::new(list).height(Size::fill())),
            )
    }
}

/// What a tie says about `doc`: which list it goes in and its words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Relation {
    Notebook,
    NotebookOf,
    Linked,
    MentionedBy,
    Mentions,
}

impl Relation {
    const ALL: [Self; 5] = [
        Self::Notebook,
        Self::NotebookOf,
        Self::Linked,
        Self::MentionedBy,
        Self::Mentions,
    ];

    const fn of(tie: &Tie, doc: usize) -> Self {
        match (tie.kind, tie.from == doc) {
            (TieKind::Notebook, true) => Self::Notebook,
            (TieKind::Notebook, false) => Self::NotebookOf,
            (TieKind::Link, _) => Self::Linked,
            (TieKind::Reference, true) => Self::Mentions,
            (TieKind::Reference, false) => Self::MentionedBy,
        }
    }

    fn heading(self) -> String {
        match self {
            Self::Notebook => tr!("map-card-notebook"),
            Self::NotebookOf => tr!("map-card-notebook-of"),
            Self::Linked => tr!("map-card-links"),
            Self::MentionedBy => tr!("map-card-mentioned-by"),
            Self::Mentions => tr!("map-card-mentions"),
        }
    }

    /// The connection in a few words, after the name of the other
    /// document.
    fn words(self, count: usize) -> String {
        match self {
            Self::Notebook => tr!("map-words-notebook"),
            Self::NotebookOf => tr!("map-words-notebook-of"),
            Self::Linked => tr!("map-words-linked"),
            Self::MentionedBy => tr!("map-words-mentioned-by", "count" => count),
            Self::Mentions => tr!("map-words-mentions", "count" => count),
        }
    }
}

/// The card of what is selected: beside the map, or under it on a phone.
pub(super) fn side_card(bottom_inset: f32, mut height: State<f32>) -> Rect {
    let p = palette();
    let compact = width_class().is_compact();
    rect()
        .width(if compact {
            Size::fill()
        } else {
            Size::px(CARD_WIDTH)
        })
        .corner_radius(CornerRadius::new_symmetric(
            tokens::radius::XL,
            if compact { 0.0 } else { tokens::radius::XL },
        ))
        .background(p.s1)
        .border(
            Border::new()
                .fill(p.line)
                .width(1.0)
                .alignment(BorderAlignment::Inner),
        )
        .shadow(Shadow::new().y(12.0).blur(32.0).color(p.shadow))
        .padding((
            20.0,
            20.0,
            20.0 + if compact { bottom_inset } else { 0.0 },
            20.0,
        ))
        .spacing(16.0)
        .on_sized(move |e: Event<SizedEventData>| height.set_if_modified(e.area.height()))
}

/// The card of the selected document.
#[derive(Clone, PartialEq)]
struct Details {
    screen: Screen,
    doc: usize,
    bottom_inset: f32,
    height: State<f32>,
}

impl Component for Details {
    #[sismo::function("map::details")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let compact = width_class().is_compact();
        let window = *Platform::get().current_window().root_size.read();
        let mut content = use_state(|| 0.0f32);
        let Some(doc) = self.screen.graph.docs.get(self.doc) else {
            return rect();
        };
        let id = doc.id;
        let (_, _, kind) = look(doc, &p);
        let sections = Relation::ALL.into_iter().filter_map(|relation| {
            let rows: Vec<Element> = self
                .screen
                .graph
                .ties_of(self.doc)
                .filter(|(tie, _)| Relation::of(tie, self.doc) == relation)
                .map(|(tie, other)| {
                    let other = &self.screen.graph.docs[other];
                    let (icon, color, _) = look(other, &p);
                    let screen = self.screen.clone();
                    let to = other.id;
                    rect()
                        .key(to.0)
                        .width(Size::fill())
                        .corner_radius(tokens::radius::MD)
                        .background(p.s2)
                        .child(
                            ListRow::new(other.name.clone())
                                .subtitle(crate::format::capitalized(&relation.words(tie.count)))
                                .kind(icon, color)
                                .chevron()
                                .on_press(move |_| screen.go(to)),
                        )
                        .into_element()
                })
                .collect();
            (!rows.is_empty()).then(|| {
                Section::new(relation.heading())
                    .child(rect().width(Size::fill()).spacing(8.0).children(rows))
                    .into_element()
            })
        });
        let sections: Vec<Element> = sections.collect();
        let lonely = sections.is_empty();
        let isolated = self.screen.shown.read().only == Some(id);
        let (screen, only) = (self.screen.clone(), self.screen.clone());
        let mut selected = self.screen.selected;
        let action = |button: Button, run: Box<dyn Fn()>| {
            rect().width(Size::flex(1.0)).child(
                button
                    .full_width()
                    .on_press(move |_: Event<PressEventData>| run()),
            )
        };
        let open = action(
            Button::new(tr!("common-open")).primary(),
            Box::new(move || close_and(|| crate::flows::open(id))),
        );
        let beside = action(
            Button::new(tr!("map-open-beside")).tonal(),
            Box::new(move || close_and(|| crate::flows::open_beside(id))),
        );
        let isolate = action(
            Button::new(if isolated {
                tr!("map-see-all-documents")
            } else {
                tr!("map-only-this")
            })
            .tonal(),
            Box::new(move || only.isolate((!isolated).then_some(id))),
        );
        let row = || {
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::Flex)
                .spacing(8.0)
        };
        let most = if compact {
            window.height * 0.3
        } else {
            (window.height - 420.0).max(120.0)
        };
        let shown = (*content.read()).min(most);
        side_card(self.bottom_inset, self.height)
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::Flex)
                    .child(
                        rect()
                            .width(Size::flex(1.0))
                            .spacing(2.0)
                            .child(Text::new(doc.name.clone()).role(TextRole::Title).lines(2))
                            .child(
                                Text::new(match &doc.folder {
                                    Some(folder) => tr!(
                                        "map-card-kind-folder",
                                        "kind" => kind,
                                        "folder" => folder.clone(),
                                    ),
                                    None => kind,
                                })
                                .role(TextRole::Meta)
                                .lines(1),
                            ),
                    )
                    .child(
                        IconButton::new(lucide::x(), tr!("common-close"))
                            .size(32.0)
                            .on_press(move |_| selected.set(None)),
                    ),
            )
            .child(if compact {
                row().child(open).child(isolate.clone())
            } else {
                row().child(open).child(beside)
            })
            .maybe_child(lonely.then(|| Text::new(tr!("map-card-lonely")).role(TextRole::Meta)))
            .maybe_child((!lonely).then(|| {
                ScrollView::new()
                    .width(Size::fill())
                    .height(Size::px(shown))
                    .child(ScrollContent::new(
                        rect()
                            .width(Size::fill())
                            .spacing(14.0)
                            .on_sized(move |e: Event<SizedEventData>| {
                                content.set_if_modified(e.area.height());
                            })
                            .children(sections),
                    ))
            }))
            .maybe_child((!compact && !lonely).then(|| row().child(isolate)))
            .child(row().child(action(
                Button::new(tr!("map-link-with")).tonal(),
                Box::new(move || {
                    let _ = &screen;
                    crate::flows::link_with_over(id);
                }),
            )))
    }
}

/// The map as a list: each connected document with its connections.
#[derive(Clone, PartialEq)]
struct DocumentList {
    screen: Screen,
    matches: Option<Vec<usize>>,
    bottom: f32,
}

impl Component for DocumentList {
    #[sismo::function("map::list")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let edge = if width_class().is_compact() {
            EDGE_COMPACT
        } else {
            EDGE
        };
        let graph = &self.screen.graph;
        let shown = self.screen.shown.read().clone();
        let seen = |d: usize| !shown.kinds_hidden.contains(&graph.docs[d].kind);
        let docs = (0..graph.docs.len())
            .filter(|&d| seen(d))
            .filter(|&d| is_match(self.matches.as_deref(), d))
            .map(|d| {
                let doc = &graph.docs[d];
                let id = doc.id;
                let screen = self.screen.clone();
                let ties: Vec<Element> = graph
                    .ties_of(d)
                    .filter(|(tie, other)| seen(*other) && !shown.ties_hidden.contains(&tie.kind))
                    .map(|(tie, other)| {
                        let other = &graph.docs[other];
                        let (_, color, _) = look(other, &p);
                        rect()
                            .width(Size::fill())
                            .horizontal()
                            .content(Content::Flex)
                            .cross_align(Alignment::Center)
                            .spacing(10.0)
                            .child(
                                rect()
                                    .width(Size::px(6.0))
                                    .height(Size::px(6.0))
                                    .corner_radius(3.0)
                                    .background(color),
                            )
                            .child(
                                rect().width(Size::flex(1.0)).child(
                                    Text::new(tr!(
                                        "map-list-tie",
                                        "name" => other.name.clone(),
                                        "words" => Relation::of(tie, d).words(tie.count),
                                    ))
                                    .color(p.t2),
                                ),
                            )
                            .into_element()
                    })
                    .collect();
                Lazy::new(
                    rect()
                        .width(Size::fill())
                        .margin((0.0, 0.0, 12.0, 0.0))
                        .padding(16.0)
                        .spacing(10.0)
                        .corner_radius(tokens::radius::LG)
                        .background(p.s2)
                        .a11y_role(AccessibilityRole::Button)
                        .on_tap(move |_| screen.go(id))
                        .child(Text::new(doc.name.clone()).role(TextRole::Strong).lines(2))
                        .children(ties),
                )
                .key(id.0)
                .into_element()
            });
        ScrollView::new()
            .width(Size::fill())
            .height(Size::fill())
            .child(ScrollContent::new(
                rect()
                    .width(Size::fill())
                    .padding((8.0, edge, self.bottom, edge))
                    .children(docs),
            ))
    }
}
