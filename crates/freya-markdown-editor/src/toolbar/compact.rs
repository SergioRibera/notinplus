//! The formatting bar of a narrow page: one row at its foot, over the
//! soft keyboard, whose buttons change with what the caret is in, and
//! panels that take the room of the keyboard.

mod panels;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use freya::icons::lucide;
use freya::prelude::*;

use super::{ColorChooser, ToolButton, separator};
use crate::controller::{ActiveFormat, Axis, EditorController, OpenFormula};
use crate::document::{BlockType, MarkFamily, MarkKind, Rgba};
use crate::editor::formula::{DOCKED, FormulaPanel};
use crate::labels::Label;
use crate::popup::{PopupArea, popup_frame};
use crate::theme::EditorTheme;

use self::panels::{HEADER, PanelView};
/// Narrower than this, with big text on a small phone, a row of a table
/// only has room for what is named.
const TIGHT: f32 = 340.;

/// Height of the row.
const ROW: f32 = 48.0;
/// The row and its panels stay together on pages wider than this.
const MAX_WIDTH: f32 = 560.0;
/// Height of a panel before any keyboard was seen.
const PANEL: f32 = 300.0;
/// What covers less than this at the bottom of the window is a system
/// bar, not a keyboard.
const KEYBOARD_MIN: f32 = 120.0;
/// How long after a press in a panel a keyboard that comes back was not
/// asked for: the field asks for it when its block changes.
const UNASKED: Duration = Duration::from_millis(700);

thread_local! {
    /// The tallest keyboard seen at each window width, for its panels to
    /// take the same room.
    static KEYBOARDS: RefCell<Vec<(f32, f32)>> = const { RefCell::new(Vec::new()) };
}

/// The soft keyboard, for whoever shares its place with it.
#[derive(Clone)]
pub struct SoftKeyboard {
    show: Rc<dyn Fn()>,
    hide: Rc<dyn Fn()>,
    /// How much of the window, from its bottom, is covered now.
    covered: f32,
}

impl SoftKeyboard {
    #[must_use]
    pub fn new(show: impl Fn() + 'static, hide: impl Fn() + 'static) -> Self {
        Self {
            show: Rc::new(show),
            hide: Rc::new(hide),
            covered: 0.0,
        }
    }

    /// Tell how much of the window, from its bottom, the keyboard and the
    /// system bars cover now.
    #[must_use]
    pub const fn covered(mut self, covered: f32) -> Self {
        self.covered = covered;
        self
    }

    pub fn show(&self) {
        (self.show)();
    }

    pub fn hide(&self) {
        (self.hide)();
    }

    const fn is_up(&self) -> bool {
        self.covered >= KEYBOARD_MIN
    }

    /// Room a panel takes for the page over it to stay as it is while the
    /// keyboard comes and goes.
    fn room(&self) -> f32 {
        let width = Platform::get().current_window().root_size.read().width;
        KEYBOARDS.with_borrow_mut(|seen| {
            let at = seen.iter().position(|(at, _)| (*at - width).abs() < 1.0);
            let tallest = match at {
                Some(at) => {
                    seen[at].1 = seen[at].1.max(self.covered);
                    seen[at].1
                }
                None if self.is_up() => {
                    seen.push((width, self.covered));
                    self.covered
                }
                None => return PANEL,
            };
            (tallest - self.covered).max(0.0)
        })
    }
}

impl std::fmt::Debug for SoftKeyboard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SoftKeyboard")
            .field("covered", &self.covered)
            .finish_non_exhaustive()
    }
}

/// How the host highlights the selected text.
#[derive(Clone)]
pub struct Highlighter {
    pub inks: Vec<Rgba>,
    /// The ink the text has now.
    pub current: Option<Rgba>,
    paint: Rc<dyn Fn(Option<Rgba>)>,
    more: Option<Rc<dyn Fn()>>,
}

impl Highlighter {
    /// Offer `inks`; `paint` gets the one chosen, or `None` to take the
    /// highlight away.
    #[must_use]
    pub fn new(inks: Vec<Rgba>, paint: impl Fn(Option<Rgba>) + 'static) -> Self {
        Self {
            inks,
            current: None,
            paint: Rc::new(paint),
            more: None,
        }
    }

