//! The name of a table, over it: what formulas call it.

use freya::icons::lucide;
use freya::prelude::*;
use notin_i18n::tr;

use super::Shared;
use crate::document::BlockId;
use crate::labels::Label as Text;
use crate::popup::input_colors;
use crate::tap::TapExt;

/// Side of the buttons that end the change.
const BUTTON: f32 = 32.0;

#[derive(Clone, PartialEq)]
pub(super) struct TableName {
    pub(super) shared: Shared,
    pub(super) block: BlockId,
    /// Its own name; it goes by the heading over it without one.
    pub(super) name: Option<String>,
}

impl Component for TableName {
    #[expect(clippy::too_many_lines, reason = "declarative layout of the row")]
    fn render(&self) -> impl IntoElement {
        let mut editing = use_state(|| false);
        let mut text = use_state(String::new);
        let theme = &self.shared.theme;
        let colors = &theme.colors;
        let labels = &theme.labels;
        let controller = self.shared.controller;
        let block = self.block;
        let editable = !self.shared.read_only;
        let shown = controller.with_document(|document| document.table_name(block));
        let icon = |icon: Bytes, side: f32, color: Color| {
            SvgViewer::new(icon)
                .color(color)
                .width(Size::px(side))
                .height(Size::px(side))
        };
        if editable && editing() {
            let mut save = move || {
                controller.set_table_name(block, text.peek().trim());
                editing.set(false);
            };
            let button = |glyph: Bytes, name: Text, color: Color, run: Box<dyn Fn()>| {
                rect()
                    .width(Size::px(BUTTON))
                    .height(Size::px(BUTTON))
                    .center()
                    .cursor(CursorIcon::Pointer)
                    .a11y_role(AccessibilityRole::Button)
                    .a11y_alt(labels.get(name).to_owned())
                    .on_tap(move |event: Event<PressEventData>| {
                        event.stop_propagation();
                        run();
                    })
                    .child(icon(glyph, 16., color))
            };
            let uses = controller.with_document(|document| document.uses_of_table(block));
            return rect()
                .width(Size::fill())
                .margin((0., 0., 6., 0.))
                .spacing(4.)
                .child(
                    rect()
                        .horizontal()
                        .cross_align(Alignment::center())
                        .spacing(2.)
                        .child(
                            Input::new(text)
                                .placeholder(labels.get(Text::TableName).to_owned())
                                .theme_colors(input_colors(colors))
                                .auto_focus(true)
                                .width(Size::px(240.))
                                .on_submit(move |_| save()),
                        )
                        .child(button(
                            lucide::check(),
                            Text::Save,
                            colors.accent,
                            Box::new(move || {
                                let mut save = save;
                                save();
                            }),
                        ))
                        .child(button(
                            lucide::x(),
                            Text::Cancel,
                            colors.muted,
                            Box::new(move || {
                                let mut editing = editing;
                                editing.set(false);
                            }),
                        )),
                )
                .maybe_child((uses > 0).then(|| {
                    label()
                        .font_size(theme.px(12.))
                        .color(colors.muted)
                        .text(tr!("md-table-uses", "count" => uses))
                }))
                .on_press(|event: Event<PressEventData>| event.stop_propagation())
                .on_key_down(move |event: Event<KeyboardEventData>| {
                    event.stop_propagation();
                    if event.key == Key::Named(NamedKey::Escape) {
                        editing.set(false);
                    }
                })
                .into_element();
        }
        let initial = self.name.clone().unwrap_or_else(|| shown.clone());
        rect()
            .horizontal()
            .cross_align(Alignment::center())
            .spacing(theme.px(5.))
            .padding((theme.px(4.), 0., theme.px(5.), 0.))
            .maybe(editable, |name| {
                name.cursor(CursorIcon::Pointer)
                    .a11y_role(AccessibilityRole::Button)
                    .a11y_alt(labels.get(Text::TableName).to_owned())
                    .on_tap(move |event: Event<PressEventData>| {
                        event.stop_propagation();
                        text.set(initial.clone());
                        editing.set(true);
                    })
            })
            .child(icon(lucide::table_2(), theme.px(13.), colors.muted))
            .child(
                label()
                    .font_size(theme.px(12.5))
                    .max_lines(1)
                    .color(colors.muted)
                    .text(if shown.is_empty() {
                        labels.get(Text::TableName).to_owned()
                    } else {
                        shown
                    }),
            )
            .into_element()
    }
}
