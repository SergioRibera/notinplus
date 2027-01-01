//! Where the values of a document are, and what they are called.

use std::ops::Range;

use super::{Calculation, NamedValue, ValueName, ValueRef};
use crate::document::table::{Column, Evaluated, Pinned, Table};
use crate::document::{
    Atom, Block, BlockId, BlockKind, Document, Inline, MarkKind, Number, TextTarget,
};

/// Where a value is in its document.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ValuePlace {
    Text {
        target: TextTarget,
        range: Range<usize>,
    },
    Result {
        target: TextTarget,
        atom: usize,
    },
    Table {
        block: BlockId,
        column: Column,
        what: Pinned,
    },
}

impl ValuePlace {
    #[must_use]
    pub const fn block(&self) -> BlockId {
        match self {
            Self::Text { target, .. } | Self::Result { target, .. } => target.block,
            Self::Table { block, .. } => *block,
        }
    }
}

/// A value formulas can use.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    /// `None` for what nothing points at yet.
    pub id: Option<String>,
    pub name: ValueName,
    pub number: Option<Number>,
    /// As shown where it lives.
    pub text: String,
    pub place: ValuePlace,
}

impl Listed {
    /// Whether `value` points at it.
    pub(super) fn is(&self, value: &ValueRef) -> bool {
        if value.id.is_some() {
            return self.id == value.id;
        }
        matches!(self.name, ValueName::Total { .. }) && same_name(&self.name, &value.name)
    }

    /// What a formula holds to use it.
    #[must_use]
    pub fn reference(&self) -> ValueRef {
        let mut value = ValueRef::new(self.id.clone(), self.name.clone());
        value.last = self.number;
        value
    }
}

fn same_name(a: &ValueName, b: &ValueName) -> bool {
    match (a, b) {
        (
            ValueName::Total {
                table: table_a,
                column: column_a,
                summary: summary_a,
            },
            ValueName::Total {
                table: table_b,
                column: column_b,
                summary: summary_b,
            },
        ) => {
            summary_a == summary_b
                && table_a.to_lowercase() == table_b.to_lowercase()
                && column_a.to_lowercase() == column_b.to_lowercase()
        }
        _ => a == b,
    }
}

/// A table with the values it offers.
#[derive(Clone, Debug, PartialEq)]
pub struct TableValues {
    pub block: BlockId,
    pub name: String,
    /// The totals it shows.
    pub totals: Vec<Listed>,
}

impl Document {
    /// What the table `block` is called: its own name, else the heading it
    /// is under, else its first header.
    #[must_use]
    pub fn table_name(&self, block: BlockId) -> String {
        let mut heading = None;
        for other in self.blocks() {
            match &other.kind {
                BlockKind::Heading { content, .. } => {
                    heading = Some(content.plain_text().trim().to_owned())
                        .filter(|text| !text.is_empty());
                }
                BlockKind::Table(table) if other.id == block => {
                    return table
                        .name()
                        .map(ToOwned::to_owned)
                        .or(heading)
                        .unwrap_or_else(|| table.first_header());
                }
                _ => {}
            }
        }
        String::new()
    }

    /// What `what` of `column` of the table `block` is called.
    #[must_use]
    pub fn value_name(&self, block: BlockId, column: Column, what: Pinned) -> Option<ValueName> {
        let table = self.table(block)?;
        let name = self.table_name(block);
        let column = table.shown_name(column);
        Some(match what {
            Pinned::Total(summary) => ValueName::Total {
                table: name,
                column,
                summary,
            },
            Pinned::Cell(row) => ValueName::Cell {
                table: name,
                column,
                row: table.row_name(row),
            },
        })
    }

    /// The table `block`, if it is one.
    #[must_use]
    pub fn table(&self, block: BlockId) -> Option<&Table> {
        match &self.block(block)?.kind {
            BlockKind::Table(table) => Some(table),
            _ => None,
        }
    }

    /// What `what` of `column` of the table `block` is now.
    #[must_use]
    pub fn listed(&self, block: BlockId, column: Column, what: Pinned) -> Option<Listed> {
        let table = self.table(block)?;
        self.listed_in(block, table, &table.evaluate(), column, what)
    }

