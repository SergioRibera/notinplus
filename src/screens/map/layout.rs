//! Where cards go when nobody placed them.
//!
//! Connected cards form a group. A group reads from left to right,
//! starting at its most connected card, and groups are set out in rows.
//! The same cards and lines always give the same map.

use std::collections::VecDeque;

use super::view::Bounds;

/// Space around the cards of a group.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Gaps {
    /// Between columns, where lines run.
    column: f32,
    /// Between the cards of a column.
    row: f32,
}

impl Gaps {
    /// For lines that are only seen.
    pub(super) const PLAIN: Self = Self {
        column: 96.0,
        row: 44.0,
    };
    /// For lines with words on them.
    pub(super) const WORDED: Self = Self {
        column: 210.0,
        row: 96.0,
    };
}

/// Space around a group; its name sits in the one above.
const GROUP_GAP: f32 = 104.0;
/// Shape the whole map aims for, width over height.
const ASPECT: f32 = 1.7;
/// Least cards a column takes before it is split.
const MIN_ROWS: usize = 4;
/// Space an automatic card keeps from any other.
const CLEARANCE: f32 = 16.0;

/// Cards with the lines between them.
#[derive(Clone, Copy, Debug)]
pub(super) struct Input<'a> {
    /// Width and height of each card.
    pub(super) sizes: &'a [(f32, f32)],
    /// Lines, as pairs of card indices.
    pub(super) lines: &'a [(usize, usize)],
    /// Top left corner of the cards the user placed.
    pub(super) placed: &'a [Option<(f32, f32)>],
    pub(super) gaps: Gaps,
}

/// A laid out map.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Arrangement {
    /// Top left corner of each card.
    pub(super) corners: Vec<(f32, f32)>,
    /// Cards of each group, biggest group first.
    pub(super) groups: Vec<Vec<usize>>,
}

/// Cards reachable from each other, biggest group first.
#[must_use]
pub(super) fn groups(count: usize, lines: &[(usize, usize)]) -> Vec<Vec<usize>> {
    let near = neighbours(count, lines);
    let mut seen = vec![false; count];
    let mut out = Vec::new();
    for start in 0..count {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let mut group = vec![start];
        let mut at = 0;
        while let Some(&card) = group.get(at) {
            at += 1;
            for &next in &near[card] {
                if !seen[next] {
                    seen[next] = true;
                    group.push(next);
                }
            }
        }
        group.sort_unstable();
        out.push(group);
    }
    out.sort_by_key(|group| (std::cmp::Reverse(group.len()), group.first().copied()));
    out
}

fn neighbours(count: usize, lines: &[(usize, usize)]) -> Vec<Vec<usize>> {
    let mut near = vec![Vec::new(); count];
    for &(a, b) in lines {
        if a != b && a < count && b < count {
            if !near[a].contains(&b) {
                near[a].push(b);
            }
            if !near[b].contains(&a) {
                near[b].push(a);
            }
        }
    }
    near
}

/// Set out every card of `input`, leaving the placed ones alone.
#[must_use]
#[sismo::function("map::arrange")]
pub(super) fn arrange(input: Input<'_>) -> Arrangement {
    let count = input.sizes.len();
    let near = neighbours(count, input.lines);
    let groups = groups(count, input.lines);
    // Lines that start at each card.
    let mut starts = vec![0usize; count];
    for &(from, _) in input.lines {
        starts[from] += 1;
    }
    let mut corners = vec![(0.0, 0.0); count];
    for group in &groups {
        set_out(group, &near, &starts, input, &mut corners);
    }
    pack(&groups, input.sizes, &mut corners);
    respect(&groups, input, &mut corners);
    Arrangement { corners, groups }
}

/// The cards of a group in columns by their distance to its most
/// connected card (the one most lines start at, among equals), around
/// the origin.
fn set_out(
    group: &[usize],
    near: &[Vec<usize>],
    starts: &[usize],
    Input { sizes, gaps, .. }: Input<'_>,
    corners: &mut [(f32, f32)],
) {
    let Some(&root) = group
        .iter()
        .max_by_key(|&&card| (near[card].len(), starts[card], std::cmp::Reverse(card)))
    else {
        return;
    };
    let rows = most_rows(group.len());
    let mut middle = vec![None::<f32>; sizes.len()];
    let mut x = 0.0;
    for mut layer in layers(root, near) {
        // Each card goes next to what it is connected to, so lines
        // cross as little as a single pass can manage.
        layer.sort_by(|&a, &b| {
            pull(a, near, &middle)
                .total_cmp(&pull(b, near, &middle))
                .then(a.cmp(&b))
        });
        for column in layer.chunks(rows) {
            let height: f32 = column.iter().map(|&c| sizes[c].1 + gaps.row).sum::<f32>() - gaps.row;
            let mut y = -height / 2.0;
            for &card in column {
                corners[card] = (x, y);
                middle[card] = Some(sizes[card].1.mul_add(0.5, y));
                y += sizes[card].1 + gaps.row;
            }
            x += column.iter().map(|&c| sizes[c].0).fold(0.0, f32::max) + gaps.column;
        }
    }
}

