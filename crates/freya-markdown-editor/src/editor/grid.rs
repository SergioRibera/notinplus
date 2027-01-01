//! A table: its cells, and while it can be edited the handles of its rows
//! and columns and the buttons that add more.

use std::cell::Cell;
use std::rc::Rc;

use freya::icons::lucide;
use freya::prelude::*;

use super::Shared;
use super::block::{BlockView, TOUCH_FIRST};
use super::table::{AddColumnButton, ComputedHeader, TotalCell, check_mark, column_is_numeric};
use super::table_name::TableName;
use super::text::{CellLook, TableTouch, TextBlock, TextLook, TextPlace};
use crate::controller::{Line, Picking};
use crate::document::{
    BlockId, BlockKind, CellPos, Column, ColumnAlign, Evaluated, Pinned, Table, TextRole,
    TextTarget, ValuePlace,
};
use crate::labels::Label;
use crate::popup::{
    Anchored, Choice, MENU_ROW, MenuItem, OpenPopups, POPUP_MARGIN, choice_row, menu_separator,
    popup_bounds, popup_frame,
};
use crate::table_width::{CELL_PADDING, Overflowing, column_widths};
use crate::tap::{TapExt, take_lift};
use crate::theme::{EditorColors, EditorTheme};

/// Room around the cells the handles and buttons on the border reach into.
const EDGE: f32 = 12.0;
/// Room at the right for the button that adds a column.
const ADD_STRIP: f32 = 26.0;
/// Diameter of the button on a divider.
const ADD_BUTTON: f32 = 18.0;
/// Length and thickness of a handle.
const HANDLE: (f32, f32) = (28.0, 14.0);
/// How close to a divider the mouse has to come for its button to show, and
/// how far it can go before the button leaves.
const NEAR: (f32, f32) = (4.0, 14.0);
/// Travel that turns a press on a handle into a drag, and a touch on the
/// cells into a slide.
const SLOP: f32 = 8.0;

/// Layers over the cells, whose text sits a few layers up.
const FIXED_BACK: Layer = Layer::Relative(20);
const FIXED_COLUMN: Layer = Layer::Relative(22);
const MARKS: Layer = Layer::Relative(40);
const BUTTONS: Layer = Layer::Relative(44);

/// The divider a new row or column would go in: before the row or column
/// of that number.
type Gap = Line;

#[derive(Clone, Copy, Default, PartialEq)]
struct Hover {
    cell: Option<CellPos>,
    gap: Option<Gap>,
}

/// A press on the handle of `line` that may become a drag.
#[derive(Clone, Copy, PartialEq)]
struct Drag {
    line: Line,
    from: (f32, f32),
    /// The divider it would be dropped on, once it moves.
    over: Option<usize>,
}

/// What moves the table sideways.
#[derive(Clone, Copy, PartialEq)]
enum Slide {
    Finger {
        from: (f32, f32),
        scroll: f32,
        sliding: bool,
    },
    Bar {
        from: f32,
        scroll: f32,
    },
}

/// Where the rows and columns are, from the top left of the visible cells.
#[derive(Clone, PartialEq)]
pub(super) struct Places {
    widths: Vec<f32>,
    heights: Vec<f32>,
    scroll: f32,
    /// Width shown at once.
    shown: f32,
    /// The first column stays in view.
    fixed: bool,
    rows: usize,
    columns: usize,
    checks: bool,
}

impl Places {
    /// Left edge of column `column`, or the right edge of the last one.
    fn left(&self, column: usize) -> f32 {
        let left: f32 = self.widths[..column.min(self.widths.len())].iter().sum();
        if column == 0 && self.fixed {
            left
        } else {
            left - self.scroll
        }
    }

    fn top(&self, row: usize) -> f32 {
        self.heights.iter().take(row).sum()
    }

    fn width(&self) -> f32 {
        self.widths.iter().sum()
    }

    fn height(&self) -> f32 {
        self.heights.iter().sum()
    }

    /// Bottom of the last row, without the totals.
    fn bottom(&self) -> f32 {
        self.top(self.rows)
    }

    /// Where the columns that slide begin to show.
    fn sliding_edge(&self) -> f32 {
        if self.fixed {
            self.widths.first().copied().unwrap_or_default()
        } else {
            0.
        }
    }

    /// The visible part of a column, from its left to its right.
    fn visible_column(&self, column: usize) -> Option<(f32, f32)> {
        let left = self.left(column);
        let right = left + self.widths.get(column)?;
        let edge = if column == 0 { 0. } else { self.sliding_edge() };
        let (left, right) = (left.max(edge), right.min(self.shown));
        (right - left > 1.).then_some((left, right))
    }

    /// Whether the divider before `column` is in view.
    fn shows_divider(&self, column: usize) -> bool {
        let x = self.left(column);
        let edge = if column <= 1 { 0. } else { self.sliding_edge() };
        (edge - 0.5..=self.shown + 0.5).contains(&x)
    }

    fn cell_at(&self, (x, y): (f32, f32)) -> Option<CellPos> {
        if x < -EDGE || y < -EDGE || x > self.shown {
            return None;
        }
        let row = (0..self.rows).find(|row| y < self.top(row + 1))?;
        let column = (0..self.columns).find(|column| {
            self.visible_column(*column)
                .is_some_and(|(left, right)| (x >= left || *column == 0) && x < right)
        })?;
        Some(CellPos { row, column })
    }

    /// The divider next to the point, if any. The one already showing holds
    /// on longer, so its button can be reached along the line.
    fn gap_at(&self, (x, y): (f32, f32), showing: Option<Gap>) -> Option<Gap> {
        if x < -EDGE || y < -EDGE || x > self.shown + EDGE || y > self.bottom() + EDGE {
            return None;
        }
        let away = |gap: Gap| match gap {
            Line::Row(row) => (self.top(row) - y).abs(),
            Line::Column(column) => (self.left(column) - x).abs(),
        };
        let columns = (usize::from(self.checks)..=self.columns)
            .filter(|column| self.shows_divider(*column))
            .map(Line::Column);
        let mut gaps = (1..=self.rows).map(Line::Row).chain(columns);
        if let Some(showing) = showing
            && away(showing) <= NEAR.1
            && gaps.clone().any(|gap| gap == showing)
        {
            return Some(showing);
        }
        gaps.find(|gap| away(*gap) <= NEAR.0)
    }

