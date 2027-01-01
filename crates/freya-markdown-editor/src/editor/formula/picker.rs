//! Choosing a value: the totals and named numbers of this document and of
//! the others, any column or cell of a table, and the functions.

use std::rc::Rc;

use freya::icons::lucide;
use freya::prelude::*;
use notin_i18n::tr;

use super::draft::Piece;
use super::parts::{Entry, Weight, button, group, header, is_narrow};
use super::{Editing, FormulaPanel, TARGET};
use crate::controller::{EditorController, NewPin, Picking};
use crate::document::{
    Aggregate, Column, Document, Function, Listed, Pinned, Source, TextTarget, ValuePlace,
    ValueRef, fresh_id,
};
use crate::labels::Label as Text;
use crate::ledger::{LedgerDocument, LedgerPin};
use crate::popup::input_colors;

/// Height of a list next to what it is for.
const LIST: f32 = 340.0;

/// `text` without capitals or accents, to look for it.
pub(super) fn plain(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|ch| match ch {
            'á' | 'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            ch => ch,
        })
        .collect()
}

/// A value to put in the formula.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Chosen {
    /// The other document it is in.
    pub(super) source: Option<Source>,
    /// Which table of that document it is in.
    table: Option<usize>,
    pub(super) listed: Listed,
}

impl Chosen {
    pub(super) const fn here(listed: Listed, table: Option<usize>) -> Self {
        Self {
            source: None,
            table,
            listed,
        }
    }

    /// What has to be noted down where it lives for formulas to find it.
    pub(super) fn pin(&self) -> Option<NewPin> {
        let ValuePlace::Table {
            block,
            column,
            what,
        } = self.listed.place
        else {
            return None;
        };
        let id = fresh_id();
        Some(match &self.source {
            None => NewPin::Here {
                block,
                column,
                what,
                id,
            },
            // Without knowing which table, its total is found by name.
            Some(source) => NewPin::There(LedgerPin {
                document: source.key.clone(),
                table: self.table?,
                column,
                what,
                id,
            }),
        })
    }

    /// With the table it is in looked up, when only its name is known.
    fn located(mut self, controller: EditorController) -> Self {
        if self.table.is_none()
            && let Some(source) = &self.source
            && let Some(document) = controller
                .ledger()
                .and_then(|ledger| ledger.document(&source.key))
        {
            let wanted = self.listed.reference();
            self.table = document
                .values()
                .iter()
                .find(|listed| listed.reference() == wanted)
                .and_then(|listed| match listed.place {
                    ValuePlace::Table { block, .. } => {
                        document.tables().position(|(at, _)| at == block)
                    }
                    ValuePlace::Text { .. } | ValuePlace::Result { .. } => None,
                });
        }
        self
    }

    fn reference(&self) -> ValueRef {
        self.listed.reference().from_source(self.source.clone())
    }

    pub(super) fn is_pinned_by(&self, pin: &NewPin) -> bool {
        let ValuePlace::Table {
            block,
            column,
            what,
        } = self.listed.place
        else {
            return false;
        };
        match (pin, &self.source) {
            (
                NewPin::Here {
                    block: at,
                    column: of,
                    what: this,
                    ..
                },
                None,
            ) => *at == block && *of == column && *this == what,
            (NewPin::There(pin), Some(source)) => {
                pin.document == source.key
                    && Some(pin.table) == self.table
                    && pin.column == column
                    && pin.what == what
            }
            _ => false,
        }
    }
}

/// The totals and named values of `document`.
pub(super) fn here(document: &Document) -> Vec<Chosen> {
    document
        .table_values()
        .into_iter()
        .enumerate()
        .flat_map(|(table, values)| {
            values
                .totals
                .into_iter()
                .map(move |listed| Chosen::here(listed, Some(table)))
        })
        .chain(
            document
                .text_values()
                .into_iter()
                .map(|listed| Chosen::here(listed, None)),
        )
        .filter(|chosen| chosen.listed.number.is_some())
        .collect()
}

