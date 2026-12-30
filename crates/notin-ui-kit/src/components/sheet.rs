//! Sheets and popovers: the two shapes every dialog takes.
//!
//! A [`Sheet`] is centred on tablets and desktop and slides from the
//! bottom on phones. A [`Popover`] hangs from the element that opened
//! it; on phones it becomes a bottom sheet with the same content.

use std::borrow::Cow;
use std::cell::Cell;
use std::rc::Rc;

use freya::prelude::*;
use notin_i18n::tr;

use super::dialog_header::{DialogHeader, HeaderAction, HeaderTitle};
use super::divider::Divider;
use super::icon::Icon;
use super::lazy::Lazy;
use super::list_row::strut;
use super::scroll_content::ScrollContent;
use super::sheet_drag::{SheetContent, SheetDrag, Stops};
use crate::modal::{Modal, ModalController};
use crate::theme::palette;
use crate::tokens::{radius, size, text};
use crate::viewport::{Held, Side, covered_bottom, held_at, rooms, safe_frame};
use crate::width::{WidthClass, width_class};

/// A dialog body: header, scrollable content and a footer that stays
/// pinned outside the scroll.
#[derive(Clone, PartialEq)]
pub struct Sheet {
    title: Option<HeaderTitle>,
    subtitle: Option<Cow<'static, str>>,
    kind: Option<(Bytes, Color)>,
    on_back: Option<EventHandler<()>>,
    actions: Vec<HeaderAction>,
    closable: bool,
    on_close: Option<EventHandler<()>>,
    width: f32,
    children: Vec<Element>,
    footer: Option<Element>,
    dismissable: bool,
    lazy: bool,
    whole: bool,
}

impl std::fmt::Debug for Sheet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sheet")
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

impl ChildrenExt for Sheet {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl Default for Sheet {
    fn default() -> Self {
        Self {
            title: None,
            subtitle: None,
            kind: None,
            on_back: None,
            actions: Vec::new(),
            closable: true,
            on_close: None,
            width: size::SHEET_WIDTH,
            children: Vec::new(),
            footer: None,
            dismissable: true,
            lazy: false,
            whole: false,
        }
    }
}

impl Sheet {
    #[must_use]
    pub fn titled(title: impl Into<Cow<'static, str>>) -> Self {
        Self::default().title(title.into())
    }

    /// The header's title: text, a `State<String>` read on every render
    /// (sheets whose content changes what they are about), an
    /// [`super::InlineEdit::title`] or any element that follows live data.
    /// The body never repeats it in a row of its own.
    #[must_use]
    pub fn title(mut self, title: impl Into<HeaderTitle>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Icon in the header, before the ×, for something done to the sheet
    /// as a whole. Phones fold more than one behind `⋯`.
    #[must_use]
    pub fn action(mut self, action: HeaderAction) -> Self {
        self.actions.push(action);
        self
    }

    /// Run `handler` once the sheet closes, however it closes.
    #[must_use]
    pub fn on_close(mut self, handler: impl Into<EventHandler<()>>) -> Self {
        self.on_close = Some(handler.into());
        self
    }

    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<Cow<'static, str>>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Kind badge before the title (create and edit sheets).
    #[must_use]
    pub fn kind(mut self, icon: Bytes, color: Color) -> Self {
        self.kind = Some((icon, color));
        self
    }

    /// Show a back chevron (multi-step sheets).
    #[must_use]
    pub fn on_back(mut self, handler: impl Into<EventHandler<()>>) -> Self {
        self.on_back = Some(handler.into());
        self
    }

    /// Hide the × (flows that must end with a button).
    #[must_use]
    pub const fn without_close(mut self) -> Self {
        self.closable = false;
        self
    }

    /// Tapping outside or Escape does not close it.
    #[must_use]
    pub const fn sticky(mut self) -> Self {
        self.dismissable = false;
        self
    }

    /// Open with all of it in sight on phones, as far as it fits, instead of
    /// part of the way: for content a finger works on, like a canvas or a
    /// camera, which is of no use cut.
    #[must_use]
    pub const fn whole(mut self) -> Self {
        self.whole = true;
        self
    }

    #[must_use]
    pub const fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Build each child only as it scrolls into the body: for long
    /// content, most of which stays under the fold until the sheet is
    /// expanded or scrolled.
    #[must_use]
    pub const fn lazy(mut self) -> Self {
        self.lazy = true;
        self
    }

    #[must_use]
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_element());
        self
    }

