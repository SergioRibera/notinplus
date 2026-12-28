//! A map as a file: a PDF or an image of its cards and lines, without
//! the app around them.
//!
//! It is painted as on the stage and always close enough for every card
//! to say all it has, however far the map is being looked at. A
//! [`Picture`] is plain data, so it is painted on a thread of its own.

mod sheet;

use std::collections::HashSet;
use std::rc::Rc;

use freya::prelude::Color;
use freya_engine::prelude::{Canvas, Color as SkColor, EncodedImageFormat, Rect as SkRect, svg};
use krilla_svg::SurfaceExt;
use notin_i18n::tr;
use notin_plugin::config::{ConfigEnumOption, ConfigField, ConfigValue};
use notin_plugin::kind::{ExportFile, ExportValues};
use notin_ui_kit::theme::{Palette, ThemeKind};

use super::paint::{Focus, Painter, Target};
use super::scene::{DETAIL_HEIGHT, Key, Route, Scene, label_half};
use super::view::{Bounds, Frame, View};
use crate::readable::ImageFormat;

pub(super) use sheet::{AreaBar, Choosing, Material, open, use_area};

/// How close the map is painted: enough for cards to show their detail
/// and lines their words.
const SCALE: f32 = 1.2;
/// Paper around what is exported, in pixels at 1x.
const MARGIN: f32 = 40.0;
/// Room the name of a group takes over its cards, and at most how wide.
const GROUP_NAME: (f32, f32) = (320.0, 34.0);
/// Most pixels of an image, and of one of its sides.
const MAX_PIXELS: f32 = 40_000_000.0;
const MAX_SIDE: f32 = 16_000.0;
/// Longest side of a page readers of PDF have to take, in points.
const MAX_PAGE: f32 = 14_400.0;

const FORMAT: &str = "format";
const BACKGROUND: &str = "background";
const SIZE: &str = "scale";
const PDF: &str = "pdf";
const PNG: &str = "png";
const JPG: &str = "jpg";
const LIGHT: &str = "light";
const DARK: &str = "dark";
const NONE: &str = "none";

/// The options of a map, given the ones chosen: only a PNG can go
/// without a background.
fn fields(now: &ExportValues) -> Vec<ConfigField> {
    let clear = now.str_or(FORMAT, PDF) == PNG;
    let grounds = [
        Some(ConfigEnumOption::new(LIGHT, tr!("map-export-light"))),
        Some(ConfigEnumOption::new(DARK, tr!("map-export-dark"))),
        clear.then(|| ConfigEnumOption::new(NONE, tr!("export-background-none"))),
    ];
    vec![
        ConfigField::choice(
            FORMAT,
            &tr!("export-format"),
            [
                ConfigEnumOption::new(PDF, tr!("export-format-pdf")),
                ConfigEnumOption::new(PNG, tr!("export-format-png")),
                ConfigEnumOption::new(JPG, tr!("export-format-jpg")),
            ],
            PDF,
        ),
        ConfigField::choice(
            BACKGROUND,
            &tr!("export-background"),
            grounds.into_iter().flatten(),
            LIGHT,
        ),
        ConfigField::choice(
            SIZE,
            &tr!("export-scale"),
            [
                ConfigEnumOption::new("1", tr!("export-scale-1")),
                ConfigEnumOption::new("2", tr!("export-scale-2")),
                ConfigEnumOption::new("3", tr!("export-scale-3")),
            ],
            "2",
        )
        .only_when(FORMAT, [PNG, JPG].map(|f| ConfigValue::String(f.into()))),
    ]
}

/// What is under the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ground {
    Light,
    Dark,
    Clear,
}

/// How a map is exported.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Options {
    /// `None` is a PDF.
    image: Option<ImageFormat>,
    ground: Ground,
    /// Times larger than on screen, for an image.
    scale: f32,
    /// The accent the user chose for the app.
    accent: Option<Color>,
}

impl Options {
    fn of(values: &ExportValues, accent: Option<Color>) -> Self {
        let image = match values.str_or(FORMAT, PDF) {
            PNG => Some(ImageFormat::Png),
            JPG => Some(ImageFormat::Jpg),
            _ => None,
        };
        let ground = match values.str_or(BACKGROUND, LIGHT) {
            DARK => Ground::Dark,
            NONE if image == Some(ImageFormat::Png) => Ground::Clear,
            _ => Ground::Light,
        };
        Self {
            image,
            ground,
            scale: values.str_or(SIZE, "2").parse().unwrap_or(2.0),
            accent,
        }
    }

