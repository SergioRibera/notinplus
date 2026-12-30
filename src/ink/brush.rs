//! How the tools that leave ink are tuned: type, size, colour and what
//! only one of them has.

use std::sync::{Arc, Mutex};

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    ColorPicker, Icon, ModalController, Popover, PopoverAlign, PopoverSide, Segmented, Switch,
    TapExt, Text, TextRole, tokens,
};

use super::{INKS, MARKERS, Tool, color, round_swatch};
use crate::brush::{
    BrushConfig, BrushKind, BrushPreset, EraserMode, HighlighterTip, PressureCurve, ShapeMode,
};
use crate::canvas::{Board, SIZE_SCALE_MAX, SIZE_SCALE_MIN, lock};
use crate::settings::SettingsStore;

/// Largest dot the size sample shows; bigger ink looks the same.
const LARGEST_DOT: f32 = 28.0;

/// Tuning of the active tool.
#[derive(Clone)]
pub(crate) struct BrushPopover {
    board: Arc<Mutex<Board>>,
    tool: Tool,
    /// In Settings, where each brush that writes is tuned by itself and
    /// others change the board too: what counts those changes.
    alone: Option<u32>,
}

impl PartialEq for BrushPopover {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.board, &other.board)
            && self.tool == other.tool
            && self.alone == other.alone
    }
}

impl BrushPopover {
    pub(super) fn open(board: Arc<Mutex<Board>>, tool: Tool, at: Area) {
        let tuning = Self {
            board,
            tool,
            alone: None,
        };
        Popover::new(at, tuning)
            .width(320.0)
            .side(PopoverSide::Above)
            .align(PopoverAlign::Center)
            .estimated_height(match tool {
                Tool::Write => 420.0,
                Tool::Shape => 290.0,
                Tool::Highlighter => 305.0,
                _ => 230.0,
            })
            .sheet_title(tool.label())
            .open();
    }

    /// Tuning of the brush `board` has in hand, as part of a page.
    /// `changes` counts what was changed on the board from anywhere.
    pub(crate) fn alone(board: Arc<Mutex<Board>>, changes: u32) -> Self {
        let tool = Tool::of(&lock(&board));
        Self {
            board,
            tool,
            alone: Some(changes),
        }
    }
}

/// The name of the tool that draws `kind`.
pub(crate) fn name(kind: BrushKind) -> String {
    match kind {
        BrushKind::Highlighter => Tool::Highlighter.label(),
        BrushKind::Eraser => Tool::Eraser.label(),
        BrushKind::Shape(_) => Tool::Shape.label(),
        writer => Writer::of(writer).label(),
    }
}

/// One of the brushes that write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Writer {
    Pen,
    Pencil,
    Marker,
}

impl Writer {
    const ALL: [Self; 3] = [Self::Pen, Self::Pencil, Self::Marker];

    pub(super) const fn of(kind: BrushKind) -> Self {
        match kind {
            BrushKind::Pencil => Self::Pencil,
            BrushKind::Marker => Self::Marker,
            _ => Self::Pen,
        }
    }

    pub(super) fn icon(self) -> Bytes {
        use freya::icons::lucide;
        match self {
            Self::Pen => lucide::pen_line(),
            Self::Pencil => lucide::pencil(),
            Self::Marker => lucide::paintbrush(),
        }
    }

    fn label(self) -> String {
        match self {
            Self::Pen => tr!("ink-tool-pen"),
            Self::Pencil => tr!("ink-tool-pencil"),
            Self::Marker => tr!("ink-tool-marker"),
        }
    }

    const fn preset(self) -> BrushPreset {
        match self {
            Self::Pen => BrushPreset::pen(),
            Self::Pencil => BrushPreset::pencil(),
            Self::Marker => BrushPreset::marker(),
        }
    }

    /// A stroke of it, as it looks next to the others.
    const fn sample(self) -> Bytes {
        Bytes::from_static(match self {
            Self::Pen => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 54 16" fill="none" stroke="currentColor" stroke-linecap="round" stroke-width="2.2"><path d="M2 12C10 2 15 3 21 9s12 3 16-1 8-4 15-2"/></svg>"#,
            Self::Pencil => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 54 16" fill="none" stroke="currentColor" stroke-linecap="round" stroke-width="1.1"><path d="M2 12C10 2 15 3 21 9s12 3 16-1 8-4 15-2"/></svg>"#,
            Self::Marker => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 54 16" fill="none" stroke="currentColor" stroke-linecap="round" stroke-width="5.5"><path d="M4 12C11 4 16 5 21 9s12 3 16-1 8-3 13-2"/></svg>"#,
        })
    }
}

