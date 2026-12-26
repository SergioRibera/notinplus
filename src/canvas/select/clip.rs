//! What is selected, copied to put it on this canvas again or on another.

use std::collections::HashMap;

use super::reshape::Reshape;
use super::{Bounds, Selection};
use crate::brush::{BrushPreset, HighlighterTip, Stroke};
use crate::canvas::Board;
use crate::doc_op::DocOp;
use crate::ids::StrokeId;
use crate::image_box::{ImageBox, ImageBoxId};
use crate::text_box::{TextBox, TextBoxId, TextFrame};

/// Width a pasted text starts at, unless it needs less (world).
const PASTED_TEXT_WIDTH: f32 = 420.0;
/// World width a letter of a pasted text is given.
const LETTER: f32 = 12.0;

/// Copies of selected things, free of the canvas they came from.
#[derive(Clone, Debug, Default)]
pub struct Clip {
    /// With the tip of highlights that say theirs.
    strokes: Vec<(Stroke, BrushPreset, Option<HighlighterTip>)>,
    /// With the height each was laid out at.
    texts: Vec<(TextBox, f32)>,
    images: Vec<ImageBox>,
    bounds: Bounds,
}

/// What a [`Clip`] is made of, for telling the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holds {
    /// Only ink. How many strokes it takes says nothing to who drew it.
    Drawing,
    Texts(usize),
    Pictures(usize),
    Mixed,
}

impl Clip {
    #[must_use]
    pub const fn holds(&self) -> Holds {
        match (self.strokes.len(), self.texts.len(), self.images.len()) {
            (_, 0, 0) => Holds::Drawing,
            (0, texts, 0) => Holds::Texts(texts),
            (0, 0, pictures) => Holds::Pictures(pictures),
            _ => Holds::Mixed,
        }
    }

    /// Files of the pictures in it, inside the `assets/` of their document.
    pub fn assets(&self) -> impl Iterator<Item = &str> {
        self.images.iter().map(|image| image.asset.as_str())
    }

    /// The texts in it as one, for other apps; `None` when it has none.
    #[must_use]
    pub fn text(&self) -> Option<String> {
        let texts: Vec<&str> = self
            .texts
            .iter()
            .map(|(text, _)| text.markdown.trim())
            .collect();
        (!texts.is_empty()).then(|| texts.join("\n\n"))
    }
}

impl Board {
    /// Copy the selection.
    #[must_use]
    #[sismo::function("select::copy")]
    pub fn copy_selection(&self) -> Option<Clip> {
        let selection = self.select.selection.as_ref()?;
        // In the order they stack, whatever the order they were picked in.
        let strokes = self.doc.strokes();
        Some(Clip {
            strokes: strokes
                .filter(|stroke| selection.strokes.contains(&stroke.id))
                .filter_map(|stroke| {
                    let preset = *self.doc.preset(stroke.brush)?;
                    Some((stroke.clone(), preset, self.doc.tip(stroke.id)))
                })
                .collect(),
            texts: selection
                .texts
                .iter()
                .filter_map(|id| Some((self.doc.text(*id)?.clone(), self.text_height(*id))))
                .collect(),
            images: selection
                .images
                .iter()
                .filter_map(|id| self.doc.image(*id).cloned())
                .collect(),
            bounds: selection.bounds,
        })
    }

    /// Put `clip` on the active layer, centred on the world point, as one
    /// undo step, and select it. `assets` says what the files of its
    /// pictures are called here. `false` when the canvas cannot take it.
    #[sismo::function("select::paste")]
    pub fn paste_clip(
        &mut self,
        clip: &Clip,
        (wx, wy): (f32, f32),
        assets: &HashMap<String, String>,
    ) -> bool {
        if self.is_read_only() {
            return false;
        }
        let Some(layer_id) = self.layer_to_edit() else {
            return false;
        };
        let (x0, y0, x1, y1) = clip.bounds;
        let by = Reshape::shift(wx - f32::midpoint(x0, x1), wy - f32::midpoint(y0, y1));
        let mut pasted = Selection::default();
        let mut ops = Vec::new();
        for (stroke, preset, tip) in &clip.strokes {
            let Some(brush) = self.doc.register_brush(*preset) else {
                tracing::warn!("this canvas holds no more brushes, a stroke was not pasted");
                continue;
            };
            let mut stroke = by.stroke(stroke);
            stroke.id = StrokeId::new_v4();
            stroke.brush = brush;
            pasted.strokes.push(stroke.id);
            ops.extend(DocOp::push_stroke(layer_id, stroke, *tip));
        }
        for (text, height) in &clip.texts {
            let text = TextBox {
                id: TextBoxId::new_v4(),
                frame: by.text(text.frame, *height),
                ..text.clone()
            };
            self.text_heights.insert(text.id, *height);
            pasted.texts.push(text.id);
            ops.push(DocOp::AddText { layer_id, text });
        }
        for image in &clip.images {
            let mut image = image.clone();
            image.id = ImageBoxId::new_v4();
            (image.frame, image.height) = by.image(image.frame, image.height);
            if let Some(name) = assets.get(&image.asset) {
                image.asset.clone_from(name);
            }
            pasted.images.push(image.id);
            ops.push(DocOp::AddImage { layer_id, image });
        }
        self.apply_ops_as_one(ops);
        self.set_selection(pasted);
        self.select_for_now();
        true
    }

