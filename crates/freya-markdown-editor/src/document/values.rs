//! Values taken from elsewhere: totals and cells of other tables, named
//! numbers of the text and results, of this document or of another one.
//!
//! A formula keeps, next to what it points at, the last number it had, so
//! showing a document calculates nothing and a formula whose origin is
//! gone or out of reach still has its result. [`Document::settle`] brings
//! those numbers up to date.

mod place;
mod settle;

use std::collections::HashMap;
use std::fmt;
use std::hash::{BuildHasher, RandomState};
use std::time::{SystemTime, UNIX_EPOCH};

use super::table::{Aggregate, Scope, Summary};
use super::{Expr, Number};

pub use place::{Listed, TableValues, ValuePlace};
pub use settle::FormulaPlace;

/// What people call a value.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ValueName {
    /// A named number of the text, or a named result.
    Text(String),
    Total {
        table: String,
        column: String,
        summary: Summary,
    },
    Cell {
        table: String,
        column: String,
        /// What its row starts with.
        row: String,
    },
}

impl ValueName {
    /// The table it is in, if it is in one.
    #[must_use]
    pub fn table(&self) -> Option<&str> {
        match self {
            Self::Text(_) => None,
            Self::Total { table, .. } | Self::Cell { table, .. } => Some(table),
        }
    }

    fn parse(text: &str) -> Option<Self> {
        let parts: Vec<String> = text.split('/').map(unescape).collect();
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        Some(match parts.as_slice() {
            ["text", name] => Self::Text((*name).to_owned()),
            ["total", table, column, op, scope] => Self::Total {
                table: (*table).to_owned(),
                column: (*column).to_owned(),
                summary: Summary {
                    op: Aggregate::from_key(op)?,
                    scope: Scope::from_key(scope)?,
                },
            },
            ["cell", table, column, row] => Self::Cell {
                table: (*table).to_owned(),
                column: (*column).to_owned(),
                row: (*row).to_owned(),
            },
            _ => return None,
        })
    }
}

impl fmt::Display for ValueName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(name) => write!(f, "text/{}", Escaped(name)),
            Self::Total {
                table,
                column,
                summary,
            } => write!(
                f,
                "total/{}/{}/{}/{}",
                Escaped(table),
                Escaped(column),
                summary.op.key(),
                summary.scope.key()
            ),
            Self::Cell { table, column, row } => write!(
                f,
                "cell/{}/{}/{}",
                Escaped(table),
                Escaped(column),
                Escaped(row)
            ),
        }
    }
}

/// How the number a formula keeps of a value stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ValueState {
    #[default]
    Current,
    /// What it pointed at is no longer there.
    Gone,
    /// The other document could not be looked at.
    Away,
    /// It needs the result of the very formula it is in.
    Circular,
}

impl ValueState {
    const fn key(self) -> &'static str {
        match self {
            Self::Current => "",
            Self::Gone => "gone",
            Self::Away => "away",
            Self::Circular => "circular",
        }
    }

    fn from_key(key: &str) -> Self {
        [Self::Gone, Self::Away, Self::Circular]
            .into_iter()
            .find(|state| state.key() == key)
            .unwrap_or_default()
    }
}

/// Another document, as its host tells it apart.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Source {
    pub key: String,
    /// What it was called last.
    pub title: String,
}

/// A value from elsewhere inside a formula.
#[derive(Clone, Debug, PartialEq)]
pub struct ValueRef {
    /// The document it is in, `None` for the one of the formula.
    pub source: Option<Source>,
    /// What tells the value apart where it lives. Without one, totals are
    /// found by their name.
    pub id: Option<String>,
    pub name: ValueName,
    /// The number it had last, `None` when it was not one.
    pub last: Option<Number>,
    /// Day `last` became that number, as `2026-03-28`.
    pub day: String,
    pub state: ValueState,
}

impl ValueRef {
    #[must_use]
    pub const fn new(id: Option<String>, name: ValueName) -> Self {
        Self {
            source: None,
            id,
            name,
            last: None,
            day: String::new(),
            state: ValueState::Current,
        }
    }

    #[must_use]
    pub fn from_source(mut self, source: Option<Source>) -> Self {
        self.source = source;
        self
    }

