//! Paints a [`Scene`].
//!
//! Hundreds of cards move at once when a map is dragged or zoomed, so
//! they are drawn, not laid out: one pass over what shows, with text
//! and icons kept from one frame to the next.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use freya::prelude::{Bytes, Color};
use freya_engine::prelude::{
    Canvas, Color as SkColor, FontCollection, FontMgr, FontStyle, Paint, PaintCap, PaintStyle,
    Paragraph, ParagraphBuilder, ParagraphStyle, PathBuilder, PathEffect, Picture, PictureRecorder,
    Rect as SkRect, Slant, TextStyle, Weight, Width, svg,
};
use notin_i18n::tr;
use notin_ui_kit::theme::{Palette, on_color};

use super::scene::{
    CARD_HEAD, Card, DETAIL_HEIGHT, DOT_RADIUS, HANDLE_RADIUS, Level, Line, MAX_ROWS, Moved, Route,
    Scene, Stroke,
};
use super::view::{Bounds, Frame, View};

/// Widths a name is laid out for go in steps of this many pixels, so
/// zooming does not lay out every name again on each frame.
const WIDTH_STEP: f32 = 8.0;
/// Corner radius of a card and of what is inside it.
const CARD_RADIUS: f32 = 12.0;
const INNER_RADIUS: f32 = 8.0;
/// Side of the tinted square with the icon.
const BADGE: f32 = 32.0;
const BADGE_INSET: f32 = 10.0;
const ICON: f32 = 18.0;
/// Opacity of what the selection leaves out.
const RESTING: f32 = 0.35;
/// Smallest size of the words over a line.
const LABEL_LEAST: f32 = 0.75;
/// Texts kept between frames before starting over.
const TEXTS_KEPT: usize = 4096;

/// What is picked out of the map, and what the hand is doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Focus {
    pub(super) selected: Option<usize>,
    /// Cards that stay lit; `None` lights all of them.
    pub(super) lit: Option<HashSet<usize>>,
    pub(super) moved: Moved,
    /// Card a new line would reach.
    pub(super) target: Option<usize>,
    /// Loose end of a line being drawn, in stage pixels.
    pub(super) loose: Option<(LooseFrom, (f32, f32))>,
    /// Words over the handle of the selected card.
    pub(super) hint: String,
}

/// Where a line being drawn starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum LooseFrom {
    Card(usize),
    /// A point of the stage, for something dragged in from outside.
    Stage((f32, f32)),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Face {
    Title,
    /// A name on a small card, sized for the stage.
    Small,
    Caption,
    Row,
    /// Names of groups and labels, sized for the stage.
    Group,
    Label,
}

impl Face {
    const fn size(self) -> f32 {
        match self {
            Self::Title | Self::Row | Self::Group => 13.0,
            Self::Caption => 11.5,
            Self::Label | Self::Small => 12.0,
        }
    }

    const fn weight(self) -> Weight {
        match self {
            Self::Title | Self::Small | Self::Group | Self::Label => Weight::SEMI_BOLD,
            Self::Caption | Self::Row => Weight::NORMAL,
        }
    }
}

/// Texts and icons ready to draw.
#[derive(Default)]
pub(super) struct Painter {
    texts: HashMap<(Face, String, u32, u32), Paragraph>,
    icons: HashMap<(u64, u32), Option<Picture>>,
}

impl std::fmt::Debug for Painter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Painter")
            .field("texts", &self.texts.len())
            .field("icons", &self.icons.len())
            .finish()
    }
}

fn sk(color: Color) -> SkColor {
    SkColor::from_argb(color.a(), color.r(), color.g(), color.b())
}

fn rect(b: &Bounds) -> SkRect {
    SkRect::new(b.x0, b.y0, b.x1, b.y1)
}

fn fill(color: Color) -> Paint {
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(sk(color));
    paint
}

fn outline(color: Color, width: f32) -> Paint {
    let mut paint = fill(color);
    paint.set_style(PaintStyle::Stroke);
    paint.set_stroke_width(width);
    paint
}

/// Paint of a line of `stroke`, `unit` map units per stage pixel.
fn line_paint(stroke: Stroke, p: &Palette, unit: f32) -> Paint {
    let mut paint = match stroke {
        Stroke::Strong => outline(p.accent, 2.4 * unit),
        Stroke::Plain => outline(p.t2, 1.8 * unit),
        Stroke::Thin => outline(p.t3, 1.1 * unit),
        Stroke::Proposed => {
            let mut paint = outline(p.accent, 1.6 * unit);
            paint.set_path_effect(PathEffect::dash(&[8.0 * unit, 6.0 * unit], 0.0));
            paint
        }
    };
    paint.set_stroke_cap(PaintCap::Round);
    paint
}

