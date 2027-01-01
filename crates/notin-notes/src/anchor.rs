//! Payload of a reference into a note.

use wincode::{SchemaRead, SchemaWrite};

/// What a heading named after a highlight starts with. No slug holds a
/// colon, and an app from before highlights had names reads it as a
/// heading that is gone, so the reference still opens the note there.
const HIGHLIGHT: &str = "mark:";

/// The same for a value formulas use.
const VALUE: &str = "value:";

/// Where a reference into a note points: the note itself, one of its
/// headings by its [`freya_markdown_editor::document::Document::outline`]
/// slug, or a highlight by its name.
#[derive(Clone, Debug, Default, PartialEq, Eq, SchemaWrite, SchemaRead)]
pub struct NoteAnchor {
    pub heading: Option<String>,
}

impl NoteAnchor {
    #[must_use]
    pub fn heading(slug: impl Into<String>) -> Self {
        Self {
            heading: Some(slug.into()),
        }
    }

    /// The highlight called `name`.
    #[must_use]
    pub fn highlight(name: &str) -> Self {
        Self::heading(format!("{HIGHLIGHT}{name}"))
    }

    /// Name of the highlight it points at, if it does.
    #[must_use]
    pub fn highlight_name(&self) -> Option<&str> {
        self.heading.as_deref()?.strip_prefix(HIGHLIGHT)
    }

    /// The value formulas know as `id`.
    #[must_use]
    pub fn value(id: &str) -> Self {
        Self::heading(format!("{VALUE}{id}"))
    }

    /// The value it points at, if it does.
    #[must_use]
    pub fn value_id(&self) -> Option<&str> {
        self.heading.as_deref()?.strip_prefix(VALUE)
    }

    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        notin_sdk::Payload::to_bytes(self)
    }

    /// `None` for bytes that are not a note anchor.
    #[must_use]
    #[cfg_attr(feature = "sismo", sismo::function("notes::anchor_decode"))]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        notin_sdk::decode_bounded(bytes, 64 << 10).ok()
    }
}

#[cfg(test)]
mod forged {
    use super::NoteAnchor;

    #[test]
    fn a_forged_length_is_no_anchor() {
        let forged = [1, 253, 255, 255, 255, 255, 255, 255, 255, 255];
        assert!(NoteAnchor::decode(&forged).is_none());
    }
}
