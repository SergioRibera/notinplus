//! Text boxes on the [`Board`]: the edit session, tap detection for
//! [`InputMode::Text`], hit testing and the scene the UI lays out.
//!
//! Editing happens in a [`TextSession`]. Moves, resizes, rotations and
//! typing land on the session's copy of the box; the doc only changes when
//! the session ends, in one undo entry. A box created by a tap lives only in
//! the session until then, so an abandoned empty box never reaches the doc.

use std::time::{Duration, Instant};

use super::select::Item;
use super::{Board, InputMode};
use crate::doc_op::DocOp;
use crate::image_box::ImageBox;
use crate::text_box::{TEXT_FALLBACK_HEIGHT, TEXT_MIN_WIDTH, TextBox, TextBoxId, TextFrame};

/// Longest press that still counts as a tap.
const TAP_MAX_DURATION: Duration = Duration::from_millis(300);
/// Movement (surface pixels) past which a press becomes a drag.
const TAP_SLOP_PX: f32 = 8.0;
/// Screen distance around the edited box that belongs to its handles, so a
/// tap on a handle does not end the session.
const SESSION_HANDLE_MARGIN_PX: f32 = 28.0;

/// Share of a figure's width the text written in it takes.
const FIGURE_TEXT_SHARE: f32 = 0.8;

/// A press that may still turn out to be a tap.
#[derive(Debug, Clone, Copy)]
pub(super) struct TapTrack {
    start: (f32, f32),
    at: Instant,
    moved: bool,
}

impl TapTrack {
    fn new(sx: f32, sy: f32) -> Self {
        Self {
            start: (sx, sy),
            at: Instant::now(),
            moved: false,
        }
    }

    fn update(&mut self, sx: f32, sy: f32) {
        if (sx - self.start.0).hypot(sy - self.start.1) > TAP_SLOP_PX {
            self.moved = true;
        }
    }

    fn is_tap(&self) -> bool {
        !self.moved && self.at.elapsed() <= TAP_MAX_DURATION
    }
}

/// A text box being edited.
#[derive(Debug, Clone)]
pub(super) struct TextSession {
    /// The box as the doc holds it, `None` while it is a fresh draft.
    original: Option<TextBox>,
    layer_id: u32,
    current: TextBox,
    /// Height the middle of the box stays at as it grows, when it is
    /// written in a figure (world).
    middle: Option<f32>,
}

/// Text boxes and images of one layer, as the UI lays them out above the
/// layer's strokes (images below the text boxes).
#[derive(Debug, Clone, PartialEq)]
pub struct TextLayerView {
    /// Position of the layer in paint order (`0` paints first).
    pub index: usize,
    pub opacity: f32,
    pub texts: Vec<SceneText>,
    pub images: Vec<ImageBox>,
}

/// A box to lay out, with its last measured height in world units.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneText {
    pub text: TextBox,
    pub height: f32,
}

/// Everything the UI needs to lay text boxes and images out.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextScene {
    /// Visible layers holding at least one box or image, bottom to top.
    pub layers: Vec<TextLayerView>,
    /// Box under edit, if any.
    pub editing: Option<TextBoxId>,
    /// Total layer count, so paint passes can cover the layers above the
    /// last one with text.
    pub layer_count: usize,
    /// Board is in [`InputMode::Text`]: boxes show their bounds.
    pub text_mode: bool,
}

impl TextScene {
    /// Layers holding text boxes, bottom to top. Images are painted by the
    /// board itself, so only text boxes need a slot between passes.
    pub fn text_layers(&self) -> impl Iterator<Item = &TextLayerView> {
        self.layers.iter().filter(|layer| !layer.texts.is_empty())
    }

    /// Layer index ranges painted by each canvas pass: one pass below each
    /// [`Self::text_layers`] entry, plus a last pass up to the top layer.
    #[must_use]
    #[sismo::function("canvas_text::paint_passes")]
    pub fn paint_passes(&self) -> Vec<std::ops::Range<usize>> {
        let mut passes = Vec::with_capacity(self.layers.len() + 1);
        let mut start = 0;
        for layer in self.text_layers() {
            passes.push(start..layer.index + 1);
            start = layer.index + 1;
        }
        passes.push(start..self.layer_count.max(start));
        passes
    }
}