    /// The divider a dragged `line` would land on with the pointer there.
    fn drop_at(&self, line: Line, (x, y): (f32, f32)) -> usize {
        match line {
            Line::Row(_) => (1..self.rows)
                .find(|row| y < self.top(*row) + self.heights[*row] / 2.)
                .unwrap_or(self.rows),
            Line::Column(_) => (usize::from(self.checks)..self.columns)
                .find(|column| x < self.left(*column) + self.widths[*column] / 2.)
                .unwrap_or(self.columns),
        }
    }
}

/// The cells and totals of a table while a value is chosen in the page.
#[derive(Clone, PartialEq)]
struct PickTargets {
    shared: Shared,
    block: BlockId,
    places: Rc<Places>,
    picking: Picking,
}

impl Component for PickTargets {
    #[expect(clippy::too_many_lines, reason = "declarative layout of the targets")]
    fn render(&self) -> impl IntoElement {
        let mut hovered = use_state(|| None::<(Column, Pinned)>);
        let controller = self.shared.controller;
        let theme = &self.shared.theme;
        let colors = &theme.colors;
        let places = &self.places;
        let document = controller.document();
        let Some(table) = document.table(self.block) else {
            return rect().into_element();
        };
        let chosen = self
            .picking
            .touched
            .as_ref()
            .and_then(|listed| match listed.place {
                ValuePlace::Table {
                    block,
                    column,
                    what,
                } if block == self.block => Some((column, what)),
                _ => None,
            });
        let cells = table
            .shown_columns()
            .enumerate()
            .filter_map(|(shown, column)| Some((places.visible_column(shown)?, column)))
            .flat_map(|(across, column)| {
                let total = table
                    .summary(column)
                    .map(|summary| (places.rows, Pinned::Total(summary)));
                (1..places.rows)
                    .map(|row| (row, Pinned::Cell(row)))
                    .chain(total)
                    .map(move |(row, what)| (across, column, row, what))
            })
            .filter_map(|(across, column, row, what)| {
                let listed = document.listed(self.block, column, what)?;
                listed.number?;
                Some((across, column, row, what, listed))
            });
        let targets = cells
            .enumerate()
            .map(|(key, ((left, right), column, row, what, listed))| {
                let here = Some((column, what));
                let marked = chosen == here || hovered() == here;
                let tip = (marked && !theme.touch).then(|| {
                    rect()
                        .position(
                            Position::new_absolute()
                                .left(0.)
                                .bottom(places.heights[row] + 4.),
                        )
                        .layer(Layer::Overlay)
                        .interactive(false)
                        .child(
                            popup_frame(colors).padding((5., 9.)).child(
                                label()
                                    .max_lines(1)
                                    .font_size(12.5)
                                    .color(colors.popup_text)
                                    .text(format!(
                                        "{}: {}",
                                        theme.labels.value_name(&listed.name),
                                        listed.text
                                    )),
                            ),
                        )
                });
                rect()
                    .key(key)
                    .position(Position::new_absolute().left(left).top(places.top(row)))
                    .layer(BUTTONS)
                    .width(Size::px(right - left))
                    .height(Size::px(places.heights[row]))
                    .corner_radius(4.)
                    .cursor(CursorIcon::Pointer)
                    .background(if marked {
                        colors.accent.with_a(48)
                    } else {
                        colors.accent.with_a(14)
                    })
                    .border(
                        Border::new()
                            .width(if marked { 2. } else { 0. })
                            .alignment(BorderAlignment::Inner)
                            .fill(colors.accent),
                    )
                    .on_pointer_enter(move |event: Event<PointerEventData>| {
                        if matches!(event.data(), PointerEventData::Mouse(_)) {
                            hovered.set_if_modified(here);
                        }
                    })
                    .on_pointer_leave(move |_| hovered.set_if_modified(None))
                    .on_focus_press(|event: Event<FocusPressEventData>| event.stop_propagation())
                    .on_tap(move |event: Event<PressEventData>| {
                        event.stop_propagation();
                        controller.pick_on_page(Some(Picking {
                            touched: Some(listed.clone()),
                            accepted: matches!(event.data(), PressEventData::Mouse(_)),
                        }));
                    })
                    .maybe_child(tip)
                    .into_element()
            });
        rect()
            .position(Position::new_absolute().left(0.).top(0.))
            .layer(BUTTONS)
            .children(targets)
            .into_element()
    }
}

/// Where `line` ends when dropped on the divider before `gap`.
const fn dropped_index(from: usize, gap: usize) -> usize {
    if gap > from { gap - 1 } else { gap }
}

#[allow(clippy::cast_possible_truncation, reason = "window coordinates")]
const fn point(location: CursorPoint) -> (f32, f32) {
    (location.x as f32, location.y as f32)
}

#[derive(Clone, PartialEq)]
pub(super) struct TableView {
    pub(super) view: BlockView,
}