    fn palette(&self) -> Palette {
        let base = match self.ground {
            Ground::Dark => ThemeKind::Noche.base(),
            Ground::Light | Ground::Clear => ThemeKind::Dia.base(),
        };
        self.accent
            .map_or(base, |accent| base.with_accent(accent).0)
    }
}

/// The pixels of an image of a map.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pixels {
    width: i32,
    height: i32,
    /// Pixels per pixel at 1x.
    scale: f32,
    /// It is smaller than what was asked for.
    capped: bool,
}

/// The cards and lines to export, where they are.
#[derive(Clone, Debug, PartialEq)]
struct Picture {
    scene: Scene,
    /// What of the map it holds, in pixels at 1x.
    area: Bounds,
}

impl Picture {
    /// All of `scene`, with a margin around it.
    fn whole(scene: Scene) -> Option<Self> {
        let area = drawn(&scene)?.grown(MARGIN);
        Some(Self { scene, area })
    }

    /// What `scene` has in `part`, in map units, cut at its edges.
    fn part(scene: Scene, part: &Bounds) -> Option<Self> {
        let seen = |card| scene.area(card, None).touches(part);
        (0..scene.cards.len()).any(seen).then(|| Self {
            area: Bounds::new(
                part.x0 * SCALE,
                part.y0 * SCALE,
                part.x1 * SCALE,
                part.y1 * SCALE,
            ),
            scene,
        })
    }

    /// The cards of `scene` in `keys` and the lines between them.
    fn among(scene: &Scene, keys: &HashSet<Key>) -> Option<Self> {
        let cards = keys.iter().filter_map(|key| scene.position(*key)).collect();
        Self::whole(scene.plain().among(&cards))
    }

    /// Card `card` of `scene`, what it is joined to and those lines.
    fn around(scene: &Scene, card: usize) -> Option<Self> {
        let mut near = scene.plain().only(card);
        // Only its own rows are all there.
        near.unfolded = scene
            .unfolded
            .and_then(|open| near.position(scene.cards.get(open)?.key));
        near.make_room();
        Self::whole(near)
    }

    /// The pixels of an image `scale` times as large as on screen, or as
    /// many as an image may have.
    fn pixels(&self, scale: f32) -> Pixels {
        let (width, height) = (self.area.width(), self.area.height());
        let most = (MAX_PIXELS / (width * height))
            .sqrt()
            .min(MAX_SIDE / width.max(height));
        let fitted = scale.min(most);
        #[expect(clippy::cast_possible_truncation, reason = "at most MAX_SIDE")]
        let side = |length: f32| (length * fitted).round().max(1.0) as i32;
        Pixels {
            width: side(width),
            height: side(height),
            scale: fitted,
            capped: fitted < scale,
        }
    }

    #[sismo::function("map::export_paint")]
    fn paint(&self, canvas: &Canvas, options: &Options) {
        let palette = options.palette();
        if options.ground != Ground::Clear {
            let mut paint = freya_engine::prelude::Paint::default();
            let bg = palette.bg;
            paint.set_color(SkColor::from_rgb(bg.r(), bg.g(), bg.b()));
            canvas.draw_rect(
                SkRect::from_wh(self.area.width(), self.area.height()),
                &paint,
            );
        }
        let view = View {
            tx: -self.area.x0,
            ty: -self.area.y0,
            scale: SCALE,
        };
        let frame = Frame {
            width: self.area.width(),
            height: self.area.height(),
            ..Frame::default()
        };
        Painter::default().paint(
            &Target {
                canvas,
                fonts: &crate::flatten::text_fonts(),
                families: &freya_core::integration::default_fonts(),
                palette: &palette,
            },
            &Rc::new(self.scene.clone()),
            view,
            &frame,
            &Focus::default(),
        );
    }

    /// The file `options` ask for.
    #[sismo::function("map::export")]
    fn render(&self, options: &Options) -> Option<ExportFile> {
        let Some(format) = options.image else {
            return Some(ExportFile::new(
                "pdf",
                "application/pdf",
                self.pdf(options)?,
            ));
        };
        let pixels = self.pixels(options.scale);
        let mut surface = freya_engine::prelude::raster_n32_premul((pixels.width, pixels.height))?;
        surface.canvas().scale((pixels.scale, pixels.scale));
        self.paint(surface.canvas(), options);
        let (kind, quality) = match format {
            ImageFormat::Png => (EncodedImageFormat::PNG, None),
            ImageFormat::Jpg => (EncodedImageFormat::JPEG, Some(92)),
        };
        let data = surface.image_snapshot().encode(None, kind, quality)?;
        Some(ExportFile::new(
            format.extension(),
            format.mime(),
            data.as_bytes().to_vec(),
        ))
    }

