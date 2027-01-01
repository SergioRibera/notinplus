//! Bringing the values of formulas up to date.

use std::collections::HashMap;

use super::place::{named_marks, results};
use super::{Calculation, Found, Outside, ValuePlace, ValueRef, ValueState, today};
use crate::document::table::{Column, Pinned};
use crate::document::{Atom, BlockId, BlockKind, Document, Expr, Number, TextTarget};

/// A formula of the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FormulaPlace {
    Column { block: BlockId, index: usize },
    Result { target: TextTarget, atom: usize },
}

/// Follows values to where they live, each at most once.
struct Solver<'a> {
    document: &'a Document,
    outside: Option<&'a Outside>,
    today: &'a str,
    /// Formulas being worked out, each needed by the one before.
    open: Vec<FormulaPlace>,
    done: HashMap<FormulaPlace, Expr>,
}

impl Solver<'_> {
    /// `formula` of `place` with its values as they are now.
    fn fresh(&mut self, place: FormulaPlace, mut formula: Expr) -> Expr {
        if let Some(done) = self.done.get(&place) {
            return done.clone();
        }
        self.open.push(place);
        formula.change_values(&mut |value| self.refresh(value));
        self.open.pop();
        self.done.insert(place, formula.clone());
        formula
    }

    fn refresh(&mut self, value: &mut ValueRef) {
        let found = match &value.source {
            Some(source) => {
                let (title, found) = self.outside.map_or((None, Found::Unasked), |outside| {
                    outside.find(source, value)
                });
                if let (Some(title), Some(source)) = (title, &mut value.source) {
                    title.clone_into(&mut source.title);
                }
                found
            }
            None => self.find(value),
        };
        value.take(found, self.today);
    }

    fn find(&mut self, value: &ValueRef) -> Found {
        let Some(place) = self.document.find_value(value) else {
            return Found::Gone;
        };
        match place {
            ValuePlace::Text { target, range } => {
                let Some(inline) = self.document.inline(target) else {
                    return Found::Gone;
                };
                let Some((_, named)) = named_marks(inline).find(|(at, _)| *at == range) else {
                    return Found::Gone;
                };
                Found::Value {
                    number: Number::read(&inline.slice(range).plain_text()),
                    name: super::ValueName::Text(named.name.clone()),
                }
            }
            ValuePlace::Result { target, atom } => self.result(target, atom),
            ValuePlace::Table {
                block,
                column,
                what,
            } => self.table(block, column, what),
        }
    }

    fn result(&mut self, target: TextTarget, atom: usize) -> Found {
        let place = FormulaPlace::Result { target, atom };
        if self.open.contains(&place) {
            return Found::Circular;
        }
        let Some(result) = self.document.calculation(target, atom) else {
            return Found::Gone;
        };
        let name = super::ValueName::Text(result.name.clone().unwrap_or_default());
        let number = result
            .expr()
            .map(|expr| self.fresh(place, expr))
            .filter(|expr| !expr.is_circular())
            .and_then(|expr| expr.evaluate(&crate::document::calc::NoTable));
        Found::Value { number, name }
    }

    fn table(&mut self, block: BlockId, column: Column, what: Pinned) -> Found {
        let (Some(table), Some(name)) = (
            self.document.table(block),
            self.document.value_name(block, column, what),
        ) else {
            return Found::Gone;
        };
        if let Column::Computed(last) = column {
            // It may read the computed columns before it.
            let mut table = table.clone();
            for index in 0..=last {
                let place = FormulaPlace::Column { block, index };
                if self.open.contains(&place) {
                    if index == last {
                        return Found::Circular;
                    }
                    continue;
                }
                let Some(expr) = table.computed()[index].expr() else {
                    continue;
                };
                let needed = index == last || table.reads_computed(last, index);
                if needed && !expr.values().is_empty() {
                    let header = table.computed()[index].header.clone();
                    let fresh = self.fresh(place, expr).to_string();
                    table.set_computed(index, &header, &fresh);
                }
            }
            return Found::Value {
                number: table.number_of(&table.evaluate(), column, what),
                name,
            };
        }
        Found::Value {
            number: table.number_of(&table.evaluate(), column, what),
            name,
        }
    }
}

impl Expr {
    /// Whether it needs its own result.
    #[must_use]
    pub fn is_circular(&self) -> bool {
        self.values()
            .iter()
            .any(|value| value.state == ValueState::Circular)
    }
}

impl Document {
    /// Every formula that uses values from elsewhere.
    fn linked_formulas(&self) -> Vec<(FormulaPlace, Expr)> {
        let mut formulas = Vec::new();
        for (block, table) in self.tables() {
            for (index, column) in table.computed().iter().enumerate() {
                if column.formula.contains('{')
                    && let Some(expr) = column.expr()
                {
                    formulas.push((FormulaPlace::Column { block, index }, expr));
                }
            }
        }
        self.each_inline(&mut |target, inline| {
            for (atom, result) in results(inline) {
                if let Some(expr) = result.expr() {
                    formulas.push((FormulaPlace::Result { target, atom }, expr));
                }
            }
        });
        formulas.retain(|(_, expr)| !expr.values().is_empty());
        formulas
    }

