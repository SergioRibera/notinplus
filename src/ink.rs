//! What floats over a canvas: the bar with every tool, the popovers that
//! tune them, the bar over a selection, the layers, the zoom and the
//! menus, and the keys that reach all of it.

use std::sync::{Arc, Mutex};

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{Icon, tokens};

use crate::brush::{BrushKind, BrushPreset};
use crate::canvas::{Board, Bounds, InputMode, Picked, lock};
use crate::library::ItemId;
use crate::ui_mask::MaskSlot;

mod brush;
pub(crate) mod choose;
pub(crate) mod clipboard;
mod dock;
mod find;
mod keys;
mod layers;
mod menus;
mod places;
mod selection;

pub use menus::sheet_menu;
pub use places::{AskedPlace, hidden_in, link, remember_hidden};

/// Ink colours one tap away, as the design sets them.
const INKS: [[u8; 4]; 6] = [
    [0x26, 0x25, 0x2A, 0xFF],
    [0x2C, 0x3A, 0xA8, 0xFF],
    [0xC8, 0x39, 0x2B, 0xFF],
    [0x2E, 0x8A, 0x57, 0xFF],
    [0xE0, 0xA8, 0x45, 0xFF],
    [0x7A, 0x55, 0xB5, 0xFF],
];

/// Highlighter inks (the theme's five markers).
const MARKERS: [[u8; 4]; 5] = [
    [0xF2, 0xD5, 0x6B, 0xFF],
    [0x9B, 0xD6, 0x7C, 0xFF],
    [0xF2, 0x9B, 0xB0, 0xFF],
    [0x7F, 0xC4, 0xF0, 0xFF],
    [0xB7, 0x9C, 0xF2, 0xFF],
];

const fn color(rgba: [u8; 4]) -> Color {
    Color::from_argb(rgba[3], rgba[0], rgba[1], rgba[2])
}

/// A tool of the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    /// The pen, the pencil and the marker.
    Write,
    Highlighter,
    Eraser,
    Shape,
    Text,
    /// Puts a picture on the canvas.
    Image,
    Point,
    /// Selects the text of the PDF.
    PdfText,
}

impl Tool {
    /// The tool `board` is using.
    #[must_use]
    pub const fn of(board: &Board) -> Self {
        match board.input_mode() {
            InputMode::Lasso => Self::Select,
            InputMode::Text => Self::Text,
            InputMode::Point => Self::Point,
            InputMode::Select => Self::PdfText,
            InputMode::Draw | InputMode::Pan => match board.current_kind() {
                BrushKind::Highlighter => Self::Highlighter,
                BrushKind::Eraser => Self::Eraser,
                BrushKind::Shape(_) => Self::Shape,
                BrushKind::Pen | BrushKind::Pencil | BrushKind::Marker | BrushKind::Custom(_) => {
                    Self::Write
                }
            },
        }
    }

    fn icon(self) -> Bytes {
        use freya::icons::lucide;
        match self {
            Self::Select => lucide::mouse_pointer_2(),
            Self::Write => lucide::pen_line(),
            Self::Highlighter => lucide::highlighter(),
            Self::Eraser => lucide::eraser(),
            Self::Shape => lucide::shapes(),
            Self::Text => lucide::icon_type(),
            Self::Image => lucide::image(),
            Self::Point => lucide::map_pin(),
            Self::PdfText => lucide::text_cursor_input(),
        }
    }

    fn label(self) -> String {
        match self {
            Self::Select => tr!("ink-tool-select"),
            Self::Write => tr!("ink-tool-write"),
            Self::Highlighter => tr!("ink-tool-highlighter"),
            Self::Eraser => tr!("ink-tool-eraser"),
            Self::Shape => tr!("ink-tool-shapes"),
            Self::Text => tr!("ink-tool-text"),
            Self::Image => tr!("ink-tool-image"),
            Self::Point => tr!("ink-tool-point"),
            Self::PdfText => tr!("ink-tool-pdf-text"),
        }
    }

    /// Key that picks it.
    const fn key(self) -> Option<char> {
        match self {
            Self::Select => Some('v'),
            Self::Write => Some('p'),
            Self::Highlighter => Some('r'),
            Self::Eraser => Some('e'),
            Self::Shape => Some('f'),
            Self::Text => Some('t'),
            Self::Image => Some('i'),
            Self::Point => Some('m'),
            Self::PdfText => None,
        }
    }

    /// Make this the board's tool. Pictures have none: the picker opens
    /// and what it brings lands selected.
    #[sismo::function("ink::activate_tool")]
    fn activate(self, board: &Arc<Mutex<Board>>, item: Option<ItemId>) {
        let mode = match self {
            Self::Image => {
                if let Some(item) = item {
                    crate::editor::images::ItemImages::new(item).add_to_canvas(Arc::clone(board));
                }
                return;
            }
            Self::Select => InputMode::Lasso,
            Self::Text => InputMode::Text,
            Self::Point => InputMode::Point,
            Self::PdfText => InputMode::Select,
            Self::Write | Self::Highlighter | Self::Eraser | Self::Shape => {
                let mut guard = lock(board);
                let preset = match self {
                    Self::Highlighter => BrushPreset::highlighter(),
                    Self::Eraser => BrushPreset::eraser(),
                    Self::Shape => guard.shape_brush(),
                    _ => guard.writing_brush(),
                };
                guard.choose_preset(preset);
                guard.set_input_mode(InputMode::Draw);
                drop(guard);
                return;
            }
        };
        lock(board).set_input_mode(mode);
    }