impl Board {
    /// Enter [`InputMode::Text`], or go back to the mode used before it.
    /// Returns the new mode.
    #[sismo::function("canvas_text::toggle_mode")]
    pub fn toggle_text_mode(&mut self) -> InputMode {
        let next = if self.input_mode == InputMode::Text {
            self.mode_before_text
        } else {
            self.mode_before_text = self.input_mode;
            InputMode::Text
        };
        self.set_input_mode(next);
        next
    }

    /// Bump the counter the text UI watches, after anything that changes
    /// what [`Self::text_scene`] returns.
    pub(super) const fn touch_text_scene(&mut self) {
        self.text_rev = self.text_rev.wrapping_add(1);
    }

    /// Changes whenever [`Self::text_scene`] may return something new.
    #[must_use]
    pub const fn text_revision(&self) -> u64 {
        self.text_rev
    }

    /// Snapshot of the text boxes to lay out, with the edit session's copy
    /// in place of the stored box.
    #[must_use]
    #[sismo::function("canvas_text::scene")]
    pub fn text_scene(&self) -> TextScene {
        let session = self.text_session.as_ref();
        let layers = self
            .doc
            .layers
            .iter()
            .enumerate()
            .filter(|(_, layer)| layer.visible)
            .filter_map(|(index, layer)| {
                let scene_text = |text: &TextBox| {
                    let mut text = text.clone();
                    let height = self.text_height(text.id);
                    if let Some(by) = self.drag_of(Item::Text(text.id)) {
                        text.frame = by.text(text.frame, height);
                    }
                    SceneText { text, height }
                };
                let mut texts: Vec<SceneText> = layer
                    .texts
                    .iter()
                    .map(|text| match session {
                        Some(s) if s.current.id == text.id => scene_text(&s.current),
                        _ => scene_text(text),
                    })
                    .collect();
                if let Some(s) = session
                    && s.original.is_none()
                    && s.layer_id == layer.id
                {
                    texts.push(scene_text(&s.current));
                }
                let images = layer.images.clone();
                (!texts.is_empty() || !images.is_empty()).then(|| TextLayerView {
                    index,
                    opacity: layer.opacity.clamp(0.0, 1.0),
                    texts,
                    images,
                })
            })
            .collect();
        TextScene {
            layers,
            editing: session.map(|s| s.current.id),
            layer_count: self.doc.layers.len(),
            text_mode: self.input_mode == InputMode::Text,
        }
    }

    /// Record the laid-out height of a box, in world units. Hit testing
    /// and the edit handles use it; nothing is persisted.
    #[sismo::function("canvas_text::set_height")]
    pub fn set_text_height(&mut self, id: TextBoxId, height: f32) {
        if !height.is_finite() || height <= 0.0 {
            return;
        }
        let previous = self.text_heights.insert(id, height);
        if previous.is_none_or(|previous| (previous - height).abs() > 0.25) {
            if let Some(session) = self.text_session.as_mut()
                && session.current.id == id
                && let Some(middle) = session.middle
            {
                session.current.frame.y = height.mul_add(-0.5, middle);
            }
            if !self.dragging_selection() {
                self.settle_selection();
            }
            self.touch_text_scene();
            self.notify();
        }
    }

    pub(super) fn text_height(&self, id: TextBoxId) -> f32 {
        self.text_heights
            .get(&id)
            .copied()
            .unwrap_or(TEXT_FALLBACK_HEIGHT)
    }

    /// Topmost box under the world point, on a visible and unlocked layer.
    #[sismo::function("canvas_text::editable_at")]
    pub(super) fn editable_text_at(&self, wx: f32, wy: f32) -> Option<TextBoxId> {
        self.doc
            .layers
            .iter()
            .rev()
            .filter(|layer| layer.visible && !layer.locked)
            .flat_map(|layer| layer.texts.iter().rev())
            .find(|text| text.frame.contains(self.text_height(text.id), wx, wy, 0.0))
            .map(|text| text.id)
    }

    /// Box under edit, as currently edited.
    #[must_use]
    pub fn text_session(&self) -> Option<&TextBox> {
        self.text_session.as_ref().map(|s| &s.current)
    }