/// A list over the formula.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum View {
    /// What this document offers, or the others.
    Values {
        others: bool,
    },
    Functions,
    /// The tables of another document.
    Tables(Source),
    /// The columns of a table.
    Table {
        source: Option<Source>,
        table: usize,
    },
    /// The totals and cells of a column.
    Column {
        source: Option<Source>,
        table: usize,
        column: Column,
    },
    /// Others would see a value of a document they cannot open.
    Exposes(Box<Chosen>),
}

/// The rows of a list, as they are added.
struct Rows<'a> {
    panel: &'a FormulaPanel,
    editing: Editing,
    wanted: String,
    height: f32,
    list: Vec<Element>,
}

impl Rows<'_> {
    fn matches(&self, texts: &[&str]) -> bool {
        self.wanted.is_empty() || {
            let text = plain(&texts.join(" "));
            self.wanted
                .split_whitespace()
                .all(|word| text.contains(word))
        }
    }

    fn group(&mut self, title: impl Into<String>, detail: Option<String>) {
        let colors = self.panel.theme.colors.on_popup();
        self.list
            .push(group(self.list.len(), title, detail, &colors));
    }

    fn entry(&mut self, entry: Entry, run: impl Fn() + 'static) {
        let colors = self.panel.theme.colors.on_popup();
        self.list
            .push(entry.row(self.list.len(), self.height, &colors, Some(Box::new(run))));
    }

    fn value(&mut self, text: String, chosen: Chosen) {
        let (editing, controller) = (self.editing, self.panel.controller);
        let entry = Entry {
            text,
            detail: None,
            value: Some(chosen.listed.text.clone()),
            opens: false,
        };
        self.entry(entry, move || {
            let chosen = chosen.clone().located(controller);
            let exposes = chosen.source.is_some()
                && controller
                    .ledger()
                    .is_some_and(|ledger| ledger.exposes(&chosen.reference()));
            if exposes {
                editing.push(View::Exposes(Box::new(chosen)));
            } else {
                editing.take(&chosen);
            }
        });
    }

    fn open(&mut self, text: String, view: View) {
        let editing = self.editing;
        let entry = Entry {
            text,
            detail: None,
            value: None,
            opens: true,
        };
        self.entry(entry, move || editing.push(view.clone()));
    }

    fn message(&mut self, text: &str) {
        let colors = self.panel.theme.colors.on_popup();
        self.list.push(
            rect()
                .key("message")
                .width(Size::fill())
                .padding((18., 14.))
                .child(
                    label()
                        .width(Size::fill())
                        .font_size(13.5)
                        .color(colors.popup_muted)
                        .text(text.to_owned()),
                )
                .into_element(),
        );
    }

    /// The tables of this document with their totals, and the text.
    fn here(&mut self, document: &Document) {
        let labels = &self.panel.theme.labels;
        let own = self.panel.columns(document);
        let own: Vec<_> = own
            .into_iter()
            .filter(|(name, _)| self.matches(&[name]))
            .collect();
        if !own.is_empty() {
            self.group(labels.get(Text::ThisTable), None);
            for (name, first) in own {
                let editing = self.editing;
                let entry = Entry {
                    text: name.clone(),
                    detail: None,
                    value: first,
                    opens: false,
                };
                self.entry(entry, move || {
                    let mut editing = editing;
                    let mut draft = editing.draft.write();
                    draft.drop_word();
                    draft.insert(Piece::Column(name.clone()));
                    drop(draft);
                    editing.views.write().clear();
                });
            }
        }
        for (table, values) in document.table_values().into_iter().enumerate() {
            let totals: Vec<(String, Listed)> = values
                .totals
                .into_iter()
                .filter(|listed| listed.number.is_some())
                .map(|listed| (self.summary_of(&listed), listed))
                .filter(|(text, _)| self.matches(&[&values.name, text]))
                .collect();
            if totals.is_empty() && !self.matches(&[&values.name]) {
                continue;
            }
            self.group(values.name, None);
            for (text, listed) in totals {
                self.value(text, Chosen::here(listed, Some(table)));
            }
            self.open(
                labels.get(Text::OtherColumnOrCell).to_owned(),
                View::Table {
                    source: None,
                    table,
                },
            );
        }
        let editing_result = self.panel.controller.formula_place(self.panel.open.request);
        let named: Vec<Listed> = document
            .text_values()
            .into_iter()
            .filter(|listed| listed.number.is_some() && !is_at(&listed.place, editing_result))
            .filter(|listed| self.matches(&[&labels.value_name(&listed.name)]))
            .collect();
        if !named.is_empty() {
            self.group(labels.get(Text::InTheText), None);
            for listed in named {
                self.value(labels.value_name(&listed.name), Chosen::here(listed, None));
            }
        }
    }

    /// What a total is called inside its own table.
    fn summary_of(&self, listed: &Listed) -> String {
        match &listed.name {
            crate::document::ValueName::Total {
                column, summary, ..
            } => tr!(
                "md-column-summary",
                "summary" => self.panel.theme.labels.summary(*summary),
                "column" => column.clone()
            ),
            name => self.panel.theme.labels.value_name(name),
        }
    }

    fn others(&mut self, documents: Vec<LedgerDocument>) {
        let labels = &self.panel.theme.labels;
        for document in documents {
            let title = document.source.title.clone();
            let values: Vec<(String, Listed)> = document
                .values
                .into_iter()
                .filter(|listed| listed.number.is_some())
                .map(|listed| (labels.value_name(&listed.name), listed))
                .filter(|(text, _)| self.matches(&[&title, text]))
                .collect();
            if values.is_empty() {
                continue;
            }
            let tables = values
                .iter()
                .any(|(_, listed)| listed.name.table().is_some());
            self.group(title, None);
            for (text, listed) in values {
                self.value(
                    text,
                    Chosen {
                        source: Some(document.source.clone()),
                        table: None,
                        listed,
                    },
                );
            }
            let can_pin = self
                .panel
                .controller
                .ledger()
                .is_some_and(|ledger| ledger.can_pin(&document.source.key));
            if tables && can_pin {
                self.open(
                    labels.get(Text::OtherColumnOrCell).to_owned(),
                    View::Tables(document.source),
                );
            }
        }
    }

    /// Every total a column can have and its cells.
    fn column(
        &mut self,
        document: &Document,
        source: Option<&Source>,
        (table, column): (usize, Column),
    ) {
        let labels = &self.panel.theme.labels;
        let Some((block, grid)) = document.tables().nth(table) else {
            return;
        };
        let chosen = |what: Pinned| {
            let listed = document.listed(block, column, what)?;
            listed.number?;
            Some(Chosen {
                source: source.cloned(),
                table: Some(table),
                listed,
            })
        };
        let shown = grid
            .summary(column)
            .filter(|summary| summary.scope != crate::document::Scope::All);
        let totals = [
            Aggregate::Sum,
            Aggregate::Average,
            Aggregate::Min,
            Aggregate::Max,
            Aggregate::CountFilled,
        ]
        .map(Into::into)
        .into_iter()
        .chain(shown);
        for summary in totals {
            if let Some(chosen) = chosen(Pinned::Total(summary)) {
                let name = labels.summary(summary);
                if self.matches(&[&name]) {
                    self.value(name, chosen);
                }
            }
        }
        let cells: Vec<(String, Chosen)> = (1..grid.rows().len())
            .filter_map(|row| Some((grid.row_name(row), chosen(Pinned::Cell(row))?)))
            .filter(|(name, _)| self.matches(&[name]))
            .collect();
        if !cells.is_empty() {
            self.group(labels.get(Text::CellsOfColumn), None);
            for (name, chosen) in cells {
                self.value(name, chosen);
            }
        }
    }
}

