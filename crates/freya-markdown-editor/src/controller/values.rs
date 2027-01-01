//! Formulas, named values and results: what is open about them and the
//! edits they make.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use freya::prelude::Area;

use super::{AtomSlot, EditorController, EditorState, Selection};
use crate::document::{
    Atom, BlockId, BlockKind, Calculation, Column, Document, Expr, FormulaPlace, Inline, Listed,
    MarkFamily, MarkKind, NamedValue, Number, Outside, Pinned, TextRole, TextTarget,
};
use crate::ledger::{Ledger, LedgerPin};

/// What the formula panel is open for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FormulaRequest {
    /// The computed column `index` of a table, a new one without it.
    Column {
        block: BlockId,
        index: Option<usize>,
    },
    /// A result of the text, a new one at the caret without it.
    Result(Option<AtomSlot>),
}

/// A formula panel: what for, and next to what it opens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct OpenFormula {
    pub(crate) request: FormulaRequest,
    pub(crate) beside: Area,
}

/// Choosing a value by pointing at it in the page.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Picking {
    /// The value touched, before it is accepted.
    pub(crate) touched: Option<Listed>,
    pub(crate) accepted: bool,
}

/// A number of the text being given a name.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Naming {
    pub(crate) target: TextTarget,
    pub(crate) range: Range<usize>,
    pub(crate) text: String,
    /// The name it has.
    pub(crate) current: Option<NamedValue>,
    pub(crate) beside: Area,
}

/// What a formula panel saves.
#[derive(Clone, Debug)]
pub(crate) struct NewFormula {
    pub(crate) name: String,
    pub(crate) formula: Expr,
    /// Values chosen for it that nothing pointed at before.
    pub(crate) pins: Vec<NewPin>,
}

/// A value of a table about to be pointed at.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum NewPin {
    Here {
        block: BlockId,
        column: Column,
        what: Pinned,
        id: String,
    },
    There(LedgerPin),
}

#[derive(Default)]
pub(super) struct Values {
    /// What other documents hold, once the host gave it. Swapping it
    /// never notifies: only the results it changes show.
    pub(super) outside: Rc<RefCell<Option<Outside>>>,
    /// Hosts may hand a fresh one every render, so swapping it never
    /// notifies.
    ledger: Rc<RefCell<Option<Rc<dyn Ledger>>>>,
    open: Option<OpenFormula>,
    picking: Option<Picking>,
    naming: Option<Naming>,
    /// Toolbars that show the formula panel in their place.
    bars: Rc<Cell<usize>>,
}

fn apply_pins(document: &mut Document, pins: &[NewPin]) {
    for pin in pins {
        if let NewPin::Here {
            block,
            column,
            what,
            id,
        } = pin
            && let Some(BlockKind::Table(table)) =
                document.block_mut(*block).map(|block| &mut block.kind)
        {
            table.pin(*column, *what, || id.clone());
        }
    }
}

impl EditorState {
    /// The number the selection is, or the named one around it.
    fn nameable(&self) -> Option<(TextTarget, Range<usize>, Option<NamedValue>)> {
        let selection = self.rich_selection()?;
        let inline = self.document.inline(selection.target)?;
        let range = selection.range();
        let named = inline.marks().iter().find_map(|mark| match &mark.kind {
            MarkKind::Value(named)
                if mark.range.start <= range.start && range.end <= mark.range.end =>
            {
                Some((mark.range.clone(), named.clone()))
            }
            _ => None,
        });
        if let Some((range, named)) = named {
            return Some((selection.target, range, Some(named)));
        }
        let text = inline.slice(range.clone());
        let plain = text.text();
        Number::read(plain)?;
        let units = |text: &str| text.chars().map(char::len_utf16).sum::<usize>();
        let start = range.start + units(plain) - units(plain.trim_start());
        Some((selection.target, start..start + units(plain.trim()), None))
    }
}

impl EditorController {
    pub(crate) fn set_ledger(&self, ledger: Option<Rc<dyn Ledger>>) {
        let slot = self.peek(|state| state.values.ledger.clone());
        *slot.borrow_mut() = ledger;
    }

    pub(crate) fn ledger(&self) -> Option<Rc<dyn Ledger>> {
        self.peek(|state| state.values.ledger.borrow().clone())
    }

    /// Look again at the other documents the formulas use. What changes
    /// is shown, and written with the next edit, not on its own.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_refresh_values"))]
    pub fn refresh_values(&self) {
        let Some(ledger) = self.ledger() else {
            return;
        };
        let keys = self.peek(|state| state.document.outside_keys());
        if keys.is_empty() {
            return;
        }
        let mut outside = Outside::default();
        for key in keys {
            if let Some(values) = ledger.values(&key) {
                outside.insert(key, values);
            }
        }
        let known = self.peek(|state| Rc::clone(&state.values.outside));
        if known.borrow().as_ref() == Some(&outside) {
            return;
        }
        let mut document = self.peek(|state| Document::clone(&state.document));
        let changed = document.settle(Some(&outside));
        *known.borrow_mut() = Some(outside);
        if !changed {
            return;
        }
        self.update(|state| {
            let text = state.written(crate::markdown::Dialect::Rich);
            state.document = Rc::new(document);
            state.revision += 1;
            state.source = Some((state.revision, text.into()));
        });
    }

