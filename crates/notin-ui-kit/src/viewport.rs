//! Window-area context for popup placement.
//!
//! `AppShell` provides a [`ViewportArea`] via `provide_context`;
//! popovers consume it to clamp their global position inside the
//! visible window. Without the context, popups fall back to a naive
//! "anchor below" placement (fine for small windows / desktop but
//! can clip on mobile when the trigger sits near the bottom edge).

use freya::prelude::*;

use crate::modal::ModalChrome;

/// Shared window-area signal. Store the `State<Area>` of a top-level
/// rect that `on_sized`-captures the full window.
#[derive(Clone, Copy)]
pub struct ViewportArea(pub State<Area>);

impl PartialEq for ViewportArea {
    fn eq(&self, _other: &Self) -> bool {
        // Instance equality is enough — the inner signal does the diffing.
        true
    }
}

impl std::fmt::Debug for ViewportArea {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewportArea").finish_non_exhaustive()
    }
}

impl ViewportArea {
    /// Read the current viewport area. Default (0×0) when the probe
    /// has not been laid out yet; callers should treat a zero-sized
    /// area as "unknown" and skip clamping.
    #[must_use]
    pub fn get(self) -> Area {
        *self.0.read()
    }
}

/// Scoped sibling of [`ViewportArea`] for popups that must stay inside
/// a specific sub-region of the window (a canvas pane, a split-view
/// half, etc.) instead of the whole viewport.
///
/// Shells install one of these per pane; descendants consume it to clamp
/// against the pane's bounds.
#[derive(Clone, Copy)]
pub struct PaneArea(pub State<Area>);

impl PartialEq for PaneArea {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for PaneArea {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PaneArea").finish_non_exhaustive()
    }
}

impl PaneArea {
    #[must_use]
    pub fn get(self) -> Area {
        *self.0.read()
    }
}

/// Compute a vertical top offset for a popup anchored to `trigger`.
/// `below_top` is the default position (just below the trigger);
/// `popup_height` is the popup's own (or capped) height.
///
/// Flips above the trigger when placing below would overflow the
/// viewport. When neither direction fits (popup larger than the whole
/// viewport) the result clamps against the viewport top so at least
/// the start of the popup stays visible.
#[must_use]
pub fn clamp_popup_top(
    viewport: Area,
    trigger: Area,
    below_top: f32,
    popup_height: f32,
    margin: f32,
) -> f32 {
    if viewport.width() <= 0.0 || viewport.height() <= 0.0 {
        return below_top;
    }
    let viewport_bottom = viewport.max_y();
    let viewport_top = viewport.min_y();
    let fits_below = below_top + popup_height + margin <= viewport_bottom;
    if fits_below {
        return below_top;
    }
    let above_top = trigger.min_y() - popup_height - margin;
    if above_top >= viewport_top + margin {
        above_top
    } else {
        (viewport_bottom - popup_height - margin).max(viewport_top + margin)
    }
}

/// Horizontal clamp — pins the popup inside the viewport width with
/// `margin` keep-out on both sides. Returns the adjusted left offset.
#[must_use]
pub fn clamp_popup_left(viewport: Area, left: f32, popup_width: f32, margin: f32) -> f32 {
    if viewport.width() <= 0.0 {
        return left;
    }
    let min_left = viewport.min_x() + margin;
    let max_left = viewport.max_x() - popup_width - margin;
    if max_left <= min_left {
        min_left
    } else {
        left.clamp(min_left, max_left)
    }
}

/// Point-based variant for callers that only know the anchor Y
/// (gesture location) and not a full trigger area.
///
/// `anchor_y` is the trigger line in viewport coords; `below_top` is where the
/// popup would sit when placed below. Flips above the anchor if below would
/// overflow.
#[must_use]
pub fn clamp_popup_top_from_point(
    viewport: Area,
    anchor_y: f32,
    below_top: f32,
    popup_height: f32,
    margin: f32,
) -> f32 {
    if viewport.width() <= 0.0 || viewport.height() <= 0.0 {
        return below_top;
    }
    let viewport_bottom = viewport.max_y();
    let viewport_top = viewport.min_y();
    let fits_below = below_top + popup_height + margin <= viewport_bottom;
    if fits_below {
        return below_top;
    }
    let above_top = anchor_y - popup_height - margin;
    if above_top >= viewport_top + margin {
        above_top
    } else {
        (viewport_bottom - popup_height - margin).max(viewport_top + margin)
    }
}

/// Edges of the window that system bars, display cutouts and the soft
/// keyboard cover, in layout units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gutters {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Gutters {
    /// `area` without the covered edges.
    #[must_use]
    pub fn inside(self, area: Area) -> Area {
        Area::new(
            (area.min_x() + self.left, area.min_y() + self.top).into(),
            (
                (area.width() - self.left - self.right).max(0.0),
                (area.height() - self.top - self.bottom).max(0.0),
            )
                .into(),
        )
    }
}