    /// Start editing a stored box.
    #[sismo::function("canvas_text::begin_edit")]
    pub fn begin_text_edit(&mut self, id: TextBoxId) {
        self.end_text_session();
        if self.is_read_only() {
            return;
        }
        let Some((layer_id, text)) = self.doc.locate_text(id) else {
            return;
        };
        let text = text.clone();
        let (_, middle) = text.frame.center(self.text_height(id));
        let centred = self.texts_share_a_middle(id, middle);
        self.text_session = Some(TextSession {
            original: Some(text.clone()),
            layer_id,
            current: text,
            middle: centred.then_some(middle),
        });
        self.touch_text_scene();
        self.notify();
    }

    /// Start a new box on the active layer with its first line centred on
    /// the world point. Ignored when the active layer is hidden or locked.
    #[sismo::function("canvas_text::begin_draft")]
    pub fn begin_text_draft(&mut self, wx: f32, wy: f32) {
        self.begin_draft(
            TextFrame::at(wx, TEXT_FALLBACK_HEIGHT.mul_add(-0.5, wy)),
            None,
        );
    }

    fn begin_draft(&mut self, frame: TextFrame, middle: Option<f32>) {
        self.end_text_session();
        if self.is_read_only() {
            return;
        }
        let Some(layer_id) = self.layer_to_edit() else {
            return;
        };
        let text = TextBox {
            id: TextBoxId::new_v4(),
            frame,
            markdown: String::new(),
            color: self.text_color.unwrap_or(crate::text_box::AUTO_TEXT_COLOR),
        };
        self.text_session = Some(TextSession {
            original: None,
            layer_id,
            current: text,
            middle,
        });
        self.touch_text_scene();
        self.notify();
    }

    /// Whether the edited box is new and goes centred in a figure.
    #[must_use]
    pub fn drafts_in_figure(&self) -> bool {
        self.text_session
            .as_ref()
            .is_some_and(|s| s.original.is_none() && s.middle.is_some())
    }

    /// Whether text box `id`, whose middle is at `middle`, sits in the
    /// middle of the figure around it.
    fn texts_share_a_middle(&self, id: TextBoxId, middle: f32) -> bool {
        let Some(text) = self.doc.text(id) else {
            return false;
        };
        let (x, y) = text.frame.center(self.text_height(id));
        self.figure_around(x, y)
            .and_then(|figure| self.figure_box(figure))
            .is_some_and(|b| (f32::midpoint(b.1, b.3) - middle).abs() < 2.0)
    }

    /// Open for writing what is at the world point: the text there, or the
    /// middle of the figure around it. `false` when there is nothing.
    #[sismo::function("canvas_text::write_at")]
    pub(super) fn write_at(&mut self, (wx, wy): (f32, f32)) -> bool {
        if self.is_read_only() {
            return false;
        }
        if let Some(id) = self.editable_text_at(wx, wy) {
            self.clear_selection();
            self.begin_text_edit(id);
            return true;
        }
        let Some(Item::Stroke(figure)) = self.item_at(wx, wy) else {
            return false;
        };
        let Some(b) = self.figure_box(figure) else {
            return false;
        };
        if let Some(id) = self.texts_inside(figure).first().copied() {
            self.clear_selection();
            self.begin_text_edit(id);
            return true;
        }
        let width = ((b.2 - b.0) * FIGURE_TEXT_SHARE).max(TEXT_MIN_WIDTH);
        let middle = f32::midpoint(b.1, b.3);
        self.clear_selection();
        self.begin_draft(
            TextFrame {
                width,
                ..TextFrame::at(
                    width.mul_add(-0.5, f32::midpoint(b.0, b.2)),
                    TEXT_FALLBACK_HEIGHT.mul_add(-0.5, middle),
                )
            },
            Some(middle),
        );
        self.text_session.is_some()
    }

    /// Whether the surface point belongs to the edited box or its handles.
    pub(super) fn on_text_session(&self, sx: f32, sy: f32) -> bool {
        let (wx, wy) = self.viewport.screen_to_world(sx, sy);
        self.text_session.as_ref().is_some_and(|session| {
            session.current.frame.contains(
                self.text_height(session.current.id),
                wx,
                wy,
                SESSION_HANDLE_MARGIN_PX / self.viewport.scale,
            )
        })
    }