    /// Whether both point at the same value, whatever each remembers of it.
    #[must_use]
    pub fn same_value(&self, other: &Self) -> bool {
        let key = |value: &Self| value.source.as_ref().map(|source| source.key.clone());
        key(self) == key(other)
            && if self.id.is_some() || other.id.is_some() {
                self.id == other.id
            } else {
                self.name == other.name
            }
    }

    /// Read what goes between the braces of a formula.
    pub(super) fn parse(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.split('|').collect();
        let [key, title, id, name, last, day, state] = parts.as_slice() else {
            return None;
        };
        let filled = |text: &str| (!text.is_empty()).then(|| unescape(text));
        Some(Self {
            source: filled(key).map(|key| Source {
                key,
                title: unescape(title),
            }),
            id: filled(id),
            name: ValueName::parse(name)?,
            last: read_number(last),
            day: unescape(day),
            state: ValueState::from_key(state),
        })
    }

    /// Take what was found of it; whether anything changed.
    fn take(&mut self, found: Found, today: &str) -> bool {
        let before = self.clone();
        match found {
            Found::Value { number, name, .. } => {
                if number != self.last || self.day.is_empty() {
                    today.clone_into(&mut self.day);
                }
                self.last = number;
                self.name = name;
                self.state = ValueState::Current;
            }
            Found::Gone => self.state = ValueState::Gone,
            Found::Away => self.state = ValueState::Away,
            Found::Circular => self.state = ValueState::Circular,
            Found::Unasked => {}
        }
        *self != before
    }
}

impl fmt::Display for ValueRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (key, title) = self
            .source
            .as_ref()
            .map_or(("", ""), |source| (&source.key, &source.title));
        write!(
            f,
            "{}|{}|{}|{}|",
            Escaped(key),
            Escaped(title),
            Escaped(self.id.as_deref().unwrap_or_default()),
            self.name
        )?;
        if let Some(last) = self.last {
            let comma = if last.comma { "c" } else { "" };
            write!(f, "{}:{}{comma}", last.value, last.decimals)?;
        }
        write!(f, "|{}|{}", Escaped(&self.day), self.state.key())
    }
}

fn read_number(text: &str) -> Option<Number> {
    let (value, decimals) = text.split_once(':')?;
    let comma = decimals.ends_with('c');
    Some(Number {
        value: value.parse().ok().filter(|value: &f64| value.is_finite())?,
        decimals: decimals
            .trim_end_matches('c')
            .parse()
            .ok()
            .filter(|n| *n < 16)?,
        comma,
    })
}

/// Text that cannot end a value, its braces, a line or a comment early.
struct Escaped<'a>(&'a str);

impl fmt::Display for Escaped<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for ch in self.0.chars() {
            if matches!(ch, '%' | '{' | '}' | '|' | '/' | '<' | '>') || ch.is_control() {
                write!(f, "%{:02X}", u32::from(ch))?;
            } else {
                write!(f, "{ch}")?;
            }
        }
        Ok(())
    }
}

/// `text` with the chars [`Escaped`] and URLs hide put back.
pub(crate) fn unescape(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hidden = (bytes[at] == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .and_then(|code| u8::from_str_radix(code, 16).ok());
        out.push(hidden.unwrap_or(bytes[at]));
        at += if hidden.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `text` with everything but plain letters and digits hidden, for a URL.
pub(crate) fn escape_url(text: &str) -> String {
    use fmt::Write as _;
    text.bytes().fold(String::new(), |mut out, byte| {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
        out
    })
}

/// A number of the text others can use by its name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NamedValue {
    pub id: String,
    pub name: String,
}

impl NamedValue {
    const SCHEME: &'static str = "notein-value:";

    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: fresh_id(),
            name: name.into(),
        }
    }

    pub(crate) fn url(&self) -> String {
        format!("{}{}", Self::SCHEME, escape_url(&self.id))
    }

    /// The named value a link stands for.
    pub(crate) fn from_link(url: &str, title: &str) -> Option<Self> {
        let id = url.strip_prefix(Self::SCHEME)?;
        Some(Self {
            id: unescape(id),
            name: title.to_owned(),
        })
    }
}

/// The result of a formula, in the middle of the text.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Calculation {
    pub id: String,
    pub name: Option<String>,
    /// Source of an [`Expr`].
    pub formula: String,
    /// The last result, as shown.
    pub result: String,
}

impl Calculation {
    const SCHEME: &'static str = "notein-result:";
    /// Shown while there is no result.
    pub const NOTHING: &'static str = "?";

