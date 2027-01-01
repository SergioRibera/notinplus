//! The values every note offers to the formulas of other documents,
//! published as notes are indexed.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use freya_markdown_editor::document::{Document, Listed, Outside, OutsideDocument};

/// How far a formula is followed through notes that use one another.
const LONGEST_CHAIN: usize = 8;

/// What a note published.
#[derive(Clone, Debug, PartialEq)]
struct Published {
    values: Vec<Listed>,
    /// Its text, when its own formulas look at other notes: its values are
    /// worked out again when asked for.
    linked: Option<Arc<str>>,
}

static PUBLISHED: RwLock<Option<HashMap<[u8; 16], Published>>> = RwLock::new(None);
static WATCHERS: Mutex<Vec<flume::Sender<()>>> = Mutex::new(Vec::new());

/// What formulas call the document `item`.
#[must_use]
pub fn key_of(item: [u8; 16]) -> String {
    format!("{:032x}", u128::from_be_bytes(item))
}

/// The document formulas call `key`.
#[must_use]
pub fn item_of(key: &str) -> Option<[u8; 16]> {
    (key.len() == 32)
        .then(|| u128::from_str_radix(key, 16).ok())
        .flatten()
        .map(u128::to_be_bytes)
}

/// Fires when what some note publishes changed.
#[must_use]
pub fn changes() -> flume::Receiver<()> {
    let (tx, rx) = flume::bounded(1);
    WATCHERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(tx);
    rx
}

/// Tell those who watch to look again.
pub fn announce() {
    WATCHERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .retain(|watcher| {
            !matches!(
                watcher.try_send(()),
                Err(flume::TrySendError::Disconnected(()))
            )
        });
}

fn change(edit: impl FnOnce(&mut HashMap<[u8; 16], Published>) -> bool) {
    let changed = edit(
        PUBLISHED
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_default(),
    );
    if changed {
        announce();
    }
}

/// Take what `document`, the text `markdown` of note `item`, offers.
pub(crate) fn publish(item: [u8; 16], document: &Document, markdown: &str) {
    let published = Published {
        values: document.values(),
        linked: (!document.outside_keys().is_empty()).then(|| markdown.into()),
    };
    change(|all| {
        if published.values.is_empty() {
            return all.remove(&item).is_some();
        }
        if all.get(&item) == Some(&published) {
            return false;
        }
        all.insert(item, published);
        true
    });
}

pub(crate) fn withdraw(item: [u8; 16]) {
    change(|all| all.remove(&item).is_some());
}

pub(crate) fn withdraw_all() {
    change(|all| !std::mem::take(all).is_empty());
}

/// The notes that offer some value.
#[must_use]
pub fn notes() -> Vec<[u8; 16]> {
    PUBLISHED
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map(|all| all.keys().copied().collect())
        .unwrap_or_default()
}

/// What a note may take from another: `(asking, asked, all it offers)`,
/// with what it may not see taken out.
pub type Gate<'a> = &'a dyn Fn([u8; 16], [u8; 16], OutsideDocument) -> OutsideDocument;

/// The values of note `item` now; `None` for a note this device does not
/// have or that offers nothing.
#[must_use]
#[cfg_attr(feature = "sismo", sismo::function("notes::values_of"))]
pub fn of(item: [u8; 16], gate: Gate<'_>) -> Option<Vec<Listed>> {
    follow(item, gate, &mut Vec::new())
}

/// `asked` holds the notes on the way here, for one that leads back to
/// itself to end with what it published.
fn follow(item: [u8; 16], gate: Gate<'_>, asked: &mut Vec<[u8; 16]>) -> Option<Vec<Listed>> {
    let published = PUBLISHED
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()?
        .get(&item)?
        .clone();
    let Some(text) = published
        .linked
        .filter(|_| asked.len() < LONGEST_CHAIN && !asked.contains(&item))
    else {
        return Some(published.values);
    };
    asked.push(item);
    let mut document = Document::parse(&text);
    let mut outside = Outside::default();
    for key in document.outside_keys() {
        let Some(from) = item_of(&key) else {
            continue;
        };
        if let Some(values) = follow(from, gate, asked) {
            let offered = OutsideDocument {
                values,
                ..OutsideDocument::default()
            };
            outside.insert(key, gate(item, from, offered));
        }
    }
    asked.pop();
    document.settle(Some(&outside));
    Some(document.values())
}

#[cfg(test)]
mod tests {
    use freya_markdown_editor::document::{Atom, Block, Calculation, Expr, Source};

    use super::*;

    fn note(item: u8, markdown: &str) {
        publish([item; 16], &Document::parse(markdown), markdown);
    }

    fn total(item: u8) -> Option<String> {
        of([item; 16], &|_, _, all| all)?
            .first()
            .map(|listed| listed.text.clone())
    }

    /// The text of a note whose one result doubles the first value of
    /// note `from`.
    fn doubles(from: u8) -> String {
        let value = of([from; 16], &|_, _, all| all)
            .expect("published")
            .remove(0);
        let value = value.reference().from_source(Some(Source {
            key: key_of([from; 16]),
            title: "Otra".to_owned(),
        }));
        let formula = Expr::parse(&format!("{{{value}}} * 2")).expect("formula");
        let mut result = Calculation::new(&formula);
        result.name = Some("Doble".to_owned());
        let mut document = Document::from(vec![Block::paragraph("")]);
        let target = document.targets()[0];
        document
            .inline_mut(target)
            .expect("text")
            .insert_atom(0, Atom::Result(Box::new(result)));
        document.to_markdown(freya_markdown_editor::markdown::Dialect::default())
    }

    #[test]
    fn a_value_is_followed_through_the_notes_that_use_one_another() {
        let first = "| a | b |\n|---|---|\n| x | 10 |\n|  | 10 |\n\n<!-- notein:table\ncalc: b = sum\n-->\n";
        note(1, first);
        note(2, &doubles(1));
        note(3, &doubles(2));
        assert_eq!(total(3).as_deref(), Some("40"));

        let told = changes();
        note(1, &first.replace("| x | 10 |", "| x | 15 |"));
        assert!(told.try_recv().is_ok());
        assert_eq!(total(3).as_deref(), Some("60"));

        // What note 2 may not see of note 1 does not get out through it.
        let gate: Gate<'_> = &|asking, _, all| {
            if asking == [2; 16] {
                OutsideDocument {
                    values: Vec::new(),
                    partial: true,
                    ..all
                }
            } else {
                all
            }
        };
        let held = of([3; 16], gate).expect("published");
        assert_eq!(held[0].text, "40");
    }
}
