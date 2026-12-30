//! The row every list is built from.

use std::borrow::Cow;

use freya::prelude::*;

use super::checkbox::Checkbox;
use super::confirm_button::ConfirmButton;
use super::icon::Icon;
use super::kind_badge::KindBadge;
use super::scroll_content::TapExt;
use super::segmented::Segmented;
use super::switch::Switch;
use crate::theme::palette;
use crate::tokens::{radius, size, text};
use crate::width::width_class;

/// What sits at the start of a [`ListRow`].
#[derive(Clone, PartialEq)]
pub enum Leading {
    Icon(Bytes),
    Kind { icon: Bytes, color: Color },
    Check(bool),
    Element(Element),
}

impl std::fmt::Debug for Leading {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Icon(_) => f.write_str("Leading::Icon"),
            Self::Kind { .. } => f.write_str("Leading::Kind"),
            Self::Check(on) => write!(f, "Leading::Check({on})"),
            Self::Element(_) => f.write_str("Leading::Element"),
        }
    }
}

/// What sits at the end of a [`ListRow`].
#[derive(Clone, PartialEq)]
pub enum Trailing {
    Text(Cow<'static, str>),
    Chevron,
    Switch {
        on: bool,
        on_toggle: EventHandler<bool>,
    },
    Element(Element),
}

impl std::fmt::Debug for Trailing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text(t) => write!(f, "Trailing::Text({t})"),
            Self::Chevron => f.write_str("Trailing::Chevron"),
            Self::Switch { on, .. } => write!(f, "Trailing::Switch({on})"),
            Self::Element(_) => f.write_str("Trailing::Element"),
        }
    }
}

/// A list row: leading visual, title, optional subtitle, trailing
/// control.
#[derive(Clone, PartialEq, Debug)]
#[allow(clippy::struct_excessive_bools)] // independent display flags of one row
pub struct ListRow {
    title: Cow<'static, str>,
    subtitle: Option<Cow<'static, str>>,
    leading: Option<Leading>,
    trailing: Option<Trailing>,
    mark: Option<(Bytes, Cow<'static, str>)>,
    explained: bool,
    below: Option<Element>,
    selected: bool,
    enabled: bool,
    danger: bool,
    dense: bool,
    indent: f32,
    on_press: Option<EventHandler<Event<PressEventData>>>,
    on_secondary: Option<EventHandler<Event<PressEventData>>>,
    key: DiffKey,
}

impl KeyExt for ListRow {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl ListRow {
    #[must_use]
    pub fn new(title: impl Into<Cow<'static, str>>) -> Self {
        Self {
            title: title.into(),
            subtitle: None,
            leading: None,
            trailing: None,
            mark: None,
            explained: false,
            below: None,
            selected: false,
            enabled: true,
            danger: false,
            dense: false,
            indent: 0.0,
            on_press: None,
            on_secondary: None,
            key: DiffKey::None,
        }
    }

    /// A second line under the title; an empty one takes no room.
    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<Cow<'static, str>>) -> Self {
        self.subtitle = Some(subtitle.into()).filter(|text| !text.trim().is_empty());
        self
    }

    #[must_use]
    pub fn leading(mut self, leading: Leading) -> Self {
        self.leading = Some(leading);
        self
    }

    #[must_use]
    pub fn icon(self, icon: Bytes) -> Self {
        self.leading(Leading::Icon(icon))
    }

    #[must_use]
    pub fn kind(self, icon: Bytes, color: Color) -> Self {
        self.leading(Leading::Kind { icon, color })
    }

    #[must_use]
    pub fn trailing(mut self, trailing: Trailing) -> Self {
        self.trailing = Some(trailing);
        self
    }

    /// A choice to make in the row: at its end when it is short, under
    /// the text when it is not and on phones.
    #[must_use]
    pub fn choice(self, choice: Segmented) -> Self {
        /// Widest choice that leaves room for its text beside it.
        const BESIDE: f32 = 290.0;
        if width_class().is_compact() || choice.natural_width() > BESIDE {
            self.choice_under(choice)
        } else {
            self.trailing(Trailing::Element(choice.into_element()))
        }
    }

