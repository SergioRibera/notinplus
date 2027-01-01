//! Pieces the formula panels are made of.

use freya::icons::lucide;
use freya::prelude::*;

use crate::popup::{POPUP_MARGIN, ReportedPopup, popup_bounds, popup_frame};
use crate::tap::TapExt;
use crate::theme::EditorColors;

/// Narrower than this, a panel takes the whole width at the bottom.
const NARROW: f32 = 560.0;
/// Space between a panel and what it is for.
const GAP: f32 = 12.0;

/// Whether panels go at the bottom of the window here.
pub(super) fn is_narrow() -> bool {
    popup_bounds().width() < NARROW
}

/// Where a panel sized `size` goes for what is at `beside`: at its right,
/// else under it, over it, or in the corner furthest from it.
fn place(beside: Area, size: Size2D, bounds: Area) -> (f32, f32) {
    let (min_x, min_y) = (bounds.min_x() + POPUP_MARGIN, bounds.min_y() + POPUP_MARGIN);
    let max_x = (bounds.max_x() - POPUP_MARGIN - size.width).max(min_x);
    let max_y = (bounds.max_y() - POPUP_MARGIN - size.height).max(min_y);
    if beside.max_x() + GAP <= max_x {
        return (beside.max_x() + GAP, beside.min_y().clamp(min_y, max_y));
    }
    let left = beside.min_x().clamp(min_x, max_x);
    if beside.max_y() + GAP <= max_y {
        (left, (beside.max_y() + GAP).max(min_y))
    } else if beside.min_y() - GAP - size.height >= min_y {
        (left, beside.min_y() - GAP - size.height)
    } else {
        (max_x, max_y)
    }
}

/// A panel over the page: next to what it is for, or a sheet at the bottom
/// where there is no room at the sides.
#[derive(Clone, PartialEq)]
pub(super) struct FloatingPanel {
    pub(super) beside: Area,
    pub(super) width: f32,
    pub(super) colors: EditorColors,
    /// A press outside closes it. Without this the page can be used while
    /// it is open.
    pub(super) modal: bool,
    pub(super) on_close: EventHandler<()>,
    pub(super) child: Element,
}

impl Component for FloatingPanel {
    fn render(&self) -> impl IntoElement {
        let mut area = use_state(Area::default);
        let bounds = popup_bounds();
        let window = *Platform::get().current_window().root_size.read();
        let narrow = is_narrow();
        let size = area.read().size;
        let shown = size.height > 0.;
        let position = if narrow {
            Position::new_global()
                .left(bounds.min_x())
                .bottom(window.height - bounds.max_y())
        } else {
            let (left, top) = place(self.beside, size, bounds);
            Position::new_global().left(left).top(top)
        };
        let scrim = (narrow && self.modal).then(|| {
            let close = self.on_close.clone();
            rect()
                .position(Position::new_global().left(0.).top(0.))
                .layer(Layer::Overlay)
                .width(Size::px(window.width))
                .height(Size::px(window.height))
                .background(Color::from_argb(90, 0, 0, 0))
                .on_pointer_down(|event: Event<PointerEventData>| event.stop_propagation())
                .on_touch_start(|event: Event<TouchEventData>| event.stop_propagation())
                .on_press(move |event: Event<PressEventData>| {
                    event.stop_propagation();
                    close.call(());
                })
        });
        let (outside, escape) = (self.on_close.clone(), self.on_close.clone());
        let frame = popup_frame(&self.colors)
            .padding(0.)
            .maybe(narrow, |frame| {
                frame.corner_radius(CornerRadius::from((16., 16., 0., 0.)))
            });
        let panel = rect()
            .key("panel")
            .layer(Layer::Overlay)
            .position(position)
            .opacity(if shown { 1. } else { 0. })
            .on_sized(move |event: Event<SizedEventData>| area.set_if_modified(event.area))
            .maybe(self.modal && !narrow, |panel| {
                panel.on_global_pointer_down(move |event: Event<PointerEventData>| {
                    let at = event.global_location().to_f32();
                    if area.peek().size.height > 0. && !area.peek().contains(at) {
                        outside.call(());
                    }
                })
            })
            .on_global_key_down(move |event: Event<KeyboardEventData>| {
                if event.key == Key::Named(NamedKey::Escape) {
                    escape.call(());
                }
            })
            .on_pointer_down(|event: Event<PointerEventData>| event.stop_propagation())
            .on_pointer_press(|event: Event<PointerEventData>| event.stop_propagation())
            .on_touch_start(|event: Event<TouchEventData>| event.stop_propagation())
            .on_wheel(|event: Event<WheelEventData>| event.stop_propagation())
            .child(ReportedPopup {
                child: frame
                    .width(Size::px(if narrow {
                        bounds.width()
                    } else {
                        self.width
                            .min(2.0f32.mul_add(-POPUP_MARGIN, bounds.width()))
                    }))
                    .child(self.child.clone())
                    .into_element(),
            });
        rect().maybe_child(scrim).child(panel)
    }
}

/// What a button of a panel looks like.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Weight {
    /// The one that finishes.
    Main,
    Plain,
    /// Only its text.
    Quiet,
    /// Only its text, for what takes something away.
    Removes,
}

/// Background of what can be pressed on a panel.
pub(super) fn soft(colors: &EditorColors) -> Color {
    colors.popup_text.with_a(20)
}

