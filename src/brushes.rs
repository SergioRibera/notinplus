//! The brushes of each document, and the ones a new document starts with.
//!
//! What is picked while drawing on a document stays with that document, in
//! a small file next to its body. The brushes a new document starts with
//! are set in Settings and nowhere else. Neither leaves this device.
//!
//! Brushes were once the same for the whole app. The documents there were
//! by then ([`begin`]) go on with those until they get their own; the old
//! records stay as they are, which is also what an older version reads.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use freya_engine::prelude::{Paint, Path};

use crate::app::CanvasMount;
use crate::brush::{
    BrushConfig, BrushKind, BrushPreset, EraserMode, HighlighterTip, InkPoint, PressureCurve,
    ShapeMode,
};
use crate::canvas::{Board, SIZE_SCALE_MAX, SIZE_SCALE_MIN};
use crate::library::{ItemId, ScratchId, bodies};
use crate::persist::{Persisted, write_atomic};
use crate::prefs::{HighlighterLine, Prefs, ToolColors};

const FILE: &str = "brushes.bin";

/// Every figure the shapes tool draws.
const FIGURES: [ShapeMode; 6] = [
    ShapeMode::Line,
    ShapeMode::Dashed,
    ShapeMode::Arrow,
    ShapeMode::Rect,
    ShapeMode::Circle,
    ShapeMode::Triangle,
];

/// How every tool is set. What is missing is as the factory has it, so the
/// default is the factory set.
///
/// Read by position: fields only ever go at the end, and a reader older
/// than a field ignores it.
#[istmo::message]
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BrushSet {
    /// Every figure shares the colour of [`ShapeMode::Line`].
    pub colors: Vec<(BrushKind, [u8; 4])>,
    pub sizes: Vec<(BrushKind, f32)>,
    /// How hard the pen has to press: 0 normal, 1 soft, 2 firm.
    pub pressure: u8,
    /// The highlighter draws straight lines.
    pub straight: bool,
    /// Angle of the highlighter's bevel; `None` is a round tip.
    pub bevel: Option<f32>,
    /// The eraser takes whole strokes.
    pub whole_strokes: bool,
    /// The brush writing goes on with.
    pub writing: Option<BrushKind>,
    pub figure: Option<ShapeMode>,
}

/// The brushes a new document starts with.
#[istmo::message]
#[derive(Clone, Debug, Default, PartialEq)]
struct DefaultBrushes {
    set: BrushSet,
}

impl Persisted for DefaultBrushes {
    const FILE: &'static str = "default-brushes.v1.bin";
}

/// Since when documents have brushes of their own, in Unix milliseconds.
#[istmo::message]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct BrushesSince {
    at_ms: u64,
}

impl Persisted for BrushesSince {
    const FILE: &'static str = "brushes-since.v1.bin";
}

/// Order that makes two equal sets compare equal.
const fn order(kind: BrushKind) -> (u8, u16) {
    match kind {
        BrushKind::Pen => (0, 0),
        BrushKind::Pencil => (1, 0),
        BrushKind::Marker => (2, 0),
        BrushKind::Highlighter => (3, 0),
        BrushKind::Eraser => (4, 0),
        BrushKind::Shape(mode) => (5, mode as u16),
        BrushKind::Custom(id) => (6, id),
    }
}

/// The factory preset of `kind`.
const fn factory(kind: BrushKind) -> BrushPreset {
    match kind {
        BrushKind::Pencil => BrushPreset::pencil(),
        BrushKind::Marker => BrushPreset::marker(),
        BrushKind::Highlighter => BrushPreset::highlighter(),
        BrushKind::Eraser => BrushPreset::eraser(),
        BrushKind::Shape(mode) => BrushPreset::shape(mode),
        BrushKind::Pen | BrushKind::Custom(_) => BrushPreset::pen(),
    }
}

/// Whether two kinds are the same tool: the figures are one.
const fn same_tool(a: BrushKind, b: BrushKind) -> bool {
    order(a).0 == order(b).0
}

