//! What can be done with what is selected: recolour, duplicate, delete,
//! change layer, beautify.

use notin_beautify::{Context, Outcome, Pt, StrokeShape, beautify_all};

use super::Selection;
use super::reshape::Reshape;
use crate::brush::Stroke;
use crate::canvas::Board;
use crate::doc_op::DocOp;
use crate::ids::StrokeId;
use crate::image_box::ImageBoxId;
use crate::text_box::TextBoxId;

/// World offset of a duplicate.
const DUPLICATE_OFFSET: f32 = 24.0;

/// A selected stroke as beautifying reads it.
struct SelectedInk {
    id: StrokeId,
    points: Vec<Pt>,
    /// Points with their pressure.
    ink: Vec<(Pt, u8)>,
}

impl Board {
    /// Paint the selected ink in `color`.
    #[sismo::function("select::recolor")]
    pub fn selection_recolor(&mut self, color: [u8; 4]) {
        let Some(selection) = self.select.selection.clone() else {
            return;
        };
        let mut ops = Vec::new();
        for id in &selection.strokes {
            if let Some(stroke) = self.stroke(*id).filter(|s| s.color != color) {
                ops.push(DocOp::SetStroke {
                    stroke: Stroke {
                        color,
                        ..stroke.clone()
                    },
                });
            }
        }
        ops.extend(selection.texts.iter().filter_map(|id| {
            let text = self.doc.text(*id)?;
            Some(DocOp::UpdateText {
                id: *id,
                markdown: text.markdown.clone(),
                color,
            })
        }));
        self.apply_ops_as_one(ops);
    }

    /// Copy the selected ink a little down and right; the copy becomes
    /// the selection.
    #[sismo::function("select::duplicate")]
    pub fn selection_duplicate(&mut self) {
        let Some(selection) = self.select.selection.clone() else {
            return;
        };
        if self.is_read_only() {
            return;
        }
        let by = Reshape::shift(DUPLICATE_OFFSET, DUPLICATE_OFFSET);
        let mut ops = Vec::with_capacity(selection.len());
        let mut copy = Selection::default();
        for id in &selection.strokes {
            if let Some((layer_id, stroke)) = self.doc.locate_stroke(*id) {
                let mut stroke = by.stroke(&stroke);
                let tip = self.doc.tip(*id);
                stroke.id = StrokeId::new_v4();
                copy.strokes.push(stroke.id);
                ops.extend(DocOp::push_stroke(layer_id, stroke, tip));
            }
        }
        for id in &selection.texts {
            if let Some((layer_id, text)) = self.doc.locate_text(*id) {
                let mut text = text.clone();
                text.id = TextBoxId::new_v4();
                let height = self.text_height(*id);
                text.frame = by.text(text.frame, height);
                self.text_heights.insert(text.id, height);
                copy.texts.push(text.id);
                ops.push(DocOp::AddText { layer_id, text });
            }
        }
        for id in &selection.images {
            if let Some((layer_id, image)) = self.doc.locate_image(*id) {
                let mut image = image.clone();
                image.id = ImageBoxId::new_v4();
                (image.frame, image.height) = by.image(image.frame, image.height);
                copy.images.push(image.id);
                ops.push(DocOp::AddImage { layer_id, image });
            }
        }
        self.apply_ops_as_one(ops);
        self.set_selection(copy);
    }

    /// Delete the selection.
    #[sismo::function("select::delete")]
    pub fn selection_delete(&mut self) {
        let Some(selection) = self.select.selection.take() else {
            return;
        };
        let ops = selection
            .strokes
            .iter()
            .map(|id| DocOp::RemoveStroke { id: *id })
            .chain(
                selection
                    .texts
                    .iter()
                    .map(|id| DocOp::DeleteText { id: *id }),
            )
            .chain(
                selection
                    .images
                    .iter()
                    .map(|id| DocOp::DeleteImage { id: *id }),
            )
            .collect();
        self.apply_ops_as_one(ops);
        self.settle_hand();
    }

    /// Whether everything selected can go to other layers, and which ones
    /// (id and name, top first).
    #[must_use]
    pub fn layers_to_move_to(&self) -> Vec<(u32, String)> {
        let Some(selection) = &self.select.selection else {
            return Vec::new();
        };
        let holds_all = |id: u32| {
            self.doc.layer(id).is_some_and(|layer| {
                selection
                    .strokes
                    .iter()
                    .all(|s| self.stroke_index.get(s).is_some_and(|(at, _)| *at == id))
                    && selection
                        .texts
                        .iter()
                        .all(|t| layer.texts.iter().any(|text| text.id == *t))
                    && selection
                        .images
                        .iter()
                        .all(|i| layer.images.iter().any(|image| image.id == *i))
            })
        };
        self.doc
            .layers
            .iter()
            .rev()
            .filter(|layer| layer.visible && !layer.locked && !holds_all(layer.id))
            .map(|layer| (layer.id, layer.name.clone()))
            .collect()
    }