    #[must_use]
    pub const fn current(mut self, current: Option<Rgba>) -> Self {
        self.current = current;
        self
    }

    /// What else the host does with the selected text, behind the last
    /// button of the row.
    #[must_use]
    pub fn on_more(mut self, more: impl Fn() + 'static) -> Self {
        self.more = Some(Rc::new(more));
        self
    }
}

impl std::fmt::Debug for Highlighter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Highlighter")
            .field("current", &self.current)
            .finish_non_exhaustive()
    }
}

/// What opens over or instead of the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Panel {
    Insert,
    Format,
    /// Font, size, alignment and background.
    More,
    Fonts,
    Color,
    Background,
    Inks,
    Ink,
    Link,
    Row,
    Column,
    /// Writing a formula, for as long as the editor has one open.
    Formula,
}

impl Panel {
    /// Where its back button leads.
    const fn parent(self) -> Option<Self> {
        match self {
            Self::Insert
            | Self::Format
            | Self::Inks
            | Self::Link
            | Self::Row
            | Self::Column
            | Self::Formula => None,
            Self::More | Self::Color => Some(Self::Format),
            Self::Fonts | Self::Background => Some(Self::More),
            Self::Ink => Some(Self::Inks),
        }
    }

    /// Whether it has a field in its header, which goes up with the
    /// keyboard.
    const fn types(self) -> bool {
        matches!(
            self,
            Self::Color | Self::Background | Self::Ink | Self::Link
        )
    }

    /// Whether it takes the place of the buttons, not of the keyboard.
    const fn in_row(self) -> bool {
        matches!(self, Self::Inks)
    }

    fn root(self) -> Self {
        self.parent().map_or(self, Self::root)
    }

    const fn axis(self) -> Option<Axis> {
        match self {
            Self::Row => Some(Axis::Row),
            Self::Column => Some(Axis::Column),
            _ => None,
        }
    }
}

/// The panel a [`CompactToolbar`] has open, for the page to close it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CompactPanels {
    open: State<Option<Panel>>,
    /// When something in a panel was pressed last.
    pressed: State<Option<Instant>>,
}

impl std::fmt::Debug for CompactPanels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompactPanels").finish_non_exhaustive()
    }
}

/// The panels of the [`CompactToolbar`] of this page. A hook.
#[must_use]
pub fn use_compact_panels() -> CompactPanels {
    CompactPanels {
        open: use_state(|| None),
        pressed: use_state(|| None),
    }
}

impl CompactPanels {
    /// Go one panel back; `false` when none was open.
    #[must_use = "when nothing was open, going back is up to the page"]
    pub fn back(self) -> bool {
        let Some(panel) = *self.open.peek() else {
            return false;
        };
        // The editor closes it, see `EditorController::dismiss_values`.
        if panel == Panel::Formula {
            return false;
        }
        self.show(panel.parent());
        true
    }

    pub fn close(self) {
        self.show(None);
    }

    fn show(mut self, panel: Option<Panel>) {
        self.open.set_if_modified(panel);
    }

    fn press(mut self) {
        self.pressed.set(Some(Instant::now()));
    }

    fn just_pressed(self) -> bool {
        self.pressed
            .peek()
            .is_some_and(|pressed| pressed.elapsed() < UNASKED)
    }
}

/// Formatting bar for pages too narrow for a one line
/// [`MarkdownToolbar`](super::MarkdownToolbar). Put it at the foot of the
/// page, under what scrolls.
///
/// With a [`SoftKeyboard`] its panels take the place of the keyboard, so
/// the page never moves; without one they float over the row.
#[derive(Clone)]
pub struct CompactToolbar {
    controller: EditorController,
    panels: CompactPanels,
    theme: Option<EditorTheme>,
    colors: Option<ColorChooser>,
    keyboard: Option<SoftKeyboard>,
    highlighter: Option<Highlighter>,
    on_finish: Option<EventHandler<()>>,
}

/// What it is given may capture anything, so it never counts as unchanged.
impl PartialEq for CompactToolbar {
    fn eq(&self, _other: &Self) -> bool {
        false
    }
}

