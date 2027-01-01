use std::cmp::Ordering;

use super::Inline;
use super::calc::{ColumnRef, Expr, Number, Operands};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColumnAlign {
    #[default]
    None,
    Left,
    Center,
    Right,
}

/// What a column's total shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Aggregate {
    CountAll,
    CountEmpty,
    CountFilled,
    Sum,
    Average,
    Median,
    Min,
    Max,
    Range,
    /// Rows ticked in the check column.
    Checked,
    Unchecked,
    PercentChecked,
}

impl Aggregate {
    pub const ALL: [Self; 12] = [
        Self::CountAll,
        Self::CountEmpty,
        Self::CountFilled,
        Self::Sum,
        Self::Average,
        Self::Median,
        Self::Min,
        Self::Max,
        Self::Range,
        Self::Checked,
        Self::Unchecked,
        Self::PercentChecked,
    ];

    /// Name in the `notein:table` spec.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::CountAll => "count",
            Self::CountEmpty => "empty",
            Self::CountFilled => "filled",
            Self::Sum => "sum",
            Self::Average => "average",
            Self::Median => "median",
            Self::Min => "min",
            Self::Max => "max",
            Self::Range => "range",
            Self::Checked => "checked",
            Self::Unchecked => "unchecked",
            Self::PercentChecked => "percent-checked",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|op| op.key() == key)
    }

    /// Whether the total needs numbers in the column.
    #[must_use]
    pub const fn numeric(self) -> bool {
        matches!(
            self,
            Self::Sum | Self::Average | Self::Median | Self::Min | Self::Max | Self::Range
        )
    }

    /// Whether the total counts ticks of the check column.
    #[must_use]
    pub const fn checks(self) -> bool {
        matches!(self, Self::Checked | Self::Unchecked | Self::PercentChecked)
    }
}

/// Which rows a total looks at, when the table has a check column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Scope {
    #[default]
    All,
    Checked,
    Unchecked,
}

impl Scope {
    pub const ALL: [Self; 3] = [Self::All, Self::Checked, Self::Unchecked];

    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Checked => "checked",
            Self::Unchecked => "unchecked",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|scope| scope.key() == key)
    }
}

/// The total shown under a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Summary {
    pub op: Aggregate,
    pub scope: Scope,
}

impl From<Aggregate> for Summary {
    fn from(op: Aggregate) -> Self {
        Self {
            op,
            scope: Scope::All,
        }
    }
}

/// A column whose cells come from a formula over the row.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ComputedColumn {
    pub header: String,
    /// Source of an [`Expr`].
    pub formula: String,
    pub summary: Option<Summary>,
}

impl ComputedColumn {
    #[must_use]
    pub fn expr(&self) -> Option<Expr> {
        Expr::parse(&self.formula).ok()
    }
}

/// A value of the table formulas elsewhere point at by its id, wherever
/// its column or its row goes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Pin {
    pub id: String,
    pub column: Column,
    pub what: Pinned,
}

/// What of a column a [`Pin`] is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pinned {
    Total(Summary),
    /// The cell in this row, the header being row `0`.
    Cell(usize),
}

/// A column of the table as shown: typed or computed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Column {
    Data(usize),
    Computed(usize),
}

/// A computed cell: the value and, when the formula could not be applied
/// to the row, nothing.
pub type ComputedCell = Option<Number>;

/// A total as shown under a column.
#[derive(Clone, Debug, PartialEq)]
pub struct Total {
    pub summary: Summary,
    /// The number, count or percentage as text.
    pub text: String,
    /// The same as a number, when there is one.
    pub number: Option<Number>,
    /// Cells with text the total could not read as a number, left out.
    pub skipped: usize,
}

/// Everything derived from the typed cells: computed columns and totals.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Evaluated {
    /// One entry per computed column, one value per body row.
    pub computed: Vec<Vec<ComputedCell>>,
    /// For each computed cell without a value, the data column whose text
    /// is not a number, when that is why.
    pub unread: Vec<Vec<Option<usize>>>,
    /// One entry per data column, then per computed column.
    pub totals: Vec<Option<Total>>,
}

impl Evaluated {
    #[must_use]
    pub fn has_totals(&self) -> bool {
        self.totals.iter().any(Option::is_some)
    }

    #[must_use]
    pub fn computed_text(&self, column: usize, body_row: usize) -> Option<String> {
        self.computed
            .get(column)?
            .get(body_row)?
            .map(|number| Number::format(number.value, number.decimals, number.comma))
    }
}

/// GFM table. Row `0` is the header. Every row holds exactly one cell per
/// column.
///
/// On top of the typed cells a table can have a check column (column `0`
/// holds `[x]` / `[ ]`), a total under any column and computed columns
/// shown after the typed ones. All of that is derived data, see
/// [`Table::evaluate`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Table {
    columns: Vec<ColumnAlign>,
    rows: Vec<Vec<Inline>>,
    check_column: bool,
    /// One per data column.
    summaries: Vec<Option<Summary>>,
    computed: Vec<ComputedColumn>,
    name: Option<String>,
    pins: Vec<Pin>,
    /// Lines of the spec this version does not know, written back as read.
    unknown: Vec<String>,
}

impl Default for Table {
    fn default() -> Self {
        Self::new(2, 2)
    }
}

const CHECKED: &str = "[x]";
const UNCHECKED: &str = "[ ]";

/// Whether `text` is a check mark cell, and whether it is ticked.
fn check_mark(text: &str) -> Option<bool> {
    match text.trim() {
        "" | "[ ]" | "[]" => Some(false),
        "[x]" | "[X]" => Some(true),
        _ => None,
    }
}

/// Where the item at `index` ends when the one at `from` goes to `to`.
pub(crate) const fn moved_index(index: usize, from: usize, to: usize) -> usize {
    if index == from {
        to
    } else if from < index && index <= to {
        index - 1
    } else if to <= index && index < from {
        index + 1
    } else {
        index
    }
}

/// What a cell is sorted by.
enum SortKey {
    Number(f64),
    Text(String),
    Empty,
}

impl SortKey {
    fn order(&self, other: &Self, descending: bool) -> Ordering {
        let order = match (self, other) {
            (Self::Empty, Self::Empty) => return Ordering::Equal,
            (Self::Empty, _) => return Ordering::Greater,
            (_, Self::Empty) => return Ordering::Less,
            (Self::Number(a), Self::Number(b)) => a.total_cmp(b),
            (Self::Number(_), Self::Text(_)) => Ordering::Less,
            (Self::Text(_), Self::Number(_)) => Ordering::Greater,
            (Self::Text(a), Self::Text(b)) => a.cmp(b),
        };
        if descending { order.reverse() } else { order }
    }
}