    /// Send the selection to `layer_id`, on top of what it holds, as one
    /// undo step.
    #[sismo::function("select::to_layer")]
    pub fn selection_to_layer(&mut self, layer_id: u32) {
        let Some(selection) = self.select.selection.clone() else {
            return;
        };
        let mut ops = Vec::new();
        for stroke in self
            .doc
            .strokes()
            .filter(|s| selection.strokes.contains(&s.id))
        {
            ops.push(DocOp::RemoveStroke { id: stroke.id });
            ops.extend(DocOp::push_stroke(
                layer_id,
                stroke.clone(),
                self.doc.tip(stroke.id),
            ));
        }
        for text in selection.texts.iter().filter_map(|id| self.doc.text(*id)) {
            ops.push(DocOp::DeleteText { id: text.id });
            ops.push(DocOp::AddText {
                layer_id,
                text: text.clone(),
            });
        }
        for image in selection.images.iter().filter_map(|id| self.doc.image(*id)) {
            ops.push(DocOp::DeleteImage { id: image.id });
            ops.push(DocOp::AddImage {
                layer_id,
                image: image.clone(),
            });
        }
        self.apply_ops_as_one(ops);
        self.set_selection(selection);
    }

    /// Where the picture selected alone was taken from, if anywhere.
    #[must_use]
    pub fn selected_picture_source(&self) -> Option<String> {
        let selection = self.select.selection.as_ref()?;
        let [image] = selection.images.as_slice() else {
            return None;
        };
        (selection.len() == 1)
            .then(|| self.doc.image(*image)?.source.clone())
            .flatten()
    }

    /// The colour everything selected shares, if any.
    #[must_use]
    pub fn selection_color(&self) -> Option<[u8; 4]> {
        let selection = self.select.selection.as_ref()?;
        let strokes = selection
            .strokes
            .iter()
            .filter_map(|id| Some(self.stroke(*id)?.color));
        let texts = selection
            .texts
            .iter()
            .filter_map(|id| self.doc.text(*id)?.custom_color());
        let mut colors = strokes.chain(texts);
        let first = colors.next()?;
        colors.all(|color| color == first).then_some(first)
    }

    /// Whether beautifying would find handwriting in the selection.
    #[must_use]
    pub fn selection_has_writing(&self) -> bool {
        self.select.selection.as_ref().is_some_and(|s| {
            s.strokes.iter().filter_map(|id| self.stroke(*id)).any(|s| {
                self.doc
                    .preset(s.brush)
                    .is_some_and(|p| crate::canvas::beautify::writes(p.kind))
            })
        })
    }

    /// Beautify the selected ink: handwriting is corrected word by word
    /// on its lines, loose strokes that pass as figures snap. Works on any
    /// ink (old, received, written with the switch off) and recomputes
    /// ink already beautified. One undo step.
    #[sismo::function("select::beautify")]
    pub fn selection_beautify(&mut self) {
        let Some(selection) = self.select.selection.clone() else {
            return;
        };
        let strokes: Vec<SelectedInk> = selection
            .strokes
            .iter()
            .filter_map(|id| self.stroke(*id))
            .filter(|s| {
                self.doc
                    .preset(s.brush)
                    .is_some_and(|p| crate::canvas::beautify::writes(p.kind))
            })
            .map(|s| {
                let ink: Vec<(Pt, u8)> = s
                    .points
                    .iter()
                    .map(|p| (Pt::new(p.x, p.y), p.pressure))
                    .collect();
                SelectedInk {
                    id: s.id,
                    points: ink.iter().map(|(p, _)| *p).collect(),
                    ink,
                }
            })
            .collect();
        let refs: Vec<&[Pt]> = strokes.iter().map(|s| s.points.as_slice()).collect();
        let background = std::sync::Arc::clone(&self.background);
        let rules = move |p: Pt| background.rule_spacing_at(p.x, p.y);
        let context = Context {
            slant: self.style_profile().slant(),
            rules: Some(&rules),
        };
        let mut ops = Vec::new();
        for outcome in beautify_all(&refs, &context) {
            match outcome {
                Outcome::Word {
                    strokes: members,
                    fix,
                } => {
                    for i in members {
                        let id = strokes[i].id;
                        ops.push(DocOp::SetStrokeShape { id, shape: None });
                        ops.push(DocOp::SetStrokeFix { id, fix: Some(fix) });
                    }
                }
                Outcome::Shape { stroke, geom } => {
                    let SelectedInk { id, ink, .. } = &strokes[stroke];
                    ops.push(DocOp::SetStrokeFix { id: *id, fix: None });
                    ops.push(DocOp::SetStrokeShape {
                        id: *id,
                        shape: Some(StrokeShape::from_ink(geom, ink)),
                    });
                }
            }
        }
        // Skip what would not change, so a second press is a no-op.
        ops.retain(|op| match op {
            DocOp::SetStrokeFix { id, fix } => self.stroke(*id).is_some_and(|s| s.fix != *fix),
            DocOp::SetStrokeShape { id, shape } => {
                self.stroke(*id).is_some_and(|s| s.shape != *shape)
            }
            _ => true,
        });
        self.apply_ops_as_one(ops);
    }

