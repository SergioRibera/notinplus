//! The panels of formulas: writing one, choosing the values it uses, what
//! a result is made of, and the names of numbers.

#![expect(
    clippy::large_types_passed_by_value,
    reason = "handles to state, copied into every closure"
)]

mod details;
mod draft;
mod field;
mod naming;
mod parts;
mod picker;

use std::rc::Rc;

use freya::icons::lucide;
use freya::prelude::*;
use notin_i18n::tr;

use self::draft::{Draft, Piece};
use self::field::{FieldKeys, FormulaField};
use self::parts::{FloatingPanel, Weight, button, header, is_narrow, line, small_icon};
use self::picker::{Chosen, View};
use crate::controller::{
    EditorController, FormulaRequest, NewFormula, NewPin, OpenFormula, Picking,
};
use crate::document::{Document, Expr, Function, NoTable, Number, ValueRef, ValueState, today};
use crate::labels::Label as Text;
use crate::popup::{PopupArea, input_colors, popup_bounds, popup_frame};
use crate::tap::{TapArea, TapExt};
use crate::theme::EditorTheme;

pub(crate) use self::details::ResultAtom;

/// Width of a panel next to what it is for.
const WIDTH: f32 = 380.0;
/// What a finger presses.
const TARGET: f32 = 44.0;
/// Least height of the panel in the place of the keyboard.
pub(crate) const DOCKED: f32 = 440.0;
/// Most things offered for a word being typed.
const OFFERED: usize = 4;

/// Everything of formulas that opens over the page.
#[derive(Clone, PartialEq)]
pub(crate) struct FormulaOverlays {
    pub(crate) controller: EditorController,
    pub(crate) theme: Rc<EditorTheme>,
}

impl Component for FormulaOverlays {
    fn render(&self) -> impl IntoElement {
        let controller = self.controller;
        // A toolbar that takes its place shows the panel itself.
        let docked = controller.formula_bars().get() > 0;
        let formula = controller
            .open_formula()
            .filter(|_| !docked)
            .map(|open| FormulaPanel {
                controller,
                theme: Rc::clone(&self.theme),
                open,
                docked: None,
            });
        let naming = controller.naming().map(|naming| naming::NamingPanel {
            controller,
            theme: Rc::clone(&self.theme),
            naming,
        });
        rect().maybe_child(formula).maybe_child(naming)
    }
}

/// Writing a formula: over the page, or in the place of the keyboard.
#[derive(Clone, PartialEq)]
pub(crate) struct FormulaPanel {
    pub(crate) controller: EditorController,
    pub(crate) theme: Rc<EditorTheme>,
    pub(crate) open: OpenFormula,
    /// Height to fill in the place of the keyboard.
    pub(crate) docked: Option<f32>,
}

/// What a formula panel remembers while it is open.
#[derive(Clone, Copy, PartialEq)]
struct Editing {
    draft: State<Draft>,
    name: State<String>,
    pins: State<Vec<NewPin>>,
    /// What is open over the formula, the last one on top.
    views: State<Vec<View>>,
    search: State<String>,
    /// Whether the name is being written, where it is not always a field.
    renaming: State<bool>,
}

impl Editing {
    /// Open `view` over what is open.
    fn push(mut self, view: View) {
        self.search.set(String::new());
        self.views.write().push(view);
    }

    fn pop(mut self) {
        self.search.set(String::new());
        self.views.write().pop();
    }

    /// Put `chosen` in the formula: in the place of what is broken in it,
    /// else where the caret is.
    fn take(mut self, chosen: &Chosen) -> ValueRef {
        let listed = &chosen.listed;
        let pinned = listed.id.clone().or_else(|| {
            self.pins
                .peek()
                .iter()
                .find(|pin| chosen.is_pinned_by(pin))
                .map(|pin| match pin {
                    NewPin::Here { id, .. } => id.clone(),
                    NewPin::There(pin) => pin.id.clone(),
                })
        });
        let mut value = listed.reference().from_source(chosen.source.clone());
        value.day = today();
        if let Some(id) = pinned {
            value.id = Some(id);
        } else if let Some(pin) = chosen.pin() {
            value.id = Some(match &pin {
                NewPin::Here { id, .. } => id.clone(),
                NewPin::There(pin) => pin.id.clone(),
            });
            self.pins.write().push(pin);
        }
        let broken = self
            .draft
            .peek()
            .pieces()
            .iter()
            .find_map(|piece| match piece {
                Piece::Value(value)
                    if matches!(value.state, ValueState::Gone | ValueState::Circular) =>
                {
                    Some((**value).clone())
                }
                _ => None,
            });
        let mut draft = self.draft.write();
        let replaced = broken.is_some_and(|broken| draft.replace_broken(&value, &broken));
        if !replaced {
            draft.drop_word();
            draft.insert(Piece::Value(Box::new(value.clone())));
        }
        drop(draft);
        self.views.write().clear();
        value
    }
}