/// The surface and the fonts of one frame.
pub(super) struct Target<'a> {
    pub(super) canvas: &'a Canvas,
    pub(super) fonts: &'a FontCollection,
    pub(super) families: &'a [std::borrow::Cow<'static, str>],
    pub(super) palette: &'a Palette,
}

impl std::fmt::Debug for Target<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Target").finish_non_exhaustive()
    }
}

impl Painter {
    /// Draw `scene` as `view` shows it on a stage of `frame`'s size.
    #[sismo::function("map::paint")]
    pub(super) fn paint(
        &mut self,
        on: &Target<'_>,
        scene: &Scene,
        view: View,
        frame: &Frame,
        focus: &Focus,
    ) {
        if self.texts.len() > TEXTS_KEPT {
            self.texts.clear();
        }
        let shown = view.visible(frame).grown(DETAIL_HEIGHT);
        let level = Level::of(view.scale);
        let routes = scene.routes(focus.moved);
        let lit = |card: usize| focus.lit.as_ref().is_none_or(|lit| lit.contains(&card));
        let canvas = on.canvas;
        // What rests goes first, faded as a whole, so what is lit is
        // never under it.
        for resting in [true, false] {
            if resting && focus.lit.is_none() {
                continue;
            }
            canvas.save();
            if resting {
                canvas.save_layer_alpha_f(None, RESTING);
            }
            canvas.translate((view.tx, view.ty));
            canvas.scale((view.scale, view.scale));
            for (line, route) in scene.lines.iter().zip(&routes) {
                let on_focus = focus.lit.is_none()
                    || focus
                        .selected
                        .is_none_or(|s| line.from.card == s || line.to.card == s)
                        && lit(line.from.card)
                        && lit(line.to.card);
                if on_focus == resting {
                    continue;
                }
                if level == Level::Far {
                    let (a, b) = (
                        scene.area(line.from.card, focus.moved).center(),
                        scene.area(line.to.card, focus.moved).center(),
                    );
                    canvas.draw_line(a, b, &line_paint(line.stroke, on.palette, 1.0 / view.scale));
                } else {
                    draw_route(canvas, route, line.stroke, line.arrow, on.palette);
                }
            }
            for (i, card) in scene.cards.iter().enumerate() {
                let area = scene.area(i, focus.moved);
                if lit(i) == resting || !area.touches(&shown) {
                    continue;
                }
                let selected = focus.selected == Some(i) || focus.target == Some(i);
                if level == Level::Far {
                    dot(canvas, card, &area, selected, on.palette, view.scale);
                } else {
                    self.card(on, card, &area, view.scale, selected);
                }
            }
            canvas.restore();
            if resting {
                canvas.restore();
            }
        }
        self.over(on, scene, &routes, view, focus);
    }

    /// Everything that keeps its size at any zoom: names of groups,
    /// labels, the handle and the line being drawn.
    fn over(
        &mut self,
        on: &Target<'_>,
        scene: &Scene,
        routes: &[Route],
        view: View,
        focus: &Focus,
    ) {
        let (canvas, p) = (on.canvas, on.palette);
        let level = Level::of(view.scale);
        for group in scene.groups.iter().filter(|_| focus.lit.is_none()) {
            let Some(area) = group
                .cards
                .iter()
                .map(|&c| scene.area(c, focus.moved))
                .reduce(|a, b| a.union(&b))
            else {
                continue;
            };
            if level == Level::Far {
                let (x, y) = view.to_stage((area.center().0, area.y1));
                let text = self.text(on, Face::Group, &group.name, p.t1, 180.0);
                text.paint(
                    canvas,
                    (x - text.longest_line() / 2.0, y + DOT_RADIUS + 4.0),
                );
            } else {
                let (x, y) = view.to_stage((area.x0, area.y0));
                let text = self.text(on, Face::Group, &group.name, p.t2, 320.0);
                text.paint(canvas, (x, y - 34.0));
            }
        }
        if level != Level::Far {
            for (line, route) in scene.lines.iter().zip(routes) {
                let near = focus
                    .lit
                    .as_ref()
                    .is_none_or(|lit| lit.contains(&line.from.card) && lit.contains(&line.to.card));
                if let Some(label) = line.label.as_deref()
                    && near
                    && (line.labelled || level == Level::Near)
                {
                    let at = view.to_stage(route.middle());
                    canvas.save();
                    canvas.translate(at);
                    // Smaller with its cards, as far as it can be read.
                    let size = view.scale.clamp(LABEL_LEAST, 1.0);
                    canvas.scale((size, size));
                    self.label(on, label, line);
                    canvas.restore();
                }
            }
        }
        if let Some((from, to)) = focus.loose {
            let from = match from {
                LooseFrom::Card(card) => scene.handle(card, view, focus.moved),
                LooseFrom::Stage(at) => at,
            };
            canvas.draw_line(from, to, &line_paint(Stroke::Plain, p, 1.0));
            canvas.draw_circle(to, 4.0, &fill(p.accent));
        }
        if let Some(card) = focus.selected.filter(|&c| c < scene.cards.len())
            && focus.moved.is_none()
        {
            let at = scene.handle(card, view, focus.moved);
            canvas.draw_circle(at, HANDLE_RADIUS + 2.0, &fill(p.bg));
            canvas.draw_circle(at, HANDLE_RADIUS, &fill(p.accent));
            if focus.loose.is_none() {
                let text = self.text(on, Face::Caption, &focus.hint, p.t3, 320.0);
                text.paint(
                    canvas,
                    (
                        at.0 - text.longest_line() / 2.0,
                        at.1 - HANDLE_RADIUS - 24.0,
                    ),
                );
            }
        }
    }

