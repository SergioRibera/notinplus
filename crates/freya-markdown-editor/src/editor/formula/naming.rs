//! Giving a number of the text a name, for formulas to use it.

use std::rc::Rc;

use freya::prelude::*;
use notin_i18n::tr;

use super::TARGET;
use super::parts::{FloatingPanel, Weight, button, header, is_narrow, line};
use crate::controller::{EditorController, Naming};
use crate::labels::Label as Text;
use crate::popup::input_colors;
use crate::theme::EditorTheme;

#[derive(Clone, PartialEq)]
pub(super) struct NamingPanel {
    pub(super) controller: EditorController,
    pub(super) theme: Rc<EditorTheme>,
    pub(super) naming: Naming,
}

impl Component for NamingPanel {
    fn render(&self) -> impl IntoElement {
        let controller = self.controller;
        let labels = &self.theme.labels;
        let colors = self.theme.colors.on_popup();
        let naming = self.naming.clone();
        let current = naming
            .current
            .as_ref()
            .map(|named| named.name.clone())
            .unwrap_or_default();
        let name = use_state(move || current);
        let height = if is_narrow() { TARGET } else { 34. };
        let valid = !name.read().trim().is_empty();
        let save = {
            let naming = naming.clone();
            move || {
                let name = name.peek().trim().to_owned();
                if !name.is_empty() {
                    controller.set_value_name(&naming, Some(&name));
                }
            }
        };
        let submit = save.clone();
        let remove = naming.current.is_some().then(|| {
            let naming = naming.clone();
            button(
                labels.get(Text::RemoveName),
                Weight::Removes,
                (height, true),
                &colors,
                move || controller.set_value_name(&naming, None),
            )
        });
        let child = rect()
            .width(Size::fill())
            .child(header(
                labels.get(Text::NameValue),
                (46., &self.theme.colors),
                None,
                Some((
                    labels.get(Text::Close).to_owned(),
                    Box::new(move || controller.close_naming()),
                )),
            ))
            .child(
                rect()
                    .width(Size::fill())
                    .padding((0., 14., 14., 14.))
                    .spacing(10.)
                    .child(
                        Input::new(name)
                            .placeholder(labels.get(Text::ValueNameField).to_owned())
                            .theme_colors(input_colors(&colors))
                            .auto_focus(true)
                            .width(Size::fill())
                            .on_submit(move |_| submit()),
                    )
                    .child(line(
                        tr!("md-value-amount", "value" => naming.text),
                        13.,
                        colors.popup_muted,
                    ))
                    .child(
                        rect()
                            .width(Size::fill())
                            .horizontal()
                            .content(Content::flex())
                            .spacing(8.)
                            .maybe_child(remove.map(|remove| remove.margin((0., 0., 0., -12.))))
                            .child(rect().width(Size::flex(1.)))
                            .child(button(
                                labels.get(Text::Save),
                                Weight::Main,
                                (height, valid),
                                &colors,
                                save,
                            )),
                    ),
            )
            .into_element();
        FloatingPanel {
            beside: self.naming.beside,
            width: 300.,
            colors: self.theme.colors.clone(),
            modal: true,
            on_close: EventHandler::new(move |()| controller.close_naming()),
            child,
        }
    }
}