/// The formula as it stands, worked out.
struct Worked {
    /// What saving would write, when it can be saved.
    new: Option<NewFormula>,
    /// What to tell about it, and whether it stops it.
    note: Option<(String, bool)>,
    /// What the result is of, and the result.
    result: Option<(String, String)>,
    /// The values as they are found now.
    values: Vec<ValueRef>,
    document: Document,
}

impl FormulaPanel {
    const fn is_column(&self) -> bool {
        matches!(self.open.request, FormulaRequest::Column { .. })
    }

    fn start(&self) -> (Draft, String) {
        let document = self.controller.peek(|state| state.document().clone());
        match self.open.request {
            FormulaRequest::Column { block, index } => index
                .and_then(|index| {
                    let column = document.table(block)?.computed().get(index)?;
                    Some((Draft::read(&column.formula), column.header.clone()))
                })
                .unwrap_or_else(|| {
                    let name = self.theme.labels.get(Text::Calculation).to_owned();
                    (Draft::default(), name)
                }),
            FormulaRequest::Result(slot) => slot
                .and_then(|slot| document.calculation(slot.target, slot.atom))
                .map(|result| {
                    (
                        Draft::read(&result.formula),
                        result.name.clone().unwrap_or_default(),
                    )
                })
                .unwrap_or_default(),
        }
    }

    fn work(&self, editing: Editing) -> Worked {
        let labels = &self.theme.labels;
        let draft = editing.draft.read();
        let name = editing.name.read().trim().to_owned();
        let expr = draft.expr();
        let (Ok(formula), false) = (&expr, draft.is_empty()) else {
            return Worked {
                new: None,
                note: (!draft.is_empty())
                    .then(|| (labels.get(Text::FormulaUnfinished).to_owned(), false)),
                result: None,
                values: Vec::new(),
                document: self.controller.peek(|state| state.document().clone()),
            };
        };
        let new = NewFormula {
            name: name.clone(),
            formula: formula.clone(),
            pins: editing.pins.read().clone(),
        };
        let (document, fresh) = self.controller.preview(self.open.request, &new);
        let result = self.result(&document, &fresh);
        let gone = fresh
            .values()
            .into_iter()
            .find(|value| value.state == ValueState::Gone)
            .cloned();
        let circular = fresh.is_circular();
        let note = if circular {
            Some((labels.get(Text::FormulaCircular).to_owned(), true))
        } else if let Some(gone) = gone {
            let name = labels.value_name(&gone.name);
            Some((tr!("md-value-missing", "name" => name), true))
        } else if result.is_none() {
            Some((labels.get(Text::FormulaNoResult).to_owned(), false))
        } else {
            None
        };
        let named = !self.is_column() || !name.is_empty();
        let values = fresh.values().into_iter().cloned().collect();
        Worked {
            new: (named && !circular).then_some(NewFormula {
                formula: fresh,
                ..new
            }),
            note,
            result: result.filter(|_| !circular),
            values,
            document,
        }
    }

    /// The first result of a column with its row, or the one of the text.
    fn result(&self, document: &Document, formula: &Expr) -> Option<(String, String)> {
        match self.open.request {
            FormulaRequest::Column { block, index } => {
                let table = document.table(block)?;
                let index = index.unwrap_or_else(|| table.computed().len().saturating_sub(1));
                let evaluated = table.evaluate();
                (0..table.rows().len().saturating_sub(1)).find_map(|row| {
                    let text = evaluated.computed_text(index, row)?;
                    Some((table.row_name(row + 1), text))
                })
            }
            FormulaRequest::Result(_) => {
                let text = formula.evaluate(&NoTable).as_ref().map(Number::to_string)?;
                Some((self.theme.labels.get(Text::ResultCaption).to_owned(), text))
            }
        }
    }