    /// Bring the selected ink back to how it was drawn.
    #[sismo::function("select::original")]
    pub fn selection_original(&mut self) {
        let Some(selection) = self.select.selection.clone() else {
            return;
        };
        let mut ops = Vec::new();
        for stroke in selection.strokes.iter().filter_map(|id| self.stroke(*id)) {
            if stroke.fix.is_some() {
                ops.push(DocOp::SetStrokeFix {
                    id: stroke.id,
                    fix: None,
                });
            }
            if stroke.shape.is_some() {
                ops.push(DocOp::SetStrokeShape {
                    id: stroke.id,
                    shape: None,
                });
            }
        }
        self.apply_ops_as_one(ops);
    }

    /// Whether any selected stroke shows a correction.
    #[must_use]
    pub fn selection_is_corrected(&self) -> bool {
        self.select.selection.as_ref().is_some_and(|s| {
            s.strokes
                .iter()
                .filter_map(|id| self.stroke(*id))
                .any(Stroke::is_corrected)
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::brush::InkPoint;
    use crate::canvas::{Board, InputMode};

    fn draw(board: &mut Board, from: (f32, f32), to: (f32, f32)) {
        board.begin_screen(InkPoint::new(from.0, from.1, 128, 0, 0));
        board.extend_screen(InkPoint::new(
            f32::midpoint(from.0, to.0),
            f32::midpoint(from.1, to.1),
            128,
            0,
            8_000,
        ));
        board.extend_screen(InkPoint::new(to.0, to.1, 128, 0, 8_000));
        board.end();
    }

    fn lasso(board: &mut Board, points: &[(f32, f32)]) {
        board.lasso_down(points[0].0, points[0].1);
        for p in &points[1..] {
            board.lasso_move(p.0, p.1);
        }
        board.lasso_up();
    }

    const SQUARE: [(f32, f32); 5] = [
        (0.0, 0.0),
        (100.0, 0.0),
        (100.0, 100.0),
        (0.0, 100.0),
        (0.0, 0.0),
    ];

    #[test]
    fn lasso_selects_moves_duplicates_and_deletes() {
        let mut board = Board::default();
        draw(&mut board, (20.0, 20.0), (60.0, 60.0));
        draw(&mut board, (300.0, 300.0), (340.0, 340.0));
        board.set_input_mode(InputMode::Lasso);
        lasso(&mut board, &SQUARE);
        let selected = board.selection().map(|s| s.strokes.len());
        assert_eq!(selected, Some(1), "only the stroke inside the loop");

        board.lasso_down(40.0, 40.0);
        board.lasso_move(140.0, 40.0);
        board.lasso_up();
        let moved = board
            .doc()
            .strokes()
            .map(|s| s.points[0].x)
            .fold(f32::MAX, f32::min);
        assert!(
            (moved - 120.0).abs() < 0.5,
            "moved by 100 world units, got {moved}"
        );
        assert!(board.undo(), "the move is one undo step");
        let back = board
            .doc()
            .strokes()
            .map(|s| s.points[0].x)
            .fold(f32::MAX, f32::min);
        assert!((back - 20.0).abs() < 0.5);

        board.selection_duplicate();
        assert_eq!(board.doc().stroke_count(), 3);
        board.selection_delete();
        assert_eq!(board.doc().stroke_count(), 2);
    }

    fn circle(board: &mut Board, (cx, cy): (f32, f32), r: f32) {
        let at = |i: u8| {
            let t = std::f32::consts::TAU * f32::from(i) / 60.0;
            InkPoint::new(r.mul_add(t.cos(), cx), r.mul_add(t.sin(), cy), 128, 0, 0)
        };
        board.begin_screen(at(0));
        for i in 1..=60 {
            board.extend_screen(at(i));
        }
        board.end();
    }

    #[test]
    fn beautify_and_original_on_a_selection() {
        let mut board = Board::default();
        board.set_beautify_options(crate::canvas::BeautifyOptions {
            writing: false,
            ..crate::canvas::BeautifyOptions::default()
        });
        circle(&mut board, (300.0, 300.0), 80.0);
        board.set_input_mode(InputMode::Lasso);
        lasso(
            &mut board,
            &[
                (150.0, 150.0),
                (450.0, 150.0),
                (450.0, 450.0),
                (150.0, 450.0),
                (150.0, 150.0),
            ],
        );
        let depth = board.undo_depth();
        board.selection_beautify();
        assert_eq!(board.undo_depth(), depth + 1, "one step");
        assert!(board.doc().strokes().all(|s| s.shape.is_some()));
        assert!(board.selection_is_corrected());
        board.selection_beautify();
        assert_eq!(board.undo_depth(), depth + 1, "nothing left to change");
        board.selection_original();
        assert!(board.doc().strokes().all(|s| !s.is_corrected()));
        assert_eq!(board.undo_depth(), depth + 2);
    }

    #[test]
    fn leaving_lasso_drops_the_selection() {
        let mut board = Board::default();
        draw(&mut board, (20.0, 20.0), (60.0, 60.0));
        board.set_input_mode(InputMode::Lasso);
        lasso(&mut board, &SQUARE);
        assert!(board.selection().is_some());
        board.set_input_mode(InputMode::Draw);
        assert!(board.selection().is_none());
    }

    /// A board with a stroke, a text box and an image inside [`SQUARE`] on
    /// the bottom layer, and an empty layer above it.
    fn mixed_board() -> (Board, u32, u32) {
        let mut board = Board {
            last_surface_size: (100.0, 100.0),
            ..Board::default()
        };
        let bottom = board.doc().active_layer;
        draw(&mut board, (20.0, 20.0), (60.0, 60.0));
        board.begin_text_draft(30.0, 30.0);
        board.set_session_markdown("hola");
        board.end_text_session();
        assert!(board.add_image_at_view_center("a.png", (20, 20)));
        board.clear_selection();
        let top = board.add_layer();
        (board, bottom, top)
    }

    fn holder(board: &Board) -> (Option<u32>, Option<u32>, Option<u32>) {
        let doc = board.doc();
        let layer_of =
            |f: &dyn Fn(&crate::doc::Layer) -> bool| doc.layers.iter().find(|l| f(l)).map(|l| l.id);
        (
            layer_of(&|l| !l.strokes.is_empty()),
            layer_of(&|l| !l.texts.is_empty()),
            layer_of(&|l| !l.images.is_empty()),
        )
    }

    #[test]
    fn lasso_takes_text_boxes_and_images_too() {
        let (mut board, ..) = mixed_board();
        board.set_input_mode(InputMode::Lasso);
        lasso(&mut board, &SQUARE);
        let selection = board.selection().expect("selection");
        assert_eq!(
            (
                selection.strokes.len(),
                selection.texts.len(),
                selection.images.len()
            ),
            (1, 1, 1)
        );
        board.selection_delete();
        let doc = board.doc();
        assert!(
            doc.layers
                .iter()
                .all(|l| l.texts.is_empty() && l.images.is_empty())
        );
        assert_eq!(doc.stroke_count(), 0);
    }

    #[test]
    fn a_selection_changes_layer_as_one_step() {
        let (mut board, bottom, top) = mixed_board();
        board.set_input_mode(InputMode::Lasso);
        lasso(&mut board, &SQUARE);
        let depth = board.undo_depth();

        let others: Vec<u32> = board
            .layers_to_move_to()
            .iter()
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(others, [top]);
        board.selection_to_layer(top);
        assert_eq!(holder(&board), (Some(top), Some(top), Some(top)));
        assert_eq!(board.undo_depth(), depth + 1);
        assert_eq!(board.selection().map(super::Selection::len), Some(3));

        assert!(board.undo());
        assert_eq!(holder(&board), (Some(bottom), Some(bottom), Some(bottom)));
    }

    #[test]
    fn locked_layers_are_not_offered() {
        let (mut board, _, middle) = mixed_board();
        let top = board.add_layer();
        board.set_layer_locked(middle, true);
        board.set_input_mode(InputMode::Lasso);
        lasso(&mut board, &SQUARE);
        let others: Vec<u32> = board
            .layers_to_move_to()
            .iter()
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(others, [top]);
    }
}