    /// Keep the edited body. Does not touch the doc until the session ends.
    #[sismo::function("canvas_text::set_session_markdown")]
    pub fn set_session_markdown(&mut self, markdown: &str) {
        if let Some(session) = self.text_session.as_mut()
            && session.current.markdown != markdown
        {
            markdown.clone_into(&mut session.current.markdown);
        }
    }

    /// Colour of the edited box's text, `None` to follow the theme.
    #[sismo::function("canvas_text::set_session_color")]
    pub fn set_session_text_color(&mut self, color: Option<[u8; 4]>) {
        let Some(session) = self.text_session.as_mut() else {
            return;
        };
        let color = color.unwrap_or(crate::text_box::AUTO_TEXT_COLOR);
        if session.current.color == color {
            return;
        }
        session.current.color = color;
        // The next box on this canvas starts with it too.
        let remembered = (color != crate::text_box::AUTO_TEXT_COLOR).then_some(color);
        if self.text_color != remembered {
            self.text_color = remembered;
            self.ping_view();
        }
        self.touch_text_scene();
        self.notify();
    }

    /// Colour new boxes on this canvas start with, `None` to follow the
    /// paper.
    #[must_use]
    pub const fn text_color(&self) -> Option<[u8; 4]> {
        self.text_color
    }

    /// Restore the colour new boxes start with, from the saved view.
    pub const fn set_text_color(&mut self, color: Option<[u8; 4]>) {
        self.text_color = color;
    }

    /// Text colour of the edited box, `None` while it follows the theme
    /// or nothing is edited.
    #[must_use]
    pub fn session_text_color(&self) -> Option<[u8; 4]> {
        self.text_session.as_ref()?.current.custom_color()
    }

    /// Move, resize or rotate the edited box.
    #[sismo::function("canvas_text::set_session_frame")]
    pub fn set_session_frame(&mut self, frame: TextFrame) {
        let Some(session) = self.text_session.as_mut() else {
            return;
        };
        if session.current.frame == frame {
            return;
        }
        if session.current.frame.y.to_bits() != frame.y.to_bits() {
            // Moved by hand: it no longer keeps to the middle.
            session.middle = None;
        }
        session.current.frame = frame;
        self.touch_text_scene();
        self.notify();
    }

    /// Close the edit session and write it to the doc as one undo entry. A
    /// blank box is dropped (and deleted when it was stored).
    #[sismo::function("canvas_text::end_session")]
    pub fn end_text_session(&mut self) {
        let Some(session) = self.text_session.take() else {
            return;
        };
        let TextSession {
            original,
            layer_id,
            current,
            middle: _,
        } = session;
        let ops = match original {
            None if current.is_blank() => Vec::new(),
            None => vec![DocOp::AddText {
                layer_id,
                text: current,
            }],
            Some(original) if current.is_blank() => vec![DocOp::DeleteText { id: original.id }],
            Some(original) => {
                let mut ops = Vec::new();
                if original.frame != current.frame {
                    ops.push(DocOp::SetTextFrame {
                        id: current.id,
                        frame: current.frame,
                    });
                }
                if original.markdown != current.markdown || original.color != current.color {
                    ops.push(DocOp::UpdateText {
                        id: current.id,
                        markdown: current.markdown,
                        color: current.color,
                    });
                }
                ops
            }
        };
        self.apply_ops_as_one(ops);
        self.touch_text_scene();
        self.notify();
    }

    /// Discard the edited box: a draft vanishes, a stored box is deleted.
    #[sismo::function("canvas_text::delete_session")]
    pub fn delete_session_text(&mut self) {
        let Some(session) = self.text_session.take() else {
            return;
        };
        if let Some(original) = session.original {
            self.apply_ops_as_one(vec![DocOp::DeleteText { id: original.id }]);
        }
        self.touch_text_scene();
        self.notify();
    }

