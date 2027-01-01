//! What the formulas of a document take from the others of the library.

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use freya_markdown_editor::document::{Document, OutsideDocument, Source, ValueName, ValueRef};
use freya_markdown_editor::markdown::Dialect;
use freya_markdown_editor::{Ledger, LedgerDocument, LedgerPin};
use notin_notes::{NoteAnchor, values};
use notin_plugin::bookmark::SourceRef;
use notin_plugin::services::Placement;

use crate::library::model::ItemId;
use crate::note_text::NoteText;
use crate::persist::Persisted;
use crate::state::LibraryView;

/// A value the person at this device agreed to show in a shared document
/// to people who cannot open where it comes from. Only kept here: what the
/// document says is written by everyone who edits it.
#[istmo::message]
#[derive(Debug, Clone, PartialEq, Eq)]
struct Agreement {
    shown_in: [u8; 16],
    from: [u8; 16],
    value: String,
}

#[istmo::message]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Agreements {
    values: Vec<Agreement>,
}

impl Persisted for Agreements {
    const FILE: &'static str = "agreed-values.bin";
}

fn agreements() -> MutexGuard<'static, Agreements> {
    static HELD: LazyLock<Mutex<Agreements>> = LazyLock::new(|| Mutex::new(Agreements::load()));
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What tells a value of a document from its others.
fn identity(id: Option<&str>, name: &ValueName) -> String {
    id.map_or_else(|| format!("{name:?}"), |id| format!("id:{id}"))
}

/// Whether some people who see `asking` cannot open `asked`. They may, for
/// as long as it is not known who sees what.
fn hidden(asking: ItemId, asked: ItemId) -> bool {
    !crate::sync::sharing_known()
        || crate::sync::shares_of(asking)
            .iter()
            .any(|share| !share.docs.contains(&asked))
}

impl Agreements {
    /// What is left of `all`, the values of `from`, in `shown_in`.
    fn keep(&self, shown_in: [u8; 16], from: [u8; 16], all: OutsideDocument) -> OutsideDocument {
        let agreed: HashSet<&str> = self
            .values
            .iter()
            .filter(|held| held.shown_in == shown_in && held.from == from)
            .map(|held| held.value.as_str())
            .collect();
        OutsideDocument {
            title: all.title,
            values: all
                .values
                .into_iter()
                .filter(|listed| {
                    agreed.contains(identity(listed.id.as_deref(), &listed.name).as_str())
                        || agreed.contains(identity(None, &listed.name).as_str())
                })
                .collect(),
            partial: true,
        }
    }
}

/// Only what `asking` may show of `asked`.
fn allowed(asking: [u8; 16], asked: [u8; 16], all: OutsideDocument) -> OutsideDocument {
    if hidden(ItemId(asking), ItemId(asked)) {
        agreements().keep(asking, asked, all)
    } else {
        all
    }
}

/// The library, for the formulas of `item`.
pub(super) struct LibraryLedger {
    pub(super) item: ItemId,
}

fn item_of(key: &str) -> Option<ItemId> {
    values::item_of(key).map(ItemId)
}

/// The text of a note as it is on screen, or as it was saved.
fn text_of(item: ItemId) -> Rc<Document> {
    super::body_editor(item).map_or_else(
        || Rc::new(Document::parse(&NoteText::of(item).text())),
        |editor| Rc::new(editor.document()),
    )
}

impl LibraryLedger {
    /// What agreeing to show `value` here says; nothing for a value of this
    /// same document.
    fn agreement(&self, value: &ValueRef) -> Option<Agreement> {
        let from = item_of(&value.source.as_ref()?.key)?;
        Some(Agreement {
            shown_in: self.item.0,
            from: from.0,
            value: identity(value.id.as_deref(), &value.name),
        })
    }

    /// Show the place of the value `id` in the note `item`.
    fn open(item: ItemId, id: Option<&str>) {
        let anchor = id.map_or_else(NoteAnchor::default, NoteAnchor::value);
        let target = SourceRef::Plugin {
            plugin_id: notin_notes::KIND_ID.to_owned(),
            item: item.0,
            anchor: anchor.encode(),
            selection: None,
        };
        crate::plugins::navigate::open(&target, Placement::Preferred);
    }
}

