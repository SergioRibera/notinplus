//! How formulas reach the values of other documents.

use std::rc::Rc;

use crate::document::{Column, Document, Listed, OutsideDocument, Pinned, Source, ValueRef};

/// Another document formulas can take values from.
#[derive(Clone, Debug, PartialEq)]
pub struct LedgerDocument {
    pub source: Source,
    /// The values it offers, as it published them.
    pub values: Vec<Listed>,
}

/// A value of a table of another document about to be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LedgerPin {
    /// Key of the document.
    pub document: String,
    /// Which of its tables, counting from zero.
    pub table: usize,
    pub column: Column,
    pub what: Pinned,
    /// What formulas will know it by.
    pub id: String,
}

/// The documents of the host, for the formulas of one of them. See
/// [`MarkdownEditor::ledger`](crate::MarkdownEditor::ledger).
pub trait Ledger {
    /// The other documents that have values, the likeliest first.
    fn documents(&self) -> Vec<LedgerDocument>;

    /// A whole document, to choose among everything in its tables.
    fn document(&self, key: &str) -> Option<Rc<Document>>;

    /// The values of a document now, `None` when it cannot be looked at.
    ///
    /// Anyone who edits this document can write a formula into it, so this
    /// must leave out whatever [`Self::exposes`] would ask about.
    fn values(&self, key: &str) -> Option<OutsideDocument>;

    /// Note down in the document that formulas point at `pin`, so they
    /// keep finding it when its table changes. Nothing to do where the
    /// document cannot be written: its totals are also found by name.
    fn pin(&self, pin: &LedgerPin);

    /// Whether [`Self::pin`] can write in the document `key`. Without it
    /// only its totals and named values can be used.
    fn can_pin(&self, key: &str) -> bool {
        let _ = key;
        true
    }

    /// Show where `value` comes from, in this document or in another.
    fn show(&self, value: &ValueRef);

    /// Whether `value` would reach people who cannot open the document it
    /// comes from, and the person at this device did not agree to that.
    fn exposes(&self, value: &ValueRef) -> bool {
        let _ = value;
        false
    }

    /// The person agreed to what [`Self::exposes`] asked about.
    fn expose(&self, value: &ValueRef) {
        let _ = value;
    }
}