impl TableView {
    /// The cells of a row, typed and computed.
    fn cells(
        &self,
        table: &Table,
        evaluated: &Evaluated,
        places: &Places,
        row: usize,
    ) -> Vec<Element> {
        let shared = &self.view.shared;
        let theme = &shared.theme;
        let colors = &theme.colors;
        let block = self.view.block.id;
        let header = row == 0;
        let checked = table.is_checked(row);
        let look = |column: usize| cell_look(theme, places, column, header);
        let typed = (0..table.columns().len()).map(|column| {
            if table.is_check_cell(row, column) {
                return look(column)
                    .frame()
                    .key(column)
                    .cross_align(Alignment::center())
                    .child(check_mark(shared, block, row, checked))
                    .into_element();
            }
            let target = TextTarget {
                block,
                cell: Some(CellPos { row, column }),
            };
            let align = match table.columns().get(column) {
                Some(ColumnAlign::Center) => TextAlign::Center,
                Some(ColumnAlign::Right) => TextAlign::Right,
                _ => TextAlign::Left,
            };
            let content = table.cell(row, column).cloned().unwrap_or_default();
            TextBlock {
                placeholder: None,
                cell: Some(look(column)),
                ..self.view.text(
                    target,
                    &content,
                    TextRole::Rich,
                    TextPlace::Cell,
                    TextLook {
                        weight: header.then_some(FontWeight::BOLD),
                        color: (checked && !header).then_some(colors.muted),
                        align,
                        ..TextLook::default()
                    },
                )
            }
            .into_element()
        });
        let computed = table
            .computed()
            .iter()
            .enumerate()
            .map(|(index, computed)| {
                let column = table.columns().len() + index;
                if header {
                    return look(column)
                        .frame()
                        .key(column)
                        .child(ComputedHeader {
                            shared: shared.clone(),
                            block,
                            index,
                            header: computed.header.clone(),
                        })
                        .into_element();
                }
                // A cell that cannot be calculated names the column to look at.
                let (text, size) = evaluated.computed_text(index, row - 1).map_or_else(
                    || {
                        let why =
                            evaluated.unread[index][row - 1].map_or_else(String::new, |unread| {
                                format!(
                                    "{} {}",
                                    theme.labels.get(Label::NoNumberIn),
                                    table.column_name(unread)
                                )
                            });
                        (why, theme.px(10.5))
                    },
                    |value| (value, theme.body_size),
                );
                CellLook {
                    background: colors.code_background.with_a(80),
                    ..look(column)
                }
                .frame()
                .key(column)
                .child(
                    label()
                        .width(Size::fill())
                        .color(colors.muted)
                        .font_size(size)
                        .text_align(TextAlign::Right)
                        .text(text),
                )
                .into_element()
            });
        typed.chain(computed).collect()
    }

    fn totals(
        &self,
        table: &Table,
        evaluated: &Evaluated,
        places: &Places,
        editing: bool,
    ) -> Vec<Element> {
        let shared = &self.view.shared;
        let theme = &shared.theme;
        let checks = table.has_check_column();
        (0..table.columns().len())
            .map(Column::Data)
            .chain((0..table.computed().len()).map(Column::Computed))
            .enumerate()
            .map(|(shown, column)| {
                let total = evaluated.totals.get(shown).cloned().flatten();
                let summary = total.as_ref().map(|total| total.summary);
                CellLook {
                    padding: (theme.px(3.), theme.px(4.)),
                    ..cell_look(theme, places, shown, false)
                }
                .frame()
                .key(shown)
                .maybe_child((summary.is_some() || editing).then(|| TotalCell {
                    shared: shared.clone(),
                    block: self.view.block.id,
                    column,
                    summary,
                    total,
                    numeric: column_is_numeric(table, column),
                    checks,
                    is_check_column: checks && column == Column::Data(0),
                }))
                .into_element()
            })
            .collect()
    }

    fn row_menu(
        &self,
        table: &Table,
        row: usize,
        mut picked: State<Option<Line>>,
        mut menu: LineMenu,
    ) -> Element {
        let controller = self.view.shared.controller;
        let block = self.view.block.id;
        let last = table.rows().len() - 1;
        menu.item(Label::RowAbove, lucide::arrow_up_to_line(), move || {
            controller.table_insert_row(block, row);
        });
        menu.item(Label::RowBelow, lucide::arrow_down_to_line(), move || {
            controller.table_insert_row(block, row + 1);
        });
        menu.item(Label::Duplicate, lucide::copy(), move || {
            controller.table_duplicate_row(block, row);
        });
        // The menu stays, so a row can go up several places.
        let mut go = move |to: usize| {
            controller.table_move_row(block, row, to);
            picked.set(Some(Line::Row(to)));
        };
        let up = menu
            .choice(Label::MoveUp, lucide::arrow_up(), move || go(row - 1))
            .enabled(row > 1);
        let down = menu
            .choice(Label::MoveDown, lucide::arrow_down(), move || go(row + 1))
            .enabled(row < last);
        menu.choices(Label::Move, [up, down]);
        menu.remove(Label::RemoveRow, move || {
            controller.table_remove_row(block, row);
        });
        menu.frame()
    }

    fn column_menu(
        &self,
        table: &Table,
        column: usize,
        mut picked: State<Option<Line>>,
        mut menu: LineMenu,
    ) -> Element {
        let controller = self.view.shared.controller;
        let block = self.view.block.id;
        let first = usize::from(table.has_check_column());
        let last = table.columns().len() - 1;
        // The check marks stay in front of everything, as they are.
        let is_check = table.is_check_column(column);
        if !is_check {
            menu.item(
                Label::ColumnBefore,
                lucide::arrow_left_to_line(),
                move || {
                    controller.table_insert_column(block, column);
                },
            );
        }
        menu.item(
            Label::ColumnAfter,
            lucide::arrow_right_to_line(),
            move || {
                controller.table_insert_column(block, column + 1);
            },
        );
        if !is_check {
            menu.item(Label::Duplicate, lucide::copy(), move || {
                controller.table_duplicate_column(block, column);
            });
            let mut go = move |to: usize| {
                controller.table_move_column(block, column, to);
                picked.set(Some(Line::Column(to)));
            };
            let left = menu
                .choice(
                    Label::MoveLeft,
                    lucide::arrow_left(),
                    move || go(column - 1),
                )
                .enabled(column > first);
            let right = menu
                .choice(Label::MoveRight, lucide::arrow_right(), move || {
                    go(column + 1);
                })
                .enabled(column < last);
            menu.choices(Label::Move, [left, right]);

            let now = match table.columns()[column] {
                ColumnAlign::None => ColumnAlign::Left,
                align => align,
            };
            let aligns = [
                (
                    Label::AlignLeft,
                    lucide::text_align_start(),
                    ColumnAlign::Left,
                ),
                (
                    Label::AlignCenter,
                    lucide::text_align_center(),
                    ColumnAlign::Center,
                ),
                (
                    Label::AlignRight,
                    lucide::text_align_end(),
                    ColumnAlign::Right,
                ),
            ]
            .map(|(label, icon, align)| Choice {
                selected: now == align,
                ..menu.choice(label, icon, move || {
                    controller.table_set_align(block, column, align);
                })
            });
            menu.choices(Label::Alignment, aligns);
        }
        let orders = [
            (Label::SortAscending, lucide::arrow_up_narrow_wide(), false),
            (
                Label::SortDescending,
                lucide::arrow_down_wide_narrow(),
                true,
            ),
        ]
        .map(|(label, icon, descending)| {
            let close = menu.close.clone();
            menu.choice(label, icon, move || {
                controller.table_sort(block, column, descending);
                close.call(());
            })
            .enabled(table.rows().len() > 2)
        });
        menu.choices(Label::Sort, orders);
        if last > 0 {
            menu.remove(Label::RemoveColumn, move || {
                controller.table_remove_column(block, column);
            });
        }
        menu.frame()
    }
}