/// A stroke ready to be painted.
#[derive(Debug)]
pub(crate) struct Ink {
    pub path: Path,
    pub paint: Paint,
}

/// Draw through `points` on `board`, pressing harder half way.
fn draw(board: &mut Board, points: impl IntoIterator<Item = (f32, f32)>) {
    let points: Vec<_> = points.into_iter().collect();
    #[expect(clippy::cast_precision_loss, reason = "a few points")]
    let last = points.len().saturating_sub(1).max(1) as f32;
    for (i, (x, y)) in points.into_iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "a few points")]
        let along = i as f32 / last;
        let pressure = 0.7f32.mul_add((along * std::f32::consts::PI).sin(), 0.15);
        let point = InkPoint::from_normalized(x, y, pressure, 0.0, 8_000);
        if i == 0 {
            board.begin(point);
        } else {
            board.extend(point);
        }
    }
    board.end();
}

/// A straight line as a hand samples it.
fn line(from: (f32, f32), to: (f32, f32)) -> impl Iterator<Item = (f32, f32)> {
    (0..=24u8).map(move |i| {
        let along = f32::from(i) / 24.0;
        (
            (to.0 - from.0).mul_add(along, from.0),
            (to.1 - from.1).mul_add(along, from.1),
        )
    })
}

/// A hand going from one end to the other, `swing` up and down.
fn wave([from, to]: [(f32, f32); 2], swing: f32) -> impl Iterator<Item = (f32, f32)> {
    let middle = f32::midpoint(from.1, to.1);
    (0..=48u8).map(move |i| {
        let along = f32::from(i) / 48.0;
        (
            (to.0 - from.0).mul_add(along, from.0),
            swing.mul_add(-(along * std::f32::consts::TAU * 1.5).sin(), middle),
        )
    })
}

impl BrushSet {
    /// How `board` has its tools set.
    #[must_use]
    pub(crate) fn of(board: &Board) -> Self {
        let mut colors: Vec<_> = board
            .tool_colors()
            .iter()
            .map(|(kind, color)| (*kind, *color))
            .collect();
        colors.sort_by_key(|(kind, _)| order(*kind));
        let mut sizes = board.size_scales_snapshot();
        sizes.sort_by_key(|(kind, _)| order(*kind));
        let pressure = match board.brush_config(BrushKind::Pen) {
            BrushConfig::Pen {
                curve: PressureCurve::Soft,
            } => 1,
            BrushConfig::Pen {
                curve: PressureCurve::Hard,
            } => 2,
            _ => 0,
        };
        let (straight, bevel) = match board.brush_config(BrushKind::Highlighter) {
            BrushConfig::Highlighter { tip, straight } => (
                straight,
                match tip {
                    HighlighterTip::Round => None,
                    HighlighterTip::Bevel { angle_deg } => Some(angle_deg),
                },
            ),
            _ => (false, None),
        };
        Self {
            colors,
            sizes,
            pressure,
            straight,
            bevel,
            whole_strokes: matches!(
                board.brush_config(BrushKind::Eraser),
                BrushConfig::Eraser {
                    mode: EraserMode::Stroke
                }
            ),
            writing: Some(board.writing_brush().kind),
            figure: match board.shape_brush().kind {
                BrushKind::Shape(mode) => Some(mode),
                _ => None,
            },
        }
    }

    /// The tip of the highlighter.
    fn tip(&self) -> HighlighterTip {
        self.bevel
            .filter(|angle| angle.is_finite())
            .map_or(HighlighterTip::Round, |angle_deg| HighlighterTip::Bevel {
                angle_deg,
            })
    }