/// Cards a column holds in a group of `count`: about as tall as wide.
const fn most_rows(count: usize) -> usize {
    let mut side = MIN_ROWS;
    // Columns are about twice as wide as rows are tall.
    while side * side < count * 2 {
        side += 1;
    }
    side
}

/// Cards by their distance to `root`.
fn layers(root: usize, near: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut depth = vec![usize::MAX; near.len()];
    depth[root] = 0;
    let mut queue = VecDeque::from([root]);
    let mut out: Vec<Vec<usize>> = Vec::new();
    while let Some(card) = queue.pop_front() {
        let level = depth[card];
        if out.len() <= level {
            out.push(Vec::new());
        }
        out[level].push(card);
        for &next in &near[card] {
            if depth[next] == usize::MAX {
                depth[next] = level + 1;
                queue.push_back(next);
            }
        }
    }
    out
}

/// Average height of the cards already set out that `card` connects to.
fn pull(card: usize, near: &[Vec<usize>], middle: &[Option<f32>]) -> f32 {
    let (sum, count) = near[card]
        .iter()
        .filter_map(|&n| middle[n])
        .fold((0.0, 0.0), |(sum, count), y| (sum + y, count + 1.0));
    if count > 0.0 { sum / count } else { 0.0 }
}

/// Area covered by the cards of `group`.
#[must_use]
pub(super) fn extent(group: &[usize], sizes: &[(f32, f32)], corners: &[(f32, f32)]) -> Bounds {
    group
        .iter()
        .map(|&c| card_area(corners[c], sizes[c]))
        .reduce(|a, b| a.union(&b))
        .unwrap_or_default()
}

fn card_area((x, y): (f32, f32), (w, h): (f32, f32)) -> Bounds {
    Bounds::new(x, y, x + w, y + h)
}

/// Put the groups side by side in rows, in order.
fn pack(groups: &[Vec<usize>], sizes: &[(f32, f32)], corners: &mut [(f32, f32)]) {
    let extents: Vec<Bounds> = groups.iter().map(|g| extent(g, sizes, corners)).collect();
    let area: f32 = extents
        .iter()
        .map(|b| (b.width() + GROUP_GAP) * (b.height() + GROUP_GAP))
        .sum();
    let widest = extents.iter().map(Bounds::width).fold(0.0, f32::max);
    let room = (area * ASPECT).sqrt().max(widest);
    let (mut x, mut y, mut tallest) = (0.0f32, 0.0f32, 0.0f32);
    for (group, extent) in groups.iter().zip(&extents) {
        if x > 0.0 && x + extent.width() > room {
            x = 0.0;
            y += tallest + GROUP_GAP;
            tallest = 0.0;
        }
        shift(group, corners, x - extent.x0, y - extent.y0);
        x += extent.width() + GROUP_GAP;
        tallest = tallest.max(extent.height());
    }
}

fn shift(group: &[usize], corners: &mut [(f32, f32)], dx: f32, dy: f32) {
    for &card in group {
        corners[card].0 += dx;
        corners[card].1 += dy;
    }
}

