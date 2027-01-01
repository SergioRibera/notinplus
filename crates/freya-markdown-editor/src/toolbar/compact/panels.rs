//! What each panel of the [`CompactToolbar`] shows.

use std::rc::Rc;

use freya::icons::lucide;
use freya::prelude::*;

use super::super::{ColorRequest, ColorUse, color_palette};
use super::{CompactToolbar, Panel, label_text};
use crate::controller::{ActiveFormat, FormulaRequest, ImageRequest};
use crate::document::{
    Align, BlockId, BlockKind, BlockType, CalloutKind, CellPos, ColumnAlign, HeadingLevel, Inline,
    MarkFamily, MarkKind, Rgba, Table,
};
use crate::labels::Label;
use crate::popup::input_colors;
use crate::theme::EditorTheme;

/// Height of the line with the back button.
pub(super) const HEADER: f32 = 52.0;
/// Side of what a finger presses.
const TARGET: f32 = 44.0;
const LINE: f32 = 48.0;
const EDGE: f32 = 16.0;
/// Colours offered before the one that opens all of them.
const CIRCLES: usize = 5;

#[derive(Clone)]
pub(super) struct PanelView {
    pub(super) bar: CompactToolbar,
    pub(super) panel: Panel,
    pub(super) theme: EditorTheme,
    pub(super) width: f32,
    /// Height under the header; as tall as what it holds when `None`.
    pub(super) body: Option<f32>,
}

impl PartialEq for PanelView {
    fn eq(&self, _other: &Self) -> bool {
        false
    }
}

/// What a button does.
type Run = Rc<dyn Fn()>;

/// A button of a card of buttons.
struct Tool {
    icon: Bytes,
    label: Label,
    active: bool,
    enabled: bool,
    run: Rc<dyn Fn()>,
}

impl Tool {
    fn new(icon: Bytes, label: Label, run: impl Fn() + 'static) -> Self {
        Self {
            icon,
            label,
            active: false,
            enabled: true,
            run: Rc::new(run),
        }
    }

    const fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl Component for PanelView {
    #[cfg_attr(feature = "sismo", sismo::function("markdown::compact_panel"))]
    fn render(&self) -> impl IntoElement {
        let format = self.bar.controller.active_format();
        let content = match self.panel {
            Panel::Insert => self.insert(&format),
            Panel::Format => self.format(&format),
            Panel::More => self.more(&format),
            Panel::Fonts => self.fonts(&format),
            // In the row itself.
            Panel::Inks | Panel::Formula => rect().into_element(),
            Panel::Row => self.row(&format),
            Panel::Column => self.column(&format),
            Panel::Color | Panel::Background | Panel::Ink => {
                return ColorPanel {
                    view: self.clone(),
                    current: self.color(&format),
                }
                .into_element();
            }
            Panel::Link => {
                return LinkPanel {
                    view: self.clone(),
                    current: format.link().map(|link| link.url.clone()),
                    selected: format.has_selection,
                }
                .into_element();
            }
        };
        let title = match self.panel {
            Panel::More => Some(Label::MoreFormat),
            Panel::Fonts => Some(Label::Font),
            _ => None,
        };
        rect()
            .width(Size::px(self.width))
            .maybe_child(title.map(|title| self.header(title, None)))
            .child(self.body(content))
            .into_element()
    }

    fn render_key(&self) -> DiffKey {
        DiffKey::from(&(self.panel as usize))
    }
}

impl PanelView {
    fn text(&self, label: Label) -> &str {
        self.theme.labels.short(label)
    }

    /// `run` as something pressed in a panel.
    fn pressing(&self, run: Rc<dyn Fn()>) -> impl Fn(Event<PressEventData>) + 'static {
        let panels = self.bar.panels;
        move |event| {
            event.stop_propagation();
            panels.press();
            run();
        }
    }

    fn open(&self, panel: Panel) -> Rc<dyn Fn()> {
        let bar = self.bar.clone();
        Rc::new(move || {
            bar.panels.show(Some(panel));
            if !panel.types() && !panel.in_row() {
                bar.hide_keyboard();
            }
        })
    }

    /// The part under the header, in the room the keyboard leaves.
    fn body(&self, content: Element) -> Element {
        let content = rect()
            .width(Size::fill())
            .padding((12., EDGE))
            .spacing(10.)
            .child(content);
        match self.body {
            Some(height) => rect()
                .width(Size::fill())
                .height(Size::px(height))
                .overflow(Overflow::Clip)
                .child(
                    ScrollView::new()
                        .width(Size::fill())
                        .height(Size::fill())
                        .show_scrollbar(false)
                        .child(content),
                )
                .into_element(),
            None => content.into_element(),
        }
    }

    fn icon_button(&self, icon: Bytes, label: Label, run: Rc<dyn Fn()>) -> Element {
        rect()
            .width(Size::px(TARGET))
            .height(Size::px(TARGET))
            .center()
            .cursor(CursorIcon::Pointer)
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(self.text(label).to_owned())
            .on_press(self.pressing(run))
            .child(self.icon(icon, self.theme.colors.text))
            .into_element()
    }

    #[expect(clippy::unused_self, reason = "one of the pieces of the panel")]
    fn icon(&self, icon: Bytes, color: Color) -> SvgViewer {
        SvgViewer::new(icon)
            .color(color)
            .width(Size::px(20.))
            .height(Size::px(20.))
    }