    /// Put a text copied elsewhere at the world point and select it.
    #[sismo::function("select::paste_text")]
    pub fn paste_text(&mut self, markdown: &str, (wx, wy): (f32, f32)) -> bool {
        let markdown = markdown.trim();
        if markdown.is_empty() || self.is_read_only() {
            return false;
        }
        let Some(layer_id) = self.layer_to_edit() else {
            return false;
        };
        let longest = markdown
            .lines()
            .map(|l| l.chars().count())
            .max()
            .unwrap_or(0);
        #[expect(clippy::cast_precision_loss, reason = "capped right after")]
        let width = (longest.min(200) as f32)
            .mul_add(LETTER, 2.0 * LETTER)
            .clamp(crate::text_box::TEXT_MIN_WIDTH, PASTED_TEXT_WIDTH);
        let text = TextBox {
            id: TextBoxId::new_v4(),
            frame: TextFrame {
                width,
                ..TextFrame::at(
                    width.mul_add(-0.5, wx),
                    crate::text_box::TEXT_FALLBACK_HEIGHT.mul_add(-0.5, wy),
                )
            },
            markdown: markdown.to_owned(),
            color: self.text_color.unwrap_or(crate::text_box::AUTO_TEXT_COLOR),
        };
        let id = text.id;
        self.apply_ops_as_one(vec![DocOp::AddText { layer_id, text }]);
        self.set_selection(Selection {
            texts: vec![id],
            ..Selection::default()
        });
        self.select_for_now();
        true
    }

    /// World point new things land on: under the pointer, or the middle of
    /// what shows when it is somewhere else.
    #[must_use]
    pub fn landing_point(&self) -> (f32, f32) {
        let (sw, sh) = self.last_surface_size;
        let (sx, sy) = self
            .pointer
            .filter(|(x, y)| (0.0..=sw).contains(x) && (0.0..=sh).contains(y))
            .unwrap_or((sw * 0.5, sh * 0.5));
        self.viewport.screen_to_world(sx, sy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush::InkPoint;

    fn drawn() -> Board {
        let mut board = Board::default();
        board.choose_preset(BrushPreset::marker());
        board.begin_screen(InkPoint::new(20.0, 20.0, 128, 0, 0));
        board.extend_screen(InkPoint::new(80.0, 60.0, 128, 0, 8_000));
        board.end();
        board
    }

    #[test]
    fn ink_goes_to_another_canvas_with_its_brush() {
        let mut from = drawn();
        from.select_all();
        let clip = from.copy_selection().expect("something selected");
        assert_eq!(clip.text(), None);
        let mut to = Board::default();
        assert!(to.paste_clip(&clip, (500.0, 500.0), &HashMap::new()));
        assert!(to.paste_clip(&clip, (900.0, 500.0), &HashMap::new()));
        assert_eq!(to.doc().stroke_count(), 2);
        assert_eq!(to.doc().brushes.len(), 1, "one brush, not one a paste");
        let stroke = to.doc().strokes().next().expect("pasted");
        assert_eq!(
            to.doc().preset(stroke.brush).map(|p| p.kind),
            Some(crate::brush::BrushKind::Marker)
        );
        assert_ne!(Some(stroke.id), from.doc().strokes().next().map(|s| s.id));
        assert_eq!(to.undo_depth(), 2);
        assert_eq!(to.selection().map(Selection::len), Some(1));
        to.undo();
        to.undo();
        assert_eq!(to.doc().stroke_count(), 0);
    }

    #[test]
    fn text_and_pictures_paste_where_asked() {
        let mut board = Board::default();
        assert!(board.paste_text("  Caldera\n", (300.0, 200.0)));
        assert!(!board.paste_text(" \n ", (300.0, 200.0)));
        let text = board.doc().layers[0].texts[0].clone();
        assert_eq!(text.markdown, "Caldera");
        assert!((text.frame.center(20.0).0 - 300.0).abs() < 0.1);

        board.last_surface_size = (400.0, 300.0);
        assert!(board.add_image_at_view_center("a.png", (20, 20)));
        let clip = board.copy_selection().expect("the picture");
        assert_eq!(clip.assets().collect::<Vec<_>>(), ["a.png"]);
        let names = HashMap::from([("a.png".to_owned(), "b.png".to_owned())]);
        let mut other = Board::default();
        assert!(other.paste_clip(&clip, (0.0, 0.0), &names));
        assert_eq!(other.doc().layers[0].images[0].asset, "b.png");
    }

    #[test]
    fn a_canvas_to_look_at_takes_nothing() {
        let mut from = drawn();
        from.select_all();
        let clip = from.copy_selection().expect("something selected");
        let mut to = Board::default();
        to.set_read_only(true);
        assert!(!to.paste_clip(&clip, (0.0, 0.0), &HashMap::new()));
        assert!(!to.paste_text("hola", (0.0, 0.0)));
        assert_eq!(to.doc().brushes.len(), 0);
    }
}