    /// Where the table `block` is, written from layout.
    pub(crate) fn record_table_area(&self, block: BlockId, area: Area) {
        self.peek(|state| {
            state.layout.borrow_mut().tables.insert(block, area);
        });
    }

    pub(crate) fn table_area(&self, block: BlockId) -> Option<Area> {
        self.peek(|state| state.layout.borrow().tables.get(&block).copied())
    }

    /// The formula panel that is open.
    pub(crate) fn open_formula(&self) -> Option<OpenFormula> {
        self.read(|state| state.values.open)
    }

    /// Open the formula panel `beside` what it is for.
    pub(crate) fn edit_formula(&self, request: FormulaRequest, beside: Area) {
        if self.peek(|state| state.read_only) {
            return;
        }
        if self.peek(|state| state.reading) {
            self.set_reading(false);
        }
        self.update(|state| {
            if state.selection.is_none() {
                state.selection = state.left.take();
            }
            state.atom_menu = None;
            state.values.naming = None;
            state.values.picking = None;
            state.values.open = Some(OpenFormula { request, beside });
        });
    }

    /// Open the panel for a new result where the caret is.
    pub fn start_calculation(&self) {
        let caret = self.caret_area().unwrap_or_default();
        self.edit_formula(FormulaRequest::Result(None), caret);
    }

    /// Whether a result can go where the caret is.
    #[must_use]
    pub fn can_calculate(&self) -> bool {
        self.read(|state| {
            !state.read_only
                && state
                    .selection
                    .is_some_and(|at| state.document.role(at.target) == Some(TextRole::Rich))
        })
    }

    pub(crate) fn close_formula(&self) {
        if self.peek(|state| state.values.open.is_some()) {
            self.update(|state| {
                state.values.open = None;
                state.values.picking = None;
            });
        }
    }

    /// Close whatever is open about formulas, one step at a time; `false`
    /// when nothing was. For the back button of the host.
    #[must_use = "when nothing was open, going back is up to the page"]
    pub fn dismiss_values(&self) -> bool {
        if self.peek(|state| state.values.picking.is_some()) {
            self.pick_on_page(None);
        } else if self.peek(|state| state.values.open.is_some()) {
            self.close_formula();
        } else if self.peek(|state| state.values.naming.is_some()) {
            self.close_naming();
        } else if self.peek(|state| state.atom_menu.is_some()) {
            self.open_atom_menu(None);
        } else {
            return false;
        }
        true
    }

    pub(crate) fn picking(&self) -> Option<Picking> {
        self.read(|state| state.values.picking.clone())
    }

    pub(crate) fn pick_on_page(&self, picking: Option<Picking>) {
        if self.peek(|state| state.values.picking != picking) {
            self.update(|state| state.values.picking = picking);
        }
    }

    /// Count a toolbar that shows the formula panel itself.
    pub(crate) fn formula_bars(&self) -> Rc<Cell<usize>> {
        self.peek(|state| Rc::clone(&state.values.bars))
    }

    /// Where `request` is or would be.
    pub(crate) fn formula_place(&self, request: FormulaRequest) -> Option<FormulaPlace> {
        match request {
            FormulaRequest::Column { block, index } => {
                let index = index.or_else(|| {
                    self.peek(|state| Some(state.document.table(block)?.computed().len()))
                })?;
                Some(FormulaPlace::Column { block, index })
            }
            FormulaRequest::Result(slot) => slot.map(|slot| FormulaPlace::Result {
                target: slot.target,
                atom: slot.atom,
            }),
        }
    }

    /// The document with `new` in it, its values up to date, and the
    /// formula as it would be there.
    pub(crate) fn preview(&self, request: FormulaRequest, new: &NewFormula) -> (Document, Expr) {
        let mut document = self.peek(|state| Document::clone(&state.document));
        apply_pins(&mut document, &new.pins);
        let place = self.formula_place(request);
        let formula = document.try_formula(place, &new.formula, None);
        if let FormulaRequest::Column { block, index } = request
            && let Some(BlockKind::Table(table)) =
                document.block_mut(block).map(|block| &mut block.kind)
        {
            let source = formula.to_string();
            match index {
                Some(index) => {
                    table.set_computed(index, &new.name, &source);
                }
                None => table.add_computed(&new.name, &source),
            }
        }
        (document, formula)
    }

