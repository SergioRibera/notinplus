//! What a link offers when a finger touches it while writing.

use std::ops::Range;

use freya::prelude::*;

use crate::document::{Link, MarkFamily, MarkKind, TextTarget};
use crate::labels::Label;
use crate::popup::{Anchored, input_colors, popup_bounds, popup_frame};
use crate::tap::TapExt;

use super::Shared;

const WIDTH: f32 = 320.0;
const ROW: f32 = 44.0;

/// The address of a link with what to do with it: open it, change it or
/// leave only its text.
#[derive(Clone, PartialEq)]
pub(super) struct LinkBubble {
    pub(super) shared: Shared,
    pub(super) target: TextTarget,
    pub(super) range: Range<usize>,
    pub(super) url: String,
    /// The line it is about, in the paragraph.
    pub(super) line: Area,
    pub(super) on_close: EventHandler<()>,
}

impl Component for LinkBubble {
    #[cfg_attr(feature = "sismo", sismo::function("markdown::link_bubble"))]
    fn render(&self) -> impl IntoElement {
        let editing = use_state(|| false);
        let draft = use_state(|| self.url.clone());
        let colors = self.shared.theme.colors.on_popup();
        let labels = &self.shared.theme.labels;
        let controller = self.shared.controller;
        let (target, range) = (self.target, self.range.clone());
        let action = |label: Label, color: Color, run: Box<dyn Fn()>| {
            rect()
                .width(Size::flex(1.))
                .height(Size::px(ROW))
                .center()
                .cursor(CursorIcon::Pointer)
                .a11y_role(AccessibilityRole::Button)
                .on_tap(move |event: Event<PressEventData>| {
                    event.stop_propagation();
                    run();
                })
                .child(
                    self::label()
                        .color(color)
                        .font_size(14.)
                        .font_weight(FontWeight::SEMI_BOLD)
                        .text(labels.get(label).to_owned()),
                )
        };
        let apply = {
            let (range, close) = (range.clone(), self.on_close.clone());
            move || {
                let url = draft.peek().trim().to_owned();
                if !url.is_empty() {
                    controller.mark_range(target, range.clone(), MarkKind::Link(Link::new(url)));
                }
                close.call(());
                controller.focus(target, range.end);
            }
        };
        let content = if *editing.read() {
            let submit = apply.clone();
            rect()
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::center())
                .padding((6., 6., 6., 10.))
                .child(
                    rect().width(Size::flex(1.)).child(
                        Input::new(draft)
                            .placeholder("https://")
                            .theme_colors(input_colors(&colors))
                            .auto_focus(true)
                            .width(Size::fill())
                            .on_submit(move |_| submit()),
                    ),
                )
                .child(
                    rect()
                        .width(Size::px(84.))
                        .horizontal()
                        .content(Content::flex())
                        .child(action(Label::ApplyLink, colors.accent, Box::new(apply))),
                )
                .into_element()
        } else {
            let (open, url, opened) = (
                self.shared.on_link.clone(),
                self.url.clone(),
                self.on_close.clone(),
            );
            let removed = self.on_close.clone();
            rect()
                .width(Size::fill())
                .child(
                    self::label()
                        .width(Size::fill())
                        .margin((12., 16., 10., 16.))
                        .color(colors.muted)
                        .font_size(13.)
                        .max_lines(1)
                        .text_overflow(TextOverflow::Ellipsis)
                        .text(self.url.clone()),
                )
                .child(
                    rect()
                        .width(Size::fill())
                        .height(Size::px(1.))
                        .background(colors.border),
                )
                .child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::flex())
                        .child(action(
                            Label::OpenLink,
                            colors.accent,
                            Box::new(move || {
                                opened.call(());
                                open.call(&url);
                            }),
                        ))
                        .child(action(
                            Label::EditSource,
                            colors.text,
                            Box::new(move || {
                                let mut editing = editing;
                                editing.set(true);
                            }),
                        ))
                        .child(action(
                            Label::RemoveLink,
                            colors.text,
                            Box::new(move || {
                                controller.unmark_range(target, range.clone(), &[MarkFamily::Link]);
                                removed.call(());
                            }),
                        )),
                )
                .into_element()
        };
        let room = popup_bounds().width() - 24.;
        let width = if room > 0. { WIDTH.min(room) } else { WIDTH };
        let close = self.on_close.clone();
        rect()
            .position(
                Position::new_absolute()
                    .left(self.line.min_x())
                    .top(self.line.min_y()),
            )
            .child(
                Anchored::new(
                    rect()
                        .width(Size::px(1.))
                        .height(Size::px(self.line.height()))
                        .interactive(false)
                        .into_element(),
                    Some(
                        popup_frame(&colors)
                            .padding(0.)
                            .width(Size::px(width))
                            .child(content)
                            .into_element(),
                    ),
                )
                .over()
                .on_dismiss(move || close.call(())),
            )
    }
}