    fn card(&mut self, on: &Target<'_>, card: &Card, area: &Bounds, scale: f32, selected: bool) {
        let (canvas, p) = (on.canvas, on.palette);
        let level = Level::of(scale);
        let mut body = *area;
        let detail = card.detail.as_deref().filter(|_| level == Level::Near);
        if detail.is_some() {
            body.y1 += DETAIL_HEIGHT;
        }
        canvas.draw_round_rect(rect(&body), CARD_RADIUS, CARD_RADIUS, &fill(p.s1));
        if selected {
            canvas.draw_round_rect(rect(&body), CARD_RADIUS, CARD_RADIUS, &fill(p.accent_soft));
        }
        let (edge, width) = if selected {
            (p.accent, 2.0)
        } else {
            (p.line, 1.0)
        };
        canvas.draw_round_rect(
            rect(&body.grown(-width / 2.0)),
            CARD_RADIUS - width / 2.0,
            CARD_RADIUS - width / 2.0,
            &outline(edge, width),
        );
        let badge = Bounds::new(
            area.x0 + BADGE_INSET,
            area.y0 + BADGE_INSET,
            area.x0 + BADGE_INSET + BADGE,
            area.y0 + BADGE_INSET + BADGE,
        );
        canvas.draw_round_rect(rect(&badge), INNER_RADIUS, INNER_RADIUS, &fill(card.tint));
        if let Some(icon) = self.icon(&card.icon, on_color(card.tint)) {
            canvas.save();
            let inset = (BADGE - ICON) / 2.0;
            canvas.translate((badge.x0 + inset, badge.y0 + inset));
            canvas.draw_picture(icon, None, None);
            canvas.restore();
        }
        let x = badge.x1 + BADGE_INSET;
        let room = area.x1 - x - BADGE_INSET;
        if level == Level::Small {
            // Laid out in stage pixels, so it reads the same however
            // small the card is.
            let title = self.text(
                on,
                Face::Small,
                &card.title,
                p.t1,
                (room * scale / WIDTH_STEP).floor() * WIDTH_STEP,
            );
            canvas.save();
            canvas.translate((
                x,
                CARD_HEAD.mul_add(0.5, area.y0) - title.height() / scale / 2.0,
            ));
            canvas.scale((1.0 / scale, 1.0 / scale));
            title.paint(canvas, (0.0, 0.0));
            canvas.restore();
            for row in 0..card.rows.len().min(MAX_ROWS) {
                let inner = placed_row(area, row);
                canvas.draw_round_rect(rect(&inner), 6.0, 6.0, &fill(p.s2));
            }
            return;
        }
        let title = self.text(on, Face::Title, &card.title, p.t1, room);
        let title_height = title.height();
        // Both lines, centred in the head.
        let top = area.y0 + (CARD_HEAD - title_height - 17.0) / 2.0;
        title.paint(canvas, (x, top));
        self.text(on, Face::Caption, &card.caption, p.t2, room)
            .paint(canvas, (x, top + title_height + 1.0));
        for row in 0..card.rows.len().min(MAX_ROWS + 1) {
            let inner = placed_row(area, row);
            let more = row == MAX_ROWS;
            let name = if more {
                tr!("map-card-more", "count" => card.rows.len() - MAX_ROWS)
            } else {
                canvas.draw_round_rect(rect(&inner), 6.0, 6.0, &fill(p.s2));
                card.rows[row].1.clone()
            };
            let color = if more { p.t3 } else { p.t1 };
            let text = self.text(on, Face::Row, &name, color, inner.width() - 24.0);
            text.paint(
                canvas,
                (inner.x0 + 12.0, inner.center().1 - text.height() / 2.0),
            );
        }
        if let Some(detail) = detail {
            self.text(on, Face::Caption, detail, p.t2, area.width() - 24.0)
                .paint(canvas, (area.x0 + 12.0, area.y1 + 2.0));
        }
    }

