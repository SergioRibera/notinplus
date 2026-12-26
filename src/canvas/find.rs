//! Looking for words on the canvas: in its texts, its points and its zones.

use freya_engine::prelude::{Canvas, Paint, PaintStyle, RRect, Rect};

use super::{Board, Bounds, Viewport};
use crate::ids::BookmarkId;
use crate::text_box::TextBoxId;

/// Room between what was found and the line around it, in surface pixels.
const ROOM: f32 = 7.0;
const ROUND: f32 = 8.0;
/// Room around words of a page, in surface pixels.
const WORD_ROOM: f32 = 2.0;
/// Half the box around the drop of a point, in surface pixels.
const POINT: f32 = 24.0;
/// Closest and farthest a found text is shown from.
const READABLE: f32 = 0.7;

/// Something with words on a canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    Text(TextBoxId),
    /// A point or a zone.
    Place(BookmarkId),
}

impl Board {
    /// Everything with words on the visible layers, from top to bottom, with
    /// how far down they are and what they say as markdown.
    #[must_use]
    #[sismo::function("canvas_find::words")]
    pub fn words_down(&self) -> Vec<(Found, f32, String)> {
        let named = |name: &str, note: &str| format!("{name}\n\n{note}");
        let texts = self
            .doc
            .layers
            .iter()
            .filter(|layer| layer.visible)
            .flat_map(|layer| &layer.texts)
            .filter(|text| !text.is_blank())
            .map(|text| {
                let at = (text.frame.y, text.frame.x);
                (at, Found::Text(text.id), text.markdown.clone())
            });
        let zones = self.doc.zones().iter().map(|zone| {
            let at = (zone.frame.y0, zone.frame.x0);
            (at, Found::Place(zone.id), named(&zone.name, &zone.note))
        });
        let points = self.doc.bookmarks().iter().map(|point| {
            let at = self.bookmark_world_position(point);
            let name = self.doc.point_name(point.id).unwrap_or_default();
            (
                (at.y, at.x),
                Found::Place(point.id),
                named(name, &point.body),
            )
        });
        let mut all: Vec<_> = texts.chain(zones).chain(points).collect();
        all.sort_by(|(a, ..), (b, ..)| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        all.into_iter()
            .map(|((y, _), found, words)| (found, y, words))
            .collect()
    }

    /// World box of `found`; a point has no size.
    fn found_bounds(&self, found: Found) -> Option<Bounds> {
        match found {
            Found::Text(id) => {
                let text = self.doc.text(id)?;
                Some(text.frame.bounds(self.text_height(id)))
            }
            Found::Place(id) => {
                if let Some(zone) = self.doc.zone(id) {
                    return Some(zone.frame.bounds());
                }
                let at = self.bookmark_world_position(self.doc.bookmark(id)?);
                Some((at.x, at.y, at.x, at.y))
            }
        }
    }

    /// The view that shows `found`, as close as now when it fits.
    #[must_use]
    pub fn view_on_found(&self, found: Found) -> Option<Viewport> {
        let bounds = self.found_bounds(found)?;
        let fit = self.view_of(bounds)?.scale;
        let scale = self.viewport.scale.clamp(READABLE.min(fit), fit);
        self.view_at(
            f32::midpoint(bounds.0, bounds.2),
            f32::midpoint(bounds.1, bounds.3),
            scale,
        )
    }

    /// The view that shows words of a page in the boxes `lines`, moving
    /// sideways only when they would be out of sight.
    #[must_use]
    pub fn view_on_line(&self, lines: &[Bounds]) -> Option<Viewport> {
        let first = lines.first()?;
        let (x, y) = (
            f32::midpoint(first.0, first.2),
            f32::midpoint(first.1, first.3),
        );
        let (left, _) = self.screen_to_world(0.0, 0.0);
        let (right, _) = self.screen_to_world(self.last_surface_size.0, 0.0);
        let seen = left <= first.0 && first.2 <= right;
        let x = if seen { f32::midpoint(left, right) } else { x };
        self.view_at(x, y, self.viewport.scale)
    }

    /// How far down the sheet the view starts; `None` before it is
    /// measured.
    #[must_use]
    pub fn world_top(&self) -> Option<f32> {
        (self.last_surface_size.1 > 0.0).then(|| self.screen_to_world(0.0, 0.0).1)
    }

    /// Wash the words of a page in the boxes `lines`.
    pub fn mark_words(&mut self, lines: Vec<Bounds>) {
        self.found = None;
        self.found_lines = lines;
        self.notify();
    }

    /// The boxes of the words washed.
    #[cfg(test)]
    pub fn marked_words(&self) -> &[Bounds] {
        &self.found_lines
    }

    /// What has a line around it.
    #[cfg(test)]
    pub const fn found(&self) -> Option<Found> {
        self.found
    }

    /// Put a line around `found`, or around nothing.
    pub fn mark_found(&mut self, found: Option<Found>) {
        if self.found != found || !self.found_lines.is_empty() {
            self.found = found;
            self.found_lines.clear();
            self.notify();
        }
    }

    /// The line around what was found, in surface pixels.
    pub(super) fn paint_found(&self, canvas: &Canvas) {
        for line in &self.found_lines {
            let (x0, y0) = self.world_to_screen(line.0, line.1);
            let (x1, y1) = self.world_to_screen(line.2, line.3);
            let around = Rect::new(
                x0 - WORD_ROOM,
                y0 - WORD_ROOM,
                x1 + WORD_ROOM,
                y1 + WORD_ROOM,
            );
            let shape = RRect::new_rect_xy(around, WORD_ROOM, WORD_ROOM);
            let mut paint = Paint::default();
            paint.set_anti_alias(true);
            paint.set_color(self.accent().with_a(90));
            canvas.draw_rrect(shape, &paint);
        }
        let Some(b) = self.found.and_then(|found| self.found_bounds(found)) else {
            return;
        };
        let (x0, y0) = self.world_to_screen(b.0, b.1);
        let (x1, y1) = self.world_to_screen(b.2, b.3);
        let around = if matches!(self.found, Some(Found::Place(_))) && x1 - x0 < 1.0 {
            // The drop stands over its tip.
            Rect::new(
                x0 - POINT,
                POINT.mul_add(-1.6, y0),
                x1 + POINT,
                POINT.mul_add(0.4, y1),
            )
        } else {
            Rect::new(x0 - ROOM, y0 - ROOM, x1 + ROOM, y1 + ROOM)
        };
        let shape = RRect::new_rect_xy(around, ROUND, ROUND);
        let accent = self.accent();
        let mut paint = Paint::default();
        paint.set_anti_alias(true);
        paint.set_color(accent.with_a(28));
        canvas.draw_rrect(shape, &paint);
        paint.set_style(PaintStyle::Stroke);
        paint.set_stroke_width(2.0);
        paint.set_color(accent);
        canvas.draw_rrect(shape, &paint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc_op::DocOp;
    use crate::text_box::{AUTO_TEXT_COLOR, TextBox, TextFrame};

    fn write(board: &mut Board, at: (f32, f32), words: &str) -> TextBoxId {
        let id = TextBoxId::new_v4();
        let layer = board.doc().active_layer;
        board.apply_op(DocOp::AddText {
            layer_id: layer,
            text: TextBox {
                id,
                frame: TextFrame::at(at.0, at.1),
                markdown: words.to_owned(),
                color: AUTO_TEXT_COLOR,
            },
        });
        id
    }

    #[test]
    fn words_come_from_top_to_bottom_and_not_from_hidden_layers() {
        let mut board = Board::default();
        let low = write(&mut board, (0.0, 900.0), "Evaporador");
        let high = write(&mut board, (0.0, 100.0), "**Condensador**");
        write(&mut board, (0.0, 300.0), "  ");
        board.drop_point((10.0, 500.0));
        let point = board.picked_place().expect("dropped");
        let order: Vec<Found> = board
            .words_down()
            .into_iter()
            .map(|(found, ..)| found)
            .collect();
        assert_eq!(
            order,
            [Found::Text(high), Found::Place(point), Found::Text(low)]
        );
        let layer = board.doc().active_layer;
        board.apply_op(DocOp::SetLayerVisible {
            id: layer,
            visible: false,
        });
        assert_eq!(board.words_down().len(), 1, "only the point is left");
    }

    #[test]
    fn what_was_found_may_go_away() {
        let mut board = Board::default();
        board.set_surface_size(800.0, 600.0);
        let id = write(&mut board, (2_000.0, 900.0), "Evaporador");
        board.mark_found(Some(Found::Text(id)));
        assert!(board.view_on_found(Found::Text(id)).is_some());
        board.apply_op(DocOp::DeleteText { id });
        assert!(board.view_on_found(Found::Text(id)).is_none());
        let mut surface = freya_engine::prelude::raster_n32_premul((800, 600)).expect("a surface");
        board.paint_found(surface.canvas());
    }
}
