//! How each note and collection was before another app changed it, so the person can go
//! back to it.
//!
//! One copy for each, from before the first change. It lasts
//! [`KEPT_FOR`], and goes when the person goes back to it or says they do
//! not need it. It stays on this device.

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use notin_plugin::Payload as _;

use crate::collections::{self, Collection};
use crate::library::{ItemId, LibraryData, bodies};
use crate::note_text::NoteText;

const KEPT_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// What a document held.
#[istmo::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Was {
    /// The Markdown of a note.
    Note(String),
    /// What a collection keeps beside its document.
    Collection(Vec<u8>),
}

/// A document before the first change.
#[istmo::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Before {
    /// The app that made it, by the name it gives itself.
    pub(crate) client: String,
    /// When, in Unix milliseconds.
    pub(crate) at: u64,
    was: Was,
}

fn path(item: ItemId) -> PathBuf {
    bodies::item_root(item).join(bodies::BEFORE_APPS)
}

impl Before {
    fn of(item: ItemId) -> Option<Self> {
        let bytes = std::fs::read(path(item)).ok()?;
        let kept: Self = notin_plugin::decode(&bytes)
            .inspect_err(|err| tracing::warn!("{item} before other apps: {err}"))
            .ok()?;
        let age = crate::library::now_millis().saturating_sub(kept.at);
        (u128::from(age) < KEPT_FOR.as_millis()).then_some(kept)
    }
}

/// Keeps `was` when nothing older is kept for `item`. Whether it did.
///
/// # Errors
///
/// When it cannot be written: then the document should stay as it is.
pub(super) fn keep(item: ItemId, client: &str, was: Was) -> io::Result<bool> {
    if Before::of(item).is_some() {
        return Ok(false);
    }
    let kept = Before {
        client: client.to_owned(),
        at: crate::library::now_millis(),
        was,
    };
    let bytes = notin_plugin::encode(&kept)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    crate::persist::write_atomic(&path(item), &bytes)?;
    Ok(true)
}

/// Each document that other apps changed lately, the last one first.
pub(crate) fn all(data: &LibraryData) -> Vec<(ItemId, String, Before)> {
    let mut found: Vec<_> = data
        .live_items()
        .filter(|item| item.kind.is(notin_notes::KIND_ID) || item.kind.is(crate::collections::KIND))
        .filter_map(|item| Some((item.id, item.name.clone(), Before::of(item.id)?)))
        .collect();
    found.sort_by_key(|(_, _, before)| std::cmp::Reverse(before.at));
    found
}

/// Puts `item` back as it was. `false` when nothing is kept or this person
/// may only look at it.
pub(crate) fn restore(item: ItemId) -> bool {
    let Some(before) = Before::of(item).filter(|_| crate::sync::can_edit(item)) else {
        return false;
    };
    match before.was {
        Was::Note(markdown) => NoteText::of(item).write(&markdown),
        Was::Collection(bytes) => {
            let Ok(was) = Collection::from_bytes(&bytes) else {
                return false;
            };
            collections::edit(item, |held| *held = was);
        }
    }
    forget(item);
    true
}

/// The person keeps `item` as it is.
pub(crate) fn forget(item: ItemId) {
    if let Err(err) = std::fs::remove_file(path(item))
        && err.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!("{item} before other apps: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::{NoteText, Was, collections, keep, restore};
    use crate::library::ItemId;
    use notin_plugin::Payload as _;

    #[test]
    fn a_note_goes_back_to_before_the_first_change() {
        crate::paths::sandbox();
        let item = ItemId::new_v4();
        NoteText::of(item).write("mine");
        for text in ["theirs", "theirs again"] {
            let was = NoteText::of(item).text();
            keep(item, "agent", Was::Note(was)).unwrap();
            NoteText::of(item).write(text);
        }
        assert_eq!(NoteText::of(item).text(), "theirs again");
        assert!(restore(item));
        assert_eq!(NoteText::of(item).text(), "mine");
        assert!(!restore(item), "it goes back once");
    }

    #[test]
    fn a_collection_goes_back_to_before_the_first_change() {
        crate::paths::sandbox();
        let item = ItemId::new_v4();
        collections::edit(item, |held| {
            held.topic_named("mine", 1);
        });
        for topic in ["theirs", "theirs again"] {
            let was = collections::get(item).to_bytes();
            keep(item, "agent", Was::Collection(was)).unwrap();
            collections::edit(item, |held| {
                held.topic_named(topic, 2);
            });
        }
        assert_eq!(collections::get(item).topics.len(), 3);
        assert!(restore(item));
        let held = collections::get(item);
        assert_eq!(held.topics.len(), 1);
        assert_eq!(held.topics[0].name, "mine");
    }
}
