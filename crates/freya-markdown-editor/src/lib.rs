#![doc = include_str!("../README.md")]
//!
//! - [`document`]: the editable model (blocks, inline marks, atoms).
//! - [`markdown`]: `CommonMark` + GFM + extensions parsing and writing, in a
//!   rich and a portable dialect.
//! - [`MarkdownEditor`]: the component, editable or read only.
//! - [`EditorController`]: shared state and commands for toolbars and
//!   integrations.
//! - [`Decorator`]: hooks to map links, text patterns, code blocks and
//!   images to custom visuals.
//! - `MarkdownToolbar` (feature `toolbar`): a ready made formatting bar.

notin_i18n::catalog!();

mod controller;
mod decorator;
pub mod document;
mod editor;
mod labels;
mod ledger;
pub mod markdown;
mod picture;
mod popup;
mod profile;
mod table_width;
mod tap;
mod theme;
#[cfg(feature = "toolbar")]
mod toolbar;

pub use controller::{
    ActiveFormat, AtomSlot, EditorController, FoundText, ImagePicker, ImageRequest, OuterHistory,
    RemoteCaret, Selection, TextPosition, use_editor_controller, use_editor_controller_with,
};
pub use decorator::{
    CodeContext, Decorator, Decorators, EmbedContext, ImageContext, MathContext, PrefixTokens,
    SchemeEmbed, SpanStyle, TextMatch, TransclusionContext,
};
pub use editor::{
    BlockShell, BlockSuggestions, InputContext, MarkdownEditor, Suggestion, SuggestionAction,
    SuggestionGroup, SuggestionRun, SuggestionSource, SuggestionWays,
};
pub use labels::{Label, Labels};
pub use ledger::{Ledger, LedgerDocument, LedgerPin};
pub use picture::MarkdownPicture;
pub use popup::PopupReporter;
pub use theme::{EditorColors, EditorTheme, TINT_SECONDARY_ALPHA};
#[cfg(feature = "toolbar")]
pub use toolbar::{
    ColorChooser, ColorRequest, ColorUse, CompactPanels, CompactToolbar, Highlighter,
    MarkdownToolbar, SoftKeyboard, color_palette, use_compact_panels,
};

/// Everything needed to embed an editor.
pub mod prelude {
    pub use crate::document::{
        Align, Atom, BlockId, BlockKind, BlockType, CalloutKind, Document, HeadingLevel, Inline,
        Link, ListKind, MarkFamily, MarkKind, Rgba, Transclusion,
    };
    pub use crate::markdown::{Dialect, Extensions, ParseOptions};
    #[cfg(feature = "toolbar")]
    pub use crate::toolbar::{
        ColorChooser, ColorRequest, ColorUse, CompactPanels, CompactToolbar, Highlighter,
        MarkdownToolbar, SoftKeyboard, color_palette, use_compact_panels,
    };
    pub use crate::{
        ActiveFormat, AtomSlot, BlockShell, BlockSuggestions, CodeContext, Decorator, Decorators,
        EditorColors, EditorController, EditorTheme, EmbedContext, FoundText, ImageContext,
        ImagePicker, ImageRequest, InputContext, Label, Labels, Ledger, LedgerDocument, LedgerPin,
        MarkdownEditor, MarkdownPicture, MathContext, OuterHistory, PopupReporter, PrefixTokens,
        RemoteCaret, SchemeEmbed, Selection, SpanStyle, Suggestion, SuggestionAction,
        SuggestionGroup, SuggestionRun, SuggestionSource, SuggestionWays, TextMatch, TextPosition,
        TransclusionContext, use_editor_controller, use_editor_controller_with,
    };
}