    /// Whether some formula uses values from elsewhere.
    #[must_use]
    pub fn has_linked_formulas(&self) -> bool {
        !self.linked_formulas().is_empty()
    }

    /// Bring every formula up to date with what it points at, here and
    /// `outside`; without it, what comes from other documents stays as it
    /// was. Blocks whose formulas stay as they were are not touched.
    /// Returns whether any changed.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::doc_settle"))]
    pub fn settle(&mut self, outside: Option<&Outside>) -> bool {
        let formulas = self.linked_formulas();
        if formulas.is_empty() {
            return false;
        }
        let today = today();
        let mut solver = Solver {
            document: self,
            outside,
            today: &today,
            open: Vec::new(),
            done: HashMap::new(),
        };
        let changed: Vec<(FormulaPlace, Expr)> = formulas
            .into_iter()
            .filter_map(|(place, old)| {
                let new = solver.fresh(place, old.clone());
                (new != old).then_some((place, new))
            })
            .collect();
        for (place, formula) in &changed {
            self.set_formula(*place, formula);
        }
        !changed.is_empty()
    }

    /// Give the formula at `place` another source, keeping its name.
    pub fn set_formula(&mut self, place: FormulaPlace, formula: &Expr) {
        match place {
            FormulaPlace::Column { block, index } => {
                if let Some(BlockKind::Table(table)) =
                    self.block_mut(block).map(|block| &mut block.kind)
                    && let Some(column) = table.computed().get(index)
                {
                    let header = column.header.clone();
                    table.set_computed(index, &header, &formula.to_string());
                }
            }
            FormulaPlace::Result { target, atom } => {
                if let Some(Atom::Result(result)) = self
                    .inline_mut(target)
                    .and_then(|inline| inline.atom_mut(atom))
                {
                    result.formula = formula.to_string();
                    result.result = Calculation::text_of(formula);
                }
            }
        }
    }

    /// Keys of the other documents its formulas use.
    #[must_use]
    pub fn outside_keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = self
            .linked_formulas()
            .iter()
            .flat_map(|(_, expr)| expr.values())
            .filter_map(|value| Some(value.source.as_ref()?.key.clone()))
            .collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    }

    /// How many formulas of this document use something of table `block`.
    #[must_use]
    pub fn uses_of_table(&self, block: BlockId) -> usize {
        self.linked_formulas()
            .iter()
            .filter(|(_, expr)| {
                expr.values().into_iter().any(|value| {
                    value.source.is_none()
                        && self
                            .find_value(value)
                            .is_some_and(|place| place.block() == block)
                })
            })
            .count()
    }

    /// `formula` as it would be at `place`, with its values up to date, and
    /// circular when it would end up needing its own result. `place` may be
    /// one past the last computed column, for one still to be added.
    #[must_use]
    pub fn try_formula(
        &self,
        place: Option<FormulaPlace>,
        formula: &Expr,
        outside: Option<&Outside>,
    ) -> Expr {
        let today = today();
        let mut document = self.clone();
        if let Some(place) = place {
            document.set_formula(place, formula);
        }
        let mut solver = Solver {
            document: &document,
            outside,
            today: &today,
            open: Vec::new(),
            done: HashMap::new(),
        };
        let Some(place) = place else {
            let mut formula = formula.clone();
            formula.change_values(&mut |value| solver.refresh(value));
            return formula;
        };
        let mut fresh = solver.fresh(place, formula.clone());
        // Another formula on the way may be the one that closes the circle.
        let mut path = Vec::new();
        if document.leads_back(place, &fresh, &mut path) {
            fresh.change_values(&mut |value| {
                if value.source.is_none() {
                    value.state = ValueState::Circular;
                }
            });
        }
        fresh
    }

    /// Whether following the values of `formula` comes back to `start`.
    fn leads_back(
        &self,
        start: FormulaPlace,
        formula: &Expr,
        seen: &mut Vec<FormulaPlace>,
    ) -> bool {
        formula.values().into_iter().any(|value| {
            if value.source.is_some() {
                return false;
            }
            let next = match self.find_value(value) {
                Some(ValuePlace::Result { target, atom }) => {
                    vec![FormulaPlace::Result { target, atom }]
                }
                Some(ValuePlace::Table {
                    block,
                    column: Column::Computed(last),
                    ..
                }) => (0..=last)
                    .filter(|index| {
                        *index == last
                            || self
                                .table(block)
                                .is_some_and(|table| table.reads_computed(last, *index))
                    })
                    .map(|index| FormulaPlace::Column { block, index })
                    .collect(),
                _ => Vec::new(),
            };
            next.into_iter().any(|place| {
                if place == start {
                    return true;
                }
                if seen.contains(&place) {
                    return false;
                }
                seen.push(place);
                self.formula(place)
                    .is_some_and(|formula| self.leads_back(start, &formula, seen))
            })
        })
    }

    /// The formula at `place`.
    #[must_use]
    pub fn formula(&self, place: FormulaPlace) -> Option<Expr> {
        match place {
            FormulaPlace::Column { block, index } => {
                self.table(block)?.computed().get(index)?.expr()
            }
            FormulaPlace::Result { target, atom } => self.calculation(target, atom)?.expr(),
        }
    }
}