    /// One page as large as the picture. Everything is a shape, words
    /// too, so it is the same wherever it is opened.
    fn pdf(&self, options: &Options) -> Option<Vec<u8>> {
        let (width, height) = (self.area.width(), self.area.height());
        let canvas = svg::Canvas::new(
            SkRect::from_wh(width, height),
            svg::canvas::Flags::CONVERT_TEXT_TO_PATHS | svg::canvas::Flags::NO_PRETTY_XML,
        );
        self.paint(&canvas, options);
        let drawn = canvas.end();
        let failed = |err: &dyn std::fmt::Display| tracing::error!("map as PDF: {err}");
        let tree = usvg::Tree::from_data(drawn.as_bytes(), &usvg::Options::default())
            .inspect_err(|err| failed(err))
            .ok()?;
        let fitted = (MAX_PAGE / width.max(height)).min(1.0);
        let page = krilla::geom::Size::from_wh(width * fitted, height * fitted)?;
        let mut document = krilla::Document::new();
        let mut sheet = document.start_page_with(krilla::page::PageSettings::new(page));
        let mut surface = sheet.surface();
        surface.draw_svg(&tree, page, krilla_svg::SvgSettings::default())?;
        surface.finish();
        sheet.finish();
        document
            .finish()
            .inspect_err(|err| tracing::error!("map as PDF: {err:?}"))
            .ok()
    }
}

/// What `scene` covers once painted, in pixels at 1x: cards, the curves
/// of its lines, their words and the names of its groups.
fn drawn(scene: &Scene) -> Option<Bounds> {
    let view = View {
        scale: SCALE,
        ..View::default()
    };
    let on_page = |b: Bounds| {
        let ((x0, y0), (x1, y1)) = (view.to_stage((b.x0, b.y0)), view.to_stage((b.x1, b.y1)));
        Bounds::new(x0, y0, x1, y1)
    };
    let routes = scene.routes(None);
    let cards = scene.cards.iter().map(|card| {
        let mut area = card.area();
        if card.detail.is_some() {
            area.y1 += DETAIL_HEIGHT;
        }
        on_page(area)
    });
    let lines = routes.iter().map(|route| on_page(reach(route)));
    let words = scene
        .labels(&routes, view, None, None)
        .into_iter()
        .map(|l| l.area);
    let names = scene.groups.iter().filter_map(|group| {
        let cards = group.cards.iter().map(|&card| scene.area(card, None));
        let area = on_page(cards.reduce(|a, b| a.union(&b))?);
        let wide = (label_half(&group.name) * 2.0).min(GROUP_NAME.0);
        Some(Bounds::new(
            area.x0,
            area.y0 - GROUP_NAME.1,
            area.x0 + wide,
            area.y0,
        ))
    });
    cards
        .chain(lines)
        .chain(words)
        .chain(names)
        .reduce(|a, b| a.union(&b))
}

