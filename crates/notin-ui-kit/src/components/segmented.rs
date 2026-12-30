//! Segmented control: every option visible, one selected.

use std::borrow::Cow;

use freya::prelude::*;

use super::icon::Icon;
use crate::components::TapExt;
use crate::theme::palette;
use crate::tokens::{radius, size, text};
use crate::width::width_class;

/// Width of a letter of a label, on the generous side.
const LETTER: f32 = 7.4;

/// One segment of a [`Segmented`].
#[derive(Clone, PartialEq, Eq)]
pub struct Segment {
    label: Option<Cow<'static, str>>,
    icon: Option<Bytes>,
}

impl std::fmt::Debug for Segment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Segment")
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl Segment {
    #[must_use]
    pub fn label(label: impl Into<Cow<'static, str>>) -> Self {
        Self {
            label: Some(label.into()),
            icon: None,
        }
    }

    #[must_use]
    pub fn with_icon(mut self, icon: Bytes) -> Self {
        self.icon = Some(icon);
        self
    }
}

impl<T: Into<Cow<'static, str>>> From<T> for Segment {
    fn from(label: T) -> Self {
        Self::label(label)
    }
}

/// Exclusive choice between a few options (≤ 4 reads best).
#[derive(Clone, PartialEq)]
pub struct Segmented {
    segments: Vec<Segment>,
    selected: usize,
    full_width: bool,
    height: f32,
    on_select: Option<EventHandler<usize>>,
}

impl std::fmt::Debug for Segmented {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Segmented")
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl Segmented {
    #[must_use]
    pub fn new(segments: impl IntoIterator<Item = impl Into<Segment>>, selected: usize) -> Self {
        Self {
            segments: segments.into_iter().map(Into::into).collect(),
            selected,
            full_width: false,
            height: 36.0,
            on_select: None,
        }
    }

    /// Stretch to the parent's width with equal segments, one under
    /// another on phones when their labels do not fit side by side.
    #[must_use]
    pub const fn full_width(mut self) -> Self {
        self.full_width = true;
        self
    }

    #[must_use]
    pub const fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// Receives the index of the tapped segment.
    #[must_use]
    pub fn on_select(mut self, handler: impl Into<EventHandler<usize>>) -> Self {
        self.on_select = Some(handler.into());
        self
    }
}

impl Segmented {
    /// About how wide it is when nothing stretches it.
    #[allow(clippy::cast_precision_loss, reason = "a handful of letters")]
    pub(super) fn natural_width(&self) -> f32 {
        self.segments
            .iter()
            .map(|segment| {
                let letters = segment.label.as_ref().map_or(0, |l| l.chars().count());
                let icon = if segment.icon.is_some() { 22.0 } else { 0.0 };
                LETTER.mul_add(letters as f32, icon + 26.0)
            })
            .sum()
    }

    /// Whether the longest label is cut when a phone splits its width
    /// between the segments.
    #[allow(clippy::cast_precision_loss, reason = "a handful of letters")]
    fn stacks(&self) -> bool {
        /// What the groups and pages around it take from the window.
        const AROUND: f32 = 56.0;
        if !self.full_width || !width_class().is_compact() {
            return false;
        }
        let window = Platform::get().current_window().root_size.read().width;
        let longest = self
            .segments
            .iter()
            .map(|segment| {
                let letters = segment.label.as_ref().map_or(0, |l| l.chars().count());
                let icon = if segment.icon.is_some() { 22.0 } else { 0.0 };
                LETTER.mul_add(letters as f32, icon)
            })
            .fold(0.0, f32::max);
        longest + 16.0 > (window - AROUND) / self.segments.len().max(1) as f32
    }
}

impl Segmented {
    /// An option of the ones that go one under another.
    fn line(&self, index: usize, segment: &Segment) -> Element {
        let p = palette();
        let active = index == self.selected;
        let color = if active { p.t1 } else { p.t2 };
        // Between two options none of which is the filled one.
        let divided = index > 0 && !active && index != self.selected + 1;
        rect()
            .key(index)
            .width(Size::fill())
            .child(
                rect().width(Size::fill()).padding((0.0, 10.0)).child(
                    rect()
                        .width(Size::fill())
                        .height(Size::px(1.0))
                        .background(if divided { p.line } else { Color::TRANSPARENT }),
                ),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::px(size::HIT))
                    .padding((0.0, 12.0))
                    .corner_radius(radius::SM)
                    .map(active.then_some(p.s4), Rect::background)
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .content(Content::Flex)
                    .spacing(8.0)
                    .a11y_role(AccessibilityRole::RadioButton)
                    .map(self.on_select.clone(), |r, handler| {
                        r.on_tap(move |_| handler.call(index))
                    })
                    .maybe_child(
                        segment
                            .icon
                            .clone()
                            .map(|icon| Icon::new(icon).size(16.0).color(color)),
                    )
                    .child(
                        label()
                            .text(segment.label.clone().unwrap_or_default())
                            .width(Size::flex(1.0))
                            .font_size(text::BODY)
                            .font_weight(if active {
                                FontWeight::SEMI_BOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .color(color)
                            .max_lines(1)
                            .text_overflow(TextOverflow::Ellipsis),
                    )
                    .maybe_child(active.then(|| {
                        Icon::new(freya::icons::lucide::check())
                            .size(16.0)
                            .color(p.accent)
                    })),
            )
            .into_element()
    }
}

impl Component for Segmented {
    #[cfg_attr(feature = "sismo", sismo::function("kit::segmented"))]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let inner = self.height - 6.0;
        let stacked = self.stacks();
        let full = self.full_width && !stacked;
        rect()
            .maybe(!stacked, |r| r.height(Size::px(self.height)).horizontal())
            .maybe(stacked, |r| r.width(Size::fill()))
            .maybe(full, |r| r.width(Size::fill()).content(Content::Flex))
            .corner_radius(radius::MD)
            .background(p.s1)
            .border(
                Border::new()
                    .fill(p.line)
                    .width(1.0)
                    .alignment(BorderAlignment::Inner),
            )
            .padding(3.0)
            .spacing(2.0)
            .a11y_role(AccessibilityRole::RadioGroup)
            .children(self.segments.iter().enumerate().map(|(index, segment)| {
                if stacked {
                    return self.line(index, segment);
                }
                let active = index == self.selected;
                let handler = self.on_select.clone();
                let color = if active { p.t1 } else { p.t2 };
                rect()
                    .key(index)
                    .height(Size::px(inner))
                    .maybe(full, |r| r.width(Size::flex(1.0)))
                    .padding((0.0, if full { 6.0 } else { 12.0 }))
                    .corner_radius(radius::SM)
                    .map(active.then_some(p.s4), Rect::background)
                    .horizontal()
                    .center()
                    .spacing(6.0)
                    .a11y_role(AccessibilityRole::RadioButton)
                    .map(handler, |r, handler| r.on_tap(move |_| handler.call(index)))
                    .maybe_child(
                        segment
                            .icon
                            .clone()
                            .map(|icon| Icon::new(icon).size(16.0).color(color)),
                    )
                    .maybe_child(segment.label.clone().map(|text_value| {
                        label()
                            .text(text_value)
                            .font_size(text::META)
                            .font_weight(if active {
                                FontWeight::SEMI_BOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .color(color)
                            .max_lines(1)
                    }))
                    .into_element()
            }))
    }
}
