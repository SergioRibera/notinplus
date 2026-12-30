//! Pieces of the shell's own interface a face can use, so a plugin's
//! text reads and edits like every other text in NotIn Plus.
//!
//! They live on the UI thread: [`HostUi`] is handed to faces in their
//! [`FaceContext`](crate::face::FaceContext) and is not `Send`.

use std::borrow::Cow;
use std::rc::Rc;

use bytes::Bytes;
use freya_markdown_editor::prelude::{EditorTheme, MarkdownEditor};
use freya_markdown_editor::{ColorChooser, SoftKeyboard};

use crate::bookmark::SourceRef;
use crate::doc::DocId;

/// Shared handle to the shell's interface. Cheap to clone.
pub type Ui = Rc<dyn HostUi>;

/// A button of the selection bar only one kind has: label, icon and
/// what it does ("Marcador" in PDFs).
pub type SelectionExtra = (Cow<'static, str>, Bytes, Rc<dyn Fn()>);

/// The bar over a text selection: five highlighters, a note, copy as
/// reference and send to the notebook.
#[derive(Clone)]
pub struct SelectionMenu {
    /// Window point the selection ends at; the bar floats above it.
    pub at: (f32, f32),
    /// Index of the highlighter already on the selection, among the
    /// palette's `highlighters`.
    pub active: Option<usize>,
    /// Highlight with one of the inks (`None` removes it).
    pub on_color: Rc<dyn Fn(Option<[u8; 3]>)>,
    /// Open the annotation for the selection; `None` hides Nota.
    pub on_note: Option<Rc<dyn Fn()>>,
    /// The place as a reference, for Al cuaderno.
    pub reference: Option<SourceRef>,
    /// The document the selection is in, for Al cuaderno.
    pub document: Option<DocId>,
    pub extra: Vec<SelectionExtra>,
    /// What the bar says it works on ("3 versículos").
    pub caption: Option<String>,
    /// The selection grows and shrinks while the bar shows: the bar docks
    /// at the bottom, taps outside it reach the document, and only its
    /// close button dismisses it. Showing the bar again replaces it.
    pub sticky: bool,
    /// The bar went away without an action.
    pub on_dismiss: Rc<dyn Fn()>,
}

impl PartialEq for SelectionMenu {
    fn eq(&self, other: &Self) -> bool {
        self.at == other.at && self.active == other.active && self.caption == other.caption
    }
}

impl std::fmt::Debug for SelectionMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SelectionMenu")
            .field("at", &self.at)
            .finish_non_exhaustive()
    }
}

/// The shell's interface, as faces use it.
pub trait HostUi {
    /// Set `editor` up as every editor in NotIn Plus: the theme, reference
    /// chips for `notein://` links, the `/ref` suggestions, links that
    /// open through the shell and the user's markdown-marks setting.
    fn editor(&self, editor: MarkdownEditor) -> MarkdownEditor;

    /// [`Self::editor`] for the body of `doc`: images it links live with
    /// the document, and people can add or replace them.
    fn editor_for(&self, editor: MarkdownEditor, _doc: DocId) -> MarkdownEditor {
        self.editor(editor)
    }

    /// The editor theme of the active palette, for toolbars.
    fn editor_theme(&self) -> EditorTheme;

    /// What a formatting bar shows to choose a colour (see
    /// `MarkdownToolbar::colors`): every colour, the ones used lately and
    /// a word about the ones hard to read. `None` leaves the bar with the
    /// palette of its theme.
    fn color_chooser(&self) -> Option<ColorChooser> {
        None
    }

    /// The soft keyboard, for a formatting bar that shares its place with
    /// it (see `CompactToolbar::keyboard`). `None` where people write with
    /// a keyboard of their own.
    fn soft_keyboard(&self) -> Option<SoftKeyboard> {
        None
    }

    /// Show the selection bar.
    fn selection(&self, menu: SelectionMenu);

    /// Take a sticky selection bar away, as when its selection emptied.
    fn close_selection(&self) {}

    /// Offer to cite `target` elsewhere, from a button at `at` (window
    /// coordinates `(x, y, width, height)`): the host's menu picks how (a live quote when the kind
    /// quotes, a reference chip, a fixed copy) and copies it for pasting
    /// into any note or canvas box.
    fn cite(&self, _target: SourceRef, _at: (f32, f32, f32, f32)) {}
}
