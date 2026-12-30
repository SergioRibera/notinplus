//! The bar of tools, and the sheet with the ones a phone leaves out.

use std::sync::{Arc, Mutex};

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{Group, ListRow, ModalController, Sheet, TapExt, Trailing, tokens, width_class};

use super::brush::{BrushPopover, open_colors};
use super::layers::Layers;
use super::{InkState, Tool, anchor, beside, color, divider, floating, named, round_swatch, tile};
use crate::canvas::{Board, lock};
use crate::library::ItemId;
use crate::settings::SettingsStore;
use crate::ui_mask::use_mask_slot;

/// The bar of tools.
#[derive(Clone)]
pub(super) struct Dock {
    pub(super) board: Arc<Mutex<Board>>,
    pub(super) item: Option<ItemId>,
    pub(super) state: InkState,
    pub(super) lift: f32,
    /// Fingers write: holding the hand makes them pan.
    pub(super) hand: bool,
}

impl PartialEq for Dock {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.board, &other.board)
            && self.item == other.item
            && self.state == other.state
            && self.hand == other.hand
            && self.lift.to_bits() == other.lift.to_bits()
    }
}

/// The corner that says a second press opens options.
fn corner_mark(on: bool) -> Rect {
    let p = palette();
    rect()
        .position(Position::new_absolute().right(4.0).bottom(4.0))
        .child(
            SvgViewer::new(Bytes::from_static(
                br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 6 6" fill="currentColor"><path d="M6 0v6H0z"/></svg>"#,
            ))
            .color(if on { p.accent_text } else { p.t3 })
            .width(Size::px(5.0))
            .height(Size::px(5.0)),
        )
}

impl Dock {
    /// A tool; pressing the active one tunes it.
    fn tool(&self, tool: Tool, bar: State<Area>) -> Element {
        let p = palette();
        let board = Arc::clone(&self.board);
        let item = self.item;
        let on = tool == *self.state.tool.read();
        let icon = if tool == Tool::Write {
            self.state.writer.read().icon()
        } else {
            tool.icon()
        };
        let inks = matches!(tool, Tool::Write | Tool::Highlighter | Tool::Shape);
        let name = tool.key().map_or_else(
            || tool.label(),
            |key| format!("{} ({})", tool.label(), key.to_uppercase()),
        );
        let button = tile(icon, tool.label(), if on { p.accent_text } else { p.t1 })
            .background(if on {
                p.accent_soft
            } else {
                Color::TRANSPARENT
            })
            .on_tap(move |e: Event<PressEventData>| {
                if on && tool.tunable() {
                    BrushPopover::open(Arc::clone(&board), tool, beside(*bar.peek(), &e));
                } else {
                    tool.activate(&board, item);
                }
            })
            .maybe_child((on && inks).then(|| {
                rect()
                    .position(Position::new_absolute().left(12.0).bottom(4.0))
                    .width(Size::px(16.0))
                    .height(Size::px(3.0))
                    .corner_radius(tokens::radius::FULL)
                    .background(color(*self.state.color.read()))
            }))
            .maybe_child(tool.tunable().then(|| corner_mark(on)));
        named(button, name)
    }

    /// Held, fingers pan instead of writing.
    fn hand(&self) -> Element {
        let (down, up) = (Arc::clone(&self.board), Arc::clone(&self.board));
        tile(
            freya::icons::lucide::hand(),
            tr!("ink-dock-hold-to-pan"),
            palette().t1,
        )
        .on_pointer_down(move |_| lock(&down).set_pan_hold(true))
        .on_global_pointer_up(move |_| lock(&up).set_pan_hold(false))
        .into_element()
    }

    /// The current ink; pressing opens the colours.
    fn swatch(&self, bar: State<Area>) -> Element {
        let board = Arc::clone(&self.board);
        rect()
            .width(Size::px(40.0))
            .height(Size::px(40.0))
            .center()
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(tr!("ink-color"))
            .on_tap(move |e: Event<PressEventData>| {
                let tool = super::Tool::of(&lock(&board));
                open_colors(Arc::clone(&board), tool, beside(*bar.peek(), &e), || {});
            })
            .child(round_swatch(color(*self.state.color.read()), true, 24.0))
            .into_element()
    }

