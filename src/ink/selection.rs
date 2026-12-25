//! The bar over what is selected.

use std::sync::{Arc, Mutex};

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Action, ActionEntry, ActionList, Floating, Icon, ModalController, PaneArea, Popover,
    PopoverAlign, PopoverSide, TapExt, Text, TextRole, tokens,
};

use super::{
    INKS, InkState, MARKERS, beside, clipboard, color, divider, floating, named, round_swatch, tile,
};
use crate::canvas::{Board, Bounds, lock};
use crate::library::ItemId;
use crate::ui_mask::MaskSlot;

/// Room the box leaves around itself for its handles.
const HANDLES: f32 = 10.0;
/// Height the turning handle takes under the box.
const TURN: f32 = 34.0;

/// What can be done with the selection, while there is one and nobody
/// drags it.
#[derive(Clone)]
pub(super) struct Actions {
    pub(super) board: Arc<Mutex<Board>>,
    pub(super) item: Option<ItemId>,
    pub(super) state: InkState,
    pub(super) mask: MaskSlot,
}

impl PartialEq for Actions {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.board, &other.board)
            && self.item == other.item
            && self.state == other.state
    }
}

impl Component for Actions {
    #[sismo::function("ink::selection_render")]
    fn render(&self) -> impl IntoElement {
        let bounds = *self.state.selection.read();
        let ink = *self.state.selection_color.read();
        let read_only = *self.state.read_only.read();
        let cites = !*self.state.pdf.read();
        rect().maybe_child(bounds.map(|bounds| Bar {
            board: Arc::clone(&self.board),
            item: self.item,
            bounds,
            ink,
            read_only,
            cites,
            mask: self.mask,
        }))
    }
}

/// Makes a zone of what is selected, to cite it.
fn cite_button(run: impl Fn() + 'static) -> Element {
    let p = palette();
    rect()
        .horizontal()
        .height(Size::px(40.0))
        .padding((0.0, 10.0))
        .spacing(8.0)
        .cross_align(Alignment::Center)
        .corner_radius(tokens::radius::MD)
        .a11y_role(AccessibilityRole::Button)
        .a11y_alt(tr!("ink-cite"))
        .on_tap(move |_| run())
        .child(
            Icon::new(freya::icons::lucide::quote())
                .size(18.0)
                .color(p.accent_text),
        )
        .child(
            Text::new(tr!("ink-cite"))
                .role(TextRole::Strong)
                .color(p.accent_text),
        )
        .into_element()
}

#[derive(Clone)]
struct Bar {
    board: Arc<Mutex<Board>>,
    item: Option<ItemId>,
    /// Pane coordinates.
    bounds: Bounds,
    /// The colour all of it shares.
    ink: Option<[u8; 4]>,
    read_only: bool,
    /// What is selected can be cited.
    cites: bool,
    mask: MaskSlot,
}

impl PartialEq for Bar {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.board, &other.board)
            && self.bounds == other.bounds
            && self.ink == other.ink
            && self.item == other.item
            && self.read_only == other.read_only
            && self.cites == other.cites
    }
}

impl Bar {
    fn button(icon: Bytes, name: String, run: impl Fn() + 'static) -> Element {
        named(
            tile(icon, name.clone(), palette().t1).on_tap(move |_| run()),
            name,
        )
    }

    fn items(&self, bar: State<Area>) -> Vec<Element> {
        use freya::icons::lucide;
        let on = |run: fn(&mut Board)| {
            let board = Arc::clone(&self.board);
            move || run(&mut lock(&board))
        };
        let (copied, item) = (Arc::clone(&self.board), self.item);
        let copy = Self::button(lucide::copy(), tr!("ink-copy"), move || {
            clipboard::copy(&copied, item);
        });
        if self.read_only {
            return vec![copy];
        }
        let (inks, more) = (Arc::clone(&self.board), Arc::clone(&self.board));
        let ink = self.ink.map_or_else(|| palette().t3, color);
        let mut items = Vec::new();
        if self.item.is_some() && self.cites {
            let board = Arc::clone(&self.board);
            items.push(cite_button(move || {
                let mut board = lock(&board);
                if let Some(zone) = board.zone_from_selection() {
                    board.ask(crate::canvas::Ask::Card(zone));
                }
            }));
            items.push(divider());
        }
        items.extend([
            named(
                rect()
                    .width(Size::px(40.0))
                    .height(Size::px(40.0))
                    .center()
                    .a11y_role(AccessibilityRole::Button)
                    .a11y_alt(tr!("ink-color"))
                    .on_tap(move |e: Event<PressEventData>| {
                        Inks::open(Arc::clone(&inks), beside(*bar.peek(), &e));
                    })
                    .child(round_swatch(ink, true, 20.0)),
                tr!("ink-color"),
            ),
            Self::button(
                lucide::copy_plus(),
                tr!("ink-duplicate"),
                on(Board::selection_duplicate),
            ),
            copy,
            Self::button(
                lucide::trash_2(),
                tr!("ink-delete"),
                on(Board::selection_delete),
            ),
            divider(),
            named(
                tile(lucide::ellipsis(), tr!("ink-more"), palette().t1).on_tap(
                    move |e: Event<PressEventData>| open_more(&more, item, beside(*bar.peek(), &e)),
                ),
                tr!("ink-more"),
            ),
        ]);
        items
    }
}