    /// Set the tools of `board` this way, the writing brush in hand.
    pub(crate) fn take_up(&self, board: &mut Board) {
        board.set_size_scales(
            self.sizes
                .iter()
                .filter(|(_, size)| size.is_finite())
                .map(|(kind, size)| (*kind, size.clamp(SIZE_SCALE_MIN, SIZE_SCALE_MAX))),
        );
        board.set_tool_colors(self.colors.iter().copied());
        board.set_brush_config(
            BrushKind::Pen,
            BrushConfig::Pen {
                curve: match self.pressure {
                    1 => PressureCurve::Soft,
                    2 => PressureCurve::Hard,
                    _ => PressureCurve::Linear,
                },
            },
        );
        board.set_brush_config(
            BrushKind::Highlighter,
            BrushConfig::Highlighter {
                tip: self.tip(),
                straight: self.straight,
            },
        );
        board.set_brush_config(
            BrushKind::Eraser,
            BrushConfig::Eraser {
                mode: if self.whole_strokes {
                    EraserMode::Stroke
                } else {
                    EraserMode::Point
                },
            },
        );
        board.set_current_preset(BrushPreset::shape(self.figure.unwrap_or_default()));
        board.set_current_preset(self.preset(self.writer()));
    }

    /// The brush writing starts with.
    #[must_use]
    pub(crate) fn writer(&self) -> BrushKind {
        self.writing
            .filter(|kind| {
                matches!(
                    kind,
                    BrushKind::Pen | BrushKind::Pencil | BrushKind::Marker | BrushKind::Custom(_)
                )
            })
            .unwrap_or(BrushKind::Pen)
    }

    /// `kind` as it draws here.
    #[must_use]
    pub(crate) fn preset(&self, kind: BrushKind) -> BrushPreset {
        let mut preset = factory(kind);
        if let Some((_, size)) = self.sizes.iter().find(|(of, _)| *of == kind) {
            preset.size_scale = *size;
        }
        preset
    }

    /// The ink `kind` leaves here when it crosses a sheet of this size, as
    /// the canvas would draw it.
    #[must_use]
    #[sismo::function("brushes::sample")]
    pub(crate) fn sample(&self, kind: BrushKind, (width, height): (f32, f32)) -> Vec<Ink> {
        let mut board = Board::default();
        let margin = height * 0.3;
        if kind == BrushKind::Eraser {
            // Something to erase.
            let lines = width / 7.0;
            for x in (1..7u8).map(|i| f32::from(i) * lines) {
                draw(
                    &mut board,
                    line((x, margin * 0.4), (x, margin.mul_add(-0.4, height))),
                );
            }
        }
        self.take_up(&mut board);
        board.choose_preset(self.preset(kind));
        let ends = [(margin, height - margin), (width - margin, margin)];
        match kind {
            BrushKind::Eraser => draw(
                &mut board,
                line((width * 0.38, height * 0.5), (width * 0.62, height * 0.5)),
            ),
            BrushKind::Shape(_) => draw(&mut board, ends),
            _ => draw(&mut board, wave(ends, height * 0.25)),
        }
        let registry = board.brush_registry();
        let doc = board.doc();
        doc.layers
            .iter()
            .flat_map(|layer| &layer.strokes)
            .filter_map(|stroke| {
                let preset = doc.preset(stroke.brush)?;
                Some(Ink {
                    path: registry.stroke_path(preset, stroke, doc.tip(stroke.id)),
                    paint: registry.brush(preset.kind).paint(preset, stroke.color),
                })
            })
            .collect()
    }

    /// Whether `kind` is as the factory has it.
    #[must_use]
    pub(crate) fn is_factory(&self, kind: BrushKind) -> bool {
        let mut back = self.clone();
        back.reset(kind);
        back == *self
    }

    /// Put `kind` back as the factory has it.
    pub(crate) fn reset(&mut self, kind: BrushKind) {
        self.colors.retain(|(of, _)| !same_tool(*of, kind));
        self.sizes.retain(|(of, _)| !same_tool(*of, kind));
        match kind {
            BrushKind::Pen => self.pressure = 0,
            BrushKind::Highlighter => {
                self.straight = false;
                self.bevel = None;
            }
            BrushKind::Eraser => self.whole_strokes = false,
            BrushKind::Shape(_) => self.figure = None,
            BrushKind::Pencil | BrushKind::Marker | BrushKind::Custom(_) => {}
        }
    }