    #[cfg_attr(feature = "sismo", sismo::function("kit::sheet_into_modal"))]
    fn into_modal(self) -> Modal {
        let compact = width_class().is_compact();
        let dismissable = self.dismissable;
        let width = self.width;
        let on_close = self.on_close.clone();
        let mut modal = Modal::new(SheetCard {
            sheet: self,
            compact,
        })
        .dismiss_on_backdrop(dismissable)
        .dismiss_on_escape(dismissable)
        .backdrop_alpha(128);
        if let Some(handler) = on_close {
            modal = modal.on_close(move || handler.call(()));
        }
        if compact {
            modal.bottom_sheet()
        } else {
            modal.center().width(width)
        }
    }

    /// Replace the top modal with this sheet.
    #[cfg_attr(feature = "sismo", sismo::function("kit::sheet_open"))]
    pub fn open(self) {
        ModalController::get().open(self.into_modal());
    }

    /// Open on top of the current modal.
    #[cfg_attr(feature = "sismo", sismo::function("kit::sheet_push"))]
    pub fn push(self) {
        ModalController::get().push(self.into_modal());
    }

    /// Close the top modal.
    #[cfg_attr(feature = "sismo", sismo::function("kit::sheet_close"))]
    pub fn close() {
        ModalController::get().close();
    }
}

#[derive(Clone, PartialEq)]
struct SheetCard {
    sheet: Sheet,
    compact: bool,
}

impl SheetCard {
    /// Back, kind, title, actions and close, when the sheet has any of
    /// them.
    #[cfg_attr(feature = "sismo", sismo::function("kit::sheet_header"))]
    fn header(&self) -> Option<DialogHeader> {
        let sheet = &self.sheet;
        let has_header = sheet.title.is_some()
            || sheet.closable
            || sheet.on_back.is_some()
            || !sheet.actions.is_empty();
        has_header.then(|| {
            let title = sheet
                .title
                .clone()
                .unwrap_or(HeaderTitle::Text(Cow::Borrowed("")));
            let mut header = DialogHeader::new(title)
                .maybe_back(sheet.on_back.clone())
                .actions(sheet.actions.clone());
            if let Some((icon, color)) = sheet.kind.clone() {
                header = header.kind(icon, color);
            }
            if !sheet.closable {
                header = header.without_close();
            }
            header
        })
    }
}

