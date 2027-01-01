//! Reading and writing the text of a note that may not be on screen.

use std::sync::Arc;

use notin_notes::kind::NoteContent;
use notin_plugin::face::RawStore as _;
use notin_plugin::services::TextBody as _;

use crate::library::ItemId;
use crate::plugins::body::SharedBody;
use crate::plugins::content::SnapshotStore;
use crate::sync::open_docs;

/// The text of a note, in the copy that an open tab and the other devices
/// share.
pub(crate) struct NoteText {
    item: ItemId,
    body: Arc<SharedBody>,
}

impl NoteText {
    pub(crate) fn of(item: ItemId) -> Self {
        let body = SharedBody::open(item);
        Self { item, body }
    }

    pub(crate) fn text(&self) -> String {
        let text = self.body.text();
        if text.is_empty() {
            // A note that was never opened has only its stored content.
            SnapshotStore::new(self.item, notin_notes::KIND_ID)
                .load()
                .map(|bytes| NoteContent::markdown_of(&bytes))
                .unwrap_or_default()
        } else {
            text
        }
    }

    /// Replaces the text; what others type meanwhile stays.
    pub(crate) fn write(&self, markdown: &str) {
        if self.body.text().is_empty() {
            let stored = self.text();
            if !stored.is_empty() {
                self.body.set(&stored);
            }
        }
        if self.body.set(markdown) {
            SnapshotStore::new(self.item, notin_notes::KIND_ID).save(NoteContent::encode(markdown));
            open_docs::notify(self.item);
        }
    }
}
