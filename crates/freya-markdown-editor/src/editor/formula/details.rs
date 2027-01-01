//! A result in the text and what it is made of.

use freya::prelude::*;
use notin_i18n::tr;

use super::TARGET;
use super::draft::{Draft, Piece};
use super::parts::{Entry, FloatingPanel, Weight, button, header, is_narrow};
use crate::controller::{AtomSlot, FormulaRequest};
use crate::document::{Calculation, ValueRef, ValueState};
use crate::editor::Shared;
use crate::labels::{Label as Text, Labels};
use crate::tap::{TapArea, TapExt};

/// The result of a formula, in the middle of the text.
#[derive(Clone, PartialEq)]
pub(crate) struct ResultAtom {
    pub(crate) shared: Shared,
    pub(crate) slot: AtomSlot,
    pub(crate) result: Calculation,
    pub(crate) font_size: f32,
}

/// `day`, like `2026-03-28`, as people say it.
fn spoken(day: &str) -> String {
    let mut parts = day.split('-').skip(1).map(str::parse::<u8>);
    match (parts.next(), parts.next()) {
        (Some(Ok(month)), Some(Ok(day))) => tr!("md-month-day", "day" => day, "month" => month),
        _ => day.to_owned(),
    }
}

/// The formula as people read it.
fn readable(result: &Calculation, labels: &Labels) -> String {
    let draft = Draft::read(&result.formula);
    let mut text = String::new();
    for piece in draft.pieces() {
        match piece {
            Piece::Char(ch @ ('+' | '*' | '/' | '-' | '<' | '>' | '=')) => {
                let ch = match ch {
                    '*' => '×',
                    '/' => '÷',
                    '-' => '−',
                    ch => *ch,
                };
                text.push(' ');
                text.push(ch);
                text.push(' ');
            }
            Piece::Char(';') => text.push_str("; "),
            Piece::Char(ch) => text.push(*ch),
            Piece::Column(name) => text.push_str(name),
            Piece::Value(value) => text.push_str(&labels.value_name(&value.name)),
            Piece::Function(function) => text.push_str(labels.function(*function)),
        }
    }
    text
}

/// What to tell about where `value` comes from.
fn origin(value: &ValueRef, labels: &Labels) -> Option<String> {
    let note = value
        .source
        .as_ref()
        .map(|source| tr!("md-value-in-note", "note" => source.title.clone()));
    match value.state {
        ValueState::Current => note,
        ValueState::Away => Some(tr!("md-value-away", "date" => spoken(&value.day))),
        ValueState::Gone => Some(tr!("md-value-missing-last", "date" => spoken(&value.day))),
        ValueState::Circular => Some(labels.get(Text::FormulaCircular).to_owned()),
    }
}