/// A figure the shapes tool draws.
fn shapes() -> [(ShapeMode, Bytes, String); 6] {
    use freya::icons::lucide;
    [
        (ShapeMode::Line, lucide::minus(), tr!("ink-shape-line")),
        (
            ShapeMode::Dashed,
            lucide::ellipsis(),
            tr!("ink-shape-dashed"),
        ),
        (
            ShapeMode::Arrow,
            lucide::move_right(),
            tr!("ink-shape-arrow"),
        ),
        (ShapeMode::Rect, lucide::square(), tr!("ink-shape-rect")),
        (ShapeMode::Circle, lucide::circle(), tr!("ink-shape-circle")),
        (
            ShapeMode::Triangle,
            lucide::triangle(),
            tr!("ink-shape-triangle"),
        ),
    ]
}

/// A card of a row where one is picked.
fn card(name: String, on: bool, height: f32) -> Rect {
    let p = palette();
    rect()
        .width(Size::flex(1.0))
        .height(Size::px(height))
        .center()
        .spacing(4.0)
        .corner_radius(tokens::radius::MD)
        .background(if on { p.accent_soft } else { p.s3 })
        .color(if on { p.accent_text } else { p.t1 })
        .border(
            Border::new()
                .fill(if on { p.accent } else { Color::TRANSPARENT })
                .width(1.0)
                .alignment(BorderAlignment::Inner),
        )
        .a11y_role(AccessibilityRole::RadioButton)
        .a11y_alt(name)
}

fn section(title: String, body: impl IntoElement) -> Rect {
    rect()
        .width(Size::fill())
        .spacing(8.0)
        .child(Text::new(title).role(TextRole::Label))
        .child(body)
}

/// A labelled choice between a few options.
fn choice(
    title: String,
    labels: impl IntoIterator<Item = String>,
    selected: usize,
    on_select: impl FnMut(usize) + 'static,
) -> Element {
    rect()
        .width(Size::fill())
        .spacing(6.0)
        .child(Text::new(title).role(TextRole::Label))
        .child(
            Segmented::new(labels, selected)
                .full_width()
                .on_select(on_select),
        )
        .into_element()
}

/// Change the settings of brush `kind`.
#[sismo::function("ink::edit_config")]
fn edit_config(board: &Arc<Mutex<Board>>, kind: BrushKind, edit: impl FnOnce(&mut BrushConfig)) {
    let mut guard = lock(board);
    let mut next = guard.brush_config(kind);
    edit(&mut next);
    guard.set_brush_config(kind, next);
}