/// The area a line goes through.
fn reach(route: &Route) -> Bounds {
    const STEPS: u8 = 16;
    let between = |from: (f32, f32), to: (f32, f32), along: f32| {
        (
            (to.0 - from.0).mul_add(along, from.0),
            (to.1 - from.1).mul_add(along, from.1),
        )
    };
    let corners = [route.from, route.bend.0, route.bend.1, route.to];
    (0..=STEPS)
        .map(|step| {
            let along = f32::from(step) / f32::from(STEPS);
            let mut left = corners.to_vec();
            while left.len() > 1 {
                left = left
                    .windows(2)
                    .map(|pair| between(pair[0], pair[1], along))
                    .collect();
            }
            let (x, y) = left[0];
            Bounds::new(x, y, x, y)
        })
        .reduce(|a, b| a.union(&b))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::sheet::too_large;
    use super::{Ground, MAX_PIXELS, Options, Picture, SCALE};
    use crate::readable::ImageFormat;
    use crate::screens::map::scene::tests::{card, line};
    use crate::screens::map::scene::{Line, Scene, Stroke};
    use crate::screens::map::view::Bounds;

    /// Four cards in a row, each joined to the next; the last line is
    /// only a suggestion.
    fn scene() -> Scene {
        Scene {
            cards: (0u8..4)
                .map(|i| card(i, (f32::from(i) * 400.0, 0.0)))
                .collect(),
            lines: vec![
                line(0, 1),
                line(1, 2),
                Line {
                    stroke: Stroke::Proposed,
                    ..line(2, 3)
                },
            ],
            ..Scene::default()
        }
    }

    fn titles(picture: Option<Picture>) -> Vec<String> {
        let cards = picture.expect("something to export").scene.cards;
        cards.into_iter().map(|card| card.title).collect()
    }

    const PDF: Options = Options {
        image: None,
        ground: Ground::Light,
        scale: 1.0,
        accent: None,
    };

    #[test]
    fn an_area_has_whole_cards_and_only_the_lines_between_them() {
        let scene = scene();
        // Around the first and the third, under the second one.
        let outline = [
            (-20.0, -20.0),
            (240.0, -20.0),
            (300.0, 200.0),
            (760.0, 200.0),
            (780.0, -20.0),
            (1040.0, -20.0),
            (1040.0, 300.0),
            (-20.0, 300.0),
        ];
        let caught = scene.enclosed(&outline);
        assert_eq!(caught, HashSet::from([[0; 16], [2; 16]]));
        let apart = Picture::among(&scene, &caught).expect("two cards");
        assert_eq!((apart.scene.cards.len(), apart.scene.lines.len()), (2, 0));

        let joined = HashSet::from([[1; 16], [2; 16], [3; 16]]);
        let joined = Picture::among(&scene, &joined).expect("three cards");
        assert_eq!(joined.scene.cards.len(), 3);
        // Neither the one that leaves nor the suggestion.
        assert_eq!(joined.scene.lines, [line(0, 1)]);
        assert_eq!(Picture::among(&scene, &HashSet::new()), None);
    }

    #[test]
    fn each_scope_has_its_cards() {
        let scene = scene();
        assert_eq!(titles(Picture::whole(scene.plain())).len(), 4);
        // A suggestion relates nothing.
        assert_eq!(titles(Picture::around(&scene, 2)), ["Card 1", "Card 2"]);
        assert_eq!(
            titles(Picture::around(&scene, 1)),
            ["Card 0", "Card 1", "Card 2"]
        );
        let seen = Bounds::new(100.0, -50.0, 500.0, 150.0);
        let shown = Picture::part(scene.plain(), &seen).expect("two cards in sight");
        assert!((shown.area.width() / seen.width() - SCALE).abs() < 0.01);
        let nowhere = Bounds::new(0.0, 900.0, 100.0, 950.0);
        assert_eq!(Picture::part(scene.plain(), &nowhere), None);
    }

    /// How many pages `pdf` has, and the size of the first.
    fn page_of(pdf: Vec<u8>) -> (usize, (f32, f32)) {
        let pdf = freya_pdf::PdfDocument::open_bytes(pdf).expect("it opens");
        (pdf.page_count(), pdf.page_size(0).expect("a page"))
    }

    #[test]
    fn a_pdf_and_an_image_come_out_as_large_as_the_map() {
        let picture = Picture::whole(scene().plain()).expect("a map");
        let pdf = picture.render(&PDF).expect("a PDF").bytes;
        let (pages, size) = page_of(pdf);
        assert_eq!(pages, 1);
        assert_eq!(size, (picture.area.width(), picture.area.height()));

        let twice = Options {
            image: Some(ImageFormat::Png),
            ground: Ground::Clear,
            scale: 2.0,
            ..PDF
        };
        let png = picture.render(&twice).expect("a PNG").bytes;
        let image = image::load_from_memory(&png).expect("it opens").to_rgba8();
        let pixels = picture.pixels(2.0);
        assert_eq!(
            (i32::try_from(image.width()), i32::try_from(image.height())),
            (Ok(pixels.width), Ok(pixels.height))
        );
        assert_eq!(pixels.scale, 2.0);
        assert_eq!(image.get_pixel(0, 0).0, [0; 4]);
        assert!(image.pixels().any(|pixel| pixel.0[3] == 255));
    }

    #[test]
    fn an_image_too_large_is_smaller_and_says_so() {
        let mut far = scene();
        far.cards[3].corner = (9000.0, 6000.0);
        let picture = Picture::whole(far.plain()).expect("a map");
        let large = Options {
            image: Some(ImageFormat::Jpg),
            scale: 3.0,
            ..PDF
        };
        assert!(too_large(&picture, &large).is_some());
        assert_eq!(too_large(&picture, &PDF), None);
        let pixels = picture.pixels(3.0);
        let count = f64::from(pixels.width) * f64::from(pixels.height);
        assert!(count <= f64::from(MAX_PIXELS) * 1.001 && count > f64::from(MAX_PIXELS) * 0.9);
        let small = Picture::whole(scene().plain()).expect("a map");
        assert_eq!(too_large(&small, &large), None);
    }
}