impl Table {
    /// Empty table with `columns` columns and `rows` rows (header included).
    #[must_use]
    pub fn new(columns: usize, rows: usize) -> Self {
        let columns = columns.max(1);
        Self {
            columns: vec![ColumnAlign::None; columns],
            rows: vec![vec![Inline::default(); columns]; rows.max(1)],
            check_column: false,
            summaries: vec![None; columns],
            computed: Vec::new(),
            name: None,
            pins: Vec::new(),
            unknown: Vec::new(),
        }
    }

    /// Build from parsed rows, padding short rows so the shape stays square.
    #[must_use]
    #[cfg_attr(feature = "sismo", sismo::function("markdown::table_from_rows"))]
    pub fn from_rows(columns: Vec<ColumnAlign>, mut rows: Vec<Vec<Inline>>) -> Self {
        let width = rows
            .iter()
            .map(Vec::len)
            .chain(std::iter::once(columns.len()))
            .max()
            .unwrap_or(1)
            .max(1);
        let mut columns = columns;
        columns.resize(width, ColumnAlign::None);
        if rows.is_empty() {
            rows.push(Vec::new());
        }
        for row in &mut rows {
            row.resize(width, Inline::default());
        }
        Self {
            columns,
            rows,
            check_column: false,
            summaries: vec![None; width],
            computed: Vec::new(),
            name: None,
            pins: Vec::new(),
            unknown: Vec::new(),
        }
    }

    #[must_use]
    pub fn columns(&self) -> &[ColumnAlign] {
        &self.columns
    }

    #[must_use]
    pub fn rows(&self) -> &[Vec<Inline>] {
        &self.rows
    }

    #[must_use]
    pub fn cell(&self, row: usize, column: usize) -> Option<&Inline> {
        self.rows.get(row)?.get(column)
    }

    pub fn cell_mut(&mut self, row: usize, column: usize) -> Option<&mut Inline> {
        self.rows.get_mut(row)?.get_mut(column)
    }