    /// Emit `ops` as a single undo entry and ping autosave. No-op when
    /// empty.
    #[sismo::function("canvas_text::apply_ops_as_one")]
    pub(super) fn apply_ops_as_one(&mut self, ops: Vec<DocOp>) {
        if ops.is_empty() {
            return;
        }
        self.undo.begin();
        for op in ops {
            self.apply_op(op);
        }
        self.undo.commit();
        self.notify_commit();
    }

    /// React to a tap in [`InputMode::Text`] at the surface point: a tap on
    /// the edited box (or its handles) is left to the editor, a tap
    /// elsewhere ends the session and opens the box under it, and a tap on
    /// empty canvas with no session starts a new box.
    #[sismo::function("canvas_text::tap")]
    pub fn text_tap(&mut self, sx: f32, sy: f32) {
        let (wx, wy) = self.viewport.screen_to_world(sx, sy);
        if self.text_session.is_some() {
            if self.on_text_session(sx, sy) {
                return;
            }
            self.end_text_session();
            if let Some(id) = self.editable_text_at(wx, wy) {
                self.begin_text_edit(id);
            }
            return;
        }
        match self.editable_text_at(wx, wy) {
            Some(id) => self.begin_text_edit(id),
            None => self.begin_text_draft(wx, wy),
        }
    }

    /// Start tracking a press that may become a text tap.
    #[sismo::function("canvas_text::press_down")]
    pub fn text_press_down(&mut self, sx: f32, sy: f32) {
        self.tap = Some(TapTrack::new(sx, sy));
    }

    pub fn text_press_move(&mut self, sx: f32, sy: f32) {
        if let Some(tap) = self.tap.as_mut() {
            tap.update(sx, sy);
        }
    }

    /// Forget the tracked press: a second finger landed, the gesture was
    /// cancelled.
    pub const fn text_press_cancel(&mut self) {
        self.tap = None;
    }

    /// Finish the tracked press: where it landed, when it was a tap.
    pub(super) fn end_tap(&mut self, sx: f32, sy: f32) -> Option<(f32, f32)> {
        let mut tap = self.tap.take()?;
        tap.update(sx, sy);
        tap.is_tap().then_some(tap.start)
    }

    /// Whether there is a text to edit under the surface point.
    pub(super) fn text_at_screen(&self, sx: f32, sy: f32) -> bool {
        let (wx, wy) = self.viewport.screen_to_world(sx, sy);
        self.editable_text_at(wx, wy).is_some()
    }

    /// Finish the tracked press: when it was a tap, do what a tap of the
    /// tool in hand does. With any tool, a double tap on text edits it.
    #[sismo::function("canvas_text::press_up")]
    pub fn text_press_up(&mut self, sx: f32, sy: f32) {
        let Some(at) = self.end_tap(sx, sy) else {
            return;
        };
        if self.input_mode != InputMode::Select && self.ask_for_point_at(at) {
            return;
        }
        match self.input_mode {
            InputMode::Point => {
                let world = self.viewport.screen_to_world(at.0, at.1);
                self.drop_point(world);
            }
            InputMode::Text => self.text_tap(at.0, at.1),
            InputMode::Lasso | InputMode::Draw | InputMode::Pan => {
                let (sx, sy) = at;
                if self.on_text_session(sx, sy) {
                    return;
                }
                self.end_text_session();
                if self.input_mode == InputMode::Lasso {
                    self.select_tap(sx, sy);
                } else if self.is_second_tap(sx, sy) {
                    let (wx, wy) = self.viewport.screen_to_world(sx, sy);
                    if let Some(id) = self.editable_text_at(wx, wy) {
                        self.begin_text_edit(id);
                    }
                }
            }
            InputMode::Select => {}
        }
    }

    /// Ids of the active layer's boxes an eraser circle touches.
    #[sismo::function("canvas_text::touching_circle")]
    pub(super) fn texts_touching_circle(&self, wx: f32, wy: f32, radius: f32) -> Vec<TextBoxId> {
        self.active_editable_texts()
            .filter(|text| {
                text.frame
                    .touches_circle(self.text_height(text.id), wx, wy, radius)
            })
            .map(|text| text.id)
            .collect()
    }