impl std::fmt::Debug for CompactToolbar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompactToolbar").finish_non_exhaustive()
    }
}

impl CompactToolbar {
    #[must_use]
    pub const fn new(controller: EditorController, panels: CompactPanels) -> Self {
        Self {
            controller,
            panels,
            theme: None,
            colors: None,
            keyboard: None,
            highlighter: None,
            on_finish: None,
        }
    }

    #[must_use]
    pub fn theme(mut self, theme: EditorTheme) -> Self {
        self.theme = Some(theme);
        self
    }

    /// Choose colours with `chooser` instead of the plain palette.
    #[must_use]
    pub fn colors(mut self, chooser: ColorChooser) -> Self {
        self.colors = Some(chooser);
        self
    }

    /// Share the bottom of the window with `keyboard`.
    #[must_use]
    pub fn keyboard(mut self, keyboard: SoftKeyboard) -> Self {
        self.keyboard = Some(keyboard);
        self
    }

    /// Highlight with the host's inks instead of the plain mark.
    #[must_use]
    pub fn highlighter(mut self, highlighter: Highlighter) -> Self {
        self.highlighter = Some(highlighter);
        self
    }

    /// Called when the keyboard goes away without a panel in its place:
    /// the person is done writing.
    #[must_use]
    pub fn on_finish(mut self, on_finish: impl FnMut(()) + 'static) -> Self {
        self.on_finish = Some(EventHandler::new(on_finish));
        self
    }

    fn show_keyboard(&self) {
        if let Some(keyboard) = &self.keyboard {
            keyboard.show();
        }
    }

    /// Give a formula being written the place of the keyboard, for as long
    /// as it is open. A hook.
    fn follow_formula(&self) -> Option<OpenFormula> {
        let (controller, panels) = (self.controller, self.panels);
        use_hook(|| {
            let bars = controller.formula_bars();
            bars.set(bars.get() + 1);
        });
        let bars = use_hook(|| controller.formula_bars());
        use_drop(move || bars.set(bars.get().saturating_sub(1)));
        let formula = controller.open_formula();
        let writing = formula.is_some();
        let was_writing = use_hook(|| Rc::new(Cell::new(false)));
        if was_writing.replace(writing) != writing {
            if writing {
                panels.press();
                self.hide_keyboard();
            }
            panels.show(writing.then_some(Panel::Formula));
        } else if writing && *panels.open.peek() != Some(Panel::Formula) {
            // Something else took its place.
            spawn(async move { controller.close_formula() });
        }
        formula
    }

    fn hide_keyboard(&self) {
        if let Some(keyboard) = &self.keyboard {
            keyboard.hide();
        }
    }

    /// Open `panel`, or go back to the keyboard when it is open.
    fn toggle(&self, panel: Panel) {
        let open = *self.panels.open.peek();
        if open == Some(panel) || open.map(Panel::root) == Some(panel) {
            self.write();
        } else {
            self.panels.press();
            self.panels.show(Some(panel));
            if !panel.types() && !panel.in_row() {
                self.hide_keyboard();
            }
        }
    }

    /// Back to the text with the keyboard.
    fn write(&self) {
        self.panels.show(None);
        self.show_keyboard();
    }

    /// Follow the keyboard: a panel closes when it comes back for the
    /// text, and writing ends when it leaves with no panel open.
    fn follow_keyboard(&self, was_up: &Cell<bool>) {
        let Some(keyboard) = &self.keyboard else {
            return;
        };
        let up = keyboard.is_up();
        if was_up.replace(up) == up {
            return;
        }
        let open = *self.panels.open.peek();
        match (up, open) {
            (true, Some(panel)) if !panel.in_row() && self.controller.has_focus() => {
                if self.panels.just_pressed() {
                    self.hide_keyboard();
                } else {
                    self.panels.show(None);
                }
            }
            (false, open) if open.is_none_or(Panel::in_row) => {
                if let Some(on_finish) = &self.on_finish {
                    on_finish.call(());
                }
            }
            _ => {}
        }
    }