/// Menu of a row or a column, entry by entry.
struct LineMenu {
    theme: Rc<EditorTheme>,
    close: EventHandler<()>,
    rows: Vec<Element>,
}

impl LineMenu {
    fn push(&mut self, item: &MenuItem) {
        let row = item.row(
            self.rows.len(),
            &self.theme.colors,
            Some(self.close.clone()),
        );
        self.rows.push(row);
    }

    fn item(&mut self, label: Label, icon: Bytes, run: impl FnMut() + 'static) {
        let item = MenuItem::new(self.theme.labels.get(label), run)
            .icon(icon, self.theme.colors.popup_muted);
        self.push(&item);
    }

    /// The entry that removes the row or column, apart from the others.
    fn remove(&mut self, label: Label, run: impl FnMut() + 'static) {
        self.rows.push(menu_separator(&self.theme.colors));
        let item = MenuItem::new(self.theme.labels.get(label), run)
            .icon(lucide::trash_2(), self.theme.colors.caution);
        self.push(&item);
    }

    fn choice(&self, label: Label, icon: Bytes, mut run: impl FnMut() + 'static) -> Choice {
        Choice {
            icon,
            name: self.theme.labels.get(label).to_owned(),
            selected: false,
            enabled: true,
            on_press: EventHandler::new(move |()| run()),
        }
    }

    fn choices(&mut self, label: Label, choices: impl IntoIterator<Item = Choice>) {
        let row = choice_row(
            self.rows.len(),
            self.theme.labels.get(label),
            &self.theme.colors,
            choices,
        );
        self.rows.push(row);
    }

    /// The menu, which scrolls when there is not room for all of it.
    #[expect(clippy::cast_precision_loss, reason = "a handful of entries")]
    fn frame(self) -> Element {
        let height = self.rows.len() as f32 * MENU_ROW;
        let room = 2.0f32.mul_add(-POPUP_MARGIN, popup_bounds().height()) - 8.;
        let frame = popup_frame(&self.theme.colors)
            .padding(4.)
            .width(Size::px(248.));
        if room > 0. && height > room {
            frame.child(ScrollView::new().height(Size::px(room)).children(self.rows))
        } else {
            frame.children(self.rows)
        }
        .into_element()
    }
}

fn cell_look(theme: &EditorTheme, places: &Places, column: usize, header: bool) -> CellLook {
    let colors = &theme.colors;
    CellLook {
        width: places.widths[column],
        padding: (theme.px(6.), theme.px(CELL_PADDING)),
        background: if header {
            colors.code_background
        } else {
            Color::TRANSPARENT
        },
        border: colors.border,
        line: theme.px(0.5),
        layer: if column == 0 && places.fixed {
            FIXED_COLUMN
        } else {
            Layer::default()
        },
    }
}

/// `cells` side by side, all but the first moved `scroll` to the left. They
/// sit in one row so every cell stretches to the tallest one.
fn row_of(key: usize, cells: Vec<Element>, places: &Places) -> Rect {
    let mut cells = cells.into_iter();
    let (first, scroll) = if places.fixed {
        (cells.next(), places.scroll)
    } else {
        (None, places.scroll)
    };
    rect()
        .key(key)
        .horizontal()
        .content(Content::fit())
        .width(Size::fill())
        .maybe_child(first)
        .child(
            rect()
                .key("scroll")
                .width(Size::px(0.))
                .height(Size::px(1.))
                .margin((0., 0., 0., -scroll)),
        )
        .children(cells)
}

/// What shows of a handle.
fn grip(icon: Bytes, (width, height): (f32, f32), chosen: bool, colors: &EditorColors) -> Rect {
    let (background, border, dots) = if chosen {
        (colors.accent, colors.accent, colors.popup_background)
    } else {
        (colors.popup_background, colors.border, colors.popup_muted)
    };
    rect()
        .width(Size::px(width))
        .height(Size::px(height))
        .corner_radius(HANDLE.1 / 2.)
        .center()
        .background(background)
        .border(
            Border::new()
                .width(1.)
                .alignment(BorderAlignment::Inner)
                .fill(border),
        )
        .child(
            SvgViewer::new(icon)
                .color(dots)
                .width(Size::px(12.))
                .height(Size::px(12.)),
        )
}

/// Round button that adds a row or a column on a divider.
fn add_button(
    (x, y): (f32, f32),
    name: &str,
    colors: &EditorColors,
    mut on_press: impl FnMut() + 'static,
) -> Element {
    // Fingers get more than what is drawn.
    let side = if TOUCH_FIRST { 32. } else { ADD_BUTTON + 4. };
    rect()
        .position(
            Position::new_absolute()
                .left(x - side / 2.)
                .top(y - side / 2.),
        )
        .layer(BUTTONS)
        .width(Size::px(side))
        .height(Size::px(side))
        .center()
        .cursor(CursorIcon::Pointer)
        .a11y_alt(name.to_owned())
        .on_pointer_down(|event: Event<PointerEventData>| event.stop_propagation())
        .on_touch_start(|event: Event<TouchEventData>| event.stop_propagation())
        .on_tap(move |event: Event<PressEventData>| {
            event.stop_propagation();
            on_press();
        })
        .child(
            rect()
                .width(Size::px(ADD_BUTTON))
                .height(Size::px(ADD_BUTTON))
                .corner_radius(ADD_BUTTON / 2.)
                .center()
                .background(colors.accent)
                .child(
                    SvgViewer::new(lucide::plus())
                        .color(colors.popup_background)
                        .width(Size::px(13.))
                        .height(Size::px(13.)),
                ),
        )
        .into_element()
}