impl Component for SheetCard {
    #[cfg_attr(feature = "sismo", sismo::function("kit::sheet_card"))]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let sheet = &self.sheet;
        let mut card_height = use_state(|| 0.0_f32);
        let mut body_height = use_state(|| 0.0_f32);
        let mut content_height = use_state(|| 0.0_f32);
        let scroll = use_scroll_controller(ScrollConfig::default);
        let drag = SheetDrag::use_new(self.compact, sheet.dismissable, scroll);
        // The whole card fits in the visible window: a sheet leaves a strip
        // of backdrop above it, a dialog a margin all round. Only the body
        // scrolls, so it gets what the header, subtitle and footer leave.
        let room = safe_frame().height() - if self.compact { 24.0 } else { 32.0 };
        let around = match (*card_height.read(), *body_height.read()) {
            (card, body) if card > 0.0 => card - body,
            _ => 220.0,
        };
        let content = *content_height.read();
        let room = room.max(around + 120.0);
        let below = if self.compact { covered_bottom() } else { 0.0 };
        let (tall, sunk) = if self.compact && content > 0.0 {
            let stops = if sheet.whole {
                Stops::whole(around + content, room)
            } else {
                Stops::new(around + content, room)
            };
            drag.place(stops, room, below)
        } else {
            (room, 0.0)
        };
        let max_body = tall - around;
        let pad = if self.compact { 20.0 } else { 24.0 };
        let sides = if self.compact {
            // It goes on under the system bar.
            BorderWidth {
                bottom: 0.0,
                ..BorderWidth::from(1.0)
            }
        } else {
            BorderWidth::from(1.0)
        };
        let handle = drag.clone();
        let card = rect()
            .width(Size::fill())
            .background(p.s2)
            .border(
                Border::new()
                    .fill(p.line_strong)
                    .width(sides)
                    .alignment(BorderAlignment::Inner),
            )
            .corner_radius(if self.compact {
                CornerRadius::new(radius::SHEET, radius::SHEET, 0.0, 0.0)
            } else {
                CornerRadius::new_all(radius::SHEET)
            })
            .shadow(Shadow::new().y(16.0).blur(48.0).color(p.shadow))
            .padding((if self.compact { 0.0 } else { pad }, pad, pad, pad))
            .spacing(16.0)
            .a11y_role(AccessibilityRole::Dialog)
            .on_sized(move |e: Event<SizedEventData>| card_height.set_if_modified(e.area.height()))
            .maybe_child(self.compact.then(|| {
                rect()
                    .width(Size::fill())
                    .height(Size::px(20.0))
                    .padding((7.0, 0.0, 0.0, 0.0))
                    .center()
                    .map(handle.expanded(), |r, expanded| {
                        r.a11y_role(AccessibilityRole::Button)
                            .a11y_alt(if expanded {
                                tr!("kit-sheet-shrink")
                            } else {
                                tr!("kit-sheet-expand")
                            })
                            .on_press(move |_| handle.toggle())
                    })
                    .child(
                        rect()
                            .width(Size::px(36.0))
                            .height(Size::px(5.0))
                            .corner_radius(radius::FULL)
                            .background(p.line_strong),
                    )
            }))
            .maybe_child(self.header())
            .maybe_child(sheet.subtitle.clone().map(|sub| {
                label()
                    .text(sub)
                    .font_size(text::BODY)
                    .color(p.t2)
                    .line_height(text::LINE_BODY)
            }))
            .child(
                rect()
                    .width(Size::fill())
                    .on_sized(move |e: Event<SizedEventData>| {
                        body_height.set_if_modified(e.area.height());
                    })
                    .child(
                        ScrollView::new_controlled(scroll)
                            // On a phone the sheet scrolls it.
                            .drag_scrolling(!self.compact)
                            .width(Size::fill())
                            .height(scroll_height(content, max_body))
                            .max_height(Size::px(max_body))
                            .child(ScrollContent::new(SheetContent {
                                drag: drag.clone(),
                                body: rect()
                                    .width(Size::fill())
                                    .spacing(14.0)
                                    .on_sized(move |e: Event<SizedEventData>| {
                                        content_height.set_if_modified(e.area.height());
                                    })
                                    .children(sheet.children.iter().cloned().map(|child| {
                                        if sheet.lazy {
                                            Lazy::new(child).height_hint(size::ROW).into_element()
                                        } else {
                                            child
                                        }
                                    }))
                                    .into_element(),
                            })),
                    ),
            )
            .maybe_child(sheet.footer.clone().map(|footer| {
                rect()
                    .width(Size::fill())
                    .spacing(16.0)
                    .child(Divider::horizontal())
                    .child(footer)
            }));
        let sheet = drag
            .sheet(rect())
            .width(Size::fill())
            .child(card)
            .maybe_child((below > 0.0).then(|| {
                rect()
                    .width(Size::fill())
                    .height(Size::px(below))
                    .background(p.s2)
                    .border(
                        Border::new()
                            .fill(p.line_strong)
                            .width(BorderWidth { top: 0.0, ..sides })
                            .alignment(BorderAlignment::Inner),
                    )
            }));
        if !self.compact {
            return sheet;
        }
        // What moves it is as tall as the window and never changes size,
        // see the container of the modal. It takes no presses.
        rect()
            .width(Size::fill())
            .height(Size::px(safe_frame().max_y() + covered_bottom()))
            .main_align(Alignment::End)
            .offset_y(sunk)
            .child(sheet)
    }
}

/// Footer row of a sheet: optional destructive action on the left, a
/// hint, then the actions on the right (primary last).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct SheetFooter {
    leading: Option<Element>,
    hint: Option<Cow<'static, str>>,
    actions: Vec<Element>,
}

impl SheetFooter {
    #[must_use]
    pub fn new(actions: impl IntoIterator<Item = Element>) -> Self {
        Self {
            leading: None,
            hint: None,
            actions: actions.into_iter().collect(),
        }
    }

    /// Element at the far left (Papelera, Terminar sesión).
    #[must_use]
    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_element());
        self
    }

    /// Hint before the actions ("Enter crea · Esc cancela").
    #[must_use]
    pub fn hint(mut self, hint: impl Into<Cow<'static, str>>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

impl Component for SheetFooter {
    #[cfg_attr(feature = "sismo", sismo::function("kit::sheet_footer"))]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        rect()
            .width(Size::fill())
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::Flex)
            .spacing(8.0)
            .maybe_child(self.leading.clone())
            .child(
                rect()
                    .width(Size::flex(1.0))
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .child(strut(40.0))
                    .maybe_child(self.hint.clone().map(|hint| {
                        label()
                            .text(hint)
                            .width(Size::fill())
                            .font_size(text::LABEL)
                            .color(p.t3)
                            .max_lines(2)
                    })),
            )
            .children(self.actions.clone())
    }
}