/// A button with its name, `height` tall.
pub(super) fn button(
    text: &str,
    weight: Weight,
    (height, enabled): (f32, bool),
    colors: &EditorColors,
    on_press: impl Fn() + 'static,
) -> Rect {
    let (background, color) = match weight {
        Weight::Main => (colors.accent, colors.popup_background),
        Weight::Plain => (soft(colors), colors.popup_text),
        Weight::Quiet => (Color::TRANSPARENT, colors.accent),
        Weight::Removes => (Color::TRANSPARENT, colors.caution),
    };
    rect()
        .height(Size::px(height))
        .padding((0., 12.))
        .corner_radius(8.)
        .center()
        .background(background)
        .opacity(if enabled { 1. } else { 0.4 })
        .a11y_role(AccessibilityRole::Button)
        .maybe(enabled, |button| {
            button
                .cursor(CursorIcon::Pointer)
                .on_tap(move |event: Event<PressEventData>| {
                    event.stop_propagation();
                    on_press();
                })
        })
        .child(
            label()
                .font_size(13.5)
                .max_lines(1)
                .color(color)
                .font_weight(FontWeight::MEDIUM)
                .text(text.to_owned()),
        )
}

pub(super) fn icon_button(
    icon: Bytes,
    name: &str,
    side: f32,
    colors: &EditorColors,
    on_press: impl Fn() + 'static,
) -> Element {
    rect()
        .width(Size::px(side))
        .height(Size::px(side))
        .center()
        .corner_radius(8.)
        .cursor(CursorIcon::Pointer)
        .a11y_role(AccessibilityRole::Button)
        .a11y_alt(name.to_owned())
        .on_tap(move |event: Event<PressEventData>| {
            event.stop_propagation();
            on_press();
        })
        .child(small_icon(icon, 18., colors.popup_muted))
        .into_element()
}

pub(super) fn small_icon(icon: Bytes, side: f32, color: Color) -> SvgViewer {
    SvgViewer::new(icon)
        .color(color)
        .width(Size::px(side))
        .height(Size::px(side))
}

/// One line of text, cut short when it does not fit.
pub(super) fn line(text: impl Into<String>, size: f32, color: Color) -> Label {
    label()
        .font_size(size)
        .color(color)
        .max_lines(1)
        .text_overflow(TextOverflow::Ellipsis)
        .text(text.into())
}

/// The way back, what this is, and the button that closes it.
pub(super) fn header(
    title: impl Into<String>,
    (height, colors): (f32, &EditorColors),
    back: Option<(String, Box<dyn Fn()>)>,
    close: Option<(String, Box<dyn Fn()>)>,
) -> Element {
    rect()
        .width(Size::fill())
        .height(Size::px(height))
        .padding((0., 4., 0., if back.is_some() { 4. } else { 14. }))
        .horizontal()
        .content(Content::flex())
        .cross_align(Alignment::center())
        .maybe_child(
            back.map(|(name, run)| icon_button(lucide::chevron_left(), &name, 40., colors, run)),
        )
        .child(
            line(title, 15., colors.popup_text)
                .width(Size::flex(1.))
                .font_weight(FontWeight::SEMI_BOLD),
        )
        .maybe_child(close.map(|(name, run)| icon_button(lucide::x(), &name, 40., colors, run)))
        .into_element()
}

/// A row of a list: what it is, more about it, its value and an arrow for
/// what opens something else.
pub(super) struct Entry {
    pub(super) text: String,
    pub(super) detail: Option<String>,
    pub(super) value: Option<String>,
    pub(super) opens: bool,
}

impl Entry {
    pub(super) fn row(
        self,
        key: usize,
        height: f32,
        colors: &EditorColors,
        on_press: Option<Box<dyn Fn()>>,
    ) -> Element {
        rect()
            .key(key)
            .width(Size::fill())
            .min_height(Size::px(height))
            .padding((4., 14.))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::center())
            .spacing(10.)
            .map(on_press, |row, run| {
                row.cursor(CursorIcon::Pointer)
                    .a11y_role(AccessibilityRole::Button)
                    .on_tap(move |event: Event<PressEventData>| {
                        event.stop_propagation();
                        run();
                    })
            })
            .child(
                rect()
                    .width(Size::flex(1.))
                    .child(line(self.text, 14., colors.popup_text))
                    .maybe_child(
                        self.detail
                            .map(|detail| line(detail, 12., colors.popup_muted)),
                    ),
            )
            .maybe_child(self.value.map(|value| {
                line(value, 14., colors.popup_text).font_weight(FontWeight::SEMI_BOLD)
            }))
            .maybe_child(
                self.opens
                    .then(|| small_icon(lucide::chevron_right(), 16., colors.popup_muted)),
            )
            .into_element()
    }
}

/// Name of a group of a list.
pub(super) fn group(
    key: usize,
    title: impl Into<String>,
    detail: Option<String>,
    colors: &EditorColors,
) -> Element {
    rect()
        .key(key)
        .width(Size::fill())
        .padding((12., 14., 4., 14.))
        .child(line(title, 12.5, colors.popup_muted).font_weight(FontWeight::SEMI_BOLD))
        .maybe_child(detail.map(|detail| line(detail, 11.5, colors.popup_muted)))
        .into_element()
}