    /// Every figure as thick as the one that is set.
    pub(crate) fn even_figures(&mut self) {
        let current = BrushKind::Shape(self.figure.unwrap_or_default());
        let size = self.preset(current).size_scale;
        self.sizes.retain(|(of, _)| !same_tool(*of, current));
        #[expect(clippy::float_cmp, reason = "exactly the factory's")]
        if size != factory(current).size_scale {
            self.sizes
                .extend(FIGURES.map(|mode| (BrushKind::Shape(mode), size)));
        }
    }

    /// The same set, without what only repeats the factory's.
    pub(crate) fn trimmed(mut self) -> Self {
        self.colors
            .retain(|(kind, color)| *color != factory(*kind).color);
        #[expect(clippy::float_cmp, reason = "exactly the factory's")]
        self.sizes
            .retain(|(kind, size)| *size != factory(*kind).size_scale);
        self.writing = self.writing.filter(|kind| *kind != BrushKind::Pen);
        self.figure = self.figure.filter(|mode| *mode != ShapeMode::default());
        self
    }
}

/// From now on documents have brushes of their own. Runs at every launch
/// and notes the first.
#[sismo::function("brushes::begin")]
pub(crate) fn begin() {
    if BrushesSince::load().at_ms == 0
        && let Err(err) = (BrushesSince {
            at_ms: crate::library::now_millis(),
        })
        .save()
    {
        tracing::error!("save since when documents have brushes: {err}");
    }
}

/// The brushes a new document starts with.
#[must_use]
pub(crate) fn defaults() -> BrushSet {
    crate::deferred::run_now(DEFAULTS_WAITING);
    DefaultBrushes::load().set
}

/// What the write of the defaults waits by.
const DEFAULTS_WAITING: &str = "default-brushes";

/// Have new documents start with `set`, written once it stops changing.
pub(crate) fn set_defaults(set: BrushSet) {
    crate::deferred::schedule(DEFAULTS_WAITING, move || {
        if let Err(err) = (DefaultBrushes { set }).save() {
            tracing::error!("save the default brushes: {err}");
        }
    });
}

/// The brushes the whole app shared.
fn shared(prefs: Prefs, colors: ToolColors, line: HighlighterLine) -> BrushSet {
    let mut colors = colors.colors;
    let current = prefs.current_preset.map(|preset| preset.kind);
    if let (Some(kind), Some(color)) = (current, prefs.current_color)
        && kind != BrushKind::Eraser
    {
        colors.retain(|(of, _)| !same_tool(*of, kind));
        colors.push((kind, color));
    }
    BrushSet {
        colors,
        sizes: prefs.size_scales,
        straight: line.straight,
        writing: current,
        figure: match current {
            Some(BrushKind::Shape(mode)) => Some(mode),
            _ => None,
        },
        ..BrushSet::default()
    }
}

/// Brushes of the drafts, for as long as the app runs.
static DRAFTS: LazyLock<Mutex<HashMap<ScratchId, BrushSet>>> = LazyLock::new(Mutex::default);

/// Documents deleted for good: what was pending for them is not written.
static GONE: LazyLock<Mutex<HashSet<ItemId>>> = LazyLock::new(Mutex::default);