/// Which side of the anchor a [`Popover`] prefers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PopoverSide {
    #[default]
    Below,
    Above,
}

/// Which edge of the anchor the popover lines up with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PopoverAlign {
    #[default]
    Start,
    Center,
    End,
}

/// A card hanging from the element that opened it.
#[derive(Clone, PartialEq)]
pub struct Popover {
    anchor: Area,
    body: Element,
    width: f32,
    side: PopoverSide,
    align: PopoverAlign,
    estimated_height: f32,
    sheet_title: Option<Cow<'static, str>>,
}

impl std::fmt::Debug for Popover {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Popover")
            .field("width", &self.width)
            .finish_non_exhaustive()
    }
}

impl Popover {
    /// `anchor` is the global area of the trigger.
    #[must_use]
    pub fn new(anchor: Area, body: impl IntoElement) -> Self {
        Self {
            anchor,
            body: body.into_element(),
            width: 280.0,
            side: PopoverSide::Below,
            align: PopoverAlign::Start,
            estimated_height: 320.0,
            sheet_title: None,
        }
    }

    #[must_use]
    pub const fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    #[must_use]
    pub const fn side(mut self, side: PopoverSide) -> Self {
        self.side = side;
        self
    }

    #[must_use]
    pub const fn align(mut self, align: PopoverAlign) -> Self {
        self.align = align;
        self
    }

    /// Height to lay the body out with until it is measured.
    #[must_use]
    pub const fn estimated_height(mut self, height: f32) -> Self {
        self.estimated_height = height;
        self
    }

    /// Title of the bottom sheet the popover becomes on phones.
    #[must_use]
    pub fn sheet_title(mut self, title: impl Into<Cow<'static, str>>) -> Self {
        self.sheet_title = Some(title.into());
        self
    }

    /// Open above whatever is showing; a popover never replaces the
    /// sheet it was opened from.
    #[cfg_attr(feature = "sismo", sismo::function("kit::popover_open"))]
    pub fn open(self) {
        if width_class() == WidthClass::Compact {
            let mut sheet = self
                .sheet_title
                .clone()
                .map_or_else(Sheet::default, Sheet::titled);
            if self.sheet_title.is_none() {
                sheet = sheet.without_close();
            }
            sheet.child(self.body).push();
            return;
        }
        ModalController::get().push(
            Modal::new(PopoverCard { popover: self })
                .manual()
                .backdrop_alpha(0),
        );
    }
}

#[derive(Clone, PartialEq)]
struct PopoverCard {
    popover: Popover,
}

impl Component for PopoverCard {
    #[cfg_attr(feature = "sismo", sismo::function("kit::popover_card"))]
    fn render(&self) -> impl IntoElement {
        /// Space kept between the card and the edges it may not cross.
        const MARGIN: f32 = 12.0;
        /// Room a growing card needs to scroll in place.
        const COMFORTABLE: f32 = 320.0;
        let p = palette();
        let pop = &self.popover;
        let mut content_height = use_state(|| 0.0_f32);
        let kept = use_hook(|| Rc::new(Cell::new(None::<Side>)));
        // The card stays where it can be seen: off the system bars and
        // the keyboard, inside the window.
        let frame = safe_frame();
        let width = pop
            .width
            .min(2.0f32.mul_add(-MARGIN, frame.width()).max(0.0));
        let tallest = 2.0f32.mul_add(-MARGIN, frame.height()).max(120.0);
        // The card is as tall as its content: working out the place from it
        // moves and resizes the card in the same frame.
        let content = *content_height.read();
        let measured = content > 0.0;
        let height = if measured {
            content
        } else {
            pop.estimated_height
        }
        .min(tallest);
        let anchor = pop.anchor;
        let side = Side::keep(
            kept.get(),
            anchor,
            height,
            pop.side == PopoverSide::Above,
            frame,
            MARGIN,
        );
        if measured {
            kept.set(Some(side));
        }
        // A card that fitted beside its trigger scrolls rather than cover
        // it when it grows, while there is room to read it.
        let (over, under) = rooms(anchor, frame, MARGIN);
        let room = if side.over { over } else { under };
        let max_height = if side.fits && room >= COMFORTABLE.min(tallest) {
            room
        } else {
            tallest
        };
        let lined_up = match pop.align {
            PopoverAlign::Start => anchor.min_x(),
            PopoverAlign::Center => anchor.center().x - width / 2.0,
            PopoverAlign::End => anchor.max_x() - width,
        };
        held_at(
            Held::horizontal(lined_up, width, frame, MARGIN),
            Held::vertical(anchor, height.min(max_height), side.over, frame, MARGIN),
            rect()
                .width(Size::px(width))
                .background(p.s2)
                .border(
                    Border::new()
                        .fill(p.line_strong)
                        .width(1.0)
                        .alignment(BorderAlignment::Inner),
                )
                .corner_radius(radius::LG)
                .shadow(Shadow::new().y(8.0).blur(24.0).color(p.shadow))
                .overflow(Overflow::Clip)
                .a11y_role(AccessibilityRole::Dialog)
                .child(
                    ScrollView::new()
                        .width(Size::fill())
                        .height(scroll_height(content, max_height))
                        .max_height(Size::px(max_height))
                        .child(ScrollContent::new(
                            rect()
                                .width(Size::fill())
                                .on_sized(move |e: Event<SizedEventData>| {
                                    content_height.set_if_modified(e.area.height());
                                })
                                .child(pop.body.clone()),
                        )),
                ),
        )
        // Its place depends on its height: not seen until that is known.
        .opacity(if measured { 1.0 } else { 0.0 })
    }
}

