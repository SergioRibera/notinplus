//! The shadow of what is about to open: a dashed outline where the
//! document chosen in the picker will land.

use freya::prelude::*;
use freya_engine::prelude::{Paint, PaintStyle, PathEffect, RRect, Rect as SkRect};
use notin_i18n::tr;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{Icon, Text, TextRole, tokens};

use crate::components::drag_drop::use_drag;
use crate::library::PaneId;
use crate::space::Spot;

/// Where the document being chosen will open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Ghost {
    pub(super) pane: PaneId,
    pub(super) spot: Spot,
}

/// What is about to open, if anything. Shared by the picker, which is a
/// modal, and the panes under it.
pub(super) fn ghost() -> State<Option<Ghost>> {
    use_drag::<Ghost>()
}

/// Icon of a place a document can open at.
pub(super) fn icon(spot: Spot) -> Bytes {
    use freya::icons::lucide;
    match spot {
        Spot::Tab => lucide::panel_top(),
        Spot::Beside => lucide::columns_2(),
        Spot::Below => lucide::rows_2(),
    }
}

/// A box with a dashed outline.
fn dashed(corner: f32) -> Rect {
    let p = palette();
    let (fill, line) = (p.accent_soft, p.accent);
    rect()
        .interactive(false)
        .background(RenderCallback::new(move |ctx| {
            let RenderTarget::Background { canvas, .. } = &ctx.target else {
                return;
            };
            let bounds = SkRect::from_wh(ctx.size.width, ctx.size.height);
            let shape = RRect::new_rect_xy(bounds.with_inset((1.0, 1.0)), corner, corner);
            let mut paint = Paint::default();
            paint.set_anti_alias(true);
            paint.set_color(fill.with_a(235));
            canvas.draw_rrect(shape, &paint);
            paint.set_style(PaintStyle::Stroke);
            paint.set_stroke_width(2.0);
            paint.set_color(line);
            paint.set_path_effect(PathEffect::dash(&[10.0, 8.0], 0.0));
            canvas.draw_rrect(shape, &paint);
        }))
}

/// The slot the document takes in the tab strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct GhostTab;

impl Component for GhostTab {
    #[sismo::function("mesa::ghost_tab")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        dashed(tokens::radius::SM)
            .height(Size::px(32.0))
            .padding((0.0, 14.0, 0.0, 10.0))
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(6.0)
            .child(
                Icon::new(freya::icons::lucide::plus())
                    .size(14.0)
                    .color(p.accent_text),
            )
            .child(
                Text::new(tr!("mesa-ghost-tab"))
                    .role(TextRole::Strong)
                    .color(p.accent_text)
                    .lines(1),
            )
    }
}

/// The half of a pane the document takes, over that pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct GhostPane {
    pub(super) spot: Spot,
}

impl Component for GhostPane {
    #[sismo::function("mesa::ghost_pane")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let (at, width, height, text) = match self.spot {
            Spot::Tab => return rect().into_element(),
            Spot::Beside => (
                Position::new_absolute().top(0.0).right(0.0),
                50.0,
                100.0,
                tr!("mesa-ghost-beside"),
            ),
            Spot::Below => (
                Position::new_absolute().bottom(0.0).left(0.0),
                100.0,
                50.0,
                tr!("mesa-ghost-below"),
            ),
        };
        dashed(tokens::radius::LG)
            .position(at)
            .layer(Layer::Overlay)
            .width(Size::percent(width))
            .height(Size::percent(height))
            // Low, where neither the picker nor a toolbar covers it.
            .main_align(Alignment::End)
            .cross_align(Alignment::Center)
            .padding((0.0, 12.0, 88.0, 12.0))
            .spacing(8.0)
            .child(Icon::new(icon(self.spot)).size(24.0).color(p.accent_text))
            .child(
                Text::new(text)
                    .role(TextRole::Strong)
                    .color(p.accent_text)
                    .lines(1),
            )
            .into_element()
    }
}