impl Ledger for LibraryLedger {
    #[sismo::function("editor::ledger_documents")]
    fn documents(&self) -> Vec<LedgerDocument> {
        let Some(data) = LibraryView::try_get().and_then(|view| view.peek_data()) else {
            return Vec::new();
        };
        let mut items: Vec<_> = values::notes()
            .into_iter()
            .map(ItemId)
            .filter(|item| *item != self.item)
            .filter_map(|item| data.item(item))
            .filter(|item| item.trashed.is_none())
            .collect();
        items.sort_by_key(|item| std::cmp::Reverse(item.updated_at));
        items
            .into_iter()
            .filter_map(|item| {
                Some(LedgerDocument {
                    source: Source {
                        key: values::key_of(item.id.0),
                        title: item.name.clone(),
                    },
                    values: values::of(item.id.0, &allowed)?,
                })
            })
            .collect()
    }

    fn document(&self, key: &str) -> Option<Rc<Document>> {
        item_of(key).map(text_of)
    }

    fn values(&self, key: &str) -> Option<OutsideDocument> {
        let item = item_of(key)?;
        let data = LibraryView::try_get()?.peek_data()?;
        // A note in the trash, or not on this device, keeps what it said.
        let held = data.item(item).filter(|item| item.trashed.is_none())?;
        let all = OutsideDocument {
            title: held.name.clone(),
            values: values::of(item.0, &allowed).unwrap_or_else(|| text_of(item).values()),
            partial: false,
        };
        Some(allowed(self.item.0, item.0, all))
    }

    #[sismo::function("editor::ledger_pin")]
    fn pin(&self, pin: &LedgerPin) {
        let Some(item) = item_of(&pin.document).filter(|item| crate::sync::can_edit(*item)) else {
            return;
        };
        if let Some(editor) = super::body_editor(item) {
            editor.pin_value(pin.table, pin.column, pin.what, &pin.id);
            return;
        }
        let note = NoteText::of(item);
        let mut document = Document::parse(&note.text());
        if document.pin_value(pin.table, pin.column, pin.what, &pin.id) {
            note.write(&document.to_markdown(Dialect::default()));
            crate::plugins::content::reindex(item);
        }
    }

    fn can_pin(&self, key: &str) -> bool {
        item_of(key).is_some_and(crate::sync::can_edit)
    }

    fn show(&self, value: &ValueRef) {
        let id = value.id.as_deref();
        match &value.source {
            Some(source) => {
                if let Some(item) = item_of(&source.key) {
                    Self::open(item, id);
                }
            }
            // A box of a canvas is already in view.
            None if super::body_editor(self.item).is_some() => Self::open(self.item, id),
            None => {}
        }
    }

    fn exposes(&self, value: &ValueRef) -> bool {
        let Some(agreement) = self.agreement(value) else {
            return false;
        };
        hidden(self.item, ItemId(agreement.from)) && !agreements().values.contains(&agreement)
    }

    fn expose(&self, value: &ValueRef) {
        let Some(agreement) = self.agreement(value) else {
            return;
        };
        // A total goes by its name until its note has the id.
        let by_name = matches!(value.name, ValueName::Total { .. }).then(|| Agreement {
            value: identity(None, &value.name),
            ..agreement.clone()
        });
        let mut agreed = agreements();
        let before = agreed.values.len();
        for agreement in std::iter::once(agreement).chain(by_name) {
            if !agreed.values.contains(&agreement) {
                agreed.values.push(agreement);
            }
        }
        if agreed.values.len() > before
            && let Err(err) = agreed.save()
        {
            tracing::warn!(%err, "what was agreed to show is not saved");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A formula someone else wrote in a shared note gets nothing of a
    /// private one, and what was agreed to lets only that value out.
    #[test]
    fn only_the_agreed_value_of_a_private_note_gets_out() {
        let text = "| Mes | Monto |\n| --- | --- |\n| Marzo | 1200 |\n| Abril | 300 |\n|  | 1500 |\n\n<!-- notein:table\ncalc: Mes = count\ncalc: Monto = sum\n-->\n";
        let all = OutsideDocument {
            title: "Privada".to_owned(),
            values: Document::parse(text).values(),
            partial: false,
        };
        assert!(all.values.len() > 1);
        let (shared, private) = ([1; 16], [2; 16]);
        let none = Agreements::default().keep(shared, private, all.clone());
        assert!(none.values.is_empty() && none.partial);

        let value = all.values[0].clone();
        let agreed = Agreements {
            values: vec![Agreement {
                shown_in: shared,
                from: private,
                value: identity(value.id.as_deref(), &value.name),
            }],
        };
        assert_eq!(agreed.keep(shared, private, all.clone()).values, [value]);
        let elsewhere = agreed.keep([3; 16], private, all);
        assert_eq!(elsewhere.values.len(), 0);
    }
}
