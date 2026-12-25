//! Points on the canvas: dropping them and asking for the one tapped.

use freya_canvas_bg::AttributionMode;

use super::surface::AnchorSourceRef;
use super::{Board, InputMode};
use crate::bookmark::WorldPoint;
use crate::ids::BookmarkId;

/// How near a tap has to land to be on a point (surface pixels).
pub(crate) const TAP_RADIUS: f32 = 20.0;
/// World distance at which a new point sticks to a stroke and follows it.
const STICKY_RADIUS: f32 = 40.0;

/// Points as the UI reaches them.
#[derive(Default)]
pub(super) struct Points {
    /// The page a point sits on, for canvases over a document.
    source: Option<AnchorSourceRef>,
    /// Tapped or just dropped, until the UI opens it.
    asked: Option<BookmarkId>,
}

impl std::fmt::Debug for Points {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Points")
            .field("asked", &self.asked)
            .finish_non_exhaustive()
    }
}

impl Board {
    pub(super) fn set_point_source(&mut self, source: Option<AnchorSourceRef>) {
        self.points.source = source;
    }

    /// The point the UI should open, once.
    pub const fn take_asked_point(&mut self) -> Option<BookmarkId> {
        self.points.asked.take()
    }

    /// Ask the UI to open the point at the surface point; `false` when
    /// there is none.
    pub(super) fn ask_for_point_at(&mut self, (x, y): (f32, f32)) -> bool {
        let Some(id) = self.bookmark_near_screen(x, y, TAP_RADIUS) else {
            return false;
        };
        self.points.asked = Some(id);
        self.notify();
        true
    }

    /// Drop a point with its tip at `(wx, wy)` (world) and ask the UI to
    /// open it. The point tool goes back to selecting.
    #[sismo::function("point::drop")]
    pub fn drop_point(&mut self, (wx, wy): (f32, f32)) {
        if self.is_read_only() {
            return;
        }
        let refs = self
            .points
            .source
            .as_ref()
            .filter(|_| self.background().attribution_mode() == AttributionMode::PerPage)
            .and_then(|source| Some(vec![source(self.background().locate(wx, wy)?)]))
            .unwrap_or_default();
        let id = self.add_bookmark_with_refs(
            WorldPoint::new(wx, wy),
            STICKY_RADIUS,
            crate::format::now(),
            refs,
        );
        self.points.asked = Some(id);
        if self.input_mode() == InputMode::Point {
            self.set_input_mode(InputMode::Lasso);
        }
        self.notify();
    }
}