/// Whether `place` is the result the formula at `editing` gives.
fn is_at(place: &ValuePlace, editing: Option<crate::document::FormulaPlace>) -> bool {
    let same = |target: TextTarget, atom: usize| {
        editing == Some(crate::document::FormulaPlace::Result { target, atom })
    };
    matches!(place, ValuePlace::Result { target, atom } if same(*target, *atom))
}

impl FormulaPanel {
    fn document_of(&self, source: Option<&Source>) -> Option<Rc<Document>> {
        match source {
            None => Some(Rc::new(
                self.controller.peek(|state| state.document().clone()),
            )),
            Some(source) => self.controller.ledger()?.document(&source.key),
        }
    }

    /// A list over the formula, with its way back.
    #[expect(clippy::too_many_lines, reason = "declarative layout of the panel")]
    pub(super) fn view(&self, view: &View, editing: Editing) -> Element {
        let labels = &self.theme.labels;
        let colors = self.theme.colors.on_popup();
        let compact = self.docked.is_some() || is_narrow();
        let mut rows = Rows {
            panel: self,
            editing,
            wanted: plain(editing.search.read().trim()),
            height: if compact { TARGET } else { 36. },
            list: Vec::new(),
        };
        let mut searches = true;
        let mut tabs = None;
        let mut foot = None;
        let title = match view {
            View::Values { others } => {
                tabs = self.controller.ledger().map(|_| *others);
                if *others {
                    let documents = self
                        .controller
                        .ledger()
                        .map(|ledger| ledger.documents())
                        .unwrap_or_default();
                    let none = documents.is_empty();
                    rows.others(documents);
                    if none {
                        rows.message(labels.get(Text::NoOtherValues));
                    }
                } else if let Some(document) = self.document_of(None) {
                    rows.here(&document);
                    if rows.list.is_empty() && rows.wanted.is_empty() {
                        rows.message(labels.get(Text::NoValuesYet));
                    }
                    if document.tables().next().is_some() {
                        foot = Some(self.pick_button(editing));
                    }
                }
                labels.get(Text::InsertValue).to_owned()
            }
            View::Functions => {
                searches = false;
                for function in Function::ALL {
                    let entry = Entry {
                        text: labels.function(function).to_owned(),
                        detail: Some(labels.function_detail(function).to_owned()),
                        value: None,
                        opens: false,
                    };
                    rows.entry(entry, move || {
                        let mut editing = editing;
                        let mut draft = editing.draft.write();
                        draft.drop_word();
                        draft.insert(Piece::Function(function));
                        drop(draft);
                        editing.views.write().clear();
                    });
                }
                labels.get(Text::Functions).to_owned()
            }
            View::Tables(source) => {
                if let Some(document) = self.document_of(Some(source)) {
                    for (table, (block, _)) in document.tables().enumerate() {
                        let name = document.table_name(block);
                        if rows.matches(&[&name]) {
                            rows.open(
                                name,
                                View::Table {
                                    source: Some(source.clone()),
                                    table,
                                },
                            );
                        }
                    }
                }
                source.title.clone()
            }
            View::Table { source, table } => {
                let document = self.document_of(source.as_ref());
                let found = document
                    .as_ref()
                    .and_then(|document| document.tables().nth(*table));
                if let Some((_, grid)) = found {
                    for column in grid
                        .shown_columns()
                        .skip(usize::from(grid.has_check_column()))
                    {
                        let name = grid.shown_name(column);
                        let numbers =
                            (1..grid.rows().len()).any(|row| grid.number_in(column, row).is_some());
                        if numbers && rows.matches(&[&name]) {
                            rows.open(
                                name,
                                View::Column {
                                    source: source.clone(),
                                    table: *table,
                                    column,
                                },
                            );
                        }
                    }
                }
                found
                    .zip(document.as_ref())
                    .map(|((block, _), document)| document.table_name(block))
                    .unwrap_or_default()
            }
            View::Column {
                source,
                table,
                column,
            } => {
                let document = self.document_of(source.as_ref());
                if let Some(document) = &document {
                    rows.column(document, source.as_ref(), (*table, *column));
                }
                document
                    .and_then(|document| {
                        let (_, grid) = document.tables().nth(*table)?;
                        Some(grid.shown_name(*column))
                    })
                    .unwrap_or_default()
            }
            View::Exposes(chosen) => return self.exposes(chosen, editing),
        };
        if rows.list.is_empty() {
            rows.message(labels.get(Text::NothingFound));
        }
        let back = labels.get(Text::Back).to_owned();
        let head = header(
            title,
            (if compact { 52. } else { 48. }, &self.theme.colors),
            Some((back, Box::new(move || editing.pop()))),
            None,
        );
        let search = searches.then(|| {
            rect()
                .width(Size::fill())
                .padding((0., 12., 6., 12.))
                .child(
                    Input::new(editing.search)
                        .placeholder(labels.get(Text::SearchValues).to_owned())
                        .theme_colors(input_colors(&colors))
                        .auto_focus(!compact)
                        .width(Size::fill()),
                )
        });
        let tabs = tabs.map(|others| {
            rect()
                .width(Size::fill())
                .padding((0., 12., 2., 12.))
                .horizontal()
                .content(Content::flex())
                .spacing(4.)
                .children(
                    [(Text::ThisDocument, false), (Text::OtherDocuments, true)]
                        .into_iter()
                        .enumerate()
                        .map(|(key, (text, which))| {
                            let selected = others == which;
                            button(
                                labels.get(text),
                                if selected {
                                    Weight::Plain
                                } else {
                                    Weight::Quiet
                                },
                                (if compact { 40. } else { 30. }, true),
                                &colors,
                                move || {
                                    let mut editing = editing;
                                    if let Some(last) = editing.views.write().last_mut() {
                                        *last = View::Values { others: which };
                                    }
                                },
                            )
                            .key(key)
                            .width(Size::flex(1.))
                            .into_element()
                        }),
                )
        });
        let used = 52.
            + if search.is_some() { 48. } else { 0. }
            + if tabs.is_some() { 42. } else { 0. }
            + if foot.is_some() { 60. } else { 0. };
        // As tall as what it lists, up to where it scrolls.
        #[expect(clippy::cast_precision_loss, reason = "a handful of rows")]
        let all = rows.list.len() as f32 * (rows.height + 2.);
        let height = self
            .docked
            .map_or_else(|| all.clamp(90., LIST), |docked| (docked - used).max(160.));
        rect()
            .width(Size::fill())
            .child(head)
            .maybe_child(search)
            .maybe_child(tabs)
            .child(
                ScrollView::new()
                    .key(format!("{view:?}"))
                    .width(Size::fill())
                    .height(Size::px(height))
                    .children(rows.list),
            )
            .maybe_child(foot)
            .into_element()
    }

