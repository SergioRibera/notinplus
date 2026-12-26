//! Uniform-grid spatial index over committed strokes.
//!
//! Buckets are 128-dp squares — a stroke registers under every bucket
//! its line goes through, not only those its points fall into: a straight
//! line is two points however long it is. Eraser queries hit-test against the
//! union of buckets touched by the eraser circle, pruning the O(N)
//! stroke scan to O(K) where K = strokes actually near the cursor.
//!
//! The index stores raw stroke ids ([`crate::brush::Stroke::id`]); it
//! does not own the strokes. Callers keep the index in sync via
//! [`insert`]/[`remove`] when the document mutates.

use std::collections::{HashMap, HashSet};

use crate::brush::InkPoint;
pub use crate::ids::StrokeId;

const BUCKET_DP: f32 = 128.0;

type BucketKey = (i32, i32);

#[derive(Debug, Default)]
pub struct SpatialIndex {
    buckets: HashMap<BucketKey, Vec<StrokeId>>,
}

impl SpatialIndex {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[sismo::function("spatial::clear")]
    pub fn clear(&mut self) {
        self.buckets.clear();
    }

    /// Index every bucket the point set touches. Duplicate keys are
    /// collapsed so a wiggly stroke doesn't register N times in the
    /// same bucket.
    #[sismo::function("spatial::insert")]
    pub fn insert(&mut self, id: StrokeId, points: &[InkPoint]) {
        for key in buckets_along(points) {
            self.buckets.entry(key).or_default().push(id);
        }
    }

    #[sismo::function("spatial::remove")]
    pub fn remove(&mut self, id: StrokeId, points: &[InkPoint]) {
        for key in buckets_along(points) {
            if let Some(v) = self.buckets.get_mut(&key) {
                v.retain(|x| *x != id);
                if v.is_empty() {
                    self.buckets.remove(&key);
                }
            }
        }
    }

    /// All stroke ids in any bucket the `(cx, cy, r)` circle overlaps.
    /// Broad-phase only — caller does the actual segment-vs-circle
    /// hit test. The eraser fires this per input sample, so we skip
    /// `HashSet` here and dedupe via sort — for the handful of ids a
    /// bucket-cell union produces, sort + dedup beats a hash-set alloc.
    #[must_use]
    #[sismo::function("spatial::query_circle")]
    pub fn query_circle(&self, cx: f32, cy: f32, r: f32) -> Vec<StrokeId> {
        let (min_x, min_y) = bucket_of(cx - r, cy - r);
        let (max_x, max_y) = bucket_of(cx + r, cy + r);
        let mut out: Vec<StrokeId> = Vec::new();
        for by in min_y..=max_y {
            for bx in min_x..=max_x {
                if let Some(v) = self.buckets.get(&(bx, by)) {
                    out.extend_from_slice(v);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// All stroke ids whose bucket overlaps the axis-aligned world
    /// rect. Broad-phase only — a stroke id here may still lie outside
    /// the rect if it lives in a bucket the rect grazes. Callers that
    /// need pixel-tight culling must intersect against the stroke's
    /// own geometry. Used by the paint pass to skip cached strokes
    /// far outside the viewport at high zoom.
    #[must_use]
    #[sismo::function("spatial::query_rect")]
    pub fn query_rect(&self, min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Vec<StrokeId> {
        let (bmin_x, bmin_y) = bucket_of(min_x, min_y);
        let (bmax_x, bmax_y) = bucket_of(max_x, max_y);
        let mut out: Vec<StrokeId> = Vec::new();
        for by in bmin_y..=bmax_y {
            for bx in bmin_x..=bmax_x {
                if let Some(v) = self.buckets.get(&(bx, by)) {
                    out.extend_from_slice(v);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// Every bucket the line through `points` crosses, once each.
fn buckets_along(points: &[InkPoint]) -> HashSet<BucketKey> {
    /// Longer than any line someone draws: coordinates that are not real
    /// ones never fill the memory.
    const MAX_SPAN: u32 = 1 << 14;
    let mut keys: HashSet<BucketKey> = points.iter().map(|p| bucket_of(p.x, p.y)).collect();
    for pair in points.windows(2) {
        let (a, b) = if pair[0].x <= pair[1].x {
            (&pair[0], &pair[1])
        } else {
            (&pair[1], &pair[0])
        };
        let (from, to) = (bucket_of(a.x, a.y), bucket_of(b.x, b.y));
        let (across, up) = (from.0.abs_diff(to.0), from.1.abs_diff(to.1));
        if across + up < 2 || across > MAX_SPAN || up > MAX_SPAN {
            continue;
        }
        let slope = (b.y - a.y) / (b.x - a.x).max(f32::EPSILON);
        let y_at = |x: f32| (x - a.x).mul_add(slope, a.y);
        for column in from.0..=to.0 {
            // Where the line comes into the column, and where it leaves.
            #[expect(clippy::cast_precision_loss, reason = "within the span of a line")]
            let left = column as f32 * BUCKET_DP;
            let enter = if column == from.0 { a.y } else { y_at(left) };
            let leave = if column == to.0 {
                b.y
            } else {
                y_at(left + BUCKET_DP)
            };
            let (first, last) = (bucket_of(left, enter).1, bucket_of(left, leave).1);
            // Rounding never takes it past its own ends.
            let (low, high) = (from.1.min(to.1), from.1.max(to.1));
            for row in first.min(last).max(low)..=first.max(last).min(high) {
                keys.insert((column, row));
            }
        }
    }
    keys
}

#[allow(clippy::cast_possible_truncation)]
fn bucket_of(x: f32, y: f32) -> BucketKey {
    (
        (x / BUCKET_DP).floor() as i32,
        (y / BUCKET_DP).floor() as i32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: f32, y: f32) -> InkPoint {
        InkPoint::new(x, y, 128, 0, 0)
    }

    #[test]
    fn query_finds_nearby() {
        let a = StrokeId::new_v4();
        let b = StrokeId::new_v4();
        let mut idx = SpatialIndex::new();
        idx.insert(a, &[pt(10.0, 10.0), pt(20.0, 20.0)]);
        idx.insert(b, &[pt(500.0, 500.0)]);
        let hits = idx.query_circle(15.0, 15.0, 20.0);
        assert!(hits.contains(&a));
        assert!(!hits.contains(&b));
    }

    #[test]
    fn remove_evicts() {
        let a = StrokeId::new_v4();
        let mut idx = SpatialIndex::new();
        idx.insert(a, &[pt(10.0, 10.0)]);
        idx.remove(a, &[pt(10.0, 10.0)]);
        assert!(idx.query_circle(10.0, 10.0, 5.0).is_empty());
    }
}