impl Component for Bar {
    #[sismo::function("ink::selection_bar_render")]
    fn render(&self) -> impl IntoElement {
        // The bar floats over the selection in the window, kept inside the
        // pane and clear of the handles.
        let (x0, y0, x1, y1) = self.bounds;
        let mask = self.mask;
        // Only read when something opens beside the bar.
        let mut bar = use_state(Area::default);
        let pane = try_consume_context::<PaneArea>()
            .map(PaneArea::get)
            .unwrap_or_default();
        let around = Area::new(
            (pane.min_x() + x0, pane.min_y() + y0 - HANDLES).into(),
            (x1 - x0, 2.0f32.mul_add(HANDLES, y1 - y0) + TURN).into(),
        );
        let floating = Floating::new(
            around,
            floating()
                .horizontal()
                .cross_align(Alignment::Center)
                .spacing(2.0)
                .padding((2.0, 4.0))
                .corner_radius(tokens::radius::LG)
                .on_sized(move |e: Event<SizedEventData>| {
                    mask.publish(e.area);
                    bar.set_if_modified(e.area);
                })
                .children(self.items(bar)),
        )
        .above()
        .centered();
        if pane.width() > 0.0 {
            floating.bounds(pane)
        } else {
            floating
        }
    }
}

/// The rest of what can be done with the selection.
#[sismo::function("ink::selection_more")]
fn open_more(board: &Arc<Mutex<Board>>, item: Option<ItemId>, at: Area) {
    use freya::icons::lucide;
    let (writing, corrected, layers, source) = {
        let board = lock(board);
        (
            board.selection_has_writing(),
            board.selection_is_corrected(),
            board.layers_to_move_to(),
            board.selected_picture_source(),
        )
    };
    let on = |run: fn(&mut Board)| {
        let board = Arc::clone(board);
        move || run(&mut lock(&board))
    };
    let cut = Arc::clone(board);
    let mut entries = vec![ActionEntry::Item(
        Action::closing(tr!("ink-cut"), move || clipboard::cut(&cut, item))
            .icon(lucide::scissors())
            .shortcut(super::keys::ctrl("X")),
    )];
    if writing {
        entries.push(ActionEntry::Item(
            Action::closing(tr!("ink-selection-beautify"), on(Board::selection_beautify))
                .icon(lucide::wand_sparkles()),
        ));
    }
    if corrected {
        entries.push(ActionEntry::Item(
            Action::closing(tr!("ink-selection-original"), on(Board::selection_original))
                .icon(lucide::undo_dot()),
        ));
    }
    if !layers.is_empty() {
        let board = Arc::clone(board);
        entries.push(ActionEntry::Item(
            Action::closing(tr!("ink-change-layer"), move || {
                let header = ActionEntry::Header(tr!("ink-change-layer").into());
                let rows = layers.iter().cloned().map(|(id, name)| {
                    let board = Arc::clone(&board);
                    ActionEntry::Item(
                        Action::closing(name, move || lock(&board).selection_to_layer(id))
                            .icon(lucide::layers()),
                    )
                });
                ActionList::new(std::iter::once(header).chain(rows)).show_at(at);
            })
            .icon(lucide::layers())
            .submenu(),
        ));
    }
    if let Some(url) = source {
        entries.push(ActionEntry::Item(
            Action::closing(tr!("canvas-image-source"), move || {
                crate::plugins::navigate::open(
                    &notin_plugin::bookmark::SourceRef::from_link(&url),
                    notin_plugin::services::Placement::Preferred,
                );
            })
            .icon(lucide::external_link()),
        ));
    }
    ActionList::new(entries).show_at(at);
}

/// Colours for what is selected.
#[derive(Clone)]
struct Inks {
    board: Arc<Mutex<Board>>,
}

impl PartialEq for Inks {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.board, &other.board)
    }
}

impl Inks {
    fn open(board: Arc<Mutex<Board>>, at: Area) {
        Popover::new(at, Self { board })
            .width(260.0)
            .side(PopoverSide::Above)
            .align(PopoverAlign::Center)
            .estimated_height(110.0)
            .sheet_title(tr!("ink-color"))
            .open();
    }

    fn row(&self, colors: &[[u8; 4]], current: Option<[u8; 4]>) -> Rect {
        rect()
            .horizontal()
            .spacing(12.0)
            .children(colors.iter().map(|&c| {
                let board = Arc::clone(&self.board);
                round_swatch(color(c), current == Some(c), 28.0)
                    .a11y_role(AccessibilityRole::RadioButton)
                    .on_tap(move |_| {
                        lock(&board).selection_recolor(c);
                        ModalController::get().close();
                    })
                    .into_element()
            }))
    }
}

impl Component for Inks {
    #[sismo::function("ink::selection_inks_render")]
    fn render(&self) -> impl IntoElement {
        let current = lock(&self.board).selection_color();
        rect()
            .width(Size::fill())
            .padding(16.0)
            .spacing(14.0)
            .child(self.row(&INKS, current))
            .child(self.row(&MARKERS, current))
    }
}
