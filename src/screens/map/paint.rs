//! Paints a [`Scene`].
//!
//! Hundreds of cards move at once when a map is dragged or zoomed, so
//! they are drawn, not laid out: one pass over what shows, with text
//! and icons kept from one frame to the next.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use freya::prelude::{Bytes, Color};
use freya_engine::prelude::{
    Canvas, Color as SkColor, FontCollection, FontMgr, FontStyle, Paint, PaintCap, PaintStyle,
    Paragraph, ParagraphBuilder, ParagraphStyle, PathBuilder, PathEffect, Picture, PictureRecorder,
    Rect as SkRect, Slant, TextStyle, Weight, Width, svg,
};
use notin_i18n::tr;
use notin_ui_kit::theme::{Palette, on_color};

use super::scene::{
    CARD_HEAD, Card, DETAIL_HEIGHT, DOT_RADIUS, End, FINGER_HANDLE_RADIUS, HANDLE_RADIUS,
    LABEL_HALF, LABEL_WIDTH, Level, Line, Lit, Moved, Route, Scene, Stroke,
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
/// Opacity of a row the selection leaves out of a card it lights.
const RESTING_ROW: u8 = 96;
/// Space between what a line would do and the card it would reach.
const SAID_GAP: f32 = 16.0;
/// Texts kept between frames before starting over.
const TEXTS_KEPT: usize = 4096;

/// What is picked out of the map, and what the hand is doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Focus {
    pub(super) selected: Option<End>,
    /// The row a mouse is over.
    pub(super) hover: Option<End>,
    /// What is used is a finger: handles are larger.
    pub(super) finger: bool,
    /// What stays lit; `None` lights everything.
    pub(super) lit: Option<Rc<Lit>>,
    pub(super) moved: Moved,
    /// What a new line would reach.
    pub(super) target: Option<End>,
    /// Loose end of a line being drawn, in stage pixels.
    pub(super) loose: Option<(LooseFrom, (f32, f32))>,
    /// What letting go of the line would do, and the card it is said
    /// under.
    pub(super) said: Option<(String, usize)>,
    /// Words over the handle of the selected card.
    pub(super) hint: String,
    /// Words at the foot of the stage while a row is selected.
    pub(super) row_hint: String,
    /// Cards picked out one by one, all of them as chosen as a selected
    /// one.
    pub(super) picked: Option<Rc<HashSet<usize>>>,
    /// What is being drawn around, in stage pixels.
    pub(super) outline: Vec<(f32, f32)>,
}

impl Focus {
    fn picks(&self, card: usize) -> bool {
        self.picked
            .as_ref()
            .is_some_and(|cards| cards.contains(&card))
    }
}

/// How a card is drawn.
#[derive(Clone, Copy, Debug)]
struct Look<'a> {
    index: usize,
    focus: &'a Focus,
    scale: f32,
}

impl Look<'_> {
    /// Chosen or aimed at as a whole.
    fn picked(self) -> bool {
        self.focus.picks(self.index)
            || [self.focus.selected, self.focus.target].contains(&Some(self.index.into()))
    }

    /// The same for its row `row`.
    fn row_picked(self, row: usize) -> bool {
        let end = End {
            card: self.index,
            row: Some(row),
        };
        [self.focus.selected, self.focus.target, self.source()].contains(&Some(end))
    }

    /// Where the line being drawn starts.
    const fn source(self) -> Option<End> {
        match self.focus.loose {
            Some((LooseFrom::Card(end), _)) => Some(end),
            _ => None,
        }
    }

    fn row_hovered(self, row: usize) -> bool {
        self.focus.hover
            == Some(End {
                card: self.index,
                row: Some(row),
            })
    }

    fn row_lit(self, row: usize) -> bool {
        self.focus
            .lit
            .as_ref()
            .is_none_or(|lit| lit.row(self.index, row))
    }
}