    /// The result of `formula` with the numbers it remembers.
    #[must_use]
    pub fn new(formula: &Expr) -> Self {
        Self {
            id: fresh_id(),
            name: None,
            formula: formula.to_string(),
            result: Self::text_of(formula),
        }
    }

    #[must_use]
    pub fn expr(&self) -> Option<Expr> {
        Expr::parse(&self.formula).ok()
    }

    fn text_of(formula: &Expr) -> String {
        formula
            .evaluate(&super::calc::NoTable)
            .map_or_else(|| Self::NOTHING.to_owned(), |number| number.to_string())
    }

    /// Make it the result of `formula`.
    pub(crate) fn change(&mut self, formula: &Expr) {
        self.formula = formula.to_string();
        self.result = Self::text_of(formula);
    }

    /// Whether some number of it may be out of date.
    #[must_use]
    pub fn is_stale(&self) -> bool {
        self.expr().is_none_or(|expr| expr.is_stale())
    }

    pub(crate) fn url(&self) -> String {
        let name = self
            .name
            .as_deref()
            .map(|name| format!("&n={}", escape_url(name)))
            .unwrap_or_default();
        format!(
            "{}{}?f={}{name}",
            Self::SCHEME,
            escape_url(&self.id),
            escape_url(&self.formula)
        )
    }

    /// The result a link stands for, `shown` being its text.
    pub(crate) fn from_link(url: &str, shown: String) -> Option<Self> {
        let (id, query) = url.strip_prefix(Self::SCHEME)?.split_once('?')?;
        let field = |key: &str| {
            query
                .split('&')
                .filter_map(|field| field.split_once('='))
                .find_map(|(name, value)| (name == key).then(|| unescape(value)))
        };
        Some(Self {
            id: unescape(id),
            name: field("n").filter(|name| !name.is_empty()),
            formula: field("f")?,
            result: shown,
        })
    }
}

impl Expr {
    /// Whether some value of it is not what its origin says now.
    #[must_use]
    pub fn is_stale(&self) -> bool {
        self.values()
            .iter()
            .any(|value| value.state != ValueState::Current)
    }
}

/// An id no other value has.
pub(crate) fn fresh_id() -> String {
    const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut bits = RandomState::new().hash_one(SystemTime::now());
    (0..10)
        .map(|_| {
            let letter = LETTERS[usize::try_from(bits % 32).unwrap_or_default()];
            bits /= 32;
            char::from(letter)
        })
        .collect()
}

/// Today as `2026-03-28`, in UTC.
#[must_use]
pub fn today() -> String {
    let days = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() / 86_400);
    // Civil date of a day count, from Howard Hinnant's algorithms.
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// What looking for a value gave.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Found {
    Value {
        number: Option<Number>,
        name: ValueName,
    },
    Gone,
    Away,
    Circular,
    /// There was nowhere to look.
    Unasked,
}

/// What other documents hold, for the formulas that use it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outside(HashMap<String, OutsideDocument>);

/// The values of another document.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OutsideDocument {
    pub title: String,
    pub values: Vec<Listed>,
    /// It has more than `values`, held back: one that is not among them
    /// counts as out of reach, not as deleted.
    pub partial: bool,
}

impl Outside {
    pub fn insert(&mut self, key: impl Into<String>, document: OutsideDocument) {
        self.0.insert(key.into(), document);
    }

    fn find(&self, source: &Source, value: &ValueRef) -> (Option<&str>, Found) {
        let Some(document) = self.0.get(&source.key) else {
            return (None, Found::Away);
        };
        let found = document
            .values
            .iter()
            .find(|listed| listed.is(value))
            // Its document could not note down the id.
            .or_else(|| {
                let unnoted = ValueRef {
                    id: None,
                    ..value.clone()
                };
                document
                    .values
                    .iter()
                    .find(|listed| listed.id.is_none() && listed.is(&unnoted))
            })
            .map_or(
                if document.partial {
                    Found::Away
                } else {
                    Found::Gone
                },
                |listed| Found::Value {
                    number: listed.number,
                    name: listed.name.clone(),
                },
            );
        // Not even its name, when the value is held back.
        let named = !document.partial || matches!(found, Found::Value { .. });
        (named.then_some(document.title.as_str()), found)
    }
}