/// The part of the window floating UI may use, in window coordinates:
/// the window without the edges the host's [`ModalChrome`] reports as
/// covered. Subscribes the caller to the window size and the gutters.
#[must_use]
pub fn safe_frame() -> Area {
    let window = try_consume_context::<ViewportArea>()
        .map(ViewportArea::get)
        .filter(|area| area.width() > 0.0 && area.height() > 0.0)
        .unwrap_or_else(|| Area::from_size(*Platform::get().current_window().root_size.read()));
    try_consume_context::<ModalChrome>()
        .unwrap_or_default()
        .gutters()
        .inside(window)
}

/// How much of the window's bottom the system bar or the keyboard covers.
/// Subscribes the caller to it.
pub(crate) fn covered_bottom() -> f32 {
    try_consume_context::<ModalChrome>()
        .unwrap_or_default()
        .gutters()
        .bottom
}

/// Between a popup and its trigger.
const GAP: f32 = 8.0;

/// Where a popup sized `size` goes for a trigger at `anchor`, as its
/// `(left, top)`.
///
/// Under the trigger (over it when `above` is preferred), flipped to the
/// other side when it does not fit, and always inside `bounds` less
/// `margin`, wherever the trigger is. A popup larger than `bounds` starts
/// at its top.
#[must_use]
pub fn place_popup(
    anchor: Area,
    size: (f32, f32),
    above: bool,
    bounds: Area,
    margin: f32,
) -> (f32, f32) {
    let over = opens_over(anchor, size.1, above, bounds, margin);
    let y = Held::vertical(anchor, size.1, over, bounds, margin);
    let x = Held::horizontal(anchor.min_x(), size.0, bounds, margin);
    (x.start(size.0), y.start(size.1))
}

/// Whether a popup `height` tall opens over its trigger: on the side it
/// prefers when it fits there, else on the other one, else where there is
/// more room.
#[must_use]
pub(crate) fn opens_over(
    anchor: Area,
    height: f32,
    above: bool,
    bounds: Area,
    margin: f32,
) -> bool {
    let (over, under) = rooms(anchor, bounds, margin);
    match (above, over >= height, under >= height) {
        (true, true, _) | (false, true, false) => true,
        (_, _, true) => false,
        (_, false, false) => over > under,
    }
}

/// Room over and under `anchor` inside `bounds`. None on a side whose
/// edge of the trigger is itself out of `bounds`.
pub(crate) fn rooms(anchor: Area, bounds: Area, margin: f32) -> (f32, f32) {
    let (min, max) = (bounds.min_y() + margin, bounds.max_y() - margin);
    let (over, under) = (anchor.min_y() - GAP, anchor.max_y() + GAP);
    (
        if over > max {
            0.0
        } else {
            (over - min).max(0.0)
        },
        if under < min {
            0.0
        } else {
            (max - under).max(0.0)
        },
    )
}

/// The point of a popup that stays put while its size changes, on one
/// axis. Laying the popup out from it, and not from a corner worked out
/// from the last size, is what keeps a popup that grows from being drawn
/// out of place first and moved after.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Held {
    /// Its top or left edge.
    Start(f32),
    /// Its middle.
    Middle(f32),
    /// Its bottom or right edge.
    End(f32),
}

impl Held {
    /// Up and down, for a popup `height` tall `over` or under `anchor`.
    pub(crate) fn vertical(
        anchor: Area,
        height: f32,
        over: bool,
        bounds: Area,
        margin: f32,
    ) -> Self {
        let wanted = if over {
            Self::End(anchor.min_y() - GAP)
        } else {
            Self::Start(anchor.max_y() + GAP)
        };
        wanted.inside(height, bounds.min_y() + margin, bounds.max_y() - margin)
    }

    /// Sideways, for a popup `width` wide that lines up with `left`.
    pub(crate) fn horizontal(left: f32, width: f32, bounds: Area, margin: f32) -> Self {
        Self::Start(left).inside(width, bounds.min_x() + margin, bounds.max_x() - margin)
    }

    /// Sideways, for a popup `width` wide centred on `middle`.
    pub(crate) fn centered(middle: f32, width: f32, bounds: Area, margin: f32) -> Self {
        Self::Middle(middle).inside(width, bounds.min_x() + margin, bounds.max_x() - margin)
    }

    /// Hold on to the edge of `min..max` that something `size` long would
    /// cross; to the first one when it crosses both.
    fn inside(self, size: f32, min: f32, max: f32) -> Self {
        let start = self.start(size);
        if start < min || size > max - min {
            Self::Start(min)
        } else if start + size > max {
            Self::End(max)
        } else {
            self
        }
    }

    /// Where something `size` long starts.
    pub(crate) fn start(self, size: f32) -> f32 {
        match self {
            Self::Start(at) => at,
            Self::Middle(at) => at - size / 2.0,
            Self::End(at) => at - size,
        }
    }
}