impl BrushPopover {
    /// The three brushes that write.
    fn writers(&self, kind: BrushKind, bump: impl Fn() + Copy + 'static) -> Rect {
        let p = palette();
        let current = Writer::of(kind);
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::Flex)
            .spacing(6.0)
            .children(Writer::ALL.into_iter().map(|writer| {
                let board = Arc::clone(&self.board);
                let on = writer == current;
                let tint = if on { p.accent_text } else { p.t1 };
                card(writer.label(), on, 88.0)
                    .on_tap(move |_| {
                        lock(&board).choose_preset(writer.preset());
                        bump();
                    })
                    .child(Icon::new(writer.icon()).size(20.0).color(tint))
                    .child(
                        SvgViewer::new(writer.sample())
                            .color(tint)
                            .width(Size::px(54.0))
                            .height(Size::px(16.0)),
                    )
                    .child(
                        label()
                            .text(writer.label())
                            .font_size(tokens::text::META)
                            .font_weight(FontWeight::SEMI_BOLD)
                            .color(tint),
                    )
                    .into_element()
            }))
    }

    /// The figures.
    fn figures(&self, kind: BrushKind, bump: impl Fn() + Copy + 'static) -> Rect {
        let p = palette();
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::Flex)
            .spacing(6.0)
            .children(shapes().into_iter().map(|(mode, icon, name)| {
                let board = Arc::clone(&self.board);
                let on = kind == BrushKind::Shape(mode);
                card(name, on, 44.0)
                    .on_tap(move |_| {
                        lock(&board).choose_preset(BrushPreset::shape(mode));
                        bump();
                    })
                    .child(
                        Icon::new(icon)
                            .size(20.0)
                            .color(if on { p.accent_text } else { p.t1 }),
                    )
                    .into_element()
            }))
    }

    /// Thickness, with a dot as big as the ink will be.
    fn size(&self, scale: f32, dot: f32, ink: Color, bump: impl Fn() + Copy + 'static) -> Rect {
        let board = Arc::clone(&self.board);
        let percent =
            f64::from((scale - SIZE_SCALE_MIN) / (SIZE_SCALE_MAX - SIZE_SCALE_MIN) * 100.0);
        let dot = dot.clamp(1.5, LARGEST_DOT);
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::Flex)
            .cross_align(Alignment::Center)
            .spacing(12.0)
            .child(
                rect().width(Size::flex(1.0)).child(
                    Slider::new(move |value: f64| {
                        #[expect(clippy::cast_possible_truncation, reason = "a percentage")]
                        let t = (value / 100.0) as f32;
                        lock(&board).set_current_size(
                            t.mul_add(SIZE_SCALE_MAX - SIZE_SCALE_MIN, SIZE_SCALE_MIN),
                        );
                        // The slider shows the board's size: without a
                        // render it stays where it was while dragged.
                        bump();
                    })
                    .value(percent),
                ),
            )
            .child(
                rect()
                    .width(Size::px(LARGEST_DOT + 8.0))
                    .height(Size::px(LARGEST_DOT + 8.0))
                    .corner_radius(tokens::radius::MD)
                    // On paper, where every ink shows.
                    .background(palette().paper)
                    .center()
                    .child(
                        rect()
                            .width(Size::px(dot))
                            .height(Size::px(dot))
                            .corner_radius(tokens::radius::FULL)
                            .background(ink),
                    ),
            )
    }

    /// The ink colours of the tool (markers for the highlighter), and any
    /// other through the picker.
    fn swatches(&self, ink: [u8; 4], bump: impl Fn() + Copy + 'static) -> Rect {
        let colors: &[[u8; 4]] = if self.tool == Tool::Highlighter {
            &MARKERS
        } else {
            &INKS
        };
        let more = Arc::clone(&self.board);
        let tool = self.tool;
        let other = (!colors.contains(&ink)).then(|| color(ink));
        rect()
            .width(Size::fill())
            .horizontal()
            .main_align(Alignment::SpaceBetween)
            .cross_align(Alignment::Center)
            .children(colors.iter().map(|&c| {
                let board = Arc::clone(&self.board);
                round_swatch(color(c), c == ink, 28.0)
                    .a11y_role(AccessibilityRole::RadioButton)
                    .on_tap(move |_| {
                        lock(&board).set_current_color(c);
                        bump();
                    })
                    .into_element()
            }))
            .child(
                rect()
                    .width(Size::px(28.0))
                    .height(Size::px(28.0))
                    .center()
                    .a11y_role(AccessibilityRole::Button)
                    .a11y_alt(tr!("ink-color-more"))
                    .on_tap(move |e: Event<PressEventData>| {
                        open_colors(Arc::clone(&more), tool, super::anchor(&e), bump);
                    })
                    .child(
                        round_swatch(other.unwrap_or(Color::TRANSPARENT), other.is_some(), 28.0)
                            .center()
                            .maybe(other.is_none(), |dot| {
                                dot.background(notin_ui_kit::rainbow()).child(
                                    Icon::new(freya::icons::lucide::plus())
                                        .size(14.0)
                                        .color(Color::WHITE),
                                )
                            }),
                    ),
            )
    }

    /// What only this tool has: pressure, tip, what the eraser takes,
    /// or the shape.
    fn specific(
        &self,
        kind: BrushKind,
        config: BrushConfig,
        bump: impl Fn() + Copy + 'static,
    ) -> Option<Element> {
        let board = Arc::clone(&self.board);
        match (self.tool, config) {
            (Tool::Write, BrushConfig::Pen { curve, .. }) => {
                let curves = [
                    PressureCurve::Linear,
                    PressureCurve::Soft,
                    PressureCurve::Hard,
                ];
                let selected = curves.iter().position(|c| *c == curve).unwrap_or(0);
                Some(choice(
                    tr!("ink-pressure"),
                    [
                        tr!("ink-pressure-linear"),
                        tr!("ink-pressure-soft"),
                        tr!("ink-pressure-hard"),
                    ],
                    selected,
                    move |i| {
                        edit_config(&board, kind, |config| {
                            if let BrushConfig::Pen { curve, .. } = config {
                                *curve = curves[i];
                            }
                        });
                        bump();
                    },
                ))
            }
            (Tool::Highlighter, BrushConfig::Highlighter { tip, straight }) => {
                let bevel = matches!(tip, HighlighterTip::Bevel { .. });
                let line = {
                    let board = Arc::clone(&board);
                    choice(
                        tr!("ink-line"),
                        [tr!("ink-line-hand"), tr!("ink-line-straight")],
                        usize::from(straight),
                        move |i| {
                            lock(&board).set_highlights_straight(i == 1);
                            bump();
                        },
                    )
                };
                let tip = choice(
                    tr!("ink-tip"),
                    [tr!("ink-tip-round"), tr!("ink-tip-bevel")],
                    usize::from(bevel),
                    move |i| {
                        edit_config(&board, kind, |config| {
                            if let BrushConfig::Highlighter { tip, .. } = config {
                                *tip = if i == 1 {
                                    HighlighterTip::Bevel { angle_deg: 30.0 }
                                } else {
                                    HighlighterTip::Round
                                };
                            }
                        });
                        bump();
                    },
                );
                Some(
                    rect()
                        .width(Size::fill())
                        .spacing(16.0)
                        .child(line)
                        .child(tip)
                        .into_element(),
                )
            }
            (Tool::Eraser, BrushConfig::Eraser { mode, .. }) => {
                let stroke = usize::from(mode == EraserMode::Stroke);
                let labels = [tr!("ink-erase-point"), tr!("ink-erase-stroke")];
                Some(choice(tr!("ink-erases"), labels, stroke, move |i| {
                    edit_config(&board, kind, |config| {
                        if let BrushConfig::Eraser { mode, .. } = config {
                            *mode = if i == 1 {
                                EraserMode::Stroke
                            } else {
                                EraserMode::Point
                            };
                        }
                    });
                    bump();
                }))
            }
            _ => None,
        }
    }
}

