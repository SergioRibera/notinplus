//! Places of a canvas other documents can point at: points and zones.
//!
//! A point is a [`Bookmark`](crate::bookmark::Bookmark), whose stored form
//! never changes; its name is kept apart, by id. A zone is a rectangle with
//! a name and a note. Both share one id space, so a link to either has the
//! same shape, and one that is deleted leaves a [`Trace`] behind: what it
//! was called and where it was.

use crate::bookmark::{Rgba, TimestampMs};
use crate::ids::BookmarkId;

/// Colours a place can have; the first is the one it starts with.
pub const PLACE_COLORS: [Rgba; 5] = [
    [0x55, 0x66, 0xE0, 0xFF],
    [0xE8, 0x73, 0x5E, 0xFF],
    [0x2E, 0x8A, 0x57, 0xFF],
    [0xE0, 0xA8, 0x45, 0xFF],
    [0x7A, 0x55, 0xB5, 0xFF],
];

/// Shortest side of a zone, in world units.
pub const ZONE_MIN_SIDE: f32 = 24.0;

/// World rectangle: least corner, then greatest.
#[istmo::message]
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Frame {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Frame {
    /// The rectangle between two opposite corners.
    #[must_use]
    pub const fn between((ax, ay): (f32, f32), (bx, by): (f32, f32)) -> Self {
        Self {
            x0: ax.min(bx),
            y0: ay.min(by),
            x1: ax.max(bx),
            y1: ay.max(by),
        }
    }

    /// `None` when a side is not a number.
    #[must_use]
    pub fn checked(self) -> Option<Self> {
        [self.x0, self.y0, self.x1, self.y1]
            .iter()
            .all(|side| side.is_finite())
            .then(|| Self::between((self.x0, self.y0), (self.x1, self.y1)))
    }

    /// `(min_x, min_y, max_x, max_y)`.
    #[must_use]
    pub const fn bounds(self) -> (f32, f32, f32, f32) {
        (self.x0, self.y0, self.x1, self.y1)
    }

    /// Pushed out by `by` on every side.
    #[must_use]
    pub fn grown(self, by: f32) -> Self {
        Self {
            x0: self.x0 - by,
            y0: self.y0 - by,
            x1: self.x1 + by,
            y1: self.y1 + by,
        }
    }

    /// At least [`ZONE_MIN_SIDE`] on each side, around the same middle.
    #[must_use]
    pub fn at_least(self) -> Self {
        let wide = |a: f32, b: f32| {
            let room = (ZONE_MIN_SIDE - (b - a)).max(0.0) * 0.5;
            (a - room, b + room)
        };
        let ((x0, x1), (y0, y1)) = (wide(self.x0, self.x1), wide(self.y0, self.y1));
        Self { x0, y0, x1, y1 }
    }
}

impl From<(f32, f32, f32, f32)> for Frame {
    fn from((x0, y0, x1, y1): (f32, f32, f32, f32)) -> Self {
        Self { x0, y0, x1, y1 }
    }
}

/// A named part of a canvas.
#[istmo::message]
#[derive(Clone, PartialEq, Debug)]
pub struct Zone {
    /// Shares its space with the ids of points.
    pub id: BookmarkId,
    pub frame: Frame,
    pub name: String,
    /// Markdown.
    pub note: String,
    /// `None` is the first of [`PLACE_COLORS`].
    pub color: Option<Rgba>,
    pub created_at: TimestampMs,
    pub updated_at: TimestampMs,
}

/// What stays of a deleted place, for the links that still point at it.
#[istmo::message]
#[derive(Clone, PartialEq, Debug)]
pub struct Trace {
    pub name: String,
    /// Where it was; a point has no size.
    pub frame: Frame,
}