impl Component for TableView {
    #[allow(clippy::too_many_lines, reason = "the gestures of one table")]
    #[cfg_attr(feature = "sismo", sismo::function("markdown::block_table"))]
    fn render(&self) -> impl IntoElement {
        let mut room = use_state(|| 0f32);
        let mut scroll = use_state(|| 0f32);
        let mut heights = use_state(Vec::<f32>::new);
        let mut hover = use_state(Hover::default);
        let mut picked = use_state(|| None::<Line>);
        let menu_open = use_state(|| false);
        let drag = use_state(|| None::<Drag>);
        let mut slide = use_state(|| None::<Slide>);
        // Read only by the gestures: scrolling the page moves it.
        let mut origin = use_state(|| (0f32, 0f32));
        let touch = use_provide_context(TableTouch::default);
        let scroll_views = use_hook(EnclosingScrollViews::get);
        let popups = use_provide_context(OpenPopups::new);
        let was_covered = use_hook(|| Rc::new(Cell::new(false)));
        let last_focus = use_hook(|| Rc::new(Cell::new(None::<CellPos>)));

        let BlockKind::Table(table) = &self.view.block.kind else {
            return rect().into_element();
        };
        let shared = &self.view.shared;
        let theme = &shared.theme;
        let colors = &theme.colors;
        let labels = &theme.labels;
        let controller = shared.controller;
        let block = self.view.block.id;
        let editable = !shared.read_only;
        let caret_cell = self
            .view
            .focused
            .filter(|target| target.block == block)
            .and_then(|target| target.cell);
        let editing = editable && caret_cell.is_some();
        let evaluated = table.evaluate();
        let with_totals = editing || evaluated.has_totals();
        let picking = controller.picking();
        let row_count = table.rows().len();

        // Before the first layout there is no width to share yet.
        let measured = room();
        // Under a finger the bar adds columns, and the table keeps its width
        // from reading to writing.
        let strip = if editable && !theme.touch {
            ADD_STRIP
        } else {
            0.
        };
        let shown = if measured > 0. {
            measured - strip
        } else {
            600.
        }
        .max(1.);
        let widths = column_widths(table, &evaluated, theme, shown, Overflowing::Scrolls);
        let whole: f32 = widths.iter().sum();
        let furthest = (whole - shown).max(0.);
        let furthest = if furthest < 1. { 0. } else { furthest };
        // Something has to hide what slides below the first column, and it
        // must leave room for the rest.
        let fixed = furthest > 0.
            && colors.surface.a() == 255
            && widths.first().is_some_and(|first| *first < shown * 0.5);
        let mut places = Places {
            widths,
            heights: heights.read().clone(),
            scroll: scroll().clamp(0., furthest),
            shown,
            fixed,
            rows: row_count,
            columns: table.columns().len(),
            checks: table.has_check_column(),
        };
        let line_height = theme.body_size.mul_add(theme.line_height, theme.px(12.));
        places
            .heights
            .resize(row_count + usize::from(with_totals), line_height);

        if last_focus.replace(caret_cell) != caret_cell {
            if !*menu_open.peek() {
                picked.set_if_modified(None);
            }
            // The caret stepped into a cell out of sight. Not while a finger
            // holds the table: that would pull it back.
            if let Some(cell) = caret_cell
                && !matches!(*slide.peek(), Some(Slide::Finger { .. }))
                && measured > 0.
                && !(fixed && cell.column == 0)
                && let Some(width) = places.widths.get(cell.column)
            {
                let left = places.left(cell.column);
                let edge = places.sliding_edge();
                let hidden = if left < edge {
                    left - edge
                } else {
                    (left + width - shown).max(0.).min(left - edge)
                };
                places.scroll = (places.scroll + hidden).clamp(0., furthest);
                scroll.set_if_modified(places.scroll);
            }
        }
        let places = Rc::new(places);

        let rows = (0..row_count)
            .map(|row| row_of(row, self.cells(table, &evaluated, &places, row), &places));
        let totals = with_totals.then(|| {
            row_of(
                row_count,
                self.totals(table, &evaluated, &places, editing),
                &places,
            )
        });
        let rows = rows.chain(totals).enumerate().map(|(row, line)| {
            line.on_sized(move |event: Event<SizedEventData>| {
                let height = event.area.height();
                if heights
                    .peek()
                    .get(row)
                    .is_none_or(|known| (known - height).abs() > 0.1)
                {
                    let mut heights = heights.write();
                    if heights.len() <= row {
                        heights.resize(row + 1, 0.);
                    }
                    heights[row] = height;
                }
            })
            .into_element()
        });
        let frame = rect()
            .width(Size::px(shown.min(places.width())))
            .corner_radius(theme.px(6.))
            .overflow(Overflow::Clip)
            .border(
                Border::new()
                    .width(1.)
                    .alignment(BorderAlignment::Inner)
                    .fill(colors.border),
            )
            .children(rows)
            .maybe_child(places.fixed.then(|| {
                rect()
                    .position(Position::new_absolute().left(0.).top(0.))
                    .layer(FIXED_BACK)
                    .interactive(false)
                    .width(Size::px(places.widths[0]))
                    .height(Size::px(places.height()))
                    .background(colors.surface)
                    .maybe(places.scroll > 0., |back| {
                        back.shadow(
                            Shadow::new()
                                .x(2.)
                                .blur(6.)
                                .color(Color::from_argb(90, 0, 0, 0)),
                        )
                    })
            }));

        let gesture = Gestures {
            places: Rc::clone(&places),
            origin,
        };
        // The mouse went its way while a popup was open: what it was over
        // before says nothing.
        let covered = popups.any();
        if was_covered.replace(covered) && !covered {
            hover.set_if_modified(Hover::default());
        }
        let marked = self
            .view
            .shared
            .marked
            .filter(|(block, _)| *block == self.view.block.id)
            .map(|(_, line)| line);
        let chosen = picked().or(marked);
        let mut hovered = *hover.read();
        if covered || chosen.is_some() {
            hovered.gap = None;
        }
        let dragging = drag().filter(|drag| drag.over.is_some());
        let stage = rect()
            .on_sized(move |event: Event<SizedEventData>| {
                origin.set_if_modified((event.area.min_x(), event.area.min_y()));
                controller.record_table_area(block, event.area);
            })
            .child(frame)
            .children(self.marks(&places, chosen, dragging, hovered.gap))
            .children(if editable && !theme.touch {
                self.controls(
                    table,
                    &gesture,
                    hovered,
                    caret_cell,
                    Handles {
                        picked,
                        menu_open,
                        drag,
                    },
                )
            } else {
                Vec::new()
            })
            .children(picking.map(|picking| {
                PickTargets {
                    shared: shared.clone(),
                    block,
                    places: Rc::clone(&places),
                    picking,
                }
                .into_element()
            }));
        let bar = (furthest > 0.).then(|| {
            let track = shown;
            let width = (track * track / whole).max(32.);
            let left = places.scroll / furthest * (track - width);
            rect()
                .width(Size::px(track))
                .padding((4., 0.))
                .child(
                    rect()
                        .margin((0., 0., 0., left))
                        .width(Size::px(width))
                        .height(Size::px(4.))
                        .corner_radius(2.)
                        .background(colors.muted.with_a(if slide.read().is_some() {
                            200
                        } else {
                            110
                        })),
                )
                .on_pointer_down(move |event: Event<PointerEventData>| {
                    event.stop_propagation();
                    slide.set(Some(Slide::Bar {
                        from: point(event.global_location()).0,
                        scroll: *scroll.peek(),
                    }));
                })
        });
        let per_pixel = {
            let width = (shown * shown / whole.max(1.)).max(32.);
            furthest / (shown - width).max(1.)
        };

        let show_adders = editing || (editable && hovered.cell.is_some());
        let adder = |name: Label| {
            rect()
                .corner_radius(6.)
                .center()
                .background(colors.code_background)
                .cursor(CursorIcon::Pointer)
                .a11y_alt(labels.get(name).to_owned())
                .child(
                    SvgViewer::new(lucide::plus())
                        .color(colors.muted)
                        .width(Size::px(14.))
                        .height(Size::px(14.)),
                )
        };
        let add_column = (editable && !theme.touch).then(|| {
            rect()
                .width(Size::px(ADD_STRIP))
                .padding((0., 0., 0., 6.))
                .maybe_child(show_adders.then(|| AddColumnButton {
                    shared: shared.clone(),
                    block,
                    columns: places.columns,
                    checks: places.checks,
                    height: places.bottom(),
                }))
        });
        let add_row = editing.then(|| {
            adder(Label::AddRow)
                .width(Size::px(shown.min(places.width())))
                .height(Size::px(if TOUCH_FIRST { 32. } else { 22. }))
                .margin((6., 0., 0., 0.))
                .on_tap(move |event: Event<PressEventData>| {
                    event.stop_propagation();
                    controller.table_insert_row(block, row_count);
                })
        });

        let hover_places = gesture;
        let (slid, selecting) = (Rc::clone(&touch.slid), Rc::clone(&touch.selecting));
        rect()
            // The handles sit on the border, half out of the table: the
            // mouse is still over it there.
            .margin((-EDGE, 0., 0., -EDGE))
            .padding((EDGE, 0., 0., EDGE))
            .width(Size::fill())
            .maybe(editable, |view| {
                view.on_pointer_move(move |event: Event<PointerEventData>| {
                    if !matches!(event.data(), PointerEventData::Mouse(_))
                        || drag.peek().is_some()
                        || popups.peek_any()
                    {
                        return;
                    }
                    let at = hover_places.local(event.global_location());
                    let gap = hover_places.places.gap_at(at, hover.peek().gap);
                    hover.set_if_modified(Hover {
                        cell: hover_places.places.cell_at(at),
                        gap,
                    });
                })
                .on_pointer_leave(move |_| {
                    // Without the mouse the button of an open popup would go.
                    if !popups.peek_any() {
                        hover.set_if_modified(Hover::default());
                    }
                })
            })
            .on_pointer_down(move |event: Event<PointerEventData>| {
                slid.set(false);
                selecting.set(false);
                if !*menu_open.peek() {
                    picked.set_if_modified(None);
                }
                if furthest > 0. && matches!(event.data(), PointerEventData::Touch(_)) {
                    slide.set(Some(Slide::Finger {
                        from: point(event.global_location()),
                        scroll: *scroll.peek(),
                        sliding: false,
                    }));
                }
            })
            .maybe(furthest > 0., |view| {
                let touch = touch.clone();
                view.on_wheel(move |event: Event<WheelEventData>| {
                    #[allow(clippy::cast_possible_truncation, reason = "pixel deltas")]
                    let (dx, dy) = (event.delta_x as f32, event.delta_y as f32);
                    if dx.abs() > dy.abs() {
                        event.stop_propagation();
                        let from = scroll.peek().clamp(0., furthest);
                        scroll.set_if_modified((from - dx).clamp(0., furthest));
                    }
                })
                .on_capture_global_pointer_move(move |event: Event<PointerEventData>| {
                    let Some(now) = *slide.peek() else {
                        return;
                    };
                    let (x, y) = point(event.global_location());
                    match now {
                        Slide::Bar {
                            from,
                            scroll: start,
                        } => {
                            let to = (x - from).mul_add(per_pixel, start);
                            scroll.set_if_modified(to.clamp(0., furthest));
                        }
                        Slide::Finger {
                            from,
                            scroll: start,
                            sliding,
                        } => {
                            let (dx, dy) = (x - from.0, y - from.1);
                            if touch.selecting.get() || (!sliding && dy.abs() > dx.abs()) {
                                slide.set(None);
                                return;
                            }
                            // The page must not follow the finger as well.
                            scroll_views.take_over_drag();
                            if sliding || dx.abs() >= SLOP {
                                touch.slid.set(true);
                                slide.set_if_modified(Some(Slide::Finger {
                                    from,
                                    scroll: start,
                                    sliding: true,
                                }));
                                scroll.set_if_modified((start - dx).clamp(0., furthest));
                            }
                        }
                    }
                })
                .on_capture_global_pointer_up(
                    move |event: Event<PointerEventData>| {
                        if matches!(
                            *slide.peek(),
                            Some(Slide::Bar { .. } | Slide::Finger { sliding: true, .. })
                        ) {
                            take_lift(event.global_location());
                        }
                        slide.set_if_modified(None);
                    },
                )
            })
            .child(
                rect()
                    .width(Size::fill())
                    .on_sized(move |event: Event<SizedEventData>| {
                        room.set_if_modified(event.area.width());
                    })
                    .maybe_child(table.name().map(|name| TableName {
                        shared: shared.clone(),
                        block,
                        name: Some(name.to_owned()),
                    }))
                    .child(rect().horizontal().child(stage).maybe_child(add_column))
                    .maybe_child(bar)
                    .maybe_child(add_row)
                    // Under it, for its cells to stay where they were
                    // touched.
                    .maybe_child((editing && table.name().is_none()).then(|| TableName {
                        shared: shared.clone(),
                        block,
                        name: None,
                    })),
            )
            .into_element()
    }
}