/// `child` laid out from what holds it on each axis, in the window.
///
/// Around it goes a box as wide as twice the window, which lets presses
/// through: only that centres a child of any width.
pub(crate) fn held_at(x: Held, y: Held, child: Rect) -> Rect {
    let window = *Platform::get().current_window().root_size.read();
    let position = match y {
        Held::Start(at) | Held::Middle(at) => Position::new_global().top(at),
        Held::End(at) => Position::new_global().bottom(window.height - at),
    };
    match x {
        Held::Start(at) => child.position(position.left(at)),
        Held::End(at) => child.position(position.right(window.width - at)),
        Held::Middle(at) => rect()
            .position(position.left(at - window.width))
            .width(Size::px(2.0 * window.width))
            .cross_align(Alignment::Center)
            .child(child),
    }
}

/// Which side of its trigger a popup opened on, kept while neither the
/// trigger nor the space around it changes: growing must not send it to
/// the other side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Side {
    anchor: Area,
    bounds: Area,
    pub(crate) over: bool,
    /// Whether it fitted there.
    pub(crate) fits: bool,
}

impl Side {
    /// The side for a popup now `height` tall.
    pub(crate) fn keep(
        before: Option<Self>,
        anchor: Area,
        height: f32,
        above: bool,
        bounds: Area,
        margin: f32,
    ) -> Self {
        if let Some(before) = before
            && before.anchor == anchor
            && before.bounds == bounds
        {
            return before;
        }
        let over = opens_over(anchor, height, above, bounds, margin);
        let (room_over, room_under) = rooms(anchor, bounds, margin);
        Self {
            anchor,
            bounds,
            over,
            fits: height <= if over { room_over } else { room_under },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
        Area::new((x, y).into(), (w, h).into())
    }

    #[test]
    fn a_popup_near_the_bottom_opens_over_its_trigger() {
        let bounds = area(0.0, 0.0, 800.0, 600.0);
        let (_, top) = place_popup(
            area(10.0, 540.0, 40.0, 30.0),
            (200.0, 160.0),
            false,
            bounds,
            8.0,
        );
        assert!((top - (540.0 - 8.0 - 160.0)).abs() < 1e-4);
    }

    #[test]
    fn a_popup_never_crosses_the_right_edge() {
        let bounds = area(0.0, 0.0, 800.0, 600.0);
        let (left, _) = place_popup(
            area(760.0, 40.0, 30.0, 30.0),
            (200.0, 100.0),
            false,
            bounds,
            8.0,
        );
        assert!((left - (800.0 - 8.0 - 200.0)).abs() < 1e-4);
    }

    #[test]
    fn a_popup_taller_than_the_bounds_starts_at_their_top() {
        let bounds = area(0.0, 24.0, 800.0, 300.0);
        let (_, top) = place_popup(
            area(10.0, 100.0, 30.0, 30.0),
            (200.0, 500.0),
            false,
            bounds,
            8.0,
        );
        assert!((top - 32.0).abs() < 1e-4);
    }

    #[test]
    fn gutters_cut_every_edge() {
        let inside = Gutters {
            top: 24.0,
            right: 0.0,
            bottom: 300.0,
            left: 10.0,
        }
        .inside(area(0.0, 0.0, 800.0, 1000.0));
        assert_eq!(inside, area(10.0, 24.0, 790.0, 676.0));
    }

    #[test]
    fn a_popup_stays_inside_when_its_trigger_leaves() {
        let bounds = area(100.0, 100.0, 600.0, 400.0);
        for (x, y) in [
            (300.0, -400.0),
            (300.0, 60.0),
            (300.0, 480.0),
            (300.0, 900.0),
            (-500.0, 300.0),
            (900.0, 300.0),
        ] {
            for above in [false, true] {
                let (left, top) =
                    place_popup(area(x, y, 80.0, 30.0), (200.0, 50.0), above, bounds, 8.0);
                assert!((108.0..=492.0).contains(&left), "{x},{y}: left {left}");
                assert!((108.0..=442.0).contains(&top), "{x},{y}: top {top}");
            }
        }
    }

    #[test]
    fn what_grows_keeps_the_edge_next_to_its_trigger() {
        let bounds = area(0.0, 0.0, 800.0, 600.0);
        let anchor = area(300.0, 500.0, 40.0, 30.0);
        let side = Side::keep(None, anchor, 100.0, false, bounds, 8.0);
        assert!(side.over && side.fits);
        for height in [100.0, 250.0, 480.0] {
            let side = Side::keep(Some(side), anchor, height, false, bounds, 8.0);
            let held = Held::vertical(anchor, height, side.over, bounds, 8.0);
            assert_eq!(held, Held::End(492.0));
        }
        // Another trigger may open on the other side.
        let moved = area(300.0, 40.0, 40.0, 30.0);
        assert!(!Side::keep(Some(side), moved, 100.0, false, bounds, 8.0).over);
    }
}