impl Component for BrushPopover {
    #[sismo::function("ink::brush_popover_render")]
    fn render(&self) -> impl IntoElement {
        let revision = use_state(|| 0u32);
        // Re-render after each change made here; the board is not reactive.
        let _ = revision.read();
        let bump = move || {
            let mut revision = revision;
            let next = revision.peek().wrapping_add(1);
            revision.set(next);
        };
        let guard = lock(&self.board);
        let preset = *guard.current_preset();
        let kind = preset.kind;
        let size = guard.current_size();
        let ink = guard.current_color();
        let config = guard.brush_config(kind);
        let zoom = guard.viewport().scale;
        drop(guard);
        let mut sheet = rect().width(Size::fill()).padding(16.0).spacing(16.0);
        match self.tool {
            Tool::Write if self.alone.is_none() => {
                sheet = sheet.child(section(tr!("ink-type"), self.writers(kind, bump)));
            }
            Tool::Shape => {
                sheet = sheet.child(section(tr!("ink-shape"), self.figures(kind, bump)));
            }
            _ => {}
        }
        let dot = preset.width(1.0, 0.0) * zoom;
        let shown = if self.tool == Tool::Eraser {
            palette().t3
        } else {
            color(ink)
        };
        sheet = sheet.child(section(tr!("ink-size"), self.size(size, dot, shown, bump)));
        if self.tool != Tool::Eraser {
            sheet = sheet.child(section(tr!("ink-color"), self.swatches(ink, bump)));
        }
        sheet
            .maybe_child(self.specific(kind, config, bump))
            .maybe_child(
                (self.tool == Tool::Write && self.alone.is_none()).then_some(BeautifySwitch),
            )
    }
}

/// "Embellecer escritura" and its switch.
#[derive(Clone, PartialEq)]
struct BeautifySwitch;

impl Component for BeautifySwitch {
    #[sismo::function("ink::beautify_switch_render")]
    fn render(&self) -> impl IntoElement {
        let on = SettingsStore::get().read().pen.beautify_writing;
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::Flex)
            .cross_align(Alignment::Center)
            .child(
                rect()
                    .width(Size::flex(1.0))
                    .child(Text::new(tr!("ink-beautify"))),
            )
            .child(Switch::new(on).on_toggle(|on| {
                SettingsStore::get().update(|s| s.pen.beautify_writing = on);
            }))
    }
}

/// Every ink colour and any other, for `board`'s tool in hand.
pub(super) fn open_colors(
    board: Arc<Mutex<Board>>,
    tool: Tool,
    at: Area,
    bump: impl Fn() + 'static,
) {
    let (current, paper) = {
        let guard = lock(&board);
        let paper = guard.background().viewport_backdrop();
        (
            guard.current_color(),
            paper.map(|c| [c.r(), c.g(), c.b(), c.a()]),
        )
    };
    let adjusted = Arc::clone(&board);
    let set = |board: &Arc<Mutex<Board>>, c: Color| {
        lock(board).set_current_color([c.r(), c.g(), c.b(), 0xFF]);
    };
    let bump = std::rc::Rc::new(bump);
    let stepped = std::rc::Rc::clone(&bump);
    // A marker lets the paper through on purpose.
    let paper = paper.filter(|_| tool != Tool::Highlighter);
    let picker = every_ink(Some(color(current)))
        .checks(crate::colors::paper_check(paper))
        .on_pick(move |c| {
            if let Some(c) = c {
                set(&board, c);
                bump();
            }
            ModalController::get().close();
        })
        .on_adjust(move |c| {
            set(&adjusted, c);
            stepped();
        });
    crate::colors::open(picker, at);
}

/// A picker with the inks and the markers.
pub(super) fn every_ink(current: Option<Color>) -> ColorPicker {
    let colors: Vec<Color> = INKS
        .iter()
        .chain(MARKERS.iter())
        .map(|c| color(*c))
        .collect();
    ColorPicker::new(colors, current)
}