    /// Whether pressing it again opens its options.
    const fn tunable(self) -> bool {
        matches!(
            self,
            Self::Write | Self::Highlighter | Self::Eraser | Self::Shape
        )
    }
}

fn anchor(e: &Event<PressEventData>) -> Area {
    notin_ui_kit::press_anchor(e.data())
}

/// Where a popover of the bar in `bar` points: at the press, clear of the
/// bar itself.
fn beside(bar: Area, e: &Event<PressEventData>) -> Area {
    let at = anchor(e);
    if bar.height() <= 0.0 {
        return at;
    }
    Area::new(
        (at.center().x, bar.min_y()).into(),
        (1.0, bar.height()).into(),
    )
}

/// What the chrome shows of a board, read in one go so the board is free
/// again before any state is written.
#[derive(Clone, Copy, Debug, PartialEq)]
#[expect(clippy::struct_excessive_bools, reason = "independent facts")]
pub struct InkSnapshot {
    tool: Tool,
    writer: brush::Writer,
    color: [u8; 4],
    can_undo: bool,
    can_redo: bool,
    zoom: f32,
    read_only: bool,
    selection: Option<Bounds>,
    selection_color: Option<[u8; 4]>,
    picked: Option<Picked>,
    places_hidden: bool,
    pdf: bool,
}

impl InkSnapshot {
    #[must_use]
    #[sismo::function("ink::snapshot")]
    pub fn of(board: &Board) -> Self {
        // Its bar would run after the hand.
        let selection = board
            .selection_screen_bounds()
            .filter(|_| !board.dragging_selection());
        Self {
            tool: Tool::of(board),
            writer: brush::Writer::of(board.writing_brush().kind),
            color: board.current_color(),
            can_undo: board.undo_depth() > 0,
            can_redo: board.redo_depth() > 0,
            zoom: board.viewport().scale,
            read_only: board.is_read_only(),
            selection,
            selection_color: selection.and_then(|_| board.selection_color()),
            picked: board.picked_on_screen(),
            places_hidden: board.places_hidden(),
            pdf: !board.cites_places(),
        }
    }
}

/// Live state the chrome reads, kept in step with the board by its
/// redraw pump.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct InkState {
    tool: State<Tool>,
    /// The brush "Write" stands for.
    writer: State<brush::Writer>,
    color: State<[u8; 4]>,
    can_undo: State<bool>,
    can_redo: State<bool>,
    zoom: State<f32>,
    read_only: State<bool>,
    /// Selection bounds in surface pixels, while nothing drags it.
    selection: State<Option<Bounds>>,
    /// The colour all of it shares.
    selection_color: State<Option<[u8; 4]>>,
    /// The point or zone picked, while nothing drags it.
    picked: State<Option<Picked>>,
    places_hidden: State<bool>,
    /// The canvas is over a PDF: text can be selected.
    pdf: State<bool>,
}

impl std::fmt::Debug for InkState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InkState").finish_non_exhaustive()
    }
}

impl InkState {
    /// Allocate the state for one canvas.
    #[must_use]
    pub fn use_state() -> Self {
        Self {
            tool: use_state(|| Tool::Write),
            writer: use_state(|| brush::Writer::Pen),
            color: use_state(|| INKS[0]),
            can_undo: use_state(|| false),
            can_redo: use_state(|| false),
            zoom: use_state(|| 1.0),
            read_only: use_state(|| false),
            selection: use_state(|| None),
            selection_color: use_state(|| None),
            picked: use_state(|| None),
            places_hidden: use_state(|| false),
            pdf: use_state(|| false),
        }
    }

    /// Bring the reactive state to `seen`, writing only what changed.
    #[sismo::function("ink::show")]
    pub fn show(mut self, seen: InkSnapshot) {
        self.tool.set_if_modified(seen.tool);
        self.writer.set_if_modified(seen.writer);
        self.color.set_if_modified(seen.color);
        self.can_undo.set_if_modified(seen.can_undo);
        self.can_redo.set_if_modified(seen.can_redo);
        let zoomed = (seen.zoom - *self.zoom.peek()).abs() > 0.001;
        if zoomed {
            self.zoom.set(seen.zoom);
        }
        self.read_only.set_if_modified(seen.read_only);
        self.selection.set_if_modified(seen.selection);
        self.selection_color.set_if_modified(seen.selection_color);
        self.picked.set_if_modified(seen.picked);
        self.places_hidden.set_if_modified(seen.places_hidden);
        self.pdf.set_if_modified(seen.pdf);
    }