    /// The way back, what this is and `field` after it.
    fn header(&self, title: Label, field: Option<Element>) -> Element {
        let bar = self.bar.clone();
        let parent = self.panel.parent();
        rect()
            .width(Size::fill())
            .height(Size::px(HEADER))
            .padding((0., EDGE, 0., 4.))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::center())
            .child(self.icon_button(
                lucide::chevron_left(),
                Label::Back,
                Rc::new(move || match parent {
                    Some(parent) => {
                        bar.panels.show(Some(parent));
                        bar.hide_keyboard();
                    }
                    None => bar.write(),
                }),
            ))
            .child(
                label_text(self.text(title), self.theme.colors.text)
                    .width(if field.is_some() && self.panel == Panel::Link {
                        Size::auto()
                    } else {
                        Size::flex(1.)
                    })
                    .font_size(15.)
                    .font_weight(FontWeight::SEMI_BOLD),
            )
            .maybe_child(field)
            .into_element()
    }

    fn card(&self) -> Rect {
        rect()
            .corner_radius(12.)
            .background(self.theme.colors.popup_background)
            .overflow(Overflow::Clip)
    }

    /// A card with a button for each of `tools`, `share` of the line wide.
    fn tools(&self, share: f32, tools: impl IntoIterator<Item = Tool>) -> Element {
        let colors = &self.theme.colors;
        self.card()
            .width(Size::flex(share))
            .height(Size::px(TARGET))
            .horizontal()
            .content(Content::flex())
            .children(tools.into_iter().map(|tool| {
                let color = if tool.active {
                    colors.accent
                } else {
                    colors.text
                };
                rect()
                    .width(Size::flex(1.))
                    .height(Size::fill())
                    .center()
                    .background(if tool.active {
                        colors.accent.with_a(46)
                    } else {
                        Color::TRANSPARENT
                    })
                    .opacity(if tool.enabled { 1. } else { 0.35 })
                    .a11y_role(AccessibilityRole::Button)
                    .a11y_alt(self.text(tool.label).to_owned())
                    .maybe(tool.enabled, |button| {
                        button
                            .cursor(CursorIcon::Pointer)
                            .on_press(self.pressing(tool.run))
                    })
                    .child(self.icon(tool.icon, color))
                    .into_element()
            }))
            .into_element()
    }

    #[expect(
        clippy::unused_self,
        reason = "reads as one builder with the rest of the panel"
    )]
    fn line(&self, children: impl IntoIterator<Item = Element>) -> Element {
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::center())
            .spacing(10.)
            .children(children)
            .into_element()
    }

    #[expect(clippy::too_many_lines, reason = "one card per thing to insert")]
    fn insert(&self, format: &ActiveFormat) -> Element {
        let controller = self.bar.controller;
        let diagram = self.theme.labels.get(Label::DiagramTemplate).to_owned();
        let summary = self.theme.labels.get(Label::DetailsSummary).to_owned();
        let block = |kind: BlockKind| -> Rc<dyn Fn()> {
            Rc::new(move || controller.insert_block(kind.clone()))
        };
        let code = |language: &str, code: &str| BlockKind::Code {
            language: language.to_owned(),
            code: Inline::from(code),
        };
        let mention = (controller.can_mention() && format.can_format()).then(|| {
            let run: Rc<dyn Fn()> = Rc::new(move || controller.start_mention());
            (lucide::at_sign(), Label::Reference, run)
        });
        // The panel stays: the picker of the system comes over it.
        let image = controller.can_pick_image().then(|| {
            let run: Rc<dyn Fn()> = Rc::new(move || controller.request_image(ImageRequest::Insert));
            (lucide::image_plus(), Label::Image, run)
        });
        let set = |block_type: BlockType| -> Rc<dyn Fn()> {
            Rc::new(move || controller.set_block_type(block_type))
        };
        let items: Vec<(Bytes, Label, Run)> = mention
            .into_iter()
            .chain(image)
            .chain([
                (
                    lucide::table(),
                    Label::Table,
                    Rc::new(move || controller.insert_table(3, 3)) as Rc<dyn Fn()>,
                ),
                (
                    lucide::calculator(),
                    Label::Calculation,
                    Rc::new(move || controller.start_calculation()) as Rc<dyn Fn()>,
                ),
                (lucide::quote(), Label::Quote, set(BlockType::Quote)),
                (
                    lucide::info(),
                    Label::Callout,
                    set(BlockType::Callout(CalloutKind::Note)),
                ),
                (
                    lucide::list_collapse(),
                    Label::Collapsible,
                    block(BlockKind::Details {
                        summary,
                        open: true,
                        content: Inline::default(),
                    }),
                ),
                (lucide::code_xml(), Label::CodeBlock, block(code("", ""))),
                (
                    lucide::sigma(),
                    Label::Formula,
                    block(BlockKind::Math(Inline::default())),
                ),
                (
                    lucide::workflow(),
                    Label::Diagram,
                    block(code("mermaid", &diagram)),
                ),
                (
                    lucide::minus(),
                    Label::Divider,
                    Rc::new(move || controller.insert_divider()),
                ),
                (
                    lucide::list_tree(),
                    Label::TableOfContents,
                    block(BlockKind::TableOfContents),
                ),
            ])
            .collect();
        let card = |(icon, label, run): &(Bytes, Label, Rc<dyn Fn()>)| {
            let bar = self.bar.clone();
            let run = Rc::clone(run);
            let stays = *label == Label::Image;
            self.card()
                .width(Size::flex(1.))
                .height(Size::px(LINE))
                .padding((0., 14.))
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::center())
                .spacing(12.)
                .cursor(CursorIcon::Pointer)
                .a11y_role(AccessibilityRole::Button)
                .on_press(move |event: Event<PressEventData>| {
                    event.stop_propagation();
                    if !stays {
                        bar.write();
                    }
                    run();
                })
                .child(self.icon(icon.clone(), self.theme.colors.muted))
                .child(label_text(self.text(*label), self.theme.colors.text).width(Size::flex(1.)))
                .into_element()
        };
        rect()
            .width(Size::fill())
            .spacing(10.)
            .children(items.chunks(2).map(|pair| {
                let rest = (pair.len() < 2).then(|| rect().width(Size::flex(1.)).into_element());
                self.line(pair.iter().map(card).chain(rest))
            }))
            .into_element()
    }

    fn block_chips(&self, format: &ActiveFormat) -> Element {
        let colors = &self.theme.colors;
        let controller = self.bar.controller;
        let enabled = format.target.is_some() && !format.in_table;
        let chips = [
            BlockType::Paragraph,
            BlockType::Heading(HeadingLevel::H1),
            BlockType::Heading(HeadingLevel::H2),
            BlockType::Heading(HeadingLevel::H3),
            BlockType::Quote,
        ]
        .into_iter()
        .map(|block_type| {
            let chosen = format.block_type == Some(block_type);
            rect()
                .height(Size::px(TARGET))
                .padding((0., 14.))
                .center()
                .corner_radius(12.)
                .background(if chosen {
                    colors.accent.with_a(46)
                } else {
                    colors.popup_background
                })
                .opacity(if enabled { 1. } else { 0.35 })
                .a11y_role(AccessibilityRole::Button)
                .maybe(enabled, |chip| {
                    chip.cursor(CursorIcon::Pointer).on_press(
                        self.pressing(Rc::new(move || controller.set_block_type(block_type))),
                    )
                })
                .child(
                    label_text(
                        self.theme.labels.block(Some(block_type)),
                        if chosen { colors.accent } else { colors.text },
                    )
                    .font_weight(if chosen {
                        FontWeight::SEMI_BOLD
                    } else {
                        FontWeight::NORMAL
                    }),
                )
                .into_element()
        });
        ScrollView::new()
            .direction(Direction::Horizontal)
            .width(Size::fill())
            .height(Size::px(TARGET))
            .show_scrollbar(false)
            .child(Chips(chips.collect()))
            .into_element()
    }

    #[expect(clippy::too_many_lines, reason = "declarative layout of the panel")]
    fn format(&self, format: &ActiveFormat) -> Element {
        let controller = self.bar.controller;
        let rich = format.can_format();
        let blocks = format.target.is_some() && !format.in_table;
        let mark = |family: MarkFamily, kind: MarkKind, icon: Bytes, label: Label| {
            Tool::new(icon, label, move || controller.toggle_mark(kind.clone()))
                .active(format.has(family))
                .enabled(rich)
        };
        let highlight = if self.bar.highlighter.is_some() {
            let open = self.open(Panel::Inks);
            Tool::new(lucide::highlighter(), Label::Highlight, move || open())
                .active(format.has(MarkFamily::Highlight))
                .enabled(rich && format.has_selection)
        } else {
            mark(
                MarkFamily::Highlight,
                MarkKind::Highlight,
                lucide::highlighter(),
                Label::Highlight,
            )
        };
        let link = self.open(Panel::Link);
        let marks = [
            mark(
                MarkFamily::Strong,
                MarkKind::Strong,
                lucide::bold(),
                Label::Bold,
            ),
            mark(
                MarkFamily::Emphasis,
                MarkKind::Emphasis,
                lucide::italic(),
                Label::Italic,
            ),
            mark(
                MarkFamily::Underline,
                MarkKind::Underline,
                lucide::underline(),
                Label::Underline,
            ),
            mark(
                MarkFamily::Strikethrough,
                MarkKind::Strikethrough,
                lucide::strikethrough(),
                Label::Strikethrough,
            ),
            highlight,
            Tool::new(lucide::link(), Label::Link, move || link())
                .active(format.link().is_some())
                .enabled(rich),
        ];
        let list = |block_type: BlockType, icon: Bytes, label: Label| {
            let active = format.block_type == Some(block_type);
            Tool::new(icon, label, move || {
                controller.set_block_type(if active {
                    BlockType::Paragraph
                } else {
                    block_type
                });
            })
            .active(active)
            .enabled(blocks)
        };
        let in_list = matches!(
            format.block_type,
            Some(BlockType::BulletList | BlockType::OrderedList | BlockType::TaskList)
        );
        let lists = [
            list(BlockType::BulletList, lucide::list(), Label::BulletedList),
            list(
                BlockType::OrderedList,
                lucide::list_ordered(),
                Label::NumberedList,
            ),
            list(BlockType::TaskList, lucide::list_todo(), Label::TodoList),
            Tool::new(lucide::list_indent_decrease(), Label::Outdent, move || {
                controller.outdent();
            })
            .enabled(in_list),
            Tool::new(lucide::list_indent_increase(), Label::Indent, move || {
                controller.indent();
            })
            .enabled(in_list),
        ];
        let moves = [
            Tool::new(lucide::arrow_up(), Label::MoveBlockUp, move || {
                controller.move_current_block(-1);
            })
            .enabled(blocks),
            Tool::new(lucide::arrow_down(), Label::MoveBlockDown, move || {
                controller.move_current_block(1);
            })
            .enabled(blocks),
        ];
        rect()
            .width(Size::fill())
            .spacing(10.)
            .child(self.block_chips(format))
            .child(self.line([self.tools(1., marks)]))
            .child(self.line([self.tools(5., lists), self.tools(2., moves)]))
            .child(self.colors(
                Label::ColorShort,
                format.color(),
                Some(self.theme.colors.text),
                Panel::Color,
                rich,
            ))
            .child(self.link_row(Label::MoreFormat, None, Panel::More))
            .into_element()
    }

    /// Row that opens `panel`, with what it holds now.
    fn link_row(&self, label: Label, value: Option<String>, panel: Panel) -> Element {
        let colors = &self.theme.colors;
        self.card()
            .width(Size::fill())
            .height(Size::px(LINE))
            .padding((0., 12., 0., 14.))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::center())
            .spacing(8.)
            .cursor(CursorIcon::Pointer)
            .a11y_role(AccessibilityRole::Button)
            .on_press(self.pressing(self.open(panel)))
            .child(label_text(self.text(label), colors.text).width(Size::flex(1.)))
            .maybe_child(value.map(|value| label_text(&value, colors.muted)))
            .child(
                SvgViewer::new(lucide::chevron_right())
                    .color(colors.muted)
                    .width(Size::px(18.))
                    .height(Size::px(18.)),
            )
            .into_element()
    }

    /// A few colours in a line and the way to every other.
    fn colors(
        &self,
        label: Label,
        current: Option<Rgba>,
        default: Option<Color>,
        panel: Panel,
        enabled: bool,
    ) -> Element {
        let offered: Vec<Rgba> = self.theme.palette.iter().copied().take(CIRCLES).collect();
        let apply = apply_color(panel);
        let controller = self.bar.controller;
        let choose = |color: Option<Rgba>| -> Rc<dyn Fn()> {
            let apply = Rc::clone(&apply);
            Rc::new(move || apply(color, &controller))
        };
        let first = self.circle(
            default,
            current.is_none(),
            self.text(Label::DefaultColor).to_owned(),
            choose(None),
        );
        let circles = offered.iter().map(|color| {
            self.circle(
                Some(Color::from(*color)),
                current == Some(*color),
                color.to_hex(),
                choose(Some(*color)),
            )
        });
        let other = current.filter(|color| !offered.contains(color));
        rect()
            .width(Size::fill())
            .height(Size::px(TARGET))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::center())
            .opacity(if enabled { 1. } else { 0.35 })
            .interactive(enabled)
            .child(label_text(self.text(label), self.theme.colors.muted).width(Size::px(84.)))
            .child(first)
            .children(circles)
            .child(self.every_color(other, panel))
            .into_element()
    }

    fn circle(
        &self,
        color: Option<Color>,
        chosen: bool,
        name: String,
        run: Rc<dyn Fn()>,
    ) -> Element {
        let colors = &self.theme.colors;
        rect()
            .width(Size::flex(1.))
            .height(Size::px(TARGET))
            .center()
            .cursor(CursorIcon::Pointer)
            .a11y_role(AccessibilityRole::RadioButton)
            .a11y_alt(name)
            .on_press(self.pressing(run))
            .child(
                rect()
                    .width(Size::px(26.))
                    .height(Size::px(26.))
                    .center()
                    .corner_radius(13.)
                    .background(color.unwrap_or(Color::TRANSPARENT))
                    .border(
                        Border::new()
                            .width(if chosen { 2. } else { 1. })
                            .alignment(BorderAlignment::Outer)
                            .fill(if chosen { colors.accent } else { colors.border }),
                    )
                    .maybe_child(color.is_none().then(|| {
                        SvgViewer::new(lucide::ban())
                            .color(colors.muted)
                            .width(Size::px(16.))
                            .height(Size::px(16.))
                    })),
            )
            .into_element()
    }

    /// The circle that leads to every colour, in the one chosen there.
    fn every_color(&self, chosen: Option<Rgba>, panel: Panel) -> Element {
        rect()
            .width(Size::flex(1.))
            .height(Size::px(TARGET))
            .center()
            .cursor(CursorIcon::Pointer)
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(self.text(Label::OtherColor).to_owned())
            .on_press(self.pressing(self.open(panel)))
            .child(
                rect()
                    .width(Size::px(26.))
                    .height(Size::px(26.))
                    .center()
                    .corner_radius(13.)
                    .map(chosen, |circle, color| {
                        circle.background(Color::from(color)).border(
                            Border::new()
                                .width(2.)
                                .alignment(BorderAlignment::Outer)
                                .fill(self.theme.colors.accent),
                        )
                    })
                    .maybe(chosen.is_none(), |circle| {
                        circle.background(rainbow()).child(
                            SvgViewer::new(lucide::plus())
                                .color(Color::WHITE)
                                .width(Size::px(14.))
                                .height(Size::px(14.)),
                        )
                    }),
            )
            .into_element()
    }

    fn more(&self, format: &ActiveFormat) -> Element {
        let controller = self.bar.controller;
        let rich = format.can_format();
        let blocks = format.target.is_some() && !format.in_table;
        let align = |value: Align, icon: Bytes, label: Label| {
            Tool::new(icon, label, move || controller.set_align(value))
                .active(blocks && format.align == value)
                .enabled(blocks)
        };
        let aligns = [
            align(Align::Left, lucide::text_align_start(), Label::AlignLeft),
            align(
                Align::Center,
                lucide::text_align_center(),
                Label::AlignCenter,
            ),
            align(Align::Right, lucide::text_align_end(), Label::AlignRight),
            align(Align::Justify, lucide::text_align_justify(), Label::Justify),
        ];
        let mark = |family: MarkFamily, kind: MarkKind, icon: Bytes, label: Label| {
            Tool::new(icon, label, move || controller.toggle_mark(kind.clone()))
                .active(format.has(family))
                .enabled(rich)
        };
        let scripts = [
            mark(
                MarkFamily::Superscript,
                MarkKind::Superscript,
                lucide::superscript(),
                Label::Superscript,
            ),
            mark(
                MarkFamily::Subscript,
                MarkKind::Subscript,
                lucide::subscript(),
                Label::Subscript,
            ),
            mark(
                MarkFamily::Code,
                MarkKind::Code,
                lucide::code(),
                Label::InlineCode,
            ),
            Tool::new(
                lucide::remove_formatting(),
                Label::ClearFormatting,
                move || controller.clear_formatting(),
            )
            .enabled(rich && format.has_selection),
        ];
        let font = format.font_family().map_or_else(
            || self.text(Label::DefaultFont).to_owned(),
            ToOwned::to_owned,
        );
        rect()
            .width(Size::fill())
            .spacing(10.)
            .child(self.link_row(Label::Font, Some(font), Panel::Fonts))
            .child(self.size(format))
            .child(self.line([self.tools(1., aligns), self.tools(1., scripts)]))
            .child(self.colors(
                Label::BackgroundShort,
                format.background(),
                None,
                Panel::Background,
                rich,
            ))
            .into_element()
    }

    /// The size of the text, one step at a time.
    fn size(&self, format: &ActiveFormat) -> Element {
        let controller = self.bar.controller;
        let colors = &self.theme.colors;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "font sizes are small and positive"
        )]
        let plain = (self.theme.body_size / self.theme.zoom).round() as u16;
        let now = format.font_size().unwrap_or(plain);
        let sizes = &self.theme.font_sizes;
        let step = |label: Label, icon: Bytes, to: Option<u16>| {
            let color = colors.text.with_a(if to.is_some() { 255 } else { 90 });
            rect()
                .width(Size::px(TARGET))
                .height(Size::px(TARGET))
                .center()
                .a11y_role(AccessibilityRole::Button)
                .a11y_alt(self.text(label).to_owned())
                .map(to.filter(|_| format.can_format()), |button, to| {
                    button
                        .cursor(CursorIcon::Pointer)
                        .on_press(self.pressing(Rc::new(move || {
                            controller.set_font_size((to != plain).then_some(to));
                        })))
                })
                .child(self.icon(icon, color))
                .into_element()
        };
        self.card()
            .width(Size::fill())
            .height(Size::px(LINE))
            .padding((0., 2., 0., 14.))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::center())
            .child(label_text(self.text(Label::FontSize), colors.text).width(Size::flex(1.)))
            .child(step(
                Label::Smaller,
                lucide::minus(),
                sizes.iter().rev().copied().find(|size| *size < now),
            ))
            .child(
                label_text(&now.to_string(), colors.text)
                    .width(Size::px(32.))
                    .text_align(TextAlign::Center),
            )
            .child(step(
                Label::Bigger,
                lucide::plus(),
                sizes.iter().copied().find(|size| *size > now),
            ))
            .into_element()
    }

    fn fonts(&self, format: &ActiveFormat) -> Element {
        let controller = self.bar.controller;
        let colors = &self.theme.colors;
        let current = format.font_family().map(ToOwned::to_owned);
        let families = std::iter::once(None).chain(
            self.theme
                .fonts
                .iter()
                .map(|family| Some(family.to_string())),
        );
        self.card()
            .width(Size::fill())
            .children(families.map(|family| {
                let chosen = family == current;
                let name = family
                    .clone()
                    .unwrap_or_else(|| self.text(Label::DefaultFont).to_owned());
                let bar = self.bar.clone();
                let set = family.clone();
                rect()
                    .width(Size::fill())
                    .height(Size::px(TARGET))
                    .padding((0., 14.))
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::center())
                    .cursor(CursorIcon::Pointer)
                    .a11y_role(AccessibilityRole::RadioButton)
                    .on_press(self.pressing(Rc::new(move || {
                        controller.set_font_family(set.clone());
                        bar.panels.show(Some(Panel::More));
                    })))
                    .child(
                        label_text(&name, if chosen { colors.accent } else { colors.text })
                            .width(Size::flex(1.))
                            .map(family, freya::prelude::Label::font_family),
                    )
                    .maybe_child(chosen.then(|| self.icon(lucide::check(), colors.accent)))
                    .into_element()
            }))
            .into_element()
    }

    pub(super) fn inks(&self) -> Element {
        let Some(highlighter) = &self.bar.highlighter else {
            return rect().into_element();
        };
        let circles = highlighter.inks.iter().map(|ink| {
            let (paint, ink) = (Rc::clone(&highlighter.paint), *ink);
            let chosen = same_ink(highlighter.current, ink);
            self.circle(
                Some(Color::from(ink)),
                chosen,
                ink.to_hex(),
                Rc::new(move || paint((!chosen).then_some(ink))),
            )
        });
        let other = highlighter.current.filter(|now| {
            !highlighter
                .inks
                .iter()
                .any(|ink| same_ink(Some(*now), *ink))
        });
        let paint = Rc::clone(&highlighter.paint);
        let bar = self.bar.clone();
        rect()
            .width(Size::fill())
            .height(Size::px(TARGET))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::center())
            .child(self.icon_button(
                lucide::chevron_left(),
                Label::Back,
                Rc::new(move || bar.write()),
            ))
            .children(circles)
            .child(self.every_color(other, Panel::Ink))
            .child(super::separator(&self.theme.colors))
            .child(self.icon_button(
                lucide::remove_formatting(),
                Label::RemoveHighlight,
                Rc::new(move || paint(None)),
            ))
            .into_element()
    }

    /// The table of the caret and the cell it is in.
    fn cell(&self, format: &ActiveFormat) -> Option<(BlockId, CellPos, Table)> {
        let target = format.target?;
        let cell = target.cell?;
        let document = self.bar.controller.document();
        match &document.block(target.block)?.kind {
            BlockKind::Table(table) => Some((target.block, cell, table.clone())),
            _ => None,
        }
    }

    /// A line of the panel of a row or a column: what it does and the two
    /// ways to do it.
    fn pair(&self, label: Label, ways: [(Label, bool, Run); 2]) -> Element {
        let colors = &self.theme.colors;
        rect()
            .width(Size::fill())
            .height(Size::px(TARGET))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::center())
            .spacing(8.)
            .child(label_text(self.text(label), colors.text).width(Size::flex(1.)))
            .children(ways.into_iter().map(|(way, enabled, run)| {
                self.card()
                    .width(Size::px(104.))
                    .height(Size::px(40.))
                    .center()
                    .opacity(if enabled { 1. } else { 0.35 })
                    .a11y_role(AccessibilityRole::Button)
                    .maybe(enabled, |button| {
                        button
                            .cursor(CursorIcon::Pointer)
                            .on_press(self.pressing(run))
                    })
                    .child(label_text(self.text(way), colors.text))
                    .into_element()
            }))
            .into_element()
    }

    /// A line of the panel that is one button.
    fn wide(&self, label: Label, run: impl Fn() + 'static) -> Element {
        self.card()
            .width(Size::fill())
            .height(Size::px(TARGET))
            .center()
            .a11y_role(AccessibilityRole::Button)
            .cursor(CursorIcon::Pointer)
            .on_press(self.pressing(Rc::new(run)))
            .child(label_text(self.text(label), self.theme.colors.text))
            .into_element()
    }

    /// The last line: a copy of it, or none of it.
    fn copy_or_remove(
        &self,
        remove: Label,
        (can_copy, copy): (bool, Rc<dyn Fn()>),
        (can_remove, run): (bool, Rc<dyn Fn()>),
    ) -> Element {
        let colors = &self.theme.colors;
        let button = |label: Label, color: Color, enabled: bool, run: Rc<dyn Fn()>| {
            self.card()
                .width(Size::flex(1.))
                .height(Size::px(TARGET))
                .center()
                .opacity(if enabled { 1. } else { 0.35 })
                .a11y_role(AccessibilityRole::Button)
                .maybe(enabled, |button| {
                    button
                        .cursor(CursorIcon::Pointer)
                        .on_press(self.pressing(run))
                })
                .child(label_text(self.text(label), color).font_weight(FontWeight::SEMI_BOLD))
                .into_element()
        };
        self.line([
            button(Label::Duplicate, colors.text, can_copy, copy),
            button(remove, colors.caution, can_remove, run),
        ])
    }

    fn row(&self, format: &ActiveFormat) -> Element {
        let Some((block, CellPos { row, .. }, table)) = self.cell(format) else {
            return rect().into_element();
        };
        let controller = self.bar.controller;
        let last = table.rows().len().saturating_sub(1);
        // The header stays first.
        let body = row > 0;
        rect()
            .width(Size::fill())
            .spacing(8.)
            .child(self.pair(
                Label::InsertRow,
                [
                    (
                        Label::Above,
                        body,
                        Rc::new(move || controller.table_insert_row(block, row)),
                    ),
                    (
                        Label::Below,
                        true,
                        Rc::new(move || controller.table_insert_row(block, row + 1)),
                    ),
                ],
            ))
            .child(self.pair(
                Label::Move,
                [
                    (
                        Label::Above,
                        row > 1,
                        Rc::new(move || controller.table_move_row(block, row, row - 1)),
                    ),
                    (
                        Label::Below,
                        body && row < last,
                        Rc::new(move || controller.table_move_row(block, row, row + 1)),
                    ),
                ],
            ))
            .child(self.copy_or_remove(
                Label::RemoveRow,
                (
                    body,
                    Rc::new(move || controller.table_duplicate_row(block, row)),
                ),
                (
                    body,
                    Rc::new(move || controller.table_remove_row(block, row)),
                ),
            ))
            .into_element()
    }

    fn column(&self, format: &ActiveFormat) -> Element {
        let Some((block, CellPos { column, .. }, table)) = self.cell(format) else {
            return rect().into_element();
        };
        let controller = self.bar.controller;
        let first = usize::from(table.has_check_column());
        let last = table.columns().len().saturating_sub(1);
        let now = table.columns().get(column).copied();
        let align = |value: ColumnAlign, icon: Bytes, label: Label| {
            Tool::new(icon, label, move || {
                controller.table_set_align(block, column, value);
            })
            .active(now == Some(value))
        };
        let sort = |descending: bool, icon: Bytes, label: Label| {
            Tool::new(icon, label, move || {
                controller.table_sort(block, column, descending);
            })
        };
        rect()
            .width(Size::fill())
            .spacing(8.)
            .child(self.pair(
                Label::InsertColumn,
                [
                    (
                        Label::Before,
                        true,
                        Rc::new(move || controller.table_insert_column(block, column)),
                    ),
                    (
                        Label::After,
                        true,
                        Rc::new(move || controller.table_insert_column(block, column + 1)),
                    ),
                ],
            ))
            .child(self.wide(Label::TableComputedColumn, move || {
                controller.edit_formula(
                    FormulaRequest::Column { block, index: None },
                    Area::default(),
                );
            }))
            .child(self.pair(
                Label::Move,
                [
                    (
                        Label::ToTheLeft,
                        column > first,
                        Rc::new(move || controller.table_move_column(block, column, column - 1)),
                    ),
                    (
                        Label::ToTheRight,
                        column < last,
                        Rc::new(move || controller.table_move_column(block, column, column + 1)),
                    ),
                ],
            ))
            .child(self.line([
                self.tools(
                    3.,
                    [
                        align(
                            ColumnAlign::Left,
                            lucide::text_align_start(),
                            Label::AlignLeft,
                        ),
                        align(
                            ColumnAlign::Center,
                            lucide::text_align_center(),
                            Label::AlignCenter,
                        ),
                        align(
                            ColumnAlign::Right,
                            lucide::text_align_end(),
                            Label::AlignRight,
                        ),
                    ],
                ),
                self.tools(
                    2.,
                    [
                        sort(false, lucide::arrow_down_a_z(), Label::SortAscending),
                        sort(true, lucide::arrow_down_z_a(), Label::SortDescending),
                    ],
                ),
            ]))
            .child(self.copy_or_remove(
                Label::RemoveColumn,
                (
                    column >= first,
                    Rc::new(move || controller.table_duplicate_column(block, column)),
                ),
                (
                    last > 0,
                    Rc::new(move || controller.table_remove_column(block, column)),
                ),
            ))
            .into_element()
    }

    fn color(&self, format: &ActiveFormat) -> Option<Rgba> {
        match self.panel {
            Panel::Color => format.color(),
            Panel::Ink => self.bar.highlighter.as_ref().and_then(|h| h.current),
            _ => format.background(),
        }
    }

    /// The change a colour of this panel makes.
    fn request(&self, current: Option<Rgba>) -> ColorRequest {
        let bar = self.bar.clone();
        let parent = self.panel.parent();
        let apply: super::super::ApplyColor = match (&self.bar.highlighter, self.panel) {
            (Some(highlighter), Panel::Ink) => {
                let paint = Rc::clone(&highlighter.paint);
                Rc::new(move |color, _| paint(color))
            }
            _ => apply_color(self.panel),
        };
        ColorRequest {
            purpose: if self.panel == Panel::Color {
                ColorUse::Text
            } else {
                ColorUse::Background
            },
            current,
            only_adjust: true,
            width: Some(2.0f32.mul_add(-EDGE, self.width).max(0.)),
            controller: self.bar.controller,
            apply,
            close: Rc::new(move || bar.panels.show(parent)),
        }
    }
}

