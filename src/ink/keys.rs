//! The keyboard over a canvas.

use std::sync::{Arc, Mutex};

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::ModalController;

use super::menus::Fit;
use super::{Tool, clipboard};
use crate::canvas::{Board, InputMode, lock};
use crate::library::ItemId;

/// Screen pixels an arrow moves the selection, and with Shift.
const NUDGE: f32 = 1.0;
const LONG_NUDGE: f32 = 10.0;

const TOOLS: [Tool; 8] = [
    Tool::Select,
    Tool::Write,
    Tool::Highlighter,
    Tool::Eraser,
    Tool::Shape,
    Tool::Text,
    Tool::Image,
    Tool::Point,
];

/// How a key pressed with Ctrl (Cmd on Apple) is written.
pub(super) fn ctrl(key: &str) -> String {
    if cfg!(any(target_os = "macos", target_os = "ios")) {
        format!("\u{2318} {key}")
    } else {
        tr!("ink-key-ctrl", "key" => key)
    }
}

/// How a key pressed with Shift is written.
pub(super) fn shift(key: &str) -> String {
    tr!("ink-key-shift", "key" => key)
}

/// Takes the keys of the focused canvas.
#[derive(Clone)]
pub(super) struct Keys {
    pub(super) board: Arc<Mutex<Board>>,
    pub(super) item: Option<ItemId>,
    /// Whether the bar that looks for words is open.
    pub(super) find: State<bool>,
}

impl PartialEq for Keys {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.board, &other.board) && self.item == other.item
    }
}

/// Whether some field has the keyboard.
fn typing() -> bool {
    let role = Platform::get()
        .current_window()
        .focused_accessibility_node
        .peek()
        .role();
    matches!(
        role,
        AccessibilityRole::TextInput
            | AccessibilityRole::MultilineTextInput
            | AccessibilityRole::SearchInput
    )
}

impl Keys {
    /// Ctrl, Shift and Space change what the pointer does while they are
    /// down.
    fn held(&self, e: &KeyboardEventData, down: bool) {
        let ctrl = match e.key {
            Key::Named(NamedKey::Control | NamedKey::Meta) => down,
            _ => e.modifiers.ctrl() || e.modifiers.meta(),
        };
        let shift = match e.key {
            Key::Named(NamedKey::Shift) => down,
            _ => e.modifiers.shift(),
        };
        let mut board = lock(&self.board);
        board.hold_keys(ctrl, shift);
        if is_space(e) && !down {
            board.set_pan_hold(false);
        }
    }

    fn up(&self, e: &KeyboardEventData) {
        self.held(e, false);
        // The editor keeps the press of Escape, to close its menus or to
        // let the keyboard go; once it did the latter, the text is done.
        if e.key == Key::Named(NamedKey::Escape) && !typing() {
            let mut board = lock(&self.board);
            if board.text_session().is_some() {
                board.end_text_session();
            }
        }
    }

    fn down(&self, e: &Event<KeyboardEventData>) {
        self.held(e, true);
        if ModalController::get().depth() > 0 {
            return;
        }
        let writing = lock(&self.board).text_session().is_some();
        if writing || typing() {
            if writing && e.key == Key::Named(NamedKey::Escape) {
                lock(&self.board).end_text_session();
            }
            return;
        }
        let command = e.modifiers.ctrl() || e.modifiers.meta();
        let handled = if command {
            self.command(e)
        } else {
            self.plain(e)
        };
        if handled {
            e.stop_propagation();
        }
    }

    fn command(&self, e: &KeyboardEventData) -> bool {
        if matches!(e.code, Code::Digit0 | Code::Numpad0) {
            Fit::Real.run(&self.board);
            return true;
        }
        let Key::Character(c) = &e.key else {
            return false;
        };
        match c.to_lowercase().as_str() {
            "c" => {
                clipboard::copy(&self.board, self.item);
            }
            "x" => clipboard::cut(&self.board, self.item),
            "v" => clipboard::paste(&self.board, self.item, None),
            "d" => lock(&self.board).selection_duplicate(),
            "a" => lock(&self.board).select_all(),
            // Over a PDF the words are the page's.
            "f" if lock(&self.board).cites_places() => {
                let mut find = self.find;
                find.set_if_modified(true);
            }
            _ => return false,
        }
        true
    }