fn held<T>(of: &'static Mutex<T>) -> MutexGuard<'static, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

fn path(item: ItemId) -> PathBuf {
    bodies::item_root(item).join(FILE)
}

/// The brushes picked on `mount`, if any was.
fn own(mount: CanvasMount) -> Option<BrushSet> {
    match mount {
        CanvasMount::Item { id, .. } => std::fs::read(path(id))
            .ok()
            .and_then(|bytes| notin_plugin::decode::<BrushSet>(&bytes).ok()),
        CanvasMount::Ephemeral(id) => held(&DRAFTS).get(&id).cloned(),
    }
}

/// What the write that waits for `item` goes by.
fn waiting(item: ItemId) -> String {
    format!("brushes:{item}")
}

/// The brushes `mount` opens with, being a document made at `created_at`.
#[must_use]
#[sismo::function("brushes::on")]
pub(crate) fn on(mount: CanvasMount, created_at: Option<u64>) -> BrushSet {
    if let Some(item) = mount.item() {
        crate::deferred::run_now(&waiting(item));
        held(&GONE).remove(&item);
    }
    own(mount).unwrap_or_else(|| {
        if is_from_before(created_at, BrushesSince::load()) {
            shared(Prefs::load(), ToolColors::load(), HighlighterLine::load())
        } else {
            defaults()
        }
    })
}

/// The tip the highlights of `item` that do not say theirs are drawn with
/// away from its board. A
/// document that never had its brushes changed has a round one.
#[must_use]
#[sismo::function("brushes::tip_on")]
pub(crate) fn tip_on(item: ItemId) -> HighlighterTip {
    crate::deferred::run_now(&waiting(item));
    own(CanvasMount::Item {
        id: item,
        slot: None,
    })
    .map_or(HighlighterTip::Round, |set| set.tip())
}

/// Whether a document made at `created_at` was drawn on with the brushes
/// the whole app shared.
fn is_from_before(created_at: Option<u64>, since: BrushesSince) -> bool {
    created_at.is_some_and(|at| at < since.at_ms)
}

/// Keep `set` as the brushes of `mount`: written once they stop changing,
/// whatever is on screen by then.
#[sismo::function("brushes::keep")]
pub(crate) fn keep(mount: CanvasMount, set: BrushSet) {
    match mount {
        CanvasMount::Item { id, .. } => crate::deferred::schedule(waiting(id), move || {
            if let Err(err) = write(id, &set) {
                tracing::error!("save the brushes of a document: {err}");
            }
        }),
        CanvasMount::Ephemeral(id) => {
            held(&DRAFTS).insert(id, set);
        }
    }
}

fn write(item: ItemId, set: &BrushSet) -> io::Result<()> {
    let gone = held(&GONE);
    if gone.contains(&item) {
        return Ok(());
    }
    let bytes =
        notin_plugin::encode(set).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    let written = write_atomic(&path(item), &bytes);
    // Held until here: a deletion meanwhile waits and takes the file.
    drop(gone);
    written
}

/// `item` is being deleted for good, its files with it.
pub(crate) fn forget(item: ItemId) {
    held(&GONE).insert(item);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mount() -> CanvasMount {
        CanvasMount::Item {
            id: ItemId::new_v4(),
            slot: None,
        }
    }

    fn some() -> BrushSet {
        BrushSet {
            colors: vec![
                (BrushKind::Pen, [1, 2, 3, 255]),
                (BrushKind::Highlighter, [4, 5, 6, 90]),
            ],
            sizes: vec![(BrushKind::Pencil, 2.0)],
            pressure: 2,
            straight: true,
            bevel: Some(30.0),
            whole_strokes: true,
            writing: Some(BrushKind::Pencil),
            figure: Some(ShapeMode::Arrow),
        }
    }

    #[test]
    fn a_board_keeps_the_set_it_takes_up() {
        let mut board = Board::default();
        some().take_up(&mut board);
        assert_eq!(BrushSet::of(&board), some());
        assert_eq!(board.current_kind(), BrushKind::Pencil);
        assert!((board.current_size() - 2.0).abs() < f32::EPSILON);
        board.choose_preset(BrushPreset::eraser());
        board.choose_preset(BrushPreset::highlighter());
        assert_eq!(
            BrushSet::of(&board),
            some(),
            "picking those changes nothing"
        );
        // The other way around too: nothing of the set before is left.
        BrushSet::default().take_up(&mut board);
        assert_eq!(BrushSet::of(&board).trimmed(), BrushSet::default());
    }

    #[test]
    fn a_document_keeps_its_own_until_it_is_deleted() {
        let (one, other) = (mount(), mount());
        keep(one, some());
        crate::deferred::flush();
        assert_eq!(own(one), Some(some()));
        assert_eq!(own(other), None);

        let id = one.item().expect("a document");
        bodies::purge(id);
        assert_eq!(own(one), None);
        // What was on its way does not bring it back.
        keep(one, some());
        crate::deferred::flush();
        assert!(!bodies::item_root(id).exists());
    }

    #[test]
    fn a_file_that_cannot_be_read_counts_as_none() {
        let one = mount();
        keep(one, some());
        crate::deferred::flush();
        std::fs::write(path(one.item().expect("a document")), [0xFF; 7]).expect("written");
        assert_eq!(own(one), None);
        let _ = on(one, None);
        // A later version may have added to it.
        let mut bytes = notin_plugin::encode(&some()).expect("encoded");
        bytes.extend([1, 2, 3]);
        std::fs::write(path(one.item().expect("a document")), bytes).expect("written");
        assert_eq!(own(one), Some(some()));
    }

    #[test]
    fn a_document_from_before_goes_on_with_what_the_app_had() {
        let since = BrushesSince { at_ms: 1_000 };
        assert!(is_from_before(Some(999), since));
        assert!(!is_from_before(Some(1_000), since));
        assert!(!is_from_before(None, since));

        let mut eraser = BrushPreset::eraser();
        eraser.size_scale = 3.0;
        let set = shared(
            Prefs {
                current_preset: Some(eraser),
                current_color: Some([9, 9, 9, 255]),
                size_scales: vec![(BrushKind::Eraser, 3.0), (BrushKind::Pen, 0.5)],
                ..Prefs::default()
            },
            ToolColors {
                colors: vec![(BrushKind::Pen, [1, 2, 3, 255])],
            },
            HighlighterLine { straight: true },
        );
        let mut board = Board::default();
        set.take_up(&mut board);
        assert_eq!(board.current_kind(), BrushKind::Pen, "never the eraser");
        assert_eq!(board.current_color(), [1, 2, 3, 255]);
        assert!((board.current_size() - 0.5).abs() < f32::EPSILON);
        assert!(board.highlights_straight());

        // A version without the record of colours only had the current one.
        let set = shared(
            Prefs {
                current_preset: Some(BrushPreset::marker()),
                current_color: Some([7, 7, 7, 255]),
                ..Prefs::default()
            },
            ToolColors::default(),
            HighlighterLine::default(),
        );
        set.take_up(&mut board);
        assert_eq!(board.current_kind(), BrushKind::Marker);
        assert_eq!(board.current_color(), [7, 7, 7, 255]);
        // Nothing was ever picked.
        let set = shared(
            Prefs::default(),
            ToolColors::default(),
            HighlighterLine::default(),
        );
        assert_eq!(set.trimmed(), BrushSet::default());
    }

    #[test]
    fn a_sample_is_drawn_for_every_tool() {
        for kind in [
            BrushKind::Pen,
            BrushKind::Highlighter,
            BrushKind::Shape(ShapeMode::Arrow),
            BrushKind::Eraser,
        ] {
            assert!(!some().sample(kind, (100.0, 36.0)).is_empty(), "{kind:?}");
        }
    }

    #[test]
    fn a_tool_goes_back_to_the_factory_alone() {
        let mut set = some();
        assert!(!set.is_factory(BrushKind::Highlighter));
        set.reset(BrushKind::Highlighter);
        assert!(set.is_factory(BrushKind::Highlighter));
        assert!(!set.straight && set.bevel.is_none());
        assert_eq!(set.colors, [(BrushKind::Pen, [1, 2, 3, 255])]);
        assert!(set.is_factory(BrushKind::Marker));
    }

    #[test]
    fn figures_are_equally_thick() {
        let mut set = some();
        set.sizes.push((BrushKind::Shape(ShapeMode::Arrow), 3.0));
        set.even_figures();
        for mode in FIGURES {
            assert!((set.preset(BrushKind::Shape(mode)).size_scale - 3.0).abs() < f32::EPSILON);
        }
    }
}
