//! Floating UI that hangs from a point of the window and stays visible.

use std::cell::Cell;
use std::rc::Rc;

use freya::prelude::*;

use crate::viewport::{Held, Side, held_at, safe_frame};

/// Space kept between floating UI and the edges it may not cross.
const MARGIN: f32 = 8.0;

/// A child laid over everything, next to `anchor` (window coordinates).
///
/// Under it, or over it when [`Floating::above`] is set, flipped when that
/// side has no room and always inside what the system bars and the
/// keyboard leave visible. [`Floating::bounds`] narrows that further, to
/// keep clear of the bars of the screen around it.
#[derive(Clone, PartialEq)]
pub struct Floating {
    anchor: Area,
    above: bool,
    centered: bool,
    bounds: Option<Area>,
    clipped: bool,
    child: Element,
}

impl std::fmt::Debug for Floating {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Floating")
            .field("anchor", &self.anchor)
            .field("above", &self.above)
            .field("centered", &self.centered)
            .field("bounds", &self.bounds)
            .field("clipped", &self.clipped)
            .finish_non_exhaustive()
    }
}

impl Floating {
    #[must_use]
    pub fn new(anchor: Area, child: impl IntoElement) -> Self {
        Self {
            anchor,
            above: false,
            centered: false,
            bounds: None,
            clipped: false,
            child: child.into_element(),
        }
    }

    /// Prefer the side over the anchor.
    #[must_use]
    pub const fn above(mut self) -> Self {
        self.above = true;
        self
    }

    /// Centre the child on the anchor instead of lining up their left
    /// edges.
    #[must_use]
    pub const fn centered(mut self) -> Self {
        self.centered = true;
        self
    }

    /// Region (window coordinates) the child must also stay inside.
    #[must_use]
    pub const fn bounds(mut self, bounds: Area) -> Self {
        self.bounds = Some(bounds);
        self
    }

    /// Part of what holds it, and cut where that is cut, instead of over
    /// the whole window.
    #[must_use]
    pub const fn clipped(mut self) -> Self {
        self.clipped = true;
        self
    }
}

impl Component for Floating {
    #[cfg_attr(feature = "sismo", sismo::function("kit::floating"))]
    fn render(&self) -> impl IntoElement {
        let mut size = use_state(Size2D::default);
        let kept = use_hook(|| Rc::new(Cell::new(None::<Side>)));
        let frame = safe_frame();
        // Nothing of the region left on screen: the screen itself.
        let bounds = self
            .bounds
            .and_then(|bounds| bounds.intersection(&frame))
            .unwrap_or(frame);
        let size_now = *size.read();
        let measured = size_now.width > 0.0 && size_now.height > 0.0;
        let anchor = self.anchor;
        let side = Side::keep(
            kept.get(),
            anchor,
            size_now.height,
            self.above,
            bounds,
            MARGIN,
        );
        if measured {
            kept.set(Some(side));
        }
        let x = if self.centered {
            Held::centered(anchor.center().x, size_now.width, bounds, MARGIN)
        } else {
            Held::horizontal(anchor.min_x(), size_now.width, bounds, MARGIN)
        };
        let y = Held::vertical(anchor, size_now.height, side.over, bounds, MARGIN);
        held_at(
            x,
            y,
            rect()
                .on_sized(move |e: Event<SizedEventData>| size.set_if_modified(e.area.size))
                .child(self.child.clone()),
        )
        // An overlay is out of reach of every clip around it.
        .layer(if self.clipped {
            Layer::Relative(1)
        } else {
            Layer::Overlay
        })
        // Its place depends on its size: not seen until that is known.
        .opacity(if measured { 1.0 } else { 0.0 })
    }
}