    /// What `word` may be the start of.
    fn offers(&self, word: &str, document: &Document) -> Vec<(String, Offer)> {
        if word.is_empty() {
            return Vec::new();
        }
        let word = picker::plain(word);
        let labels = &self.theme.labels;
        let columns = self
            .columns(document)
            .into_iter()
            .map(|(name, _)| (name.clone(), Offer::Piece(Piece::Column(name))));
        let functions = Function::ALL.into_iter().map(|function| {
            (
                labels.function(function).to_owned(),
                Offer::Piece(Piece::Function(function)),
            )
        });
        let values = picker::here(document).into_iter().map(|chosen| {
            (
                labels.value_name(&chosen.listed.name),
                Offer::Value(Box::new(chosen)),
            )
        });
        columns
            .chain(functions)
            .chain(values)
            .filter(|(name, _)| {
                picker::plain(name)
                    .split_whitespace()
                    .any(|part| part.starts_with(&word))
            })
            .take(OFFERED)
            .collect()
    }

    /// The columns the formula can use by their name, with their first
    /// number.
    fn columns(&self, document: &Document) -> Vec<(String, Option<String>)> {
        let FormulaRequest::Column { block, index } = self.open.request else {
            return Vec::new();
        };
        let Some(table) = document.table(block) else {
            return Vec::new();
        };
        let data = table.columns().len();
        let until = data + index.unwrap_or_else(|| table.computed().len());
        table
            .shown_columns()
            .enumerate()
            .take(until)
            .skip(usize::from(table.has_check_column()))
            .map(|(_, column)| {
                let first = (1..table.rows().len())
                    .find_map(|row| table.number_in(column, row))
                    .map(|number| number.to_string());
                (table.shown_name(column), first)
            })
            .filter(|(name, first)| {
                first.is_some() && !name.is_empty() && !name.contains(['[', ']'])
            })
            .collect()
    }

    fn save(&self, new: Option<&NewFormula>) {
        if let Some(new) = new {
            self.controller.save_formula(self.open.request, new);
        }
    }

    const fn title(&self) -> Text {
        if self.is_column() {
            Text::FormulaComputedColumn
        } else {
            Text::FormulaResult
        }
    }

