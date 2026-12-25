//! Images on the [`Board`]: adding them, hit testing and erasing. They are
//! moved and resized as part of the selection (see `canvas::select`).

use super::Board;
use super::select::Selection;
use crate::doc_op::DocOp;
use crate::image_box::{ImageBox, ImageBoxId};

impl Board {
    /// Library item whose `assets/` folder holds the images; `None` (scratch
    /// surfaces) paints none.
    pub fn set_image_item(&mut self, item: Option<crate::library::ItemId>) {
        if self.pictures.set_item(item) {
            self.ink_rev += 1;
            self.notify();
        }
    }

    /// Put `asset` (`natural` pixels big) on the active layer, centred on
    /// what the pane shows, as one undo step, and select it. Returns
    /// `false` when the canvas cannot take it (read only, hidden or locked
    /// layer, size unknown).
    #[sismo::function("canvas_image::add_at_view_center")]
    pub fn add_image_at_view_center(&mut self, asset: &str, natural: (u32, u32)) -> bool {
        let (sw, sh) = self.last_surface_size;
        if self.is_read_only() || sw <= 0.0 || sh <= 0.0 || self.viewport.scale <= 0.0 {
            return false;
        }
        let Some(layer_id) = self.layer_to_edit() else {
            return false;
        };
        let cx = sw.mul_add(0.5, -self.viewport.tx) / self.viewport.scale;
        let cy = sh.mul_add(0.5, -self.viewport.ty) / self.viewport.scale;
        let image = ImageBox::centred(asset, natural, cx, cy);
        let id = image.id;
        self.apply_ops_as_one(vec![DocOp::AddImage { layer_id, image }]);
        self.set_selection(Selection::picture(id));
        self.select_for_now();
        true
    }

    /// Put the pictures of a snapshot of `source` (`assets`, each with its
    /// pixel size) on the active layer as a column centred on what the
    /// pane shows, as one undo step. Nothing gets selected: the text box
    /// that asked for them may still be under edit. Returns `false` when
    /// the canvas cannot take them, as [`Self::add_image_at_view_center`].
    #[sismo::function("canvas_image::add_snapshots")]
    pub fn add_snapshots_at_view_center(
        &mut self,
        assets: &[(String, (u32, u32))],
        source: Option<&str>,
    ) -> bool {
        let (sw, sh) = self.last_surface_size;
        if assets.is_empty()
            || self.is_read_only()
            || sw <= 0.0
            || sh <= 0.0
            || self.viewport.scale <= 0.0
        {
            return false;
        }
        let Some(layer_id) = self.layer_to_edit() else {
            return false;
        };
        let cx = sw.mul_add(0.5, -self.viewport.tx) / self.viewport.scale;
        let cy = sh.mul_add(0.5, -self.viewport.ty) / self.viewport.scale;
        let ops = ImageBox::column(assets, source, cx, cy)
            .into_iter()
            .map(|image| DocOp::AddImage { layer_id, image })
            .collect();
        sismo::counter!("canvas_image.snapshots_added", assets.len());
        self.apply_ops_as_one(ops);
        true
    }

    /// Ids of the active layer's images an eraser circle touches.
    #[sismo::function("canvas_image::touching_circle")]
    pub(super) fn images_touching_circle(&self, wx: f32, wy: f32, radius: f32) -> Vec<ImageBoxId> {
        self.active_editable_images()
            .filter(|image| image.frame.touches_circle(image.height, wx, wy, radius))
            .map(|image| image.id)
            .collect()
    }

    /// Ids of the active layer's images whose bounds overlap the world
    /// rect.
    #[sismo::function("canvas_image::in_rect")]
    pub(super) fn images_in_rect(
        &self,
        min_x: f32,
        min_y: f32,
        max_x: f32,
        max_y: f32,
    ) -> Vec<ImageBoxId> {
        self.active_editable_images()
            .filter(|image| {
                let (x0, y0, x1, y1) = image.frame.bounds(image.height);
                x0 <= max_x && x1 >= min_x && y0 <= max_y && y1 >= min_y
            })
            .map(|image| image.id)
            .collect()
    }

    fn active_editable_images(&self) -> impl Iterator<Item = &ImageBox> {
        self.doc
            .layer(self.doc.active_layer)
            .filter(|layer| layer.visible && !layer.locked)
            .into_iter()
            .flat_map(|layer| layer.images.iter())
    }

    /// Delete images as part of the caller's undo transaction.
    #[sismo::function("canvas_image::erase")]
    pub(super) fn erase_images(&mut self, ids: &[ImageBoxId]) {
        if ids.is_empty() {
            return;
        }
        for id in ids {
            self.apply_op(DocOp::DeleteImage { id: *id });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush::InkPoint;
    use crate::canvas::{HeldTool, Pointer};

    fn board_with_image() -> (Board, ImageBoxId) {
        let mut board = Board {
            last_surface_size: (400.0, 300.0),
            ..Default::default()
        };
        assert!(board.add_image_at_view_center("a.png", (200, 100)));
        let id = selected(&board).expect("selected");
        (board, id)
    }

    fn selected(board: &Board) -> Option<ImageBoxId> {
        board.selection().and_then(|s| s.images.first().copied())
    }

    fn drag(board: &mut Board, from: (f32, f32), to: (f32, f32)) {
        let at = |(x, y)| InkPoint::new(x, y, 128, 0, 8_000);
        board.press_down(Pointer::Mouse, HeldTool::Own, at(from));
        board.press_move(Pointer::Mouse, at(to));
        board.press_up(Pointer::Mouse, to);
    }

    #[test]
    fn adding_selects_and_is_one_undo_step() {
        let (mut board, id) = board_with_image();
        assert_eq!(board.undo_depth(), 1);
        let image = board.doc().image(id).expect("stored").clone();
        let (cx, cy) = image.frame.center(image.height);
        assert!((cx - 200.0).abs() < 1e-3 && (cy - 150.0).abs() < 1e-3);
        board.undo();
        assert!(board.doc().image(id).is_none());
        assert!(board.selection().is_none());
    }

    #[test]
    fn a_corner_scales_it_keeping_its_shape() {
        let (mut board, id) = board_with_image();
        let before = board.doc().image(id).expect("stored").clone();
        let (_, _, x1, y1) = board.selection_screen_bounds().expect("a box");
        drag(&mut board, (x1, y1), (x1 + 60.0, y1 + 30.0));
        assert_eq!(board.undo_depth(), 2);
        let after = board.doc().image(id).expect("stored").clone();
        assert!(after.frame.width > before.frame.width * 1.1);
        let shape = |image: &ImageBox| image.frame.width / image.height;
        assert!((shape(&after) - shape(&before)).abs() < 1e-3);
        board.undo();
        assert_eq!(board.doc().image(id), Some(&before));
    }

    #[test]
    fn a_tap_takes_it_and_another_outside_lets_go() {
        let (mut board, id) = board_with_image();
        board.set_input_mode(crate::canvas::InputMode::Lasso);
        drag(&mut board, (390.0, 5.0), (390.0, 5.0));
        assert_eq!(selected(&board), None);
        drag(&mut board, (200.0, 150.0), (200.0, 150.0));
        assert_eq!(selected(&board), Some(id));
    }

    #[test]
    fn marquee_eraser_deletes_images() {
        let (mut board, id) = board_with_image();
        board.erase_strokes_in_rect(190.0, 140.0, 210.0, 160.0);
        assert!(board.doc().image(id).is_none());
    }
}