    pub fn set_align(&mut self, column: usize, align: ColumnAlign) {
        if let Some(slot) = self.columns.get_mut(column) {
            *slot = align;
        }
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::table_insert_row"))]
    pub fn insert_row(&mut self, at: usize) {
        let at = at.clamp(1, self.rows.len());
        let mut row = vec![Inline::default(); self.columns.len()];
        if self.check_column
            && let Some(first) = row.first_mut()
        {
            *first = Inline::from(UNCHECKED);
        }
        self.rows.insert(at, row);
        self.place_rows(|row| Some(if row >= at { row + 1 } else { row }));
    }

    /// Take the values pinned to a row along with it.
    fn place_rows(&mut self, place: impl Fn(usize) -> Option<usize>) {
        self.pins.retain_mut(|pin| {
            let Pinned::Cell(row) = &mut pin.what else {
                return true;
            };
            place(*row).map(|to| *row = to).is_some()
        });
    }

    /// Insert an empty column. The check column stays first.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::table_insert_column"))]
    pub fn insert_column(&mut self, at: usize) {
        let at = at.clamp(usize::from(self.check_column), self.columns.len());
        self.rearrange(
            |column| Some(if column >= at { column + 1 } else { column }),
            |table| {
                table.columns.insert(at, ColumnAlign::None);
                table.summaries.insert(at, None);
                for row in &mut table.rows {
                    row.insert(at, Inline::default());
                }
            },
        );
    }

    /// Remove a body row. The header row is kept.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::table_remove_row"))]
    pub fn remove_row(&mut self, row: usize) -> bool {
        if row == 0 || row >= self.rows.len() {
            return false;
        }
        self.rows.remove(row);
        self.place_rows(|other| match other.cmp(&row) {
            Ordering::Less => Some(other),
            Ordering::Equal => None,
            Ordering::Greater => Some(other - 1),
        });
        true
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::table_remove_column"))]
    pub fn remove_column(&mut self, column: usize) -> bool {
        if self.columns.len() <= 1 || column >= self.columns.len() {
            return false;
        }
        self.rearrange(
            |other| match other.cmp(&column) {
                Ordering::Less => Some(other),
                Ordering::Equal => None,
                Ordering::Greater => Some(other - 1),
            },
            |table| {
                table.columns.remove(column);
                table.summaries.remove(column);
                for row in &mut table.rows {
                    row.remove(column);
                }
                if column == 0 {
                    table.check_column = false;
                }
            },
        );
        true
    }

    /// Copy a body row right under itself.
    pub fn duplicate_row(&mut self, row: usize) -> bool {
        if row == 0 || row >= self.rows.len() {
            return false;
        }
        self.rows.insert(row + 1, self.rows[row].clone());
        self.place_rows(|other| Some(if other > row { other + 1 } else { other }));
        true
    }

    /// Copy a typed column right after itself.
    pub fn duplicate_column(&mut self, column: usize) -> bool {
        if column >= self.columns.len() || self.is_check_column(column) {
            return false;
        }
        self.rearrange(
            |other| Some(if other > column { other + 1 } else { other }),
            |table| {
                table.columns.insert(column + 1, table.columns[column]);
                table.summaries.insert(column + 1, table.summaries[column]);
                for row in &mut table.rows {
                    row.insert(column + 1, row[column].clone());
                }
            },
        );
        true
    }

    /// Take body row `from` to position `to`. The header stays on top.
    pub fn move_row(&mut self, from: usize, to: usize) -> bool {
        let body = 1..self.rows.len();
        if from == to || !body.contains(&from) || !body.contains(&to) {
            return false;
        }
        let row = self.rows.remove(from);
        self.rows.insert(to, row);
        self.place_rows(|row| Some(moved_index(row, from, to)));
        true
    }

    /// Take column `from` to position `to`. The check column stays first.
    pub fn move_column(&mut self, from: usize, to: usize) -> bool {
        let movable = usize::from(self.check_column)..self.columns.len();
        if from == to || !movable.contains(&from) || !movable.contains(&to) {
            return false;
        }
        self.rearrange(
            |column| Some(moved_index(column, from, to)),
            |table| {
                let align = table.columns.remove(from);
                table.columns.insert(to, align);
                let summary = table.summaries.remove(from);
                table.summaries.insert(to, summary);
                for row in &mut table.rows {
                    let cell = row.remove(from);
                    row.insert(to, cell);
                }
            },
        );
        true
    }

    /// Order the body rows by `column`: numbers by their value whatever
    /// their unit, then text, and the empty cells at the end either way.
    /// Returns where each row went, or `None` if they were in order.
    pub fn sort_rows(&mut self, column: usize, descending: bool) -> Option<Vec<usize>> {
        if column >= self.columns.len() {
            return None;
        }
        let keys: Vec<SortKey> = (0..self.rows.len())
            .map(|row| {
                if self.is_check_cell(row, column) {
                    return SortKey::Number(f64::from(u8::from(self.is_checked(row))));
                }
                if let Some(number) = self.cell_number(row, column) {
                    return SortKey::Number(number.value);
                }
                let text = self
                    .cell(row, column)
                    .map(|cell| cell.plain_text().trim().to_lowercase())
                    .unwrap_or_default();
                if text.is_empty() {
                    SortKey::Empty
                } else {
                    SortKey::Text(text)
                }
            })
            .collect();
        let mut order: Vec<usize> = (1..self.rows.len()).collect();
        order.sort_by(|a, b| keys[*a].order(&keys[*b], descending));
        if order.is_sorted() {
            return None;
        }
        let mut places = vec![0; self.rows.len()];
        let mut rows = vec![self.rows[0].clone()];
        for (place, row) in order.into_iter().enumerate() {
            places[row] = place + 1;
            rows.push(self.rows[row].clone());
        }
        self.rows = rows;
        self.place_rows(|row| places.get(row).copied());
        Some(places)
    }

    /// Whether every typed cell of a row is empty.
    #[must_use]
    pub fn row_is_empty(&self, row: usize) -> bool {
        (0..self.columns.len())
            .all(|column| self.is_check_cell(row, column) || !self.cell_is_filled(row, column))
    }

    /// Run `change`, which takes each column to the place `place` tells
    /// (`None` for a removed one), keeping the formulas on the columns they
    /// used.
    fn rearrange(
        &mut self,
        place: impl Fn(usize) -> Option<usize>,
        change: impl FnOnce(&mut Self),
    ) {
        let used: Vec<(ColumnRef, Option<usize>, String)> = self
            .computed
            .iter()
            .filter_map(ComputedColumn::expr)
            .flat_map(|expr| expr.columns().into_iter().cloned().collect::<Vec<_>>())
            .filter_map(|reference| {
                let column = self.data_column(&reference)?;
                Some((reference, place(column), self.column_name(column)))
            })
            .collect();
        self.pins.retain_mut(|pin| {
            let Column::Data(column) = &mut pin.column else {
                return true;
            };
            place(*column).map(|to| *column = to).is_some()
        });
        change(self);
        let moved: Vec<(ColumnRef, ColumnRef)> = used
            .into_iter()
            .filter(|(reference, column, _)| self.data_column(reference) != *column)
            .map(|(reference, column, name)| {
                // A column that is gone is named, so the formula does not
                // take the one that slid into its place.
                let new = column.map_or(ColumnRef::Header(name), |column| {
                    ColumnRef::Index(column + 1)
                });
                (reference, new)
            })
            .collect();
        if moved.is_empty() {
            return;
        }
        for computed in &mut self.computed {
            if let Some(mut expr) = computed.expr() {
                expr.change_columns(&|reference| {
                    moved
                        .iter()
                        .find(|(from, _)| from == reference)
                        .map(|(_, to)| to.clone())
                });
                computed.formula = expr.to_string();
            }
        }
    }

    // Check column.

    /// Whether column `0` holds a check mark per row.
    #[must_use]
    pub const fn has_check_column(&self) -> bool {
        self.check_column
    }

    /// Turn column `0` into check marks (its body cells become `[ ]`) or
    /// back into text (the marks are cleared).
    pub fn set_check_column(&mut self, check: bool) {
        if self.check_column == check {
            return;
        }
        self.check_column = check;
        for row in self.rows.iter_mut().skip(1) {
            if let Some(first) = row.first_mut() {
                *first = if check {
                    Inline::from(match check_mark(first.text()) {
                        Some(true) => CHECKED,
                        _ => UNCHECKED,
                    })
                } else {
                    Inline::default()
                };
            }
        }
        if let Some(summary) = self.summaries.first_mut()
            && !check
            && summary.is_some_and(|summary| summary.op.checks())
        {
            *summary = None;
        }
    }

    /// Whether `column` is the check column.
    #[must_use]
    pub const fn is_check_column(&self, column: usize) -> bool {
        self.check_column && column == 0
    }

    /// Give the table a check column: the first one when nothing is typed
    /// under its header, else a new one before it.
    pub fn add_check_column(&mut self) -> bool {
        if self.check_column {
            return false;
        }
        if (1..self.rows.len()).any(|row| self.cell_is_filled(row, 0)) {
            self.insert_column(0);
        }
        self.set_check_column(true);
        true
    }

    /// Whether the cell at `row`, `column` is a check mark rather than text.
    #[must_use]
    pub const fn is_check_cell(&self, row: usize, column: usize) -> bool {
        self.check_column && column == 0 && row > 0
    }

    /// Whether body row `row` is ticked.
    #[must_use]
    pub fn is_checked(&self, row: usize) -> bool {
        self.check_column
            && row > 0
            && self
                .cell(row, 0)
                .is_some_and(|cell| check_mark(cell.text()) == Some(true))
    }

    pub fn toggle_check(&mut self, row: usize) -> bool {
        if !self.is_check_cell(row, 0) {
            return false;
        }
        let checked = self.is_checked(row);
        if let Some(cell) = self.cell_mut(row, 0) {
            *cell = Inline::from(if checked { UNCHECKED } else { CHECKED });
        }
        true
    }

    /// Adopt column `0` as a check column when every body cell reads as a
    /// mark and at least one is written out, as in a table typed by hand.
    pub fn detect_check_column(&mut self) {
        let body = self.rows.iter().skip(1);
        let marks: Option<Vec<bool>> = body
            .map(|row| row.first().and_then(|cell| check_mark(cell.text())))
            .collect();
        let written = self.rows.iter().skip(1).any(|row| {
            row.first()
                .is_some_and(|cell| !cell.text().trim().is_empty())
        });
        if let Some(marks) = marks
            && !marks.is_empty()
            && written
        {
            self.check_column = false;
            self.set_check_column(true);
        }
    }

    // Totals and computed columns.

    /// Total of every data column.
    #[must_use]
    pub fn summaries(&self) -> &[Option<Summary>] {
        &self.summaries
    }

    #[must_use]
    pub fn summary(&self, column: Column) -> Option<Summary> {
        match column {
            Column::Data(index) => self.summaries.get(index).copied().flatten(),
            Column::Computed(index) => self.computed.get(index).and_then(|c| c.summary),
        }
    }

    pub fn set_summary(&mut self, column: Column, summary: Option<Summary>) -> bool {
        let slot = match column {
            Column::Data(index) => self.summaries.get_mut(index),
            Column::Computed(index) => self.computed.get_mut(index).map(|c| &mut c.summary),
        };
        match slot {
            Some(slot) if *slot != summary => {
                *slot = summary;
                true
            }
            _ => false,
        }
    }

    #[must_use]
    pub fn computed(&self) -> &[ComputedColumn] {
        &self.computed
    }

    /// Add a computed column after the existing ones.
    pub fn add_computed(&mut self, header: impl Into<String>, formula: impl Into<String>) {
        self.computed.push(ComputedColumn {
            header: header.into(),
            formula: formula.into(),
            summary: None,
        });
    }

    pub fn set_computed(&mut self, index: usize, header: &str, formula: &str) -> bool {
        let Some(column) = self.computed.get_mut(index) else {
            return false;
        };
        let changed = column.header != header || column.formula != formula;
        header.clone_into(&mut column.header);
        formula.clone_into(&mut column.formula);
        changed
    }

    pub fn remove_computed(&mut self, index: usize) -> bool {
        if index >= self.computed.len() {
            return false;
        }
        self.computed.remove(index);
        self.pins.retain_mut(|pin| match &mut pin.column {
            Column::Computed(column) if *column == index => false,
            Column::Computed(column) if *column > index => {
                *column -= 1;
                true
            }
            _ => true,
        });
        true
    }

    // Values used elsewhere.

    /// The name given to the table, if any.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Name the table, or go back to being called like its heading with an
    /// empty name.
    pub fn set_name(&mut self, name: &str) -> bool {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let name = (!name.is_empty()).then_some(name);
        let changed = self.name != name;
        self.name = name;
        changed
    }

    #[must_use]
    pub fn pins(&self) -> &[Pin] {
        &self.pins
    }

    /// The id of the pin on `what` of `column`, pinning it as `fresh` when
    /// it had none.
    pub fn pin(&mut self, column: Column, what: Pinned, fresh: impl FnOnce() -> String) -> String {
        if let Some(pin) = self
            .pins
            .iter()
            .find(|pin| pin.column == column && pin.what == what)
        {
            return pin.id.clone();
        }
        let id = fresh();
        self.pins.push(Pin {
            id: id.clone(),
            column,
            what,
        });
        id
    }

    /// Every column as shown, left to right.
    pub fn shown_columns(&self) -> impl Iterator<Item = Column> + use<> {
        (0..self.columns.len())
            .map(Column::Data)
            .chain((0..self.computed.len()).map(Column::Computed))
    }

    /// What `column` is called.
    #[must_use]
    pub fn shown_name(&self, column: Column) -> String {
        match column {
            Column::Data(index) => self.column_name(index),
            Column::Computed(index) => self
                .computed
                .get(index)
                .map(|column| column.header.clone())
                .unwrap_or_default(),
        }
    }

    /// The column called `name` or `#n`.
    #[must_use]
    pub fn column_named(&self, name: &str) -> Option<Column> {
        let reference = name
            .strip_prefix('#')
            .and_then(|index| index.parse().ok())
            .map_or_else(|| ColumnRef::Header(name.to_owned()), ColumnRef::Index);
        self.data_column(&reference)
            .map(Column::Data)
            .or_else(|| self.computed_column(&reference).map(Column::Computed))
    }

    /// The number `what` of `column` is, with the computed columns as
    /// `evaluated` says.
    #[must_use]
    pub fn number_of(&self, evaluated: &Evaluated, column: Column, what: Pinned) -> Option<Number> {
        match what {
            Pinned::Cell(row) => self.shown_number(evaluated, column, row),
            Pinned::Total(summary) => self.total(evaluated, column, summary).number,
        }
    }

    /// The number in `row` of `column`, typed or computed.
    #[must_use]
    pub fn number_in(&self, column: Column, row: usize) -> Option<Number> {
        match column {
            Column::Data(column) => self.cell_number(row, column),
            Column::Computed(_) => self.shown_number(&self.evaluate(), column, row),
        }
    }

    fn shown_number(&self, evaluated: &Evaluated, column: Column, row: usize) -> Option<Number> {
        match column {
            Column::Data(column) => self.cell_number(row, column),
            Column::Computed(column) => {
                *evaluated.computed.get(column)?.get(row.checked_sub(1)?)?
            }
        }
    }

    /// The total `summary` of `column`, shown under it or not.
    #[must_use]
    pub fn total(&self, evaluated: &Evaluated, column: Column, summary: Summary) -> Total {
        let number = |row| self.shown_number(evaluated, column, row);
        let unread = |row: usize| match column {
            Column::Data(column) => self.cell_is_unread(row, column),
            Column::Computed(column) => evaluated
                .unread
                .get(column)
                .and_then(|rows| rows.get(row - 1))
                .is_some_and(Option::is_some),
        };
        let (text, value) = match column {
            Column::Data(column) => {
                self.total_of(summary, number, |row| self.cell_is_filled(row, column))
            }
            Column::Computed(_) => self.total_of(summary, number, |row| number(row).is_some()),
        };
        Total {
            summary,
            text,
            number: value,
            skipped: self.skipped(summary, unread),
        }
    }

    /// Header text of a data column, trimmed.
    #[must_use]
    pub fn header(&self, column: usize) -> String {
        self.cell(0, column)
            .map(|cell| cell.plain_text().trim().to_owned())
            .unwrap_or_default()
    }

    /// Point every formula naming data column `column` at its new header.
    pub fn rename_in_formulas(&mut self, column: usize, from: &str, to: &str) {
        let from = from.trim();
        let to = to.trim();
        if from == to {
            return;
        }
        let old = ColumnRef::Header(from.to_owned());
        let new = if to.is_empty() {
            ColumnRef::Index(column + 1)
        } else {
            ColumnRef::Header(to.to_owned())
        };
        for computed in &mut self.computed {
            if let Ok(mut expr) = Expr::parse(&computed.formula)
                && expr.columns().contains(&&old)
            {
                expr.rename_column(&old, &new);
                computed.formula = expr.to_string();
            }
        }
    }

    /// Data column named by `reference`, matching headers case
    /// insensitively.
    fn data_column(&self, reference: &ColumnRef) -> Option<usize> {
        match reference {
            ColumnRef::Index(index) => {
                (*index >= 1 && *index <= self.columns.len()).then(|| index - 1)
            }
            ColumnRef::Header(name) => {
                let name = name.trim().to_lowercase();
                (0..self.columns.len()).find(|column| self.header(*column).to_lowercase() == name)
            }
        }
    }

    fn computed_column(&self, reference: &ColumnRef) -> Option<usize> {
        let ColumnRef::Header(name) = reference else {
            return None;
        };
        let name = name.trim().to_lowercase();
        self.computed
            .iter()
            .position(|column| column.header.trim().to_lowercase() == name)
    }

    /// Whether computed column `reader` needs computed column `read`,
    /// which comes before it.
    pub(super) fn reads_computed(&self, reader: usize, read: usize) -> bool {
        self.computed
            .get(reader)
            .and_then(ComputedColumn::expr)
            .is_some_and(|expr| {
                expr.columns().into_iter().any(|reference| {
                    self.data_column(reference).is_none()
                        && self
                            .computed_column(reference)
                            .filter(|other| *other < reader)
                            .is_some_and(|other| other == read || self.reads_computed(other, read))
                })
            })
    }

    /// The number in a typed body cell, whatever its unit.
    #[must_use]
    pub fn cell_number(&self, row: usize, column: usize) -> Option<Number> {
        if self.is_check_cell(row, column) {
            return None;
        }
        self.cell(row, column)
            .and_then(|cell| Number::read(&cell.plain_text()))
    }

    /// Whether a typed body cell has text that is not a number.
    fn cell_is_unread(&self, row: usize, column: usize) -> bool {
        !self.is_check_cell(row, column)
            && self.cell_is_filled(row, column)
            && self.cell_number(row, column).is_none()
    }

    /// How a data column is called where there is no header to point at.
    #[must_use]
    pub fn column_name(&self, column: usize) -> String {
        let header = self.header(column);
        if header.is_empty() {
            format!("#{}", column + 1)
        } else {
            header
        }
    }

    /// Whether any body cell of data column `column` holds a number.
    #[must_use]
    pub fn column_is_numeric(&self, column: usize) -> bool {
        (1..self.rows.len()).any(|row| self.cell_number(row, column).is_some())
    }

    /// Body rows `scope` looks at.
    fn rows_in(&self, scope: Scope) -> Vec<usize> {
        (1..self.rows.len())
            .filter(|row| match scope {
                Scope::All => true,
                Scope::Checked => self.is_checked(*row),
                Scope::Unchecked => !self.is_checked(*row),
            })
            .filter(|_| self.check_column || scope == Scope::All)
            .collect()
    }

    /// Computed columns and totals for the current cells.
    #[must_use]
    #[cfg_attr(feature = "sismo", sismo::function("markdown::table_evaluate"))]
    pub fn evaluate(&self) -> Evaluated {
        let body = self.rows.len().saturating_sub(1);
        let mut computed: Vec<Vec<ComputedCell>> = Vec::with_capacity(self.computed.len());
        let mut unread: Vec<Vec<Option<usize>>> = Vec::with_capacity(self.computed.len());
        for (index, column) in self.computed.iter().enumerate() {
            let expr = column.expr();
            let values: Vec<ComputedCell> = (0..body)
                .map(|body_row| {
                    expr.as_ref()?.evaluate(&RowOperands {
                        table: self,
                        computed: &computed[..index],
                        row: body_row + 1,
                    })
                })
                .collect();
            let culprits = (0..body)
                .map(|body_row| {
                    if values[body_row].is_some() {
                        return None;
                    }
                    expr.as_ref()?.columns().into_iter().find_map(|reference| {
                        self.data_column(reference).map_or_else(
                            || {
                                self.computed_column(reference)
                                    .filter(|other| *other < index)
                                    .and_then(|other| unread[other][body_row])
                            },
                            |data| self.cell_is_unread(body_row + 1, data).then_some(data),
                        )
                    })
                })
                .collect();
            computed.push(values);
            unread.push(culprits);
        }
        let mut evaluated = Evaluated {
            computed,
            unread,
            totals: Vec::new(),
        };
        evaluated.totals = self
            .shown_columns()
            .map(|column| {
                let summary = self.summary(column)?;
                Some(self.total(&evaluated, column, summary))
            })
            .collect();
        evaluated
    }

    /// How many of the rows a numeric total looks at are `unread`.
    fn skipped(&self, summary: Summary, unread: impl Fn(usize) -> bool) -> usize {
        if !summary.op.numeric() {
            return 0;
        }
        self.rows_in(summary.scope)
            .into_iter()
            .filter(|row| unread(*row))
            .count()
    }

    #[allow(clippy::cast_precision_loss, reason = "row counts are far below 2^52")]
    fn total_of(
        &self,
        summary: Summary,
        number: impl Fn(usize) -> Option<Number>,
        filled: impl Fn(usize) -> bool,
    ) -> (String, Option<Number>) {
        let rows = self.rows_in(summary.scope);
        let numbers: Vec<Number> = rows.iter().filter_map(|row| number(*row)).collect();
        let decimals = numbers.iter().map(|n| n.decimals).max().unwrap_or(0);
        let comma = numbers.iter().any(|n| n.comma);
        let values: Vec<f64> = numbers.iter().map(|n| n.value).collect();
        let plain = |value: f64| Number {
            value,
            decimals: 0,
            comma: false,
        };
        let count = |n: usize| (n.to_string(), Some(plain(n as f64)));
        let percent = |part: usize| {
            let share = if rows.is_empty() {
                0.
            } else {
                (part as f64 / rows.len() as f64 * 100.).round()
            };
            (format!("{share} %"), Some(plain(share)))
        };
        let number = |value: f64| Number {
            value,
            decimals,
            comma,
        };
        let fixed = |value: f64| (Number::format(value, decimals, comma), Some(number(value)));
        let loose = |value: f64| {
            let text = Number::format(value, decimals.max(2), comma);
            let separator = if comma { ',' } else { '.' };
            let text = if text.contains(separator) {
                text.trim_end_matches('0')
                    .trim_end_matches(separator)
                    .to_owned()
            } else {
                text
            };
            (text, Some(Number::result(value, decimals, comma)))
        };
        match summary.op {
            Aggregate::CountAll => count(rows.len()),
            Aggregate::CountFilled => count(rows.iter().filter(|row| filled(**row)).count()),
            Aggregate::CountEmpty => count(rows.iter().filter(|row| !filled(**row)).count()),
            Aggregate::Sum => fixed(values.iter().sum()),
            Aggregate::Average | Aggregate::Median if values.is_empty() => Default::default(),
            Aggregate::Average => loose(values.iter().sum::<f64>() / values.len() as f64),
            Aggregate::Median => {
                let mut sorted = values;
                sorted.sort_by(f64::total_cmp);
                let middle = sorted.len() / 2;
                loose(if sorted.len() % 2 == 0 {
                    f64::midpoint(sorted[middle - 1], sorted[middle])
                } else {
                    sorted[middle]
                })
            }
            Aggregate::Min => values
                .iter()
                .copied()
                .min_by(f64::total_cmp)
                .map(fixed)
                .unwrap_or_default(),
            Aggregate::Max => values
                .iter()
                .copied()
                .max_by(f64::total_cmp)
                .map(fixed)
                .unwrap_or_default(),
            Aggregate::Range => {
                let min = values.iter().copied().min_by(f64::total_cmp);
                let max = values.iter().copied().max_by(f64::total_cmp);
                min.zip(max)
                    .map(|(min, max)| fixed(max - min))
                    .unwrap_or_default()
            }
            Aggregate::Checked => count(rows.iter().filter(|row| self.is_checked(**row)).count()),
            Aggregate::Unchecked => {
                count(rows.iter().filter(|row| !self.is_checked(**row)).count())
            }
            Aggregate::PercentChecked => {
                percent(rows.iter().filter(|row| self.is_checked(**row)).count())
            }
        }
    }

    /// Whether a typed body cell counts as filled for the count totals.
    #[must_use]
    pub fn cell_is_filled(&self, row: usize, column: usize) -> bool {
        self.cell(row, column)
            .is_some_and(|cell| !cell.plain_text().trim().is_empty())
    }

    // The `notein:table` spec.

    /// Whether the table has anything beyond typed cells.
    #[must_use]
    pub fn has_spec(&self) -> bool {
        self.check_column
            || self.summaries.iter().any(Option::is_some)
            || !self.computed.is_empty()
            || self.name.is_some()
            || !self.pins.is_empty()
            || !self.unknown.is_empty()
    }

    /// How a data column is named in the spec: its header unless that is
    /// empty, repeated or ambiguous, then `#n`.
    fn spec_ref(&self, column: usize) -> String {
        let header = self.header(column);
        let unique = (0..self.columns.len())
            .filter(|other| self.header(*other).eq_ignore_ascii_case(&header))
            .count()
            == 1;
        let taken_by_computed = self
            .computed
            .iter()
            .any(|computed| computed.header.trim().eq_ignore_ascii_case(&header));
        if header.is_empty() || !unique || taken_by_computed || header.contains('=') {
            format!("#{}", column + 1)
        } else {
            header
        }
    }

    /// Lines of the `notein:table` comment, without the tag.
    #[must_use]
    pub fn spec_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(name) = &self.name {
            lines.push(format!("name: {name}"));
        }
        if self.check_column {
            lines.push("check: 1".to_owned());
        }
        for computed in &self.computed {
            lines.push(format!(
                "column: {} = {}",
                computed.header, computed.formula
            ));
        }
        let calc = |name: String, summary: Summary| {
            let scope = match summary.scope {
                Scope::All => String::new(),
                scope => format!(", {}", scope.key()),
            };
            format!("calc: {name} = {}{scope}", summary.op.key())
        };
        for (column, summary) in self.summaries.iter().enumerate() {
            if let Some(summary) = summary {
                lines.push(calc(self.spec_ref(column), *summary));
            }
        }
        for computed in &self.computed {
            if let Some(summary) = computed.summary {
                lines.push(calc(computed.header.clone(), summary));
            }
        }
        for pin in &self.pins {
            let column = match pin.column {
                Column::Data(column) => self.spec_ref(column),
                Column::Computed(_) => self.shown_name(pin.column),
            };
            let what = match pin.what {
                Pinned::Total(summary) => {
                    format!("{} {}", summary.op.key(), summary.scope.key())
                }
                Pinned::Cell(row) => format!("row {row}"),
            };
            lines.push(format!("value: {} {what} {column}", pin.id));
        }
        lines.extend(self.unknown.iter().cloned());
        lines
    }

    /// Apply the lines of a `notein:table` comment to a table read from
    /// markdown, dropping the cells that were written for the computed
    /// columns and the totals since they are derived again.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::table_apply_spec"))]
    pub fn apply_spec(&mut self, lines: &str) {
        let mut calcs: Vec<(String, Summary)> = Vec::new();
        let mut check = None;
        let mut pins: Vec<(String, Pinned, String)> = Vec::new();
        for line in lines.lines() {
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "check" => check = Some(matches!(value, "1" | "true" | "yes")),
                "column" => {
                    let Some((header, formula)) = value.split_once('=') else {
                        continue;
                    };
                    let header = header.trim();
                    if let Some(column) = (0..self.columns.len())
                        .rev()
                        .find(|column| self.header(*column).eq_ignore_ascii_case(header))
                        && column > 0
                    {
                        self.remove_column(column);
                    }
                    self.add_computed(header, formula.trim());
                }
                "calc" => {
                    let Some((name, op)) = value.split_once('=') else {
                        continue;
                    };
                    let (op, scope) = op.split_once(',').unwrap_or((op, ""));
                    let Some(op) = Aggregate::from_key(op.trim()) else {
                        continue;
                    };
                    let scope = Scope::from_key(scope.trim()).unwrap_or_default();
                    calcs.push((name.trim().to_owned(), Summary { op, scope }));
                }
                "name" => {
                    self.set_name(value);
                }
                "value" => pins.extend(read_pin(value)),
                _ => self.unknown.push(line.trim().to_owned()),
            }
        }
        let reference = |name: &str| {
            name.strip_prefix('#')
                .and_then(|index| index.parse().ok())
                .map_or_else(|| ColumnRef::Header(name.to_owned()), ColumnRef::Index)
        };
        // Totals were written as the last row; it is one when the cells
        // under columns without a total are empty (or check marks).
        let summarised = |column: usize| {
            calcs
                .iter()
                .any(|(name, _)| self.data_column(&reference(name)) == Some(column))
        };
        let looks_like_totals = !calcs.is_empty()
            && self.rows.len() > 1
            && self.rows.last().is_some_and(|row| {
                row.iter().enumerate().all(|(column, cell)| {
                    summarised(column)
                        || cell.text().trim().is_empty()
                        || (column == 0 && check_mark(cell.text()).is_some())
                })
            });
        if looks_like_totals {
            self.rows.pop();
        }
        if let Some(check) = check {
            self.set_check_column(check);
        }
        for (name, summary) in calcs {
            if let Some(column) = self.data_column(&reference(&name)) {
                self.summaries[column] = Some(summary);
            } else if let Some(column) = self.computed_column(&reference(&name)) {
                self.computed[column].summary = Some(summary);
            }
        }
        for (id, what, column) in pins {
            if let Some(column) = self.column_named(&column) {
                self.pins.push(Pin { id, column, what });
            }
        }
    }
}

