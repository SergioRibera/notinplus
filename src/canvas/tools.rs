//! Picking tools, and the stylus shortcut that flips between two.

use std::time::{Duration, Instant};

use super::{Board, InputMode};
use crate::brush::{BrushKind, BrushPreset, ShapeMode};
use crate::settings::PenDoubleTap;

/// A stylus shortcut this recent came from the button now held.
const SHORTCUT_IS_THE_BUTTON: Duration = Duration::from_secs(3);

/// The tool whose colour `kind` paints with: every figure shares one, and
/// the eraser has none.
const fn colour_slot(kind: BrushKind) -> Option<BrushKind> {
    match kind {
        BrushKind::Eraser => None,
        BrushKind::Shape(_) => Some(BrushKind::Shape(ShapeMode::Line)),
        kind => Some(kind),
    }
}

/// Brushes the buttons that hold several go back to.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct LastUsed {
    writing: Option<BrushPreset>,
    shape: Option<BrushPreset>,
}

/// The tool in use before the stylus shortcut changed it.
#[derive(Clone, Copy, Debug)]
pub(super) struct BeforeShortcut {
    at: Instant,
    preset: BrushPreset,
    previous: Option<BrushPreset>,
    mode: InputMode,
}

impl Board {
    /// The last colour picked for `kind`.
    pub(super) fn tool_color(&self, kind: BrushKind) -> Option<[u8; 4]> {
        self.tool_colors.get(&colour_slot(kind)?).copied()
    }

    pub(super) fn remember_tool_color(&mut self, kind: BrushKind, color: [u8; 4]) {
        if let Some(slot) = colour_slot(kind) {
            self.tool_colors.insert(slot, color);
        }
    }

    /// The colours picked for each tool, to keep them across runs.
    #[must_use]
    pub const fn tool_colors(&self) -> &std::collections::HashMap<BrushKind, [u8; 4]> {
        &self.tool_colors
    }

    /// Bring back the colours picked for each tool.
    pub fn set_tool_colors(&mut self, colors: impl IntoIterator<Item = (BrushKind, [u8; 4])>) {
        self.tool_colors = colors
            .into_iter()
            .filter_map(|(kind, color)| Some((colour_slot(kind)?, color)))
            .collect();
    }

    /// The brush writing goes on with: the last one of the three used.
    #[must_use]
    pub const fn writing_brush(&self) -> BrushPreset {
        match self.last_used.writing {
            Some(preset) => preset,
            None => BrushPreset::pen(),
        }
    }

    /// The last figure drawn.
    #[must_use]
    pub fn shape_brush(&self) -> BrushPreset {
        self.last_used
            .shape
            .unwrap_or_else(|| BrushPreset::shape(ShapeMode::Line))
    }

    /// Keep `preset` as the one its button goes back to.
    pub(super) const fn remember_brush(&mut self, preset: BrushPreset) {
        match preset.kind {
            BrushKind::Pen | BrushKind::Pencil | BrushKind::Marker | BrushKind::Custom(_) => {
                self.last_used.writing = Some(preset);
            }
            BrushKind::Shape(_) => self.last_used.shape = Some(preset),
            BrushKind::Highlighter | BrushKind::Eraser => {}
        }
    }

    /// Switch to `preset`, remembering the tool it replaces so the
    /// stylus shortcut can come back to it. Leaves lasso and text.
    #[sismo::function("tools::choose_preset")]
    pub fn choose_preset(&mut self, preset: BrushPreset) {
        self.let_go_of_held_tool();
        self.clear_selection();
        let current = *self.current_preset();
        if current.kind != preset.kind {
            self.previous_preset = Some(current);
        }
        self.set_current_preset(preset);
        if matches!(
            self.input_mode(),
            InputMode::Lasso | InputMode::Text | InputMode::Point
        ) {
            self.set_input_mode(InputMode::Draw);
        }
        self.notify();
    }

    /// The tool before the current one.
    #[must_use]
    pub const fn previous_preset(&self) -> Option<BrushPreset> {
        self.previous_preset
    }

    /// Run the stylus shortcut.
    #[sismo::function("tools::pen_shortcut")]
    pub fn pen_shortcut(&mut self, action: PenDoubleTap) {
        self.before_shortcut = Some(BeforeShortcut {
            at: Instant::now(),
            preset: self.current_preset,
            previous: self.previous_preset,
            mode: self.own_tool().mode,
        });
        match action {
            PenDoubleTap::Nothing => {}
            PenDoubleTap::Eraser => {
                if self.current_preset().kind == BrushKind::Eraser {
                    let back = self.previous_preset.unwrap_or_else(BrushPreset::pen);
                    self.choose_preset(back);
                } else {
                    self.choose_preset(BrushPreset::eraser());
                }
            }
            PenDoubleTap::LastBrush => {
                if let Some(back) = self.previous_preset {
                    self.choose_preset(back);
                }
            }
        }
    }
    /// The side button is held to select: where pressing it also runs the
    /// stylus shortcut, that was not what it was pressed for.
    pub(super) fn take_back_shortcut(&mut self) {
        if let Some(before) = self.before_shortcut.take()
            && before.at.elapsed() < SHORTCUT_IS_THE_BUTTON
        {
            self.set_current_preset(before.preset);
            self.set_input_mode(before.mode);
            self.previous_preset = before.previous;
        }
    }
}