    /// The name, the formula and what to do with it.
    #[expect(clippy::too_many_lines, reason = "declarative layout of the panel")]
    fn writing(&self, editing: Editing, field: AccessibilityId, worked: &Worked) -> Element {
        let theme = &self.theme;
        let labels = &theme.labels;
        let colors = theme.colors.on_popup();
        let big = self.docked.is_some() || is_narrow();
        let height = if big { TARGET } else { 34. };
        let controller = self.controller;
        let new = Rc::new(worked.new.clone());
        let offers = self.offers(&editing.draft.read().word(), &worked.document);
        let take = move |offer: &Offer| match offer {
            Offer::Piece(piece) => {
                let mut draft = editing.draft;
                let mut draft = draft.write();
                draft.drop_word();
                draft.insert(piece.clone());
            }
            Offer::Value(chosen) => {
                editing.take(chosen);
            }
        };
        let on_enter = {
            let (panel, new) = (self.clone(), Rc::clone(&new));
            let first = offers.first().map(|(_, offer)| offer.clone());
            EventHandler::new(move |()| match &first {
                Some(offer) => take(offer),
                None => panel.save(new.as_ref().as_ref()),
            })
        };
        let caption = |text: &str| line(text, 12.5, colors.popup_muted);
        let result = worked.result.as_ref().map(|(of, result)| {
            line(format!("{of}: {result}"), 13.5, colors.popup_text)
                .font_weight(FontWeight::SEMI_BOLD)
                .text_align(TextAlign::End)
        });
        let name = (!big).then(|| {
            rect()
                .width(Size::fill())
                .spacing(4.)
                .child(caption(labels.get(Text::ValueNameField)))
                .child(
                    Input::new(editing.name)
                        .placeholder(
                            labels
                                .get(if self.is_column() {
                                    Text::ColumnName
                                } else {
                                    Text::ResultName
                                })
                                .to_owned(),
                        )
                        .theme_colors(input_colors(&colors))
                        .width(Size::fill())
                        .on_submit({
                            let (panel, new) = (self.clone(), Rc::clone(&new));
                            move |_| panel.save(new.as_ref().as_ref())
                        }),
                )
        });
        let formula = rect()
            .width(Size::fill())
            .spacing(4.)
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(8.)
                    .child(caption(labels.get(Text::Formula)).width(Size::flex(1.)))
                    .maybe_child(result),
            )
            .child(FormulaField {
                draft: editing.draft,
                theme: theme.as_ref().clone(),
                id: field,
                keys: FieldKeys { on_enter },
                big,
            })
            .maybe_child(worked.note.clone().map(|(note, stops)| {
                label()
                    .width(Size::fill())
                    .font_size(12.5)
                    .color(if stops {
                        colors.warning
                    } else {
                        colors.popup_muted
                    })
                    .text(note)
            }));
        let offered = (!offers.is_empty()).then(|| {
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(6.))
                .spacing(6.)
                .children(offers.into_iter().enumerate().map(|(key, (name, offer))| {
                    button(
                        &name,
                        Weight::Plain,
                        (if big { 36. } else { 28. }, true),
                        &colors,
                        move || take(&offer),
                    )
                    .key(key)
                    .into_element()
                }))
        });
        let insert = button(
            labels.get(Text::InsertValue),
            Weight::Plain,
            (height, true),
            &colors,
            move || editing.push(View::Values { others: false }),
        );
        let functions = button(
            labels.get(Text::Functions),
            Weight::Plain,
            (height, true),
            &colors,
            move || editing.push(View::Functions),
        );
        let can_save = worked.new.is_some();
        let remove = match self.open.request {
            FormulaRequest::Column {
                block,
                index: Some(index),
            } => Some(
                button(
                    labels.get(Text::RemoveComputedColumn),
                    Weight::Removes,
                    (height, true),
                    &colors,
                    move || {
                        controller.close_formula();
                        controller.table_remove_computed(block, index);
                    },
                )
                .margin((0., 0., 0., -12.)),
            ),
            _ => None,
        };
        let save = {
            let (panel, new) = (self.clone(), Rc::clone(&new));
            move || panel.save(new.as_ref().as_ref())
        };
        let body = rect().width(Size::fill()).spacing(10.);
        if big {
            return body
                .padding((0., 12., 12., 12.))
                .child(formula)
                .maybe_child(offered)
                .child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::flex())
                        .spacing(8.)
                        .child(insert.width(Size::flex(1.)))
                        .child(functions.width(Size::flex(1.))),
                )
                .child(self.keypad(editing.draft, can_save, &(Rc::new(save) as Rc<dyn Fn()>)))
                .maybe_child(remove)
                .into_element();
        }
        body.padding((0., 14., 14., 14.))
            .maybe_child(name)
            .child(formula)
            .maybe_child(offered)
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(8.)
                    .child(insert)
                    .child(functions)
                    .child(rect().width(Size::flex(1.)))
                    .child(button(
                        labels.get(Text::Save),
                        Weight::Main,
                        (height, can_save),
                        &colors,
                        save,
                    )),
            )
            .maybe_child(remove)
            .into_element()
    }

    /// Digits and operators, in the place of the keyboard.
    fn keypad(&self, draft: State<Draft>, can_save: bool, save: &Rc<dyn Fn()>) -> Element {
        let theme = &self.theme;
        let colors = theme.colors.on_popup();
        // What separates the values of a function takes the place of what
        // has no use inside one.
        let fifth = if draft.read().open_calls() > 0 {
            ';'
        } else {
            '%'
        };
        let comma = notin_i18n::Lang::current() == notin_i18n::Lang::Es;
        let decimal = if comma { ',' } else { '.' };
        let rows = [
            ['7', '8', '9', '÷', '⌫'],
            ['4', '5', '6', '×', '('],
            ['1', '2', '3', '−', ')'],
            ['0', decimal, fifth, '+', '✓'],
        ];
        rect()
            .width(Size::fill())
            .spacing(6.)
            .children(rows.into_iter().enumerate().map(|(row, keys)| {
                rect()
                    .key(row)
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(6.)
                    .children(keys.into_iter().enumerate().map(|(column, key)| {
                        let mut draft = draft;
                        let save = Rc::clone(save);
                        let (background, color, enabled) = match key {
                            '✓' => (colors.accent, colors.popup_background, can_save),
                            '0'..='9' | ',' | '.' => {
                                (parts::soft(&colors), colors.popup_text, true)
                            }
                            _ => (parts::soft(&colors), colors.accent, true),
                        };
                        let face = match key {
                            '⌫' => small_icon(lucide::delete(), 20., color).into_element(),
                            '✓' => line(theme.labels.get(Text::Save), 13.5, color)
                                .font_weight(FontWeight::SEMI_BOLD)
                                .into_element(),
                            key => line(key.to_string(), 18., color).into_element(),
                        };
                        rect()
                            .key(column)
                            .width(Size::flex(1.))
                            .height(Size::px(TARGET))
                            .corner_radius(8.)
                            .center()
                            .background(background)
                            .opacity(if enabled { 1. } else { 0.4 })
                            .a11y_role(AccessibilityRole::Button)
                            .maybe(enabled, |button| {
                                button.on_tap(move |event: Event<PressEventData>| {
                                    event.stop_propagation();
                                    match key {
                                        '⌫' => draft.write().backspace(),
                                        '✓' => save(),
                                        // A hundredth of what is before it.
                                        '%' => draft.write().type_text("÷100"),
                                        key => draft.write().type_char(key),
                                    }
                                })
                            })
                            .child(face)
                            .into_element()
                    }))
                    .into_element()
            }))
            .into_element()
    }

    /// The first line of the panel where the name is not a field: it, or
    /// what this is, and the pencil that changes it.
    fn compact_header(&self, mut editing: Editing) -> Element {
        let labels = &self.theme.labels;
        let colors = self.theme.colors.on_popup();
        let controller = self.controller;
        let name = editing.name.read().trim().to_owned();
        let title = if name.is_empty() {
            labels.get(self.title()).to_owned()
        } else {
            name
        };
        if *editing.renaming.read() {
            return rect()
                .width(Size::fill())
                .height(Size::px(52.))
                .padding((0., 4., 0., 12.))
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::center())
                .spacing(4.)
                .child(
                    Input::new(editing.name)
                        .placeholder(
                            labels
                                .get(if self.is_column() {
                                    Text::ColumnName
                                } else {
                                    Text::ResultName
                                })
                                .to_owned(),
                        )
                        .theme_colors(input_colors(&colors))
                        .auto_focus(true)
                        .width(Size::flex(1.))
                        .on_submit(move |_| editing.renaming.set(false)),
                )
                .child(parts::icon_button(
                    lucide::check(),
                    labels.get(Text::Done),
                    TARGET,
                    &colors,
                    move || {
                        let mut editing = editing;
                        editing.renaming.set(false);
                    },
                ))
                .into_element();
        }
        rect()
            .width(Size::fill())
            .height(Size::px(52.))
            .padding((0., 4., 0., 14.))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::center())
            .child(
                rect()
                    .width(Size::flex(1.))
                    .height(Size::fill())
                    .horizontal()
                    .content(Content::fit())
                    .cross_align(Alignment::center())
                    .spacing(8.)
                    .a11y_role(AccessibilityRole::Button)
                    .a11y_alt(labels.get(Text::EditName).to_owned())
                    .on_tap(move |event: Event<PressEventData>| {
                        event.stop_propagation();
                        editing.renaming.set(true);
                    })
                    .child(line(title, 15., colors.popup_text).font_weight(FontWeight::SEMI_BOLD))
                    .child(small_icon(lucide::pencil(), 15., colors.popup_muted)),
            )
            .child(parts::icon_button(
                lucide::x(),
                labels.get(Text::Close),
                TARGET,
                &colors,
                move || controller.close_formula(),
            ))
            .into_element()
    }

    /// What is asked while a value is chosen in the page: what to do, then
    /// what was touched and the button that takes it.
    fn picking(&self, picking: &Picking, editing: Editing) -> Element {
        let labels = &self.theme.labels;
        let colors = self.theme.colors.on_popup();
        let controller = self.controller;
        let touched = picking.touched.clone();
        let what = touched.as_ref().map_or_else(
            || {
                line(labels.get(Text::PickHint), 14., colors.popup_text)
                    .max_lines(2)
                    .width(Size::flex(1.))
                    .into_element()
            },
            |listed| {
                rect()
                    .width(Size::flex(1.))
                    .child(line(
                        labels.value_name(&listed.name),
                        12.5,
                        colors.popup_muted,
                    ))
                    .child(
                        line(listed.text.clone(), 17., colors.popup_text)
                            .font_weight(FontWeight::SEMI_BOLD),
                    )
                    .into_element()
            },
        );
        let height = if self.docked.is_some() || is_narrow() {
            TARGET
        } else {
            34.
        };
        rect()
            .width(Size::fill())
            .padding((10., 10., 10., 14.))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::center())
            .spacing(8.)
            .child(what)
            .child(button(
                labels.get(Text::Cancel),
                Weight::Quiet,
                (height, true),
                &colors,
                move || controller.pick_on_page(None),
            ))
            .maybe_child(touched.map(|listed| {
                button(
                    labels.get(Text::UseValue),
                    Weight::Main,
                    (height, true),
                    &colors,
                    move || {
                        controller.pick_on_page(None);
                        editing.take(&Chosen::here(listed.clone(), None));
                    },
                )
            }))
            .into_element()
    }
}