/// Section label + content block used inside sheets and settings.
#[derive(Clone, PartialEq, Debug)]
pub struct Section {
    title: Cow<'static, str>,
    icon: Option<Bytes>,
    trailing: Option<Element>,
    children: Vec<Element>,
}

impl ChildrenExt for Section {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl Section {
    #[must_use]
    pub fn new(title: impl Into<Cow<'static, str>>) -> Self {
        Self {
            title: title.into(),
            icon: None,
            trailing: None,
            children: Vec::new(),
        }
    }

    #[must_use]
    pub fn icon(mut self, icon: Bytes) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Element at the right of the label row.
    #[must_use]
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing = Some(element.into_element());
        self
    }
}

impl Component for Section {
    #[cfg_attr(feature = "sismo", sismo::function("kit::section"))]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        rect()
            .width(Size::fill())
            .spacing(10.0)
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .content(Content::Flex)
                    .spacing(6.0)
                    .maybe_child(
                        self.icon
                            .clone()
                            .map(|icon| Icon::new(icon).size(14.0).color(p.t3)),
                    )
                    .child(
                        label()
                            .text(self.title.to_uppercase())
                            .font_size(text::CAPTION)
                            .font_weight(FontWeight::BOLD)
                            .letter_spacing(text::LABEL_TRACKING)
                            .color(p.t3)
                            .width(Size::flex(1.0)),
                    )
                    .maybe_child(self.trailing.clone()),
            )
            .children(self.children.clone())
    }
}

/// Rounded card that groups rows (settings groups, conflict lists).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Group {
    children: Vec<Element>,
    divided: Option<f32>,
}

impl ChildrenExt for Group {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl Group {
    /// A line between every two rows.
    #[must_use]
    pub const fn divided(mut self) -> Self {
        self.divided = Some(12.0);
        self
    }

    /// Like [`Self::divided`], for rows that open with an icon: the lines
    /// start where their text does.
    #[must_use]
    pub const fn divided_after_icons(mut self) -> Self {
        self.divided = Some(42.0);
        self
    }

    /// The children, with the lines between them.
    fn rows(&self) -> Vec<Element> {
        let Some(inset) = self.divided else {
            return self.children.clone();
        };
        let line = || {
            rect()
                .width(Size::fill())
                .padding((3.0, 12.0, 3.0, inset))
                .child(
                    rect()
                        .width(Size::fill())
                        .height(Size::px(1.0))
                        .background(palette().line),
                )
                .into_element()
        };
        let mut rows = Vec::with_capacity(self.children.len() * 2);
        for child in &self.children {
            if !rows.is_empty() {
                rows.push(line());
            }
            rows.push(child.clone());
        }
        rows
    }
}

impl Component for Group {
    #[cfg_attr(feature = "sismo", sismo::function("kit::group"))]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        rect()
            .width(Size::fill())
            .corner_radius(radius::XL)
            .background(p.s1)
            .padding(4.0)
            .children(self.rows())
    }
}

/// Height of a scroll view that hugs `content` up to `max`. An auto height
/// lays the content out against a size it is still working out, and
/// while a finger scrolls the rows jump; a fixed one does not. Auto only
/// until the content is measured.
#[cfg_attr(feature = "sismo", sismo::function("kit::sheet_scroll_height"))]
fn scroll_height(content: f32, max: f32) -> Size {
    if content > 0.0 {
        Size::px(content.min(max))
    } else {
        Size::auto()
    }
}