    fn listed_in(
        &self,
        block: BlockId,
        table: &Table,
        evaluated: &Evaluated,
        column: Column,
        what: Pinned,
    ) -> Option<Listed> {
        let number = table.number_of(evaluated, column, what);
        let text = match what {
            Pinned::Total(summary) => table.total(evaluated, column, summary).text,
            Pinned::Cell(_) => number.map(|number| number.to_string()).unwrap_or_default(),
        };
        Some(Listed {
            id: table
                .pins()
                .iter()
                .find(|pin| pin.column == column && pin.what == what)
                .map(|pin| pin.id.clone()),
            name: self.value_name(block, column, what)?,
            number,
            text,
            place: ValuePlace::Table {
                block,
                column,
                what,
            },
        })
    }

    /// Every table with the totals it shows, in order.
    #[must_use]
    pub fn table_values(&self) -> Vec<TableValues> {
        self.tables()
            .map(|(block, table)| {
                let evaluated = table.evaluate();
                let totals = table
                    .shown_columns()
                    .filter_map(|column| {
                        let what = Pinned::Total(table.summary(column)?);
                        self.listed_in(block, table, &evaluated, column, what)
                    })
                    .collect();
                TableValues {
                    block,
                    name: self.table_name(block),
                    totals,
                }
            })
            .collect()
    }

    /// Pin a value of the table number `table`; whether it was not yet.
    pub fn pin_value(&mut self, table: usize, column: Column, what: Pinned, id: &str) -> bool {
        let Some((block, _)) = self.tables().nth(table) else {
            return false;
        };
        let Some(BlockKind::Table(table)) = self.block_mut(block).map(|block| &mut block.kind)
        else {
            return false;
        };
        let known = table
            .pins()
            .iter()
            .any(|pin| pin.column == column && pin.what == what);
        if known {
            return false;
        }
        table.pin(column, what, || id.to_owned());
        true
    }

    pub(crate) fn tables(&self) -> impl Iterator<Item = (BlockId, &Table)> {
        self.blocks().iter().filter_map(|block| match &block.kind {
            BlockKind::Table(table) => Some((block.id, table)),
            _ => None,
        })
    }

    /// The named numbers and results of the text, in order.
    #[must_use]
    pub fn text_values(&self) -> Vec<Listed> {
        let mut values: Vec<Listed> = Vec::new();
        self.each_inline(&mut |target, inline| {
            for (mark, named) in named_marks(inline) {
                let text = inline.slice(mark.clone()).plain_text();
                values.push(Listed {
                    id: Some(named.id.clone()),
                    name: ValueName::Text(named.name.clone()),
                    number: Number::read(&text),
                    text: text.trim().to_owned(),
                    place: ValuePlace::Text {
                        target,
                        range: mark,
                    },
                });
            }
            for (atom, result) in results(inline) {
                let Some(name) = &result.name else {
                    continue;
                };
                values.push(Listed {
                    id: Some(result.id.clone()),
                    name: ValueName::Text(name.clone()),
                    number: result
                        .expr()
                        .and_then(|expr| expr.evaluate(&crate::document::calc::NoTable)),
                    text: result.result.clone(),
                    place: ValuePlace::Result { target, atom },
                });
            }
        });
        values
    }

    /// Everything another document can use of this one: the totals its
    /// tables show, what is pinned in them, and the named values.
    #[must_use]
    pub fn values(&self) -> Vec<Listed> {
        let mut values: Vec<Listed> = self
            .table_values()
            .into_iter()
            .flat_map(|table| table.totals)
            .collect();
        for (block, table) in self.tables().filter(|(_, table)| !table.pins().is_empty()) {
            let evaluated = table.evaluate();
            for pin in table.pins() {
                if values
                    .iter()
                    .all(|value| value.id.as_ref() != Some(&pin.id))
                {
                    values.extend(
                        self.listed_in(block, table, &evaluated, pin.column, pin.what)
                            .map(|listed| Listed {
                                id: Some(pin.id.clone()),
                                ..listed
                            }),
                    );
                }
            }
        }
        values.extend(self.text_values());
        values
    }