    /// A choice under the text whatever its length, for rows that sit
    /// together and look alike.
    #[must_use]
    pub fn choice_under(self, choice: Segmented) -> Self {
        let choice = if width_class().is_compact() {
            choice.height(size::HIT)
        } else {
            choice
        };
        self.below(choice.full_width())
    }

    /// What does not fit beside the text, as wide as the row.
    #[must_use]
    pub fn below(mut self, below: impl IntoElement) -> Self {
        self.below = Some(below.into_element());
        self
    }

    /// A quiet line under the subtitle that says something about the row
    /// itself, like where it applies.
    #[must_use]
    pub fn mark(mut self, icon: Bytes, text: impl Into<Cow<'static, str>>) -> Self {
        self.mark = Some((icon, text.into()));
        self
    }

    /// A button that asks twice: at the end of the row, or under the text
    /// on phones, where its question is too long to sit beside it.
    #[must_use]
    pub fn confirm(self, button: ConfirmButton) -> Self {
        if width_class().is_compact() {
            self.below(button.full_width(true))
        } else {
            self.explained()
                .trailing(Trailing::Element(button.into_element()))
        }
    }

    /// Show the text whole. Rows of a list cut it so they stay even;
    /// one that explains a setting does not.
    #[must_use]
    pub const fn explained(mut self) -> Self {
        self.explained = true;
        self
    }

    #[must_use]
    pub fn meta(self, meta: impl Into<Cow<'static, str>>) -> Self {
        self.trailing(Trailing::Text(meta.into()))
    }

    #[must_use]
    pub fn chevron(self) -> Self {
        self.trailing(Trailing::Chevron)
    }

    #[must_use]
    pub const fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Red title and icon (destructive menu entries).
    #[must_use]
    pub const fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }

    /// 40 px instead of 48 px.
    #[must_use]
    pub const fn dense(mut self, dense: bool) -> Self {
        self.dense = dense;
        self
    }

    /// Extra left padding (outline trees).
    #[must_use]
    pub const fn indent(mut self, indent: f32) -> Self {
        self.indent = indent;
        self
    }

    #[must_use]
    pub fn on_press(mut self, handler: impl Into<EventHandler<Event<PressEventData>>>) -> Self {
        self.on_press = Some(handler.into());
        self
    }

    /// Right click / long press.
    #[must_use]
    pub fn on_secondary(mut self, handler: impl Into<EventHandler<Event<PressEventData>>>) -> Self {
        self.on_secondary = Some(handler.into());
        self
    }
}

impl Leading {
    #[cfg_attr(feature = "sismo", sismo::function("kit::leading"))]
    fn render(self, danger: bool) -> Element {
        let p = palette();
        match self {
            Self::Icon(icon) => Icon::new(icon)
                .size(18.0)
                .color(if danger { p.danger } else { p.t2 })
                .into_element(),
            Self::Kind { icon, color } => KindBadge::new(icon, color).into_element(),
            Self::Check(on) => Checkbox::new(on).into_element(),
            Self::Element(element) => element,
        }
    }
}

impl Trailing {
    #[cfg_attr(feature = "sismo", sismo::function("kit::trailing"))]
    fn render(self) -> Element {
        let p = palette();
        match self {
            Self::Text(t) => label()
                .text(t)
                .font_size(text::LABEL)
                .color(p.t3)
                .max_lines(1)
                .into_element(),
            Self::Chevron => Icon::new(freya::icons::lucide::chevron_right())
                .size(16.0)
                .color(p.t3)
                .into_element(),
            Self::Switch { on, on_toggle } => Switch::new(on).on_toggle(on_toggle).into_element(),
            Self::Element(element) => element,
        }
    }
}