/// What is offered for a word being typed.
#[derive(Clone)]
enum Offer {
    Piece(Piece),
    Value(Box<Chosen>),
}

impl Component for FormulaPanel {
    fn render(&self) -> impl IntoElement {
        let controller = self.controller;
        let (draft, name) = use_hook(|| self.start());
        let editing = Editing {
            draft: use_state(move || draft),
            name: use_state(move || name),
            pins: use_state(Vec::new),
            views: use_state(Vec::new),
            search: use_state(String::new),
            renaming: use_state(|| false),
        };
        let field = use_a11y();
        use_hook(move || field.request_focus());
        // A click is enough where there is a mouse.
        let picking = controller.picking();
        if let Some(Picking {
            touched: Some(listed),
            accepted: true,
        }) = &picking
        {
            let listed = listed.clone();
            spawn(async move {
                if controller.picking().is_some_and(|picking| picking.accepted) {
                    controller.pick_on_page(None);
                    editing.take(&Chosen::here(listed, None));
                    field.request_focus();
                }
            });
        }
        let compact = self.docked.is_some() || is_narrow();
        let view = editing.views.read().last().cloned();
        let content = match (&picking, view) {
            (Some(picking), _) => self.picking(picking, editing),
            (None, Some(view)) => self.view(&view, editing),
            (None, None) => {
                let worked = self.work(editing);
                // What changed since it was written shows as it is now.
                let stale = draft_states(&editing.draft.peek(), &worked.values);
                if let Some(draft) = stale {
                    let mut editing = editing;
                    spawn(async move { editing.draft.set(draft) });
                }
                let head = if compact {
                    self.compact_header(editing)
                } else {
                    let labels = &self.theme.labels;
                    header(
                        labels.get(self.title()),
                        (48., &self.theme.colors),
                        None,
                        Some((
                            labels.get(Text::Close).to_owned(),
                            Box::new(move || controller.close_formula()),
                        )),
                    )
                };
                rect()
                    .width(Size::fill())
                    .child(head)
                    .child(self.writing(editing, field, &worked))
                    .into_element()
            }
        };
        let content = TapArea { child: content }.into_element();
        if let Some(height) = self.docked {
            provide_context(PopupArea(None));
            return rect()
                .width(Size::fill())
                .background(self.theme.colors.popup_background)
                .horizontal()
                // Holds the height, for the page to stay where it is.
                .maybe(picking.is_none() && !*editing.renaming.read(), |panel| {
                    panel.child(rect().width(Size::px(0.)).height(Size::px(height)))
                })
                .child(content)
                .into_element();
        }
        if picking.is_some() && !compact {
            return self.banner(content);
        }
        FloatingPanel {
            beside: self.open.beside,
            width: WIDTH,
            colors: self.theme.colors.clone(),
            modal: false,
            on_close: EventHandler::new(move |()| {
                if controller.picking().is_some() {
                    controller.pick_on_page(None);
                } else if editing.views.peek().is_empty() {
                    controller.close_formula();
                } else {
                    editing.pop();
                }
            }),
            child: content,
        }
        .into_element()
    }

    fn render_key(&self) -> DiffKey {
        DiffKey::from(&format!("{:?}", self.open.request))
    }
}

/// `draft` with its values as `found`, when that changes how they look.
fn draft_states(draft: &Draft, found: &[ValueRef]) -> Option<Draft> {
    let mut draft = draft.clone();
    draft.refresh(found).then_some(draft)
}

impl FormulaPanel {
    /// What to do, at the top of the page, while the rest of it is used.
    fn banner(&self, content: Element) -> Element {
        let bounds = popup_bounds();
        let width = 440f32.min(bounds.width() - 24.);
        let left = bounds.min_x() + (bounds.width() - width) / 2.;
        let controller = self.controller;
        rect()
            .layer(Layer::Overlay)
            .position(Position::new_global().left(left).top(bounds.min_y() + 12.))
            .on_global_key_down(move |event: Event<KeyboardEventData>| {
                if event.key == Key::Named(NamedKey::Escape) {
                    controller.pick_on_page(None);
                }
            })
            .child(
                popup_frame(&self.theme.colors)
                    .padding(0.)
                    .width(Size::px(width))
                    .child(content),
            )
            .into_element()
    }
}