    /// Put `new` in the document and close its panel.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_save_formula"))]
    pub(crate) fn save_formula(&self, request: FormulaRequest, new: &NewFormula) {
        let ledger = self.ledger();
        for pin in &new.pins {
            if let (NewPin::There(pin), Some(ledger)) = (pin, &ledger) {
                ledger.pin(pin);
            }
        }
        let name = Some(new.name.trim().to_owned()).filter(|name| !name.is_empty());
        let source = new.formula.to_string();
        self.update(|state| {
            state.record(None);
            let document = state.document_mut();
            apply_pins(document, &new.pins);
            match request {
                FormulaRequest::Column { block, index } => {
                    if let Some(BlockKind::Table(table)) =
                        document.block_mut(block).map(|block| &mut block.kind)
                    {
                        let header = name.as_deref().unwrap_or_default();
                        match index {
                            Some(index) => {
                                table.set_computed(index, header, &source);
                            }
                            None => table.add_computed(header, &source),
                        }
                    }
                }
                FormulaRequest::Result(Some(slot)) => {
                    if let Some(Atom::Result(result)) = document
                        .inline_mut(slot.target)
                        .and_then(|inline| inline.atom_mut(slot.atom))
                    {
                        result.name = name;
                        result.change(&new.formula);
                    }
                }
                FormulaRequest::Result(None) => {
                    let mut result = Calculation::new(&new.formula);
                    result.name = name;
                    state.insert_result(result);
                }
            }
            state.changed();
            state.values.open = None;
            state.values.picking = None;
        });
        self.refresh_values();
    }

    /// Leave the result at `slot` as the text it shows.
    pub(crate) fn result_to_text(&self, slot: AtomSlot) {
        self.update(|state| {
            let Some(text) = state
                .document
                .calculation(slot.target, slot.atom)
                .map(|result| result.result.clone())
            else {
                return;
            };
            state.record(None);
            if let Some(inline) = state.document_mut().inline_mut(slot.target)
                && let Some(at) = inline.atom_position(slot.atom)
            {
                inline.replace(at..at + 1, &text);
            }
            state.atom_menu = None;
            state.changed();
        });
    }

    /// Whether the selection is a number that can have a name, or has one.
    #[must_use]
    pub fn can_name_value(&self) -> bool {
        self.read(|state| !state.read_only && state.nameable().is_some())
    }

    /// Ask for the name of the selected number.
    pub fn name_value(&self) {
        let beside = self.caret_area().unwrap_or_default();
        self.update(|state| {
            let Some((target, range, current)) = state.nameable() else {
                return;
            };
            let text = state
                .document
                .inline(target)
                .map(|inline| inline.slice(range.clone()).plain_text())
                .unwrap_or_default();
            state.values.open = None;
            state.values.naming = Some(Naming {
                target,
                range,
                text,
                current,
                beside,
            });
        });
    }

    pub(crate) fn naming(&self) -> Option<Naming> {
        self.read(|state| state.values.naming.clone())
    }

    pub(crate) fn close_naming(&self) {
        if self.peek(|state| state.values.naming.is_some()) {
            self.update(|state| state.values.naming = None);
        }
    }

    /// Give the number being named `name`; without one it loses it.
    pub(crate) fn set_value_name(&self, naming: &Naming, name: Option<&str>) {
        let named = name.map(|name| {
            naming.current.clone().map_or_else(
                || NamedValue::new(name),
                |current| NamedValue {
                    name: name.to_owned(),
                    ..current
                },
            )
        });
        self.update(|state| {
            state.values.naming = None;
            if state.document.inline(naming.target).is_none() {
                return;
            }
            state.record(None);
            if let Some(inline) = state.document_mut().inline_mut(naming.target) {
                match named {
                    Some(named) => inline.add_mark(naming.range.clone(), MarkKind::Value(named)),
                    None => inline.remove_family(naming.range.clone(), MarkFamily::Link),
                }
            }
            state.changed();
        });
    }

    /// Call the table `block` `name`, or after its heading when empty.
    pub(crate) fn set_table_name(&self, block: BlockId, name: &str) {
        self.edit_table_block(block, |table| {
            let before = table.name().map(ToOwned::to_owned);
            table.set_name(name);
            before.as_deref() != table.name()
        });
    }

    /// Show where `place` is through the host.
    pub(crate) fn show_value(&self, value: &crate::document::ValueRef) {
        if let Some(ledger) = self.ledger() {
            self.open_atom_menu(None);
            ledger.show(value);
        }
    }

    /// Note that formulas of other documents point at a value of table
    /// number `table` of this one.
    pub fn pin_value(&self, table: usize, column: Column, what: Pinned, id: &str) {
        self.update(|state| {
            let mut document = Document::clone(&state.document);
            if document.pin_value(table, column, what, id) {
                state.record(None);
                state.document = Rc::new(document);
                state.changed();
            }
        });
    }
}

impl EditorState {
    /// Put `result` where the caret is, or at the end of the text.
    fn insert_result(&mut self, result: Calculation) {
        let Some(target) = self.target_or_last() else {
            return;
        };
        let end = self.document.inline(target).map_or(0, Inline::len);
        let range = self
            .selection
            .filter(|selection| selection.target == target)
            .map_or(end..end, |selection| selection.range());
        let Some(inline) = self.document_mut().inline_mut(target) else {
            return;
        };
        inline.replace(range.clone(), "");
        inline.insert_atom(range.start, Atom::Result(Box::new(result)));
        self.request_caret(Selection::caret(target, range.start + 1));
    }
}