    /// Ids of the active layer's boxes whose bounds overlap the world rect.
    #[sismo::function("canvas_text::in_rect")]
    pub(super) fn texts_in_rect(
        &self,
        min_x: f32,
        min_y: f32,
        max_x: f32,
        max_y: f32,
    ) -> Vec<TextBoxId> {
        self.active_editable_texts()
            .filter(|text| {
                let (x0, y0, x1, y1) = text.frame.bounds(self.text_height(text.id));
                x0 <= max_x && x1 >= min_x && y0 <= max_y && y1 >= min_y
            })
            .map(|text| text.id)
            .collect()
    }

    fn active_editable_texts(&self) -> impl Iterator<Item = &TextBox> {
        self.doc
            .layer(self.doc.active_layer)
            .filter(|layer| layer.visible && !layer.locked)
            .into_iter()
            .flat_map(|layer| layer.texts.iter())
    }

    /// Delete text boxes as part of the caller's undo transaction. The edit
    /// session is closed first when it holds one of them.
    #[sismo::function("canvas_text::erase")]
    pub(super) fn erase_texts(&mut self, ids: &[TextBoxId]) {
        if ids.is_empty() {
            return;
        }
        if self
            .text_session
            .as_ref()
            .is_some_and(|s| ids.contains(&s.current.id))
        {
            self.text_session = None;
        }
        for id in ids {
            self.apply_op(DocOp::DeleteText { id: *id });
        }
    }
}

impl Board {
    /// Add a text box holding `markdown` at the centre of what the pane
    /// shows, as one undo step. Returns `false` when the canvas cannot
    /// take text (read only, hidden or locked layer, size unknown).
    #[sismo::function("canvas_text::insert_at_view_center")]
    pub fn insert_text_at_view_center(&mut self, markdown: &str) -> bool {
        let (sw, sh) = self.last_surface_size;
        if sw <= 0.0 || sh <= 0.0 || self.viewport.scale <= 0.0 {
            return false;
        }
        let wx = crate::text_box::TEXT_DEFAULT_WIDTH.mul_add(
            -0.5,
            sw.mul_add(0.5, -self.viewport.tx) / self.viewport.scale,
        );
        let wy = sh.mul_add(0.5, -self.viewport.ty) / self.viewport.scale;
        self.begin_text_draft(wx, wy);
        if self.text_session.is_none() {
            return false;
        }
        self.set_session_markdown(markdown);
        self.end_text_session();
        true
    }
}