    /// Undo or redo, dimmed while there is nothing to go to.
    fn step(
        &self,
        icon: Bytes,
        name: String,
        enabled: bool,
        step: fn(&mut Board) -> bool,
    ) -> Element {
        let p = palette();
        let board = Arc::clone(&self.board);
        let button =
            tile(icon, name.clone(), if enabled { p.t1 } else { p.t3 }).on_tap(move |_| {
                step(&mut lock(&board));
            });
        named(button, name)
    }

    fn undo(&self) -> Element {
        self.step(
            freya::icons::lucide::undo_2(),
            tr!("ink-undo"),
            *self.state.can_undo.read(),
            Board::undo,
        )
    }

    /// Phones: the everyday tools; the rest live under "More".
    fn phone_items(&self, bar: State<Area>) -> Vec<Element> {
        let mut items: Vec<Element> = [Tool::Select, Tool::Write, Tool::Highlighter, Tool::Eraser]
            .into_iter()
            .map(|tool| self.tool(tool, bar))
            .collect();
        items.push(self.swatch(bar));
        items.push(self.undo());
        let (board, item) = (Arc::clone(&self.board), self.item);
        let pdf = self.state.pdf;
        items.push(
            tile(
                freya::icons::lucide::ellipsis(),
                tr!("ink-more-tools"),
                palette().t1,
            )
            .on_tap(move |_| {
                let pdf = *pdf.peek();
                Sheet::titled(tr!("ink-tools-title"))
                    .child(MoreTools {
                        board: Arc::clone(&board),
                        item,
                        pdf,
                    })
                    .open();
            })
            .into_element(),
        );
        items
    }

    /// Wider screens: every tool, grouped.
    fn wide_items(&self, bar: State<Area>) -> Vec<Element> {
        use freya::icons::lucide;
        let mut items = vec![self.tool(Tool::Select, bar), divider()];
        items.extend(
            [Tool::Write, Tool::Highlighter, Tool::Eraser, Tool::Shape]
                .into_iter()
                .map(|tool| self.tool(tool, bar)),
        );
        items.push(divider());
        items.push(self.tool(Tool::Text, bar));
        if self.item.is_some() {
            items.push(self.tool(Tool::Image, bar));
        }
        items.push(self.tool(Tool::Point, bar));
        if *self.state.pdf.read() {
            items.push(self.tool(Tool::PdfText, bar));
        }
        items.extend([divider(), self.swatch(bar), divider(), self.undo()]);
        items.push(self.step(
            lucide::redo_2(),
            tr!("ink-redo"),
            *self.state.can_redo.read(),
            Board::redo,
        ));
        let board = Arc::clone(&self.board);
        items.push(named(
            tile(lucide::layers(), tr!("ink-layers"), palette().t1).on_tap(
                move |e: Event<PressEventData>| {
                    Layers::open(Arc::clone(&board), beside(*bar.peek(), &e));
                },
            ),
            tr!("ink-layers"),
        ));
        items
    }
}

impl Component for Dock {
    #[sismo::function("ink::dock_render")]
    fn render(&self) -> impl IntoElement {
        // Only read when something opens beside the bar.
        let mut bar = use_state(Area::default);
        let mut items: Vec<Element> = Vec::new();
        if self.hand {
            items.push(self.hand());
            items.push(divider());
        }
        items.extend(if width_class().is_compact() {
            self.phone_items(bar)
        } else {
            self.wide_items(bar)
        });
        let mask = use_mask_slot();
        rect()
            .position(Position::new_absolute().left(0.0).bottom(16.0 + self.lift))
            .width(Size::fill())
            .horizontal()
            .main_align(Alignment::Center)
            .child(
                floating()
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(2.0)
                    .padding((4.0, 6.0))
                    .corner_radius(tokens::radius::XL)
                    .on_sized(move |e: Event<SizedEventData>| {
                        mask.publish(e.area);
                        bar.set_if_modified(e.area);
                    })
                    .children(items),
            )
    }
}