fn apply_color(panel: Panel) -> super::super::ApplyColor {
    if panel == Panel::Color {
        Rc::new(|color, controller| controller.set_color(color))
    } else {
        Rc::new(|color, controller| controller.set_background(color))
    }
}

/// Inks are painted lighter than the circle that offers them.
fn same_ink(now: Option<Rgba>, ink: Rgba) -> bool {
    now.is_some_and(|now| (now.r, now.g, now.b) == (ink.r, ink.g, ink.b))
}

/// What stands for every colour.
fn rainbow() -> ConicGradient {
    [
        (255, 90, 90),
        (250, 204, 60),
        (90, 200, 110),
        (70, 190, 230),
        (120, 110, 240),
        (230, 100, 200),
        (255, 90, 90),
    ]
    .into_iter()
    .zip([0., 17., 33., 50., 67., 83., 100.])
    .fold(ConicGradient::new(), |gradient, ((r, g, b), at)| {
        gradient.stop((Color::from_rgb(r, g, b), at))
    })
}

/// The button at the end of a field over the keyboard.
fn done(view: &PanelView, run: Rc<dyn Fn()>) -> Element {
    rect()
        .height(Size::px(TARGET))
        .padding((0., 4., 0., 12.))
        .center()
        .cursor(CursorIcon::Pointer)
        .a11y_role(AccessibilityRole::Button)
        .on_press(view.pressing(run))
        .child(
            label_text(view.text(Label::Done), view.theme.colors.accent)
                .font_weight(FontWeight::SEMI_BOLD),
        )
        .into_element()
}