impl crate::doc::Doc {
    /// Append a text box with `markdown` below the existing ones on the
    /// active layer (for documents that are not open).
    #[sismo::function("canvas_text::append")]
    pub fn append_text(&mut self, markdown: &str, color: [u8; 4]) {
        let layer_id = self.active_layer;
        let below = self.layer(layer_id).map_or(0.0, |layer| {
            layer
                .texts
                .iter()
                .map(|t| crate::text_box::TEXT_FALLBACK_HEIGHT.mul_add(3.0, t.frame.y))
                .fold(0.0_f32, f32::max)
        });
        self.emit(crate::doc_op::DocOp::AddText {
            layer_id,
            text: crate::text_box::TextBox {
                id: crate::text_box::TextBoxId::new_v4(),
                frame: crate::text_box::TextFrame::at(0.0, below),
                markdown: markdown.to_owned(),
                color,
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board_with_text(markdown: &str) -> (Board, TextBoxId) {
        let mut board = Board::default();
        board.begin_text_draft(10.0, 10.0);
        board.set_session_markdown(markdown);
        let id = board.text_session().map(|t| t.id).expect("draft open");
        board.end_text_session();
        (board, id)
    }

    #[test]
    fn blank_draft_never_reaches_the_doc() {
        let (board, id) = board_with_text("   ");
        assert!(board.doc().text(id).is_none());
        assert_eq!(board.undo_depth(), 0);
    }

    #[test]
    fn edit_session_is_one_undo_step() {
        let (mut board, id) = board_with_text("hola");
        assert_eq!(board.undo_depth(), 1);

        board.begin_text_edit(id);
        board.set_session_markdown("hola mundo");
        let mut frame = board.text_session().expect("editing").frame;
        frame.width = 200.0;
        frame.rotation = 15.0;
        board.set_session_frame(frame);
        board.end_text_session();
        assert_eq!(board.undo_depth(), 2);

        board.undo();
        let text = board.doc().text(id).expect("still there");
        assert_eq!(text.markdown, "hola");
        assert!(text.frame.rotation.abs() < f32::EPSILON);
        board.undo();
        assert!(board.doc().text(id).is_none());
    }

    #[test]
    fn clearing_the_body_deletes_the_box() {
        let (mut board, id) = board_with_text("hola");
        board.begin_text_edit(id);
        board.set_session_markdown("");
        board.end_text_session();
        assert!(board.doc().text(id).is_none());
        board.undo();
        assert!(board.doc().text(id).is_some());
    }

    #[test]
    fn taps_create_end_and_reopen() {
        let mut board = Board::default();
        board.set_input_mode(InputMode::Text);
        board.text_tap(50.0, 50.0);
        let id = board.text_session().map(|t| t.id).expect("draft");
        board.set_session_markdown("x");
        // Far away: only closes the session.
        board.text_tap(900.0, 900.0);
        assert!(board.text_session().is_none());
        assert!(board.doc().text(id).is_some());
        // On the box: opens it again.
        board.text_tap(60.0, 50.0);
        assert_eq!(board.text_session().map(|t| t.id), Some(id));
    }

    #[test]
    fn drag_is_not_a_tap() {
        let mut board = Board::default();
        board.set_input_mode(InputMode::Text);
        board.text_press_down(10.0, 10.0);
        board.text_press_move(60.0, 10.0);
        board.text_press_up(60.0, 10.0);
        assert!(board.text_session().is_none());
    }

    #[test]
    fn leaving_text_mode_commits() {
        let mut board = Board::default();
        board.set_input_mode(InputMode::Text);
        board.text_tap(50.0, 50.0);
        board.set_session_markdown("x");
        assert_eq!(board.toggle_text_mode(), InputMode::Draw);
        assert!(board.text_session().is_none());
        assert_eq!(board.text_scene().layers.len(), 1);
    }

    #[test]
    fn marquee_eraser_deletes_boxes() {
        let (mut board, id) = board_with_text("hola");
        board.erase_strokes_in_rect(0.0, 0.0, 30.0, 30.0);
        assert!(board.doc().text(id).is_none());
        assert_eq!(board.undo_depth(), 2);
    }

    #[test]
    fn scene_splits_paint_around_text_layers() {
        let (mut board, _) = board_with_text("hola");
        board.add_layer();
        let passes = board.text_scene().paint_passes();
        assert_eq!(passes, vec![0..1, 1..2]);
    }

    #[test]
    fn boxes_follow_the_theme_until_given_a_colour() {
        let (mut board, id) = board_with_text("hola");
        assert_eq!(board.doc().text(id).and_then(TextBox::custom_color), None);

        board.begin_text_edit(id);
        board.set_session_text_color(Some([200, 0, 0, 255]));
        assert_eq!(board.session_text_color(), Some([200, 0, 0, 255]));
        board.end_text_session();
        assert_eq!(
            board.doc().text(id).and_then(TextBox::custom_color),
            Some([200, 0, 0, 255])
        );
        assert!(board.undo(), "the colour is one undo step");
        assert_eq!(board.doc().text(id).and_then(TextBox::custom_color), None);
    }

    #[test]
    fn the_next_box_starts_with_the_last_colour_picked() {
        let (mut board, id) = board_with_text("hola");
        board.begin_text_edit(id);
        board.set_session_text_color(Some([0, 90, 200, 255]));
        board.end_text_session();
        assert_eq!(board.text_color(), Some([0, 90, 200, 255]));

        board.begin_text_draft(10.0, 10.0);
        assert_eq!(board.session_text_color(), Some([0, 90, 200, 255]));
        // "Default" goes back to following the paper, for later boxes too.
        board.set_session_text_color(None);
        assert_eq!(board.text_color(), None);
    }

    #[test]
    fn images_alone_do_not_split_the_paint() {
        let mut board = Board {
            last_surface_size: (400.0, 300.0),
            ..Board::default()
        };
        assert!(board.add_image_at_view_center("a.png", (20, 20)));
        board.add_layer();
        let passes = board.text_scene().paint_passes();
        assert_eq!(passes, vec![0..2]);
    }
}