    /// Button that leaves the page free to choose the value there.
    fn pick_button(&self, editing: Editing) -> Element {
        let controller = self.controller;
        let colors = self.theme.colors.on_popup();
        let compact = self.docked.is_some() || is_narrow();
        rect()
            .width(Size::fill())
            .padding((8., 12., 10., 12.))
            .child(
                button(
                    self.theme.labels.get(Text::PickFromPage),
                    Weight::Plain,
                    (if compact { TARGET } else { 36. }, true),
                    &colors,
                    move || {
                        let mut editing = editing;
                        editing.views.write().clear();
                        controller.pick_on_page(Some(Picking::default()));
                    },
                )
                .width(Size::fill()),
            )
            .into_element()
    }

    /// Asks before a value of a document others cannot open goes in.
    fn exposes(&self, chosen: &Chosen, editing: Editing) -> Element {
        let labels = &self.theme.labels;
        let colors = self.theme.colors.on_popup();
        let compact = self.docked.is_some() || is_narrow();
        let height = if compact { TARGET } else { 34. };
        let source = chosen.source.clone();
        let note = source
            .as_ref()
            .map(|source| source.title.clone())
            .unwrap_or_default();
        let controller = self.controller;
        let chosen = chosen.clone();
        rect()
            .width(Size::fill())
            .padding(14.)
            .spacing(12.)
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(10.)
                    .child(super::parts::small_icon(
                        lucide::users(),
                        20.,
                        colors.warning,
                    ))
                    .child(
                        label()
                            .width(Size::flex(1.))
                            .font_size(14.)
                            .color(colors.popup_text)
                            .text(tr!("md-value-exposes", "note" => note)),
                    ),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(8.)
                    .child(rect().width(Size::flex(1.)))
                    .child(button(
                        labels.get(Text::Cancel),
                        Weight::Quiet,
                        (height, true),
                        &colors,
                        move || editing.pop(),
                    ))
                    .child(button(
                        labels.get(Text::ExposeAnyway),
                        Weight::Main,
                        (height, true),
                        &colors,
                        move || {
                            let value = editing.take(&chosen);
                            if let Some(ledger) = controller.ledger() {
                                ledger.expose(&value);
                            }
                        },
                    )),
            )
            .into_element()
    }
}