    fn plain(&self, e: &KeyboardEventData) -> bool {
        if is_space(e) {
            lock(&self.board).set_pan_hold(true);
            return true;
        }
        if e.modifiers.shift() {
            match e.code {
                Code::Digit1 | Code::Numpad1 => {
                    Fit::All.run(&self.board);
                    return true;
                }
                Code::Digit2 | Code::Numpad2 => {
                    Fit::Selection.run(&self.board);
                    return true;
                }
                _ => {}
            }
        }
        let step = if e.modifiers.shift() {
            LONG_NUDGE
        } else {
            NUDGE
        };
        match &e.key {
            Key::Named(NamedKey::Delete | NamedKey::Backspace) => {
                let mut board = lock(&self.board);
                match board.picked_place() {
                    Some(place) => {
                        board.delete_place(place);
                    }
                    None => board.selection_delete(),
                }
            }
            Key::Named(NamedKey::Escape) => return self.escape(),
            Key::Named(NamedKey::ArrowLeft) => lock(&self.board).nudge_selection(-step, 0.0),
            Key::Named(NamedKey::ArrowRight) => lock(&self.board).nudge_selection(step, 0.0),
            Key::Named(NamedKey::ArrowUp) => lock(&self.board).nudge_selection(0.0, -step),
            Key::Named(NamedKey::ArrowDown) => lock(&self.board).nudge_selection(0.0, step),
            Key::Character(c) => return self.pick(c),
            Key::Named(_) => return false,
        }
        true
    }

    /// Drop what is going on, then the selection, then the tool. `false`
    /// when there was nothing to leave, so the key goes on.
    #[expect(
        clippy::significant_drop_tightening,
        reason = "one decision over one state of the board"
    )]
    fn escape(&self) -> bool {
        let mut board = lock(&self.board);
        if board.press_pointer().is_some() {
            board.press_abort();
        } else if board.selection().is_some() || board.picked_place().is_some() {
            board.clear_selection();
        } else if board.leave_passing_tool() {
            // Back to the tool that was chosen.
        } else if board.input_mode() != InputMode::Lasso && !board.is_read_only() {
            board.set_input_mode(InputMode::Lasso);
        } else {
            return false;
        }
        true
    }

    fn pick(&self, key: &str) -> bool {
        let mut chars = key.chars();
        let (Some(key), None) = (chars.next(), chars.next()) else {
            return false;
        };
        let key = key.to_ascii_lowercase();
        let Some(tool) = TOOLS.into_iter().find(|tool| tool.key() == Some(key)) else {
            return false;
        };
        if lock(&self.board).is_read_only() {
            return false;
        }
        tool.activate(&self.board, self.item);
        true
    }
}

fn is_space(e: &KeyboardEventData) -> bool {
    e.code == Code::Space || matches!(&e.key, Key::Character(c) if c == " ")
}

impl Component for Keys {
    #[sismo::function("ink::keys_render")]
    fn render(&self) -> impl IntoElement {
        let (down, up, gone) = (self.clone(), self.clone(), self.clone());
        let board = Arc::clone(&self.board);
        use_side_effect(move || {
            if !*Platform::get().current_window().is_app_focused.read() {
                lock(&board).unattended();
            }
        });
        use_drop(move || {
            let mut board = lock(&gone.board);
            board.hold_keys(false, false);
            board.set_pan_hold(false);
        });
        rect()
            .on_global_key_down(move |e: Event<KeyboardEventData>| down.down(&e))
            .on_global_key_up(move |e: Event<KeyboardEventData>| up.up(&e))
    }
}