/// Where a line being drawn starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum LooseFrom {
    Card(End),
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
    /// The lines of the last scene with every card in its place.
    routes: Option<(Rc<Scene>, Rc<Vec<Route>>)>,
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
        Stroke::Bundle => outline(p.t2, 3.0 * unit),
        Stroke::Opened => outline(p.accent, 2.0 * unit),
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
        scene: &Rc<Scene>,
        view: View,
        frame: &Frame,
        focus: &Focus,
    ) {
        if self.texts.len() > TEXTS_KEPT {
            self.texts.clear();
        }
        let shown = view.visible(frame).grown(DETAIL_HEIGHT);
        let level = Level::of(view.scale);
        let routes = self.routes(scene, focus.moved);
        let lit = |card: usize| focus.lit.as_ref().is_none_or(|l| l.cards.contains(&card));
        let line_lit = |line: usize| {
            focus
                .lit
                .as_ref()
                .is_none_or(|l| l.lines.get(line).copied().unwrap_or_default())
        };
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
            for (i, (line, route)) in scene.lines.iter().zip(routes.iter()).enumerate() {
                if line_lit(i) == resting {
                    continue;
                }
                if level == Level::Far {
                    let (a, b) = (
                        scene.folded(line.from.card, focus.moved).center(),
                        scene.folded(line.to.card, focus.moved).center(),
                    );
                    canvas.draw_line(a, b, &line_paint(line.stroke, on.palette, 1.0 / view.scale));
                } else {
                    draw_route(canvas, route, line.stroke, line.arrow, on.palette);
                }
            }
            // The unfolded card goes over its neighbours.
            let over = scene.unfolded.filter(|&card| card < scene.cards.len());
            let under = (0..scene.cards.len()).filter(|&card| Some(card) != over);
            for i in under.chain(over) {
                let (card, area) = (&scene.cards[i], scene.area(i, focus.moved));
                if lit(i) == resting || !area.touches(&shown) {
                    continue;
                }
                let look = Look {
                    index: i,
                    focus,
                    scale: view.scale,
                };
                if level == Level::Far {
                    let chosen = [focus.selected, focus.target]
                        .into_iter()
                        .flatten()
                        .any(|end| end.card == i)
                        || focus.picks(i);
                    let area = scene.folded(i, focus.moved);
                    dot(canvas, card, &area, chosen, on.palette, view.scale);
                } else {
                    self.card(on, card, &area, look);
                }
            }
            canvas.restore();
            if resting {
                canvas.restore();
            }
        }
        self.over(on, scene, &routes, (view, frame), focus);
    }

    /// The curves of `scene`, worked out once while nothing moves.
    fn routes(&mut self, scene: &Rc<Scene>, moved: Moved) -> Rc<Vec<Route>> {
        if moved.is_some() {
            return Rc::new(scene.routes(moved));
        }
        match &self.routes {
            Some((of, routes)) if Rc::ptr_eq(of, scene) => Rc::clone(routes),
            _ => {
                let routes = Rc::new(scene.routes(None));
                self.routes = Some((Rc::clone(scene), Rc::clone(&routes)));
                routes
            }
        }
    }

    /// Everything that keeps its size at any zoom: names of groups,
    /// labels, the handles, the line being drawn and what it would do.
    fn over(
        &mut self,
        on: &Target<'_>,
        scene: &Scene,
        routes: &[Route],
        (view, frame): (View, &Frame),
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
            for label in scene.labels(routes, view, focus.lit.as_deref(), focus.moved) {
                let line = &scene.lines[label.line];
                canvas.save();
                canvas.translate(label.at);
                // Smaller with its cards, as far as it can be read.
                canvas.scale((label.size, label.size));
                self.label(on, line.label.as_deref().unwrap_or_default(), line);
                canvas.restore();
            }
        }
        if let Some((from, to)) = focus.loose {
            let from = match from {
                LooseFrom::Card(end) => scene.handle(end, view, focus.moved),
                LooseFrom::Stage(at) => Some(at),
            };
            if let Some(from) = from {
                canvas.draw_line(from, to, &line_paint(Stroke::Opened, p, 1.0));
            }
            canvas.draw_circle(to, 4.0, &fill(p.accent));
        }
        if focus.moved.is_none() {
            self.handles(on, scene, view, focus);
        }
        if let Some((words, card)) = &focus.said {
            let area = scene.area(*card, focus.moved);
            let (x, below) = view.to_stage((area.center().0, area.y1));
            let (_, above) = view.to_stage((area.center().0, area.y0));
            let open = frame.open();
            let low = below + SAID_GAP + LABEL_HALF;
            let y = if low + LABEL_HALF > open.y1 {
                above - SAID_GAP - LABEL_HALF
            } else {
                low
            };
            self.said(on, words, (x, y), &open);
        } else if focus.loose.is_none()
            && !focus.row_hint.is_empty()
            && focus.selected.is_some_and(|end| end.row.is_some())
        {
            let open = frame.open();
            let at = (open.center().0, open.y1 - 32.0);
            self.said(on, &focus.row_hint, at, &open);
        }
        crate::lasso::paint(canvas, focus.outline.iter().copied(), sk(p.accent));
    }

    /// The points lines are drawn from: full for what is chosen, hollow
    /// for what a mouse is over.
    fn handles(&mut self, on: &Target<'_>, scene: &Scene, view: View, focus: &Focus) {
        let (canvas, p) = (on.canvas, on.palette);
        let drawn = match focus.loose {
            Some((LooseFrom::Card(end), _)) => Some(end),
            _ => None,
        };
        let full = drawn.or(focus.selected);
        if let Some(end) = focus.hover.filter(|end| full != Some(*end))
            && focus.loose.is_none()
            && let Some(at) = scene.handle(end, view, None)
        {
            canvas.draw_circle(at, HANDLE_RADIUS, &fill(p.bg));
            canvas.draw_circle(at, HANDLE_RADIUS - 1.0, &outline(p.accent, 2.0));
        }
        let Some((end, at)) = full.and_then(|end| Some((end, scene.handle(end, view, None)?)))
        else {
            return;
        };
        let radius = if end.row.is_some() && focus.finger {
            canvas.draw_circle(at, FINGER_HANDLE_RADIUS + 13.0, &fill(p.accent.with_a(40)));
            FINGER_HANDLE_RADIUS
        } else {
            HANDLE_RADIUS
        };
        canvas.draw_circle(at, radius + 2.0, &fill(p.bg));
        canvas.draw_circle(at, radius, &fill(p.accent));
        if focus.loose.is_none() && end.row.is_none() {
            let text = self.text(on, Face::Caption, &focus.hint, p.t3, 320.0);
            text.paint(
                canvas,
                (at.0 - text.longest_line() / 2.0, at.1 - radius - 24.0),
            );
        }
    }

    /// Words on a light ground around `at`, kept inside `open`.
    fn said(&mut self, on: &Target<'_>, words: &str, at: (f32, f32), open: &Bounds) {
        let (canvas, p) = (on.canvas, on.palette);
        let room = (open.width() - 56.0).max(1.0);
        let text = self.text(on, Face::Label, words, p.bg, room);
        let half = text.longest_line() / 2.0 + 16.0;
        let least = open.x0 + half + 8.0;
        let x = at.0.min(open.x1 - half - 8.0).max(least);
        let pill = SkRect::new(x - half, at.1 - LABEL_HALF, x + half, at.1 + LABEL_HALF);
        canvas.draw_round_rect(pill, LABEL_HALF, LABEL_HALF, &fill(p.t1));
        text.paint(
            canvas,
            (x - text.longest_line() / 2.0, at.1 - text.height() / 2.0),
        );
    }

    fn card(&mut self, on: &Target<'_>, card: &Card, area: &Bounds, look: Look<'_>) {
        let (scale, selected) = (look.scale, look.picked());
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
            for row in 0..card.rows.len() {
                row_ground(canvas, &placed_row(area, row), look, row, p);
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
        let more = (card.more > 0).then(|| tr!("map-card-more", "count" => card.more));
        let names = card.rows.iter().map(|(_, name)| name.as_str());
        for (row, name) in names.chain(more.as_deref()).enumerate() {
            let inner = placed_row(area, row);
            let color = if row == card.rows.len() {
                p.t3
            } else {
                row_ground(canvas, &inner, look, row, p);
                p.t1
            };
            let color = if look.row_lit(row) || look.row_picked(row) {
                color
            } else {
                color.with_a(RESTING_ROW)
            };
            let text = self.text(on, Face::Row, name, color, inner.width() - 24.0);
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
        let text = self.text(on, Face::Label, words, color, LABEL_WIDTH);
        let (w, h) = (text.longest_line() / 2.0 + 14.0, LABEL_HALF);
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

/// What is behind the words of row `row`.
fn row_ground(canvas: &Canvas, area: &Bounds, look: Look<'_>, row: usize, p: &Palette) {
    let radius = 6.0;
    let picked = look.row_picked(row);
    let ground = if look.row_lit(row) || picked {
        p.s2
    } else {
        p.s2.with_a(RESTING_ROW)
    };
    canvas.draw_round_rect(rect(area), radius, radius, &fill(ground));
    if picked || look.row_hovered(row) {
        canvas.draw_round_rect(rect(area), radius, radius, &fill(p.accent_soft));
    }
    if picked {
        canvas.draw_round_rect(
            rect(&area.grown(-1.0)),
            radius - 1.0,
            radius - 1.0,
            &outline(p.accent, 2.0),
        );
    }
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