impl ListRow {
    /// Title and subtitle, at least `min_height` tall.
    fn text(&self, title_color: Color, min_height: f32) -> Rect {
        let explained = self.explained
            || self.below.is_some()
            || matches!(self.trailing, Some(Trailing::Switch { .. }));
        let column = rect()
            .width(Size::fill())
            .spacing(2.0)
            .child(
                label()
                    .text(self.title.clone())
                    .font_size(text::BODY)
                    .font_weight(FontWeight::MEDIUM)
                    .color(title_color)
                    .max_lines(if explained { 2 } else { 1 })
                    .text_overflow(TextOverflow::Ellipsis),
            )
            .maybe_child(self.subtitle.clone().map(|sub| {
                label()
                    .text(sub)
                    .font_size(text::LABEL)
                    .color(palette().t3)
                    // A setting is explained whole; a list stays even.
                    .max_lines(if explained { 6 } else { 2 })
                    .text_overflow(TextOverflow::Ellipsis)
            }))
            .maybe_child(self.mark.clone().map(|(icon, about)| {
                rect()
                    .width(Size::fill())
                    .padding((2.0, 0.0, 0.0, 0.0))
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(6.0)
                    .child(Icon::new(icon).size(12.0).color(palette().t3))
                    .child(
                        label()
                            .text(about)
                            .font_size(text::CAPTION)
                            .color(palette().t3)
                            .max_lines(1),
                    )
            }));
        rect()
            .width(Size::flex(1.0))
            .horizontal()
            .cross_align(Alignment::Center)
            .child(strut(min_height))
            .child(column)
    }
}

/// An invisible column that holds a row open to `height`. Rows use it
/// instead of `min_height`: a flex row with a minimum height keeps its
/// children at the top and grows past its content.
pub(super) fn strut(height: f32) -> Rect {
    rect()
        .width(Size::px(0.0))
        .height(Size::px(height.max(0.0)))
}

impl Component for ListRow {
    #[cfg_attr(feature = "sismo", sismo::function("kit::list_row"))]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let mut hovering = use_state(|| false);
        let a11y_id = use_a11y();
        let focus = use_focus(a11y_id);
        // A row that ends in a switch toggles from anywhere on it.
        let on_press = self.on_press.clone().or_else(|| match &self.trailing {
            Some(Trailing::Switch { on, on_toggle }) => {
                let (on, on_toggle) = (*on, on_toggle.clone());
                Some(EventHandler::new(move |_| on_toggle.call(!on)))
            }
            _ => None,
        });
        let clickable = on_press.is_some() && self.enabled;
        let background = if self.selected {
            Some(p.s3)
        } else if hovering() && clickable {
            Some(p.s3.with_a(150))
        } else {
            None
        };
        let title_color = if self.danger { p.danger } else { p.t1 };
        let on_secondary = self.on_secondary.clone();
        let height = if self.below.is_some() {
            // What is below holds the row open.
            0.0
        } else if self.subtitle.is_some() {
            if self.dense { 48.0 } else { 56.0 }
        } else if self.dense {
            size::ROW_DENSE
        } else {
            size::ROW
        };

        rect()
            .a11y_id(a11y_id)
            .a11y_focusable(clickable)
            .a11y_role(if clickable {
                AccessibilityRole::Button
            } else {
                AccessibilityRole::ListItem
            })
            .a11y_alt(self.title.to_string())
            .width(Size::fill())
            .padding((6.0, 12.0, 6.0, 12.0 + self.indent))
            .corner_radius(radius::MD)
            .opacity(if self.enabled { 1.0 } else { 0.45 })
            .map(background, Rect::background)
            .maybe(focus() == Focus::Keyboard, |r| {
                r.border(
                    Border::new()
                        .fill(p.focus)
                        .width(p.focus_width)
                        .alignment(BorderAlignment::Inner),
                )
            })
            .maybe(clickable, |r| {
                r.on_pointer_enter(move |e: Event<PointerEventData>| {
                    hovering.set(super::press::is_mouse(&e));
                })
                .on_pointer_leave(move |_| hovering.set(false))
                .map(on_press, |r, handler| r.on_tap(move |e| handler.call(e)))
            })
            .map(on_secondary, |r, handler| {
                r.on_secondary_down(move |e| handler.call(e))
            })
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .content(Content::Flex)
                    .spacing(12.0)
                    .maybe_child(
                        self.leading
                            .clone()
                            .map(|leading| leading.render(self.danger)),
                    )
                    .child(self.text(title_color, height - 12.0))
                    .maybe_child(self.trailing.clone().map(Trailing::render)),
            )
            .maybe_child(self.below.clone().map(|below| {
                rect()
                    .width(Size::fill())
                    .padding((8.0, 0.0, 6.0, 0.0))
                    .child(below)
            }))
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}