    /// The buttons for what the caret is in.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per place the caret can be in"
    )]
    fn buttons(&self, format: &ActiveFormat, theme: &EditorTheme, width: f32) -> Vec<Element> {
        let open = (*self.panels.open.read()).map(Panel::root);
        let row = RowButtons {
            bar: self,
            theme,
            open,
            tight: width < TIGHT,
        };
        let controller = self.controller;
        let undo = || {
            row.button(lucide::undo_2(), Label::Undo)
                .enabled(controller.can_undo())
                .on_press(move || controller.undo())
        };
        let insert = || row.panel(Panel::Insert, lucide::plus(), Label::Insert);
        let format_panel = || row.panel(Panel::Format, lucide::a_large_small(), Label::TextFormat);
        let task = || {
            let is_task = format.block_type == Some(BlockType::TaskList);
            row.button(lucide::list_todo(), Label::TodoList)
                .active(is_task)
                .enabled(!format.in_table && format.target.is_some())
                .on_press(move || {
                    controller.set_block_type(if is_task {
                        BlockType::Paragraph
                    } else {
                        BlockType::TaskList
                    });
                })
        };
        let in_list = matches!(
            format.block_type,
            Some(BlockType::BulletList | BlockType::OrderedList | BlockType::TaskList)
        );
        let mut buttons: Vec<Element> = if format.has_selection && format.can_format() {
            let mark = |family: MarkFamily, kind: MarkKind, icon: Bytes, label: Label| {
                row.button(icon, label)
                    .active(format.has(family))
                    .on_press(move || controller.toggle_mark(kind.clone()))
            };
            let highlight = if self.highlighter.is_some() {
                row.panel(Panel::Inks, lucide::highlighter(), Label::Highlight)
            } else {
                mark(
                    MarkFamily::Highlight,
                    MarkKind::Highlight,
                    lucide::highlighter(),
                    Label::Highlight,
                )
            };
            vec![
                row.cell(mark(
                    MarkFamily::Strong,
                    MarkKind::Strong,
                    lucide::bold(),
                    Label::Bold,
                )),
                row.cell(mark(
                    MarkFamily::Emphasis,
                    MarkKind::Emphasis,
                    lucide::italic(),
                    Label::Italic,
                )),
                row.cell(
                    highlight
                        .active(format.has(MarkFamily::Highlight) || open == Some(Panel::Inks)),
                ),
                row.cell(
                    row.panel(Panel::Link, lucide::link(), Label::Link)
                        .active(format.link().is_some() || open == Some(Panel::Link)),
                ),
                row.cell(format_panel()),
            ]
        } else if format.in_table {
            vec![
                row.cell(insert()),
                row.cell(format_panel()),
                row.named(Panel::Row, Label::Row),
                row.named(Panel::Column, Label::Column),
            ]
            .into_iter()
            .chain((!row.tight).then(|| row.cell(undo())))
            .collect()
        } else if in_list {
            vec![
                row.cell(insert()),
                row.cell(format_panel()),
                row.cell(
                    row.button(lucide::list_indent_decrease(), Label::Outdent)
                        .on_press(move || controller.outdent()),
                ),
                row.cell(
                    row.button(lucide::list_indent_increase(), Label::Indent)
                        .on_press(move || controller.indent()),
                ),
                row.cell(task()),
                row.cell(undo()),
            ]
        } else {
            let mention = controller.can_mention().then(|| {
                let bar = self.clone();
                row.cell(
                    row.button(lucide::at_sign(), Label::Reference)
                        .enabled(format.can_format())
                        .on_press(move || {
                            bar.write();
                            controller.start_mention();
                        }),
                )
            });
            [
                row.cell(insert()),
                row.cell(format_panel()),
                row.cell(task()),
            ]
            .into_iter()
            .chain(mention)
            .chain([
                row.cell(undo()),
                row.cell(
                    row.button(lucide::redo_2(), Label::Redo)
                        .enabled(controller.can_redo())
                        .on_press(move || controller.redo()),
                ),
            ])
            .collect()
        };
        let more = self
            .highlighter
            .as_ref()
            .and_then(|highlighter| highlighter.more.clone())
            .filter(|_| format.has_selection);
        if let Some(more) = more {
            buttons.push(
                row.cell(
                    row.button(lucide::ellipsis(), Label::MoreActions)
                        .on_press(move || more()),
                ),
            );
        } else if self.keyboard.is_none() {
            buttons.push(row.cell(row.panel(Panel::More, lucide::ellipsis(), Label::MoreFormat)));
        }
        if self.keyboard.is_some() {
            buttons.push(separator(&theme.colors));
            let bar = self.clone();
            buttons.push(row.cell(if open.is_some() {
                row.button(lucide::keyboard(), Label::Done)
                    .on_press(move || bar.write())
            } else {
                row.button(lucide::keyboard_off(), Label::HideKeyboard)
                    .on_press(move || {
                        if bar.keyboard.as_ref().is_some_and(SoftKeyboard::is_up) {
                            bar.hide_keyboard();
                        } else if let Some(on_finish) = &bar.on_finish {
                            // A keyboard of its own, or none to hide.
                            on_finish.call(());
                        }
                    })
            }));
        }
        buttons
    }
}