/// The tools the phone bar leaves out.
#[derive(Clone)]
struct MoreTools {
    board: Arc<Mutex<Board>>,
    item: Option<ItemId>,
    pdf: bool,
}

impl PartialEq for MoreTools {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.board, &other.board) && self.item == other.item && self.pdf == other.pdf
    }
}

impl MoreTools {
    fn tile(&self, tool: Tool, on: bool) -> Element {
        let p = palette();
        let (board, item) = (Arc::clone(&self.board), self.item);
        let tint = if on { p.accent_text } else { p.t1 };
        rect()
            .width(Size::flex(1.0))
            .height(Size::px(80.0))
            .center()
            .spacing(8.0)
            .corner_radius(tokens::radius::LG)
            .background(if on { p.accent_soft } else { p.s3 })
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(tool.label())
            .on_tap(move |e: Event<PressEventData>| {
                ModalController::get().close();
                if on && tool.tunable() {
                    BrushPopover::open(Arc::clone(&board), tool, anchor(&e));
                } else {
                    tool.activate(&board, item);
                }
            })
            .child(notin_ui_kit::Icon::new(tool.icon()).size(22.0).color(tint))
            .child(
                label()
                    .text(tool.label())
                    .font_size(tokens::text::META)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .color(tint),
            )
            .into_element()
    }

    /// A row that closes the sheet and runs `run`.
    fn row(icon: Bytes, name: String, run: impl Fn() + 'static) -> ListRow {
        ListRow::new(name).icon(icon).on_press(move |_| {
            ModalController::get().close();
            run();
        })
    }
}

impl Component for MoreTools {
    #[sismo::function("ink::more_tools_render")]
    fn render(&self) -> impl IntoElement {
        use freya::icons::lucide;
        let beautify = SettingsStore::get().read().pen.beautify_writing;
        let (current, can_redo, places, hidden) = {
            let board = lock(&self.board);
            (
                Tool::of(&board),
                board.redo_depth() > 0,
                board.has_places(),
                board.places_hidden(),
            )
        };
        let tools = [Tool::Shape, Tool::Text, Tool::Image, Tool::Point]
            .into_iter()
            .filter(|tool| *tool != Tool::Image || self.item.is_some());
        let (redo, paste, layers, pdf) = (
            Arc::clone(&self.board),
            Arc::clone(&self.board),
            Arc::clone(&self.board),
            Arc::clone(&self.board),
        );
        let item = self.item;
        rect()
            .width(Size::fill())
            .spacing(12.0)
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::Flex)
                    .spacing(8.0)
                    .children(tools.map(|tool| self.tile(tool, tool == current))),
            )
            .child(
                Group::default()
                    .maybe_child(self.pdf.then(|| {
                        Self::row(Tool::PdfText.icon(), Tool::PdfText.label(), move || {
                            Tool::PdfText.activate(&pdf, item);
                        })
                    }))
                    .child(
                        Self::row(lucide::redo_2(), tr!("ink-redo"), move || {
                            lock(&redo).redo();
                        })
                        .enabled(can_redo),
                    )
                    .child(Self::row(
                        lucide::clipboard_paste(),
                        tr!("ink-paste"),
                        move || super::clipboard::paste(&paste, item, None),
                    ))
                    .child(Self::row(lucide::layers(), tr!("ink-layers"), move || {
                        let size = *Platform::get().current_window().root_size.peek();
                        Layers::open(
                            Arc::clone(&layers),
                            Area::new((size.width / 2.0, size.height).into(), (1.0, 1.0).into()),
                        );
                    }))
                    .maybe_child(places.then(|| {
                        let board = Arc::clone(&self.board);
                        Self::row(
                            super::menus::hide_icon(hidden),
                            super::menus::hide_label(hidden),
                            move || lock(&board).set_places_hidden(!hidden),
                        )
                    }))
                    .child(
                        ListRow::new(tr!("ink-beautify"))
                            .icon(lucide::wand_sparkles())
                            .trailing(Trailing::Switch {
                                on: beautify,
                                on_toggle: EventHandler::new(|on| {
                                    SettingsStore::get().update(|s| s.pen.beautify_writing = on);
                                }),
                            }),
                    ),
            )
    }
}
