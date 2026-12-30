//! The pieces of the shell's interface plugins get to use.

use std::rc::Rc;

use freya::prelude::Area;
use freya_markdown_editor::prelude::{EditorTheme, MarkdownEditor};
use freya_markdown_editor::{ColorChooser, SoftKeyboard};
use notin_plugin::bookmark::SourceRef;
use notin_plugin::doc::DocId;
use notin_plugin::ui::{HostUi, SelectionMenu, Ui};

use crate::library::model::ItemId;

/// The shell's [`HostUi`].
#[derive(Debug, Default)]
pub struct ShellUi;

impl HostUi for ShellUi {
    fn editor(&self, editor: MarkdownEditor) -> MarkdownEditor {
        crate::editor::configure(editor)
    }

    fn editor_for(&self, editor: MarkdownEditor, doc: DocId) -> MarkdownEditor {
        crate::editor::configure_for(editor, ItemId(doc.0))
    }

    fn editor_theme(&self) -> EditorTheme {
        crate::editor::theme(&notin_ui_kit::palette())
    }

    fn color_chooser(&self) -> Option<ColorChooser> {
        Some(crate::colors::chooser())
    }

    fn soft_keyboard(&self) -> Option<SoftKeyboard> {
        crate::soft_keyboard::exists()
            .then(|| SoftKeyboard::new(crate::soft_keyboard::show_soon, crate::soft_keyboard::hide))
    }

    fn selection(&self, menu: SelectionMenu) {
        crate::selection::show(menu);
    }

    fn close_selection(&self) {
        crate::selection::close_sticky();
    }

    fn cite(&self, target: SourceRef, (x, y, width, height): (f32, f32, f32, f32)) {
        crate::cite::open(target, Area::new((x, y).into(), (width, height).into()));
    }
}

/// The handle faces receive.
#[must_use]
#[sismo::function("plugins::ui_handle")]
pub fn handle() -> Ui {
    Rc::new(ShellUi)
}