impl ResultAtom {
    #[expect(clippy::too_many_lines, reason = "declarative layout of the panel")]
    fn details(&self, anchor: Area) -> Element {
        let labels = &self.shared.theme.labels;
        let colors = self.shared.theme.colors.on_popup();
        let controller = self.shared.controller;
        let slot = self.slot;
        // Reading is one step away from writing.
        let editable = !self.shared.read_only || self.shared.reading;
        let height = if is_narrow() { TARGET } else { 34. };
        let title = self
            .result
            .name
            .clone()
            .unwrap_or_else(|| labels.get(Text::ResultCaption).to_owned());
        let expr = self.result.expr();
        let values: Vec<ValueRef> = expr
            .as_ref()
            .map(|expr| expr.values().into_iter().cloned().collect())
            .unwrap_or_default();
        let broken = values
            .iter()
            .any(|value| matches!(value.state, ValueState::Gone | ValueState::Circular));
        let origins = values.into_iter().enumerate().map(|(key, value)| {
            let name = labels.value_name(&value.name);
            let gone = value.state == ValueState::Gone;
            let entry = Entry {
                text: if gone {
                    tr!("md-value-missing", "name" => name)
                } else {
                    name
                },
                detail: origin(&value, labels),
                value: value.last.map(|last| last.to_string()),
                opens: !gone,
            };
            let show: Option<Box<dyn Fn()>> =
                (!gone).then(|| Box::new(move || controller.show_value(&value)) as Box<dyn Fn()>);
            entry.row(key, height.max(40.), &colors, show)
        });
        let anchor_for_edit = anchor;
        let child = rect()
            .width(Size::fill())
            .child(header(
                title,
                (46., &self.shared.theme.colors),
                None,
                Some((
                    labels.get(Text::Close).to_owned(),
                    Box::new(move || controller.open_atom_menu(None)),
                )),
            ))
            .child(
                rect()
                    .width(Size::fill())
                    .padding((0., 14., 8., 14.))
                    .spacing(4.)
                    .child(
                        label()
                            .font_size(26.)
                            .font_weight(FontWeight::BOLD)
                            .color(if broken {
                                colors.warning
                            } else {
                                colors.popup_text
                            })
                            .text(self.result.result.clone()),
                    )
                    .child(
                        label()
                            .width(Size::fill())
                            .font_size(13.5)
                            .color(colors.popup_muted)
                            .text(readable(&self.result, labels)),
                    ),
            )
            .children(origins)
            .maybe_child(editable.then(|| {
                rect()
                    .width(Size::fill())
                    .padding((8., 14., 14., 14.))
                    .horizontal()
                    .content(Content::flex())
                    .spacing(8.)
                    .child(
                        button(
                            labels.get(if broken {
                                Text::PickAnother
                            } else {
                                Text::EditFormula
                            }),
                            Weight::Main,
                            (height, true),
                            &colors,
                            move || {
                                controller.edit_formula(
                                    FormulaRequest::Result(Some(slot)),
                                    anchor_for_edit,
                                );
                            },
                        )
                        .width(Size::flex(1.)),
                    )
                    .child(
                        button(
                            labels.get(Text::ConvertToText),
                            Weight::Plain,
                            (height, true),
                            &colors,
                            move || controller.result_to_text(slot),
                        )
                        .width(Size::flex(1.)),
                    )
            }))
            .into_element();
        FloatingPanel {
            beside: anchor,
            width: 340.,
            colors: self.shared.theme.colors.clone(),
            modal: true,
            on_close: EventHandler::new(move |()| controller.open_atom_menu(None)),
            child: TapArea { child }.into_element(),
        }
        .into_element()
    }
}

impl Component for ResultAtom {
    fn render(&self) -> impl IntoElement {
        let mut area = use_state(Area::default);
        let theme = &self.shared.theme;
        let colors = &theme.colors;
        let controller = self.shared.controller;
        let slot = self.slot;
        let open = controller.atom_menu() == Some(slot);
        let broken = self.result.expr().is_none_or(|expr| {
            expr.values()
                .iter()
                .any(|value| matches!(value.state, ValueState::Gone | ValueState::Circular))
        });
        let tint = if broken {
            colors.warning
        } else {
            colors.accent
        };
        rect()
            .child(
                rect()
                    .on_sized(move |event: Event<SizedEventData>| {
                        area.set_if_modified(event.area);
                    })
                    .padding((0., theme.px(5.)))
                    .corner_radius(theme.px(4.))
                    .background(tint.with_a(if open { 70 } else { 36 }))
                    .cursor(CursorIcon::Pointer)
                    .on_tap(move |event: Event<PressEventData>| {
                        event.stop_propagation();
                        controller.open_atom_menu(Some(slot));
                    })
                    .child(
                        label()
                            .font_size(self.font_size)
                            .font_weight(FontWeight::BOLD)
                            .max_lines(1)
                            .color(if broken { colors.warning } else { colors.text })
                            .text(self.result.result.clone()),
                    ),
            )
            .maybe_child(open.then(|| self.details(*area.peek())))
    }
}