/// Any colour: what the host shows to adjust one, and its code to type.
#[derive(Clone)]
struct ColorPanel {
    view: PanelView,
    current: Option<Rgba>,
}

impl PartialEq for ColorPanel {
    fn eq(&self, _other: &Self) -> bool {
        false
    }
}

/// `color` as it is typed, without how much shows through it.
fn code_of(color: Option<Rgba>) -> String {
    color.map_or_else(String::new, |Rgba { r, g, b, .. }| {
        Rgba::rgb(r, g, b).to_hex()
    })
}

impl Component for ColorPanel {
    #[cfg_attr(feature = "sismo", sismo::function("markdown::compact_color"))]
    fn render(&self) -> impl IntoElement {
        let view = &self.view;
        let colors = &view.theme.colors;
        let request = view.request(self.current);
        let field = use_a11y();
        let typing = use_focus(field)().is_focused();
        let mut draft = use_state(|| code_of(self.current));
        // Colours typed so far: what adjusts one starts again from each.
        let mut typed = use_state(|| 0_usize);
        let mut last = use_state(|| code_of(self.current));
        let code = code_of(self.current);
        if !typing && *draft.peek() != code {
            draft.set(code.clone());
            last.set(code);
        }
        let written = draft.read().clone();
        if typing && *last.peek() != written {
            last.set(written.clone());
            let full = written.trim_start_matches('#').len() == 6;
            let color = format!("#{}", written.trim_start_matches('#')).parse::<Rgba>();
            if let (true, Ok(color)) = (full, color) {
                request.adjust(color);
                *typed.write() += 1;
            }
        }
        use_drop({
            let request = request.clone();
            move || {
                if request.controller.is_mounted() {
                    request.end();
                }
            }
        });
        let bar = view.bar.clone();
        let finish: Rc<dyn Fn()> = Rc::new(move || {
            field.request_unfocus();
            bar.hide_keyboard();
        });
        let entered = Rc::clone(&finish);
        let input = rect()
            .horizontal()
            .cross_align(Alignment::center())
            .spacing(8.)
            .child(
                rect()
                    .width(Size::px(22.))
                    .height(Size::px(22.))
                    .corner_radius(11.)
                    .background(self.current.map_or(Color::TRANSPARENT, Color::from))
                    .border(
                        Border::new()
                            .width(1.)
                            .alignment(BorderAlignment::Inner)
                            .fill(colors.border),
                    ),
            )
            .child(
                Input::new(draft)
                    .a11y_id(field)
                    .placeholder("#000000")
                    .theme_colors(input_colors(colors))
                    .width(Size::px(104.))
                    .on_submit(move |_| entered()),
            )
            .maybe_child(typing.then(|| done(view, finish)));
        let title = match view.panel {
            Panel::Color => Label::TextColor,
            Panel::Ink => Label::HighlightColor,
            _ => Label::BackgroundColor,
        };
        let body = match &view.bar.colors {
            Some(chooser) => (chooser.0)(request),
            None => color_palette(&view.theme, self.current, move |color| request.pick(color)),
        };
        let restart = *typed.read();
        rect()
            .width(Size::px(view.width))
            .child(view.header(title, Some(input.into_element())))
            .child(view.body(rect().key(restart).child(body).into_element()))
    }
}