/// Builds the buttons of the row.
struct RowButtons<'a> {
    bar: &'a CompactToolbar,
    theme: &'a EditorTheme,
    open: Option<Panel>,
    /// Names take the room of what is not essential.
    tight: bool,
}

impl RowButtons<'_> {
    fn button(&self, icon: Bytes, label: Label) -> ToolButton {
        ToolButton::new(icon, self.theme.labels.short(label))
            .big()
            .colors(self.theme)
    }

    /// Button that opens `panel`.
    fn panel(&self, panel: Panel, icon: Bytes, label: Label) -> ToolButton {
        let bar = self.bar.clone();
        self.button(icon, label)
            .active(self.open == Some(panel))
            .on_press(move || bar.toggle(panel))
    }

    #[expect(
        clippy::unused_self,
        reason = "reads as one builder with the other buttons"
    )]
    fn cell(&self, button: ToolButton) -> Element {
        rect()
            .width(Size::flex(1.))
            .height(Size::fill())
            .center()
            .child(button)
            .into_element()
    }

    /// Button with its name, for what an icon does not tell apart.
    fn named(&self, panel: Panel, label: Label) -> Element {
        let colors = &self.theme.colors;
        let active = self.open == Some(panel);
        let color = if active { colors.accent } else { colors.text };
        let bar = self.bar.clone();
        rect()
            .width(Size::flex(2.))
            .height(Size::fill())
            .center()
            .cursor(CursorIcon::Pointer)
            .a11y_role(AccessibilityRole::Button)
            .on_press(move |event: Event<PressEventData>| {
                event.stop_propagation();
                bar.toggle(panel);
            })
            .child(
                rect()
                    .height(Size::px(36.))
                    .padding((0., if self.tight { 6. } else { 10. }))
                    .corner_radius(10.)
                    .horizontal()
                    .cross_align(Alignment::center())
                    .spacing(4.)
                    .background(if active {
                        colors.accent.with_a(46)
                    } else {
                        colors.popup_background
                    })
                    .child(
                        label_text(self.theme.labels.get(label), color)
                            .font_weight(FontWeight::SEMI_BOLD),
                    )
                    .maybe_child((!self.tight).then(|| {
                        SvgViewer::new(if active {
                            lucide::chevron_up()
                        } else {
                            lucide::chevron_down()
                        })
                        .color(color)
                        .width(Size::px(14.))
                        .height(Size::px(14.))
                    })),
            )
            .into_element()
    }
}

/// One line of text of the row or of a panel.
fn label_text(text: &str, color: Color) -> freya::prelude::Label {
    label()
        .font_size(14.)
        .color(color)
        .max_lines(1)
        .text_overflow(TextOverflow::Ellipsis)
        .text(text.to_owned())
}