    pub(super) fn each_inline<'a>(&'a self, see: &mut dyn FnMut(TextTarget, &'a Inline)) {
        for block in self.blocks() {
            block.each_inline(see);
        }
    }

    /// Where the value `value` points at is, in this document.
    #[must_use]
    pub fn find_value(&self, value: &ValueRef) -> Option<ValuePlace> {
        let Some(id) = &value.id else {
            return self.find_total(&value.name);
        };
        let pinned = self.tables().find_map(|(block, table)| {
            let pin = table.pins().iter().find(|pin| pin.id == *id)?;
            Some(ValuePlace::Table {
                block,
                column: pin.column,
                what: pin.what,
            })
        });
        pinned
            .or_else(|| self.find_text(id))
            // A version that knows no pins drops them when it saves.
            .or_else(|| self.find_total(&value.name))
    }

    /// The block that holds what formulas know as `id`.
    #[must_use]
    pub fn value_block(&self, id: &str) -> Option<BlockId> {
        self.tables()
            .find(|(_, table)| table.pins().iter().any(|pin| pin.id == id))
            .map(|(block, _)| block)
            .or_else(|| self.find_text(id).as_ref().map(ValuePlace::block))
    }

    fn find_text(&self, id: &str) -> Option<ValuePlace> {
        let mut found = None;
        self.each_inline(&mut |target, inline| {
            if found.is_some() {
                return;
            }
            let named = named_marks(inline)
                .find(|(_, named)| named.id == id)
                .map(|(range, _)| ValuePlace::Text { target, range });
            found = named.or_else(|| {
                results(inline)
                    .find(|(_, result)| result.id == id)
                    .map(|(atom, _)| ValuePlace::Result { target, atom })
            });
        });
        found
    }

    fn find_total(&self, name: &ValueName) -> Option<ValuePlace> {
        let ValueName::Total {
            table: wanted,
            column,
            summary,
        } = name
        else {
            return None;
        };
        let wanted = wanted.to_lowercase();
        self.tables()
            .filter(|(block, _)| self.table_name(*block).to_lowercase() == wanted)
            .find_map(|(block, table)| {
                Some(ValuePlace::Table {
                    block,
                    column: table.column_named(column)?,
                    what: Pinned::Total(*summary),
                })
            })
    }

    /// The result at atom `atom` of `target`.
    #[must_use]
    pub fn calculation(&self, target: TextTarget, atom: usize) -> Option<&Calculation> {
        match self.inline(target)?.atoms().get(atom)? {
            Atom::Result(result) => Some(result),
            _ => None,
        }
    }
}

impl Block {
    /// Every run of text of the block.
    fn each_inline<'a>(&'a self, see: &mut dyn FnMut(TextTarget, &'a Inline)) {
        if let BlockKind::Table(table) = &self.kind {
            for (row, cells) in table.rows().iter().enumerate() {
                for (column, cell) in cells.iter().enumerate() {
                    see(TextTarget::cell(self.id, row, column), cell);
                }
            }
        } else if let Some(content) = self.kind.content() {
            see(self.id.into(), content);
        }
    }
}

pub(super) fn named_marks(inline: &Inline) -> impl Iterator<Item = (Range<usize>, &NamedValue)> {
    inline.marks().iter().filter_map(|mark| match &mark.kind {
        MarkKind::Value(named) => Some((mark.range.clone(), named)),
        _ => None,
    })
}

pub(super) fn results(inline: &Inline) -> impl Iterator<Item = (usize, &Calculation)> {
    inline
        .atoms()
        .iter()
        .enumerate()
        .filter_map(|(index, atom)| match atom {
            Atom::Result(result) => Some((index, &**result)),
            _ => None,
        })
}

impl Table {
    fn first_header(&self) -> String {
        (0..self.columns().len())
            .map(|column| self.header(column))
            .find(|header| !header.is_empty())
            .unwrap_or_default()
    }

    /// What row `row` starts with.
    pub(crate) fn row_name(&self, row: usize) -> String {
        self.rows()
            .get(row)
            .into_iter()
            .flatten()
            .skip(usize::from(self.has_check_column()))
            .map(|cell| cell.plain_text().trim().to_owned())
            .find(|text| !text.is_empty())
            .unwrap_or_else(|| row.to_string())
    }
}