/// What a gesture needs to know to tell where it is.
#[derive(Clone)]
struct Gestures {
    places: Rc<Places>,
    origin: State<(f32, f32)>,
}

impl Gestures {
    fn local(&self, location: CursorPoint) -> (f32, f32) {
        let (x, y) = point(location);
        let origin = *self.origin.peek();
        (x - origin.0, y - origin.1)
    }
}

/// State the handles share.
#[derive(Clone, Copy)]
struct Handles {
    picked: State<Option<Line>>,
    menu_open: State<bool>,
    drag: State<Option<Drag>>,
}

impl TableView {
    /// Paint over the picked row or column, and the divider something goes
    /// in.
    fn marks(
        &self,
        places: &Places,
        picked: Option<Line>,
        dragging: Option<Drag>,
        gap: Option<Gap>,
    ) -> Vec<Element> {
        let colors = &self.view.shared.theme.colors;
        let mark = |key: &'static str, left: f32, top: f32, width: f32, height: f32| {
            rect()
                .key(key)
                .position(Position::new_absolute().left(left).top(top))
                .layer(MARKS)
                .interactive(false)
                .width(Size::px(width))
                .height(Size::px(height))
        };
        let across = places.shown.min(places.width());
        let mut marks = Vec::new();
        let area = match picked {
            Some(Line::Row(row)) if row < places.rows => {
                Some((0., places.top(row), across, places.heights[row]))
            }
            Some(Line::Column(column)) => places
                .visible_column(column)
                .map(|(left, right)| (left, 0., right - left, places.bottom())),
            _ => None,
        };
        if let Some((left, top, width, height)) = area {
            marks.push(
                mark("picked", left, top, width, height)
                    .background(colors.accent.with_a(38))
                    .border(
                        Border::new()
                            .width(1.5)
                            .alignment(BorderAlignment::Inner)
                            .fill(colors.accent),
                    )
                    .into_element(),
            );
        }
        let divider = dragging
            .and_then(|drag| {
                let over = drag.over?;
                Some(match drag.line {
                    Line::Row(_) => Line::Row(over),
                    Line::Column(_) => Line::Column(over),
                })
            })
            .or(gap);
        let thick = if dragging.is_some() { 3. } else { 2. };
        let divider = match divider {
            Some(Line::Row(row)) => Some((0., places.top(row) - thick / 2., across, thick)),
            Some(Line::Column(column)) if places.shows_divider(column) => {
                Some((places.left(column) - thick / 2., 0., thick, places.bottom()))
            }
            _ => None,
        };
        if let Some((left, top, width, height)) = divider {
            marks.push(
                mark("divider", left, top, width, height)
                    .background(colors.accent)
                    .into_element(),
            );
        }
        marks
    }

    /// Handles of the row and column in use, and the buttons that add more
    /// on their dividers.
    fn controls(
        &self,
        table: &Table,
        gesture: &Gestures,
        hovered: Hover,
        caret: Option<CellPos>,
        handles: Handles,
    ) -> Vec<Element> {
        let places = &gesture.places;
        let theme = &self.view.shared.theme;
        let labels = &theme.labels;
        let controller = self.view.shared.controller;
        let block = self.view.block.id;
        let picked = *handles.picked.read();
        let dragging = handles.drag.read().is_some_and(|drag| drag.over.is_some());
        let active = hovered.cell.or(caret);
        let row = match picked {
            Some(Line::Row(row)) => Some(row),
            Some(Line::Column(_)) => None,
            None => active.map(|cell| cell.row),
        };
        let column = match picked {
            Some(Line::Column(column)) => Some(column),
            Some(Line::Row(_)) => None,
            None => active.map(|cell| cell.column),
        };
        let mut controls = Vec::new();
        // The header stays on top: there is nothing to do with that row.
        for line in row
            .filter(|row| *row > 0 && *row < places.rows)
            .map(Line::Row)
            .into_iter()
            .chain(
                column
                    .filter(|column| *column < places.columns)
                    .map(Line::Column),
            )
        {
            controls.extend(self.handle(table, gesture, line, handles));
        }
        if dragging {
            return controls;
        }
        let gaps = match picked {
            Some(Line::Row(row)) => [Some(Line::Row(row)), Some(Line::Row(row + 1))],
            Some(Line::Column(column)) => {
                [Some(Line::Column(column)), Some(Line::Column(column + 1))]
            }
            None => [hovered.gap, None],
        };
        // By the mouse, in the middle of the edge of the cell it is over.
        // Those of a picked row go on its other end: a row is too low for
        // both of them and its handle.
        let row_buttons = if picked.is_some() {
            places.shown.min(places.width())
        } else {
            hovered
                .cell
                .and_then(|cell| places.visible_column(cell.column))
                .map_or(0., |(left, right)| f32::midpoint(left, right))
        };
        let column_buttons = if picked.is_some() {
            0.
        } else {
            hovered.cell.map_or(0., |cell| {
                places.heights[cell.row].mul_add(0.5, places.top(cell.row))
            })
        };
        for gap in gaps.into_iter().flatten() {
            let mut picked = handles.picked;
            let mut menu_open = handles.menu_open;
            match gap {
                Line::Row(at) if at > 0 => controls.push(add_button(
                    (row_buttons, places.top(at)),
                    labels.get(Label::AddRow),
                    &theme.colors,
                    move || {
                        menu_open.set_if_modified(false);
                        picked.set_if_modified(None);
                        controller.table_insert_row(block, at);
                    },
                )),
                Line::Column(at)
                    if at >= usize::from(places.checks) && places.shows_divider(at) =>
                {
                    controls.push(add_button(
                        (places.left(at), column_buttons),
                        labels.get(Label::AddColumn),
                        &theme.colors,
                        move || {
                            menu_open.set_if_modified(false);
                            picked.set_if_modified(None);
                            controller.table_insert_column(block, at);
                        },
                    ));
                }
                _ => {}
            }
        }
        controls
    }

    /// Handle of `line`: pressed it picks the line and opens its menu,
    /// dragged it takes the line elsewhere.
    #[expect(clippy::too_many_lines, reason = "one gesture from press to drop")]
    fn handle(
        &self,
        table: &Table,
        gesture: &Gestures,
        line: Line,
        handles: Handles,
    ) -> Option<Element> {
        let Handles {
            mut picked,
            mut menu_open,
            mut drag,
        } = handles;
        let places = &gesture.places;
        let theme = &self.view.shared.theme;
        let colors = &theme.colors;
        let controller = self.view.shared.controller;
        let block = self.view.block.id;
        let chosen = *picked.read() == Some(line);
        // Fingers get more than what is drawn, mostly out of the cells.
        let slack: f32 = if TOUCH_FIRST { 9. } else { 2. };
        let (key, (x, y), (width, height), icon, name) = match line {
            Line::Row(row) => (
                "row",
                (0., places.heights[row].mul_add(0.5, places.top(row))),
                (HANDLE.1, HANDLE.0.min(places.heights[row] - ADD_BUTTON)),
                lucide::grip_vertical(),
                Label::RowOptions,
            ),
            Line::Column(column) => {
                let (left, right) = places.visible_column(column)?;
                (
                    "column",
                    (f32::midpoint(left, right), 0.),
                    (HANDLE.0.min(right - left), HANDLE.1),
                    lucide::grip_horizontal(),
                    Label::ColumnOptions,
                )
            }
        };
        let movable = !matches!(line, Line::Column(column) if table.is_check_column(column));
        let on_move = gesture.clone();
        let pill = rect()
            .width(Size::px(slack.mul_add(2., width)))
            .height(Size::px(slack.mul_add(2., height)))
            .center()
            .cursor(if drag.read().is_some_and(|drag| drag.over.is_some()) {
                CursorIcon::Grabbing
            } else {
                CursorIcon::Grab
            })
            .a11y_alt(theme.labels.get(name).to_owned())
            .on_touch_start(|event: Event<TouchEventData>| event.stop_propagation())
            .on_pointer_down(move |event: Event<PointerEventData>| {
                event.stop_propagation();
                if event.data().is_primary() {
                    drag.set(Some(Drag {
                        line,
                        from: point(event.global_location()),
                        over: None,
                    }));
                }
            })
            .on_global_pointer_move(move |event: Event<PointerEventData>| {
                let Some(now) = *drag.peek() else {
                    return;
                };
                if now.line != line || !movable {
                    return;
                }
                let (x, y) = point(event.global_location());
                if now.over.is_none() && (x - now.from.0).hypot(y - now.from.1) < SLOP {
                    return;
                }
                let over = on_move
                    .places
                    .drop_at(line, on_move.local(event.global_location()));
                menu_open.set_if_modified(false);
                picked.set_if_modified(Some(line));
                drag.set_if_modified(Some(Drag {
                    over: Some(over),
                    ..now
                }));
            })
            // The press that picks a line, or drops it, is not one on the note.
            .on_capture_global_pointer_up(move |event: Event<PointerEventData>| {
                if drag.peek().is_some_and(|drag| drag.line == line) {
                    take_lift(event.global_location());
                }
            })
            .on_global_pointer_up(move |_| {
                let Some(now) = drag.peek().filter(|drag| drag.line == line) else {
                    return;
                };
                drag.set(None);
                match (now.over, line) {
                    (Some(over), Line::Row(from)) => {
                        let to = dropped_index(from, over);
                        controller.table_move_row(block, from, to);
                        picked.set(None);
                    }
                    (Some(over), Line::Column(from)) => {
                        let to = dropped_index(from, over);
                        controller.table_move_column(block, from, to);
                        picked.set(None);
                    }
                    (None, _) => {
                        let open = *menu_open.peek() && *picked.peek() == Some(line);
                        picked.set_if_modified(Some(line));
                        menu_open.set(!open);
                    }
                }
            })
            .child(grip(icon, (width, height), chosen, colors))
            .into_element();
        let menu = (chosen && menu_open()).then(|| {
            let close = EventHandler::new(move |()| {
                menu_open.set_if_modified(false);
                picked.set_if_modified(None);
            });
            let menu = LineMenu {
                theme: theme.clone(),
                close,
                rows: Vec::new(),
            };
            match line {
                // Under the header, so the name of the column still shows.
                Line::Column(column) => rect()
                    .padding((places.heights[0] - height / 2., 0., 0., 0.))
                    .child(self.column_menu(table, column, picked, menu))
                    .into_element(),
                Line::Row(row) => self.row_menu(table, row, picked, menu),
            }
        });
        Some(
            rect()
                .key(key)
                .position(
                    Position::new_absolute()
                        .left(x - width / 2. - slack)
                        .top(y - height / 2. - slack),
                )
                .layer(BUTTONS)
                .child(
                    Anchored::new(pill, menu).on_dismiss(move || menu_open.set_if_modified(false)),
                )
                .into_element(),
        )
    }
}