/// Give the placed cards their place. The rest of their group follows
/// them, and whatever was not placed moves out of the way.
fn respect(groups: &[Vec<usize>], input: Input<'_>, corners: &mut [(f32, f32)]) {
    let place = |card: usize| input.placed.get(card).copied().flatten();
    if (0..corners.len()).all(|card| place(card).is_none()) {
        return;
    }
    let mut taken: Vec<Bounds> = Vec::new();
    let (held, free): (Vec<_>, Vec<_>) = groups
        .iter()
        .partition(|group| group.iter().any(|&c| place(c).is_some()));
    for group in held {
        let (dx, dy, count) = group
            .iter()
            .filter_map(|&c| Some((place(c)?, corners[c])))
            .fold((0.0, 0.0, 0.0), |(dx, dy, n), (to, from)| {
                (dx + to.0 - from.0, dy + to.1 - from.1, n + 1.0)
            });
        shift(group, corners, dx / count, dy / count);
        let mut settled: Vec<Bounds> = Vec::new();
        for &card in group {
            if let Some(at) = place(card) {
                corners[card] = at;
                settled.push(card_area(at, input.sizes[card]));
            }
        }
        for &card in group {
            if place(card).is_none() {
                clear(&mut corners[card], input.sizes[card], &settled, CLEARANCE);
                settled.push(card_area(corners[card], input.sizes[card]));
            }
        }
        taken.push(extent(group, input.sizes, corners));
    }
    for group in free {
        let area = extent(group, input.sizes, corners);
        let mut corner = (area.x0, area.y0);
        clear(
            &mut corner,
            (area.width(), area.height()),
            &taken,
            GROUP_GAP / 2.0,
        );
        shift(group, corners, 0.0, corner.1 - area.y0);
        taken.push(extent(group, input.sizes, corners));
    }
}

/// Move a box down until it touches none of `others`.
fn clear(corner: &mut (f32, f32), size: (f32, f32), others: &[Bounds], gap: f32) {
    // Each step passes below one of them for good.
    for _ in 0..=others.len() {
        let area = card_area(*corner, size).grown(gap - 1.0);
        let Some(hit) = others.iter().find(|o| o.touches(&area)) else {
            return;
        };
        corner.1 = hit.y1 + gap;
    }
}

#[cfg(test)]
mod tests {
    use super::{Gaps, Input, arrange, card_area, groups};

    const CARD: (f32, f32) = (200.0, 52.0);

    fn overlaps(corners: &[(f32, f32)]) -> bool {
        corners.iter().enumerate().any(|(i, &a)| {
            corners[i + 1..]
                .iter()
                .any(|&b| card_area(a, CARD).touches(&card_area(b, CARD)))
        })
    }

    #[test]
    fn connected_cards_are_one_group() {
        assert_eq!(
            groups(5, &[(0, 3), (3, 4)]),
            [vec![0, 3, 4], vec![1], vec![2]]
        );
    }

    #[test]
    fn a_group_reads_from_its_most_connected_card() {
        let out = arrange(Input {
            sizes: &[CARD; 4],
            lines: &[(1, 0), (1, 2), (1, 3)],
            placed: &[],
            gaps: Gaps::PLAIN,
        });
        assert!(
            [0, 2, 3]
                .iter()
                .all(|&c| out.corners[c].0 > out.corners[1].0)
        );
    }

    #[test]
    fn nothing_overlaps_in_a_big_library() {
        let mut lines: Vec<(usize, usize)> = (1..90).map(|i| (0, i)).collect();
        lines.extend((100..180).map(|i| (i, i + 1)));
        lines.extend([(200, 201), (202, 203), (203, 204)]);
        let out = arrange(Input {
            sizes: &[CARD; 240],
            lines: &lines,
            placed: &[],
            gaps: Gaps::PLAIN,
        });
        assert!(!overlaps(&out.corners));
        assert_eq!(
            out,
            arrange(Input {
                sizes: &[CARD; 240],
                lines: &lines,
                placed: &[],
                gaps: Gaps::PLAIN,
            }),
            "the same library draws the same map"
        );
    }

    #[test]
    fn a_placed_card_stays_and_the_rest_make_room() {
        let mut placed = [None; 5];
        placed[0] = Some((5000.0, 40.0));
        let out = arrange(Input {
            sizes: &[CARD; 5],
            lines: &[(0, 1), (0, 2), (3, 4)],
            placed: &placed,
            gaps: Gaps::PLAIN,
        });
        assert_eq!(out.corners[0], (5000.0, 40.0));
        assert!(
            (out.corners[1].0 - 5000.0).abs() < 600.0,
            "its group follows"
        );
        assert!(!overlaps(&out.corners));

        placed[3] = Some((5000.0, 50.0));
        let out = arrange(Input {
            sizes: &[CARD; 5],
            lines: &[(0, 1), (0, 2), (3, 4)],
            placed: &placed,
            gaps: Gaps::PLAIN,
        });
        assert_eq!(out.corners[3], (5000.0, 50.0), "even on top of another");
    }

    #[test]
    fn an_empty_map_is_fine() {
        let out = arrange(Input {
            sizes: &[],
            lines: &[],
            placed: &[],
            gaps: Gaps::PLAIN,
        });
        assert_eq!(out.corners, []);
    }
}