impl Component for CompactToolbar {
    #[cfg_attr(feature = "sismo", sismo::function("markdown::compact_toolbar"))]
    fn render(&self) -> impl IntoElement {
        let context_theme = use_try_consume::<EditorTheme>();
        let theme = self.theme.clone().or(context_theme).unwrap_or_default();
        let controller = self.controller;
        let panels = self.panels;
        let was_up = use_hook(|| {
            let up = self.keyboard.as_ref().is_some_and(SoftKeyboard::is_up);
            Rc::new(Cell::new(up))
        });
        let mut area = use_state(Area::default);
        let mut panel_area = use_state(Area::default);
        provide_context(PopupArea(None));
        self.follow_keyboard(&was_up);
        let format = controller.active_format();
        // A panel for what is no longer under the caret has nothing to say.
        let stale = panels.open.peek().is_some_and(|open| match open.root() {
            Panel::Row | Panel::Column => !format.in_table,
            Panel::Inks => !format.has_selection,
            _ => false,
        });
        if stale {
            panels.show(None);
        }
        use_side_effect(move || {
            controller.mark_line(panels.open.read().and_then(Panel::axis));
        });
        use_drop(move || {
            if controller.is_mounted() {
                controller.mark_line(None);
            }
        });

        let formula = self.follow_formula();
        let writing = formula.is_some();
        let colors = theme.colors.clone();
        let open = *panels.open.read();
        let width = area.read().width().min(MAX_WIDTH);
        let room = self.keyboard.as_ref().map(SoftKeyboard::room);
        let docked_formula = formula
            .filter(|_| open == Some(Panel::Formula))
            .map(|open| FormulaPanel {
                controller,
                theme: Rc::new(theme.clone()),
                open,
                docked: Some(room.unwrap_or_default().max(DOCKED)),
            });
        let panel = open
            .filter(|panel| *panel != Panel::Formula)
            .map(|panel| PanelView {
                bar: self.clone(),
                panel,
                theme: theme.clone(),
                width,
                body: room.map(|room| {
                    (room
                        - if panel.parent().is_some() || panel.types() {
                            HEADER
                        } else {
                            0.
                        })
                    .max(0.)
                }),
            });
        let (inks, panel) = match panel {
            Some(panel) if panel.panel.in_row() => (Some(panel.inks()), None),
            panel => (None, panel),
        };
        let (docked, floating) = match (panel, room) {
            (Some(panel), Some(_)) => (Some(panel), None),
            (panel, _) => (None, panel),
        };
        let floats = floating.is_some();
        rect()
            .width(Size::fill())
            .background(colors.surface)
            .cross_align(Alignment::center())
            .on_sized(move |event: Event<SizedEventData>| area.set_if_modified(event.area))
            .maybe(floats, |bar| {
                bar.on_global_pointer_up(move |event: Event<PointerEventData>| {
                    let at = event.global_location().to_f32();
                    if !panel_area.peek().contains(at) && !area.peek().contains(at) {
                        panels.show(None);
                    }
                })
                .on_global_key_down(move |event: Event<KeyboardEventData>| {
                    if event.key == Key::Named(NamedKey::Escape) {
                        let _closed = panels.back();
                    }
                })
            })
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::px(1.))
                    .background(colors.border),
            )
            .maybe(!writing, |bar| {
                bar.child(
                    rect()
                        .width(Size::fill())
                        .max_width(Size::px(MAX_WIDTH))
                        .height(Size::px(ROW))
                        .padding((0., 4.))
                        .horizontal()
                        .content(Content::flex())
                        .cross_align(Alignment::center())
                        .map(inks.clone(), ChildrenExt::child)
                        .maybe(inks.is_none(), |row| {
                            row.children(self.buttons(&format, &theme, width))
                        }),
                )
            })
            .maybe_child(docked)
            .maybe_child(docked_formula)
            .maybe_child(floating.map(|panel| {
                rect()
                    .position(
                        Position::new_absolute()
                            .bottom(ROW + 8.)
                            .left((area.read().width() - width) / 2. + 8.),
                    )
                    .layer(Layer::Overlay)
                    .on_sized(move |event: Event<SizedEventData>| {
                        panel_area.set_if_modified(event.area);
                    })
                    .child(
                        popup_frame(&colors)
                            .padding(0.)
                            .background(colors.surface)
                            .overflow(Overflow::Clip)
                            .width(Size::px((width - 16.).max(0.)))
                            .child(PanelView {
                                width: (width - 16.).max(0.),
                                ..panel
                            }),
                    )
            }))
    }
}