/// The address of a link, typed with the keyboard under it.
#[derive(Clone)]
struct LinkPanel {
    view: PanelView,
    current: Option<String>,
    /// Text to link; without any the address itself goes in.
    selected: bool,
}

impl PartialEq for LinkPanel {
    fn eq(&self, _other: &Self) -> bool {
        false
    }
}

impl Component for LinkPanel {
    #[cfg_attr(feature = "sismo", sismo::function("markdown::compact_link"))]
    fn render(&self) -> impl IntoElement {
        let view = &self.view;
        let draft = use_state(|| self.current.clone().unwrap_or_default());
        let controller = view.bar.controller;
        let bare = !self.selected && self.current.is_none();
        let apply: Rc<dyn Fn()> = {
            let bar = view.bar.clone();
            Rc::new(move || {
                let url = draft.peek().trim().to_owned();
                if url.is_empty() {
                    controller.set_link(None);
                } else if bare {
                    controller.insert_link(&url, &url);
                } else {
                    controller.set_link(Some(url));
                }
                bar.write();
            })
        };
        let entered = Rc::clone(&apply);
        let field = rect()
            .width(Size::flex(1.))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::center())
            .margin((0., 0., 0., 12.))
            .child(
                rect().width(Size::flex(1.)).child(
                    Input::new(draft)
                        .placeholder("https://")
                        .auto_focus(true)
                        .theme_colors(input_colors(&view.theme.colors))
                        .width(Size::fill())
                        .on_submit(move |_| entered()),
                ),
            )
            .child(done(view, apply));
        let bar = view.bar.clone();
        let remove = self.current.is_some().then(|| {
            view.card()
                .width(Size::fill())
                .height(Size::px(TARGET))
                .center()
                .cursor(CursorIcon::Pointer)
                .a11y_role(AccessibilityRole::Button)
                .on_press(view.pressing(Rc::new(move || {
                    controller.set_link(None);
                    bar.write();
                })))
                .child(label_text(
                    view.text(Label::RemoveLink),
                    view.theme.colors.caution,
                ))
                .into_element()
        });
        rect()
            .width(Size::px(view.width))
            .child(view.header(Label::Link, Some(field.into_element())))
            .maybe_child(remove.map(|remove| view.body(remove)))
    }
}

/// Things in a line as wide as they need, to slide inside a scroll view:
/// text given the width left on screen would be cut short.
#[derive(PartialEq)]
struct Chips(Vec<Element>);

impl Component for Chips {
    #[cfg_attr(feature = "sismo", sismo::function("markdown::compact_chips"))]
    fn render(&self) -> impl IntoElement {
        /// More than any of them take, until they are measured.
        const UNMEASURED: f32 = 4000.;
        let mut width = use_state(|| None::<f32>);
        rect()
            .width(Size::px(width().unwrap_or(UNMEASURED)))
            .height(Size::px(TARGET))
            .child(
                rect()
                    .horizontal()
                    .spacing(8.)
                    .on_sized(move |event: Event<SizedEventData>| {
                        if width.peek().is_none() {
                            width.set(Some(event.area.width().ceil() + 1.));
                        }
                    })
                    .children(self.0.clone()),
            )
    }
}