/// The `id what column` of a `value:` line.
fn read_pin(line: &str) -> Option<(String, Pinned, String)> {
    let mut parts = line.splitn(4, ' ');
    let (id, op, scope, column) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let what = if op == "row" {
        Pinned::Cell(scope.parse().ok().filter(|row| *row > 0)?)
    } else {
        Pinned::Total(Summary {
            op: Aggregate::from_key(op)?,
            scope: Scope::from_key(scope)?,
        })
    };
    Some((id.to_owned(), what, column.trim().to_owned()))
}

/// The numbers a computed column sees from one of its rows.
struct RowOperands<'a> {
    table: &'a Table,
    /// The computed columns before it.
    computed: &'a [Vec<ComputedCell>],
    row: usize,
}

impl RowOperands<'_> {
    fn earlier(&self, reference: &ColumnRef) -> Option<&Vec<ComputedCell>> {
        self.computed.get(self.table.computed_column(reference)?)
    }
}

impl Operands for RowOperands<'_> {
    fn cell(&self, reference: &ColumnRef) -> Option<Number> {
        match self.table.data_column(reference) {
            Some(column) => self.table.cell_number(self.row, column),
            None => *self.earlier(reference)?.get(self.row - 1)?,
        }
    }

    fn column(&self, reference: &ColumnRef) -> Option<Vec<Number>> {
        match self.table.data_column(reference) {
            Some(column) => Some(
                (1..self.table.rows.len())
                    .filter_map(|row| self.table.cell_number(row, column))
                    .collect(),
            ),
            None => Some(self.earlier(reference)?.iter().flatten().copied().collect()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shopping() -> Table {
        let mut table = Table::from_rows(
            vec![ColumnAlign::None; 4],
            vec![
                vec![
                    "".into(),
                    "Artículo".into(),
                    "Presupuesto".into(),
                    "Costo".into(),
                ],
                vec!["[x]".into(), "Pan".into(), "10".into(), "12,50".into()],
                vec!["[ ]".into(), "Leche".into(), "5".into(), "".into()],
                vec!["[x]".into(), "Queso".into(), "20".into(), "18".into()],
            ],
        );
        table.detect_check_column();
        table.add_computed("Diferencia", "[Costo] - [Presupuesto]");
        table.set_summary(Column::Data(2), Some(Aggregate::Sum.into()));
        table.set_summary(
            Column::Data(3),
            Some(Summary {
                op: Aggregate::Sum,
                scope: Scope::Checked,
            }),
        );
        table.set_summary(Column::Computed(0), Some(Aggregate::Sum.into()));
        table.set_summary(Column::Data(0), Some(Aggregate::PercentChecked.into()));
        table
    }

    #[test]
    fn from_rows_pads_shape() {
        let table = Table::from_rows(
            vec![ColumnAlign::Left],
            vec![vec!["a".into(), "b".into()], vec!["c".into()]],
        );
        assert_eq!(table.columns().len(), 2);
        assert!(table.rows().iter().all(|row| row.len() == 2));
    }

    #[test]
    fn header_row_is_permanent() {
        let mut table = Table::new(2, 1);
        assert!(!table.remove_row(0));
        table.insert_row(1);
        assert!(table.remove_row(1));
    }

    #[test]
    fn check_column_is_detected_and_toggled() {
        let mut table = shopping();
        assert!(table.has_check_column());
        assert!(table.is_checked(1));
        assert!(!table.is_checked(2));
        assert!(table.toggle_check(2));
        assert!(table.is_checked(2));
        assert!(!table.toggle_check(0));
        table.insert_row(2);
        assert_eq!(table.cell(2, 0).map(Inline::text), Some("[ ]"));
        table.set_check_column(false);
        assert!(table.cell(1, 0).is_some_and(Inline::is_empty));
        assert!(table.summary(Column::Data(0)).is_none());
    }

    #[test]
    fn evaluation_computes_columns_and_totals() {
        let table = shopping();
        let evaluated = table.evaluate();
        assert_eq!(evaluated.computed_text(0, 0).as_deref(), Some("2,50"));
        assert_eq!(evaluated.computed_text(0, 1), None);
        assert_eq!(evaluated.computed_text(0, 2).as_deref(), Some("-2"));
        let totals: Vec<Option<&str>> = evaluated
            .totals
            .iter()
            .map(|total| total.as_ref().map(|total| total.text.as_str()))
            .collect();
        assert_eq!(
            totals,
            vec![Some("67 %"), None, Some("35"), Some("30,50"), Some("0,50")]
        );
    }

    #[test]
    fn cells_with_units_calculate_and_other_text_is_told_apart() {
        let row = |cells: [&str; 3]| cells.into_iter().map(Inline::from).collect::<Vec<_>>();
        let mut table = Table::from_rows(
            vec![ColumnAlign::None; 3],
            vec![
                row(["Precio", "Cantidad", "Por persona"]),
                row(["91", "8Kg", "36\\6.5"]),
                row(["9", "1kg", "0.5"]),
                row(["15", "a gusto", "3"]),
                row(["5", "", "1"]),
            ],
        );
        table.add_computed("Cada uno", "([Precio] * [Cantidad]) / 20");
        table.set_summary(Column::Data(2), Some(Aggregate::Sum.into()));
        table.set_summary(Column::Computed(0), Some(Aggregate::Sum.into()));
        let evaluated = table.evaluate();
        let shown: Vec<_> = (0..4).map(|row| evaluated.computed_text(0, row)).collect();
        assert_eq!(
            shown,
            [Some("36.4".to_owned()), Some("0.45".to_owned()), None, None]
        );
        assert_eq!(evaluated.unread[0], [None, None, Some(1), None]);
        let total = |column: usize| {
            let total = evaluated.totals[column].as_ref().expect("total");
            (total.text.as_str(), total.skipped)
        };
        assert_eq!(total(2), ("4.5", 1));
        assert_eq!(total(3), ("36.85", 1));
    }

    #[test]
    fn averages_drop_trailing_zeros() {
        let mut table = Table::from_rows(
            vec![ColumnAlign::None],
            vec![
                vec!["n".into()],
                vec!["1".into()],
                vec!["2".into()],
                vec!["4".into()],
            ],
        );
        table.set_summary(Column::Data(0), Some(Aggregate::Average.into()));
        assert_eq!(
            table.evaluate().totals[0].as_ref().map(|t| t.text.as_str()),
            Some("2.33")
        );
        table.set_summary(Column::Data(0), Some(Aggregate::Median.into()));
        assert_eq!(
            table.evaluate().totals[0].as_ref().map(|t| t.text.as_str()),
            Some("2")
        );
        table.set_summary(Column::Data(0), Some(Aggregate::Range.into()));
        assert_eq!(
            table.evaluate().totals[0].as_ref().map(|t| t.text.as_str()),
            Some("3")
        );
    }

    #[test]
    fn spec_round_trips_through_lines() {
        let table = shopping();
        let lines = table.spec_lines();
        assert_eq!(
            lines,
            vec![
                "check: 1",
                "column: Diferencia = [Costo] - [Presupuesto]",
                "calc: #1 = percent-checked",
                "calc: Presupuesto = sum",
                "calc: Costo = sum, checked",
                "calc: Diferencia = sum",
            ]
        );
        // What the serializer writes: the computed column and a totals row.
        let mut written = Table::from_rows(
            vec![ColumnAlign::None; 5],
            vec![
                vec![
                    "".into(),
                    "Artículo".into(),
                    "Presupuesto".into(),
                    "Costo".into(),
                    "Diferencia".into(),
                ],
                vec![
                    "[x]".into(),
                    "Pan".into(),
                    "10".into(),
                    "12,50".into(),
                    "2,50".into(),
                ],
                vec![
                    "[ ]".into(),
                    "Leche".into(),
                    "5".into(),
                    "".into(),
                    "".into(),
                ],
                vec![
                    "[x]".into(),
                    "Queso".into(),
                    "20".into(),
                    "18".into(),
                    "-2".into(),
                ],
                vec![
                    "67 %".into(),
                    "".into(),
                    "35".into(),
                    "30,50".into(),
                    "0,50".into(),
                ],
            ],
        );
        written.apply_spec(&lines.join("\n"));
        assert_eq!(written, table);
    }

    #[test]
    fn renaming_a_header_follows_in_formulas() {
        let mut table = shopping();
        table.rename_in_formulas(3, "Costo", "Gasto");
        assert_eq!(table.computed()[0].formula, "[Gasto] - [Presupuesto]");
        table.rename_in_formulas(3, "Gasto", "");
        assert_eq!(table.computed()[0].formula, "#4 - [Presupuesto]");
    }

    #[test]
    fn formulas_follow_their_columns() {
        let mut table = Table::from_rows(
            vec![ColumnAlign::None; 3],
            vec![
                vec!["".into(), "B".into(), "".into()],
                vec!["1".into(), "2".into(), "30".into()],
            ],
        );
        table.add_computed("R", "#3 - #1 * [B]");
        let result = |table: &Table| table.evaluate().computed_text(0, 0);
        assert_eq!(result(&table).as_deref(), Some("28"));
        assert!(table.move_column(0, 2));
        assert_eq!(table.computed()[0].formula, "#2 - #3 * [B]");
        assert_eq!(result(&table).as_deref(), Some("28"));
        table.insert_column(0);
        assert_eq!(result(&table).as_deref(), Some("28"));
        // The copy has the same header: the formula stays on the original.
        assert!(table.duplicate_column(1));
        assert!(table.move_column(1, 3));
        assert_eq!(result(&table).as_deref(), Some("28"));
        // The column that slides into the place of a removed one is not used.
        let gone = table.columns().len() - 1;
        assert!(table.remove_column(gone));
        assert_eq!(result(&table), None);
    }

    #[test]
    fn rows_sort_by_number_whatever_the_unit() {
        let cell = |text: &str| vec![Inline::from(text)];
        let mut table = Table::from_rows(
            vec![ColumnAlign::None],
            ["Cantidad", "20u", "", "poco", "9lb", "8,5Kg"]
                .map(cell)
                .into(),
        );
        let column = |table: &Table| -> Vec<String> {
            table.rows()[1..]
                .iter()
                .map(|row| row[0].text().to_owned())
                .collect()
        };
        assert_eq!(table.sort_rows(0, false), Some(vec![0, 3, 5, 4, 2, 1]));
        assert_eq!(column(&table), ["8,5Kg", "9lb", "20u", "poco", ""]);
        assert_eq!(table.sort_rows(0, false), None);
        assert!(table.sort_rows(0, true).is_some());
        assert_eq!(column(&table), ["poco", "20u", "9lb", "8,5Kg", ""]);
    }

    #[test]
    fn the_check_column_stays_first() {
        let mut table = shopping();
        assert!(!table.move_column(0, 2));
        assert!(!table.move_column(2, 0));
        assert!(!table.duplicate_column(0));
        table.insert_column(0);
        assert!(table.has_check_column());
        assert_eq!(table.header(1), "");
        let mut typed = Table::from_rows(
            vec![ColumnAlign::None],
            vec![vec!["Artículo".into()], vec!["Pan".into()]],
        );
        assert!(typed.add_check_column());
        assert_eq!(typed.rows()[1][0].text(), "[ ]");
        assert_eq!(typed.rows()[1][1].text(), "Pan");
    }
}