    /// Whether `seen` hides points and zones and what shows does not, or
    /// the other way round.
    #[must_use]
    pub fn hides_otherwise(self, seen: &InkSnapshot) -> Option<bool> {
        (*self.places_hidden.peek() != seen.places_hidden).then_some(seen.places_hidden)
    }
}

/// Every overlay of one canvas.
#[derive(Clone)]
pub struct Chrome {
    pub board: Arc<Mutex<Board>>,
    /// Document the canvas belongs to; scratch canvases have none.
    pub item: Option<ItemId>,
    pub state: InkState,
    pub dock_mask: MaskSlot,
    pub zoom_mask: MaskSlot,
    pub bar_mask: MaskSlot,
    pub place_mask: MaskSlot,
    /// Extra bottom offset (text toolbar while editing).
    pub lift: f32,
    /// The pane showing this canvas, when it sits in a mesa: the dock
    /// floats only in the focused pane.
    pub slot: Option<crate::library::ViewSlot>,
}

impl PartialEq for Chrome {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.board, &other.board)
            && self.item == other.item
            && self.state == other.state
            && self.lift.to_bits() == other.lift.to_bits()
    }
}

impl std::fmt::Debug for Chrome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Chrome").finish_non_exhaustive()
    }
}

impl Component for Chrome {
    #[sismo::function("ink::chrome_render")]
    fn render(&self) -> impl IntoElement {
        let settings = crate::settings::SettingsStore::get().read();
        let pen_seen = crate::pen_pump::use_pen_seen();
        let finger_draws = settings.pen.finger_draws.finger_draws(*pen_seen.read());
        lock(&self.board).set_finger_draws(finger_draws);
        let read_only = *self.state.read_only.read();
        let finding = use_state(|| false);
        let focused = self.slot.is_none_or(|slot| {
            crate::state::LibraryView::get()
                .data()
                .and_then(|d| {
                    d.workspace(slot.workspace)
                        .and_then(crate::screens::mesa::Focus::of)
                })
                .is_none_or(|focus| focus.pane == slot.pane)
        });
        rect()
            .width(Size::fill())
            .height(Size::fill())
            .position(Position::new_absolute().top(0.0).left(0.0))
            .layer(Layer::Overlay)
            .maybe_child((!read_only && focused).then(|| dock::Dock {
                board: Arc::clone(&self.board),
                item: self.item,
                state: self.state,
                mask: self.dock_mask,
                lift: self.lift,
                hand: finger_draws,
            }))
            .maybe_child(focused.then(|| keys::Keys {
                board: Arc::clone(&self.board),
                item: self.item,
                find: finding,
            }))
            .maybe_child((focused && *finding.read()).then(|| find::FindBar {
                board: Arc::clone(&self.board),
                open: finding,
            }))
            .child(selection::Actions {
                board: Arc::clone(&self.board),
                item: self.item,
                state: self.state,
                mask: self.bar_mask,
            })
            .child(places::PlaceBar {
                board: Arc::clone(&self.board),
                item: self.item,
                state: self.state,
                mask: self.place_mask,
            })
            .child(menus::Zoom {
                board: Arc::clone(&self.board),
                state: self.state,
                mask: self.zoom_mask,
                find: finding,
            })
    }
}

/// The look of what floats: the bars and the zoom.
fn floating() -> Rect {
    let p = palette();
    rect()
        .background(p.s2)
        .border(
            Border::new()
                .fill(p.line)
                .width(1.0)
                .alignment(BorderAlignment::Inner),
        )
        .shadow(Shadow::new().y(8.0).blur(24.0).color(p.shadow))
}

/// A square button of a floating bar, named on hover.
fn tile(icon: Bytes, name: String, tint: Color) -> Rect {
    rect()
        .width(Size::px(40.0))
        .height(Size::px(40.0))
        .corner_radius(tokens::radius::MD)
        .center()
        .a11y_role(AccessibilityRole::Button)
        .a11y_alt(name)
        .child(Icon::new(icon).size(20.0).color(tint))
}

/// `button` with its name showing while the mouse rests on it.
fn named(button: Rect, name: String) -> Element {
    TooltipContainer::new(Tooltip::new_text(name))
        .position(AttachedPosition::Top)
        .child(button)
        .into_element()
}

fn divider() -> Element {
    rect()
        .width(Size::px(1.0))
        .height(Size::px(24.0))
        .margin((0.0, 4.0))
        .background(palette().line)
        .into_element()
}

/// A round colour, ringed when it is the one in use.
fn round_swatch(fill: Color, on: bool, size: f32) -> Rect {
    let p = palette();
    rect()
        .width(Size::px(size))
        .height(Size::px(size))
        .corner_radius(tokens::radius::FULL)
        .background(fill)
        .border(
            Border::new()
                .fill(if on { p.t1 } else { p.line_strong })
                .width(if on { 2.0 } else { 1.0 })
                .alignment(BorderAlignment::Outer),
        )
}