    /// Words over a line, around the origin.
    fn label(&mut self, on: &Target<'_>, words: &str, line: &Line) {
        let (canvas, p) = (on.canvas, on.palette);
        let proposed = line.stroke == Stroke::Proposed;
        let (color, back, edge) = if proposed {
            (p.accent_text, p.s1, Some(p.accent))
        } else if line.invite {
            (p.t2, p.bg, Some(p.line_strong))
        } else {
            (p.t1, p.s3, None)
        };
        let text = self.text(on, Face::Label, words, color, 220.0);
        let (w, h) = (text.longest_line() / 2.0 + 14.0, 13.0);
        let pill = SkRect::new(-w, -h, w, h);
        canvas.draw_round_rect(pill, h, h, &fill(back));
        if let Some(edge) = edge {
            canvas.draw_round_rect(pill, h, h, &outline(edge, 1.0));
        }
        text.paint(canvas, (-text.longest_line() / 2.0, -text.height() / 2.0));
    }

    /// `words` on one line of at most `width`, laid out once.
    fn text(
        &mut self,
        on: &Target<'_>,
        face: Face,
        words: &str,
        color: Color,
        width: f32,
    ) -> &Paragraph {
        let color = sk(color);
        let key = (
            face,
            words.to_owned(),
            u32::from_be_bytes([color.a(), color.r(), color.g(), color.b()]),
            width.to_bits(),
        );
        self.texts.entry(key).or_insert_with(|| {
            let mut text = TextStyle::new();
            text.set_font_size(face.size());
            text.set_color(color);
            text.set_font_families(on.families);
            text.set_font_style(FontStyle::new(face.weight(), Width::NORMAL, Slant::Upright));
            let mut style = ParagraphStyle::new();
            style.set_text_style(&text);
            style.set_max_lines(1);
            style.set_ellipsis("…");
            let mut builder = ParagraphBuilder::new(&style, on.fonts.clone());
            builder.add_text(words);
            let mut paragraph = builder.build();
            paragraph.layout(width.max(1.0));
            paragraph
        })
    }

    /// `svg` in `color`, [`ICON`] on a side.
    fn icon(&mut self, svg: &Bytes, color: Color) -> Option<&Picture> {
        let mut hasher = DefaultHasher::new();
        svg.hash(&mut hasher);
        let tone = u32::from_be_bytes([color.a(), color.r(), color.g(), color.b()]);
        self.icons
            .entry((hasher.finish(), tone))
            .or_insert_with(|| record_icon(svg, color))
            .as_ref()
    }
}

fn record_icon(bytes: &[u8], color: Color) -> Option<Picture> {
    let mut dom = svg::Dom::from_bytes(bytes, FontMgr::empty()).ok()?;
    dom.set_container_size((ICON, ICON));
    let mut root = dom.root();
    root.set_width(svg::Length::new(ICON, svg::LengthUnit::PX));
    root.set_height(svg::Length::new(ICON, svg::LengthUnit::PX));
    root.set_color(sk(color));
    let mut recorder = PictureRecorder::new();
    dom.render(recorder.begin_recording(SkRect::from_wh(ICON, ICON), false));
    recorder.finish_recording_as_picture(None)
}

/// Row `row` of the card at `area`.
fn placed_row(area: &Bounds, row: usize) -> Bounds {
    let inner = Card::row_area(row);
    Bounds::new(
        area.x0 + inner.x0,
        area.y0 + inner.y0,
        area.x0 + inner.x1,
        area.y0 + inner.y1,
    )
}

fn dot(canvas: &Canvas, card: &Card, area: &Bounds, selected: bool, p: &Palette, scale: f32) {
    let radius = DOT_RADIUS / scale;
    canvas.draw_circle(area.center(), radius, &fill(card.tint));
    if selected {
        canvas.draw_circle(
            area.center(),
            radius + 3.0 / scale,
            &outline(p.t1, 2.0 / scale),
        );
    }
}

fn draw_route(canvas: &Canvas, route: &Route, stroke: Stroke, arrow: bool, p: &Palette) {
    let paint = line_paint(stroke, p, 1.0);
    let mut path = PathBuilder::new();
    path.move_to(route.from);
    path.cubic_to(route.bend.0, route.bend.1, route.to);
    canvas.draw_path(&path.detach(), &paint);
    if arrow {
        let (dx, dy) = route.arrival();
        let (x, y) = route.to;
        let mut head = paint;
        head.set_path_effect(None);
        for side in [-1.0f32, 1.0] {
            let back = (
                x - 8.0f32.mul_add(dx, -4.5 * side * dy),
                y - 8.0f32.mul_add(dy, 4.5 * side * dx),
            );
            canvas.draw_line(route.to, back, &head);
        }
    }
}
