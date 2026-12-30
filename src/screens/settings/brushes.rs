//! Settings › Pen: the brushes a new document starts with.

use std::sync::{Arc, Mutex};

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{Button, Group, Icon, ListRow, Text, TextRole, Trailing, tokens};

use crate::brush::{BrushKind, ShapeMode};
use crate::brushes::{BrushSet, defaults, set_defaults};
use crate::canvas::{Board, lock};
use crate::ink::brush::{BrushPopover, name};

/// The tools, in the order of the canvas.
const TOOLS: [BrushKind; 6] = [
    BrushKind::Pen,
    BrushKind::Pencil,
    BrushKind::Marker,
    BrushKind::Highlighter,
    BrushKind::Shape(ShapeMode::Line),
    BrushKind::Eraser,
];

/// What the tools are called.
pub(super) fn names() -> [String; 6] {
    TOOLS.map(name)
}

/// Widest the options of a tool get.
const OPTIONS_WIDTH: f32 = 420.0;

/// The set of tools being tuned: a board nothing is drawn on, so the
/// options are the very ones of the canvas.
#[derive(Clone)]
struct Tuning {
    board: Arc<Mutex<Board>>,
    changes: State<u32>,
}

impl Tuning {
    #[sismo::function("settings::brushes_tuning")]
    fn start(changes: State<u32>) -> Self {
        let (tx, rx) = flume::unbounded();
        let mut board = Board::default();
        defaults().take_up(&mut board);
        board.set_prefs_sink(tx);
        let tuning = Self {
            board: Arc::new(Mutex::new(board)),
            changes,
        };
        let mut keeper = Keeper {
            kept: tuning.set(),
            tuning: tuning.clone(),
        };
        // Ends with the page: nothing here is written after it is gone.
        spawn(async move {
            while rx.recv_async().await.is_ok() {
                while rx.try_recv().is_ok() {}
                keeper.keep();
                let mut changes = keeper.tuning.changes;
                let next = changes.peek().wrapping_add(1);
                changes.set(next);
            }
        });
        tuning
    }

    /// The brushes as they are set.
    fn set(&self) -> BrushSet {
        let mut set = BrushSet::of(&lock(&self.board));
        // Looking at a brush is not choosing to write with it.
        set.writing = None;
        set.even_figures();
        set.trimmed()
    }

    /// Take the brush of `kind` in hand.
    fn pick(&self, kind: BrushKind) {
        let preset = self.set().preset(kind);
        lock(&self.board).set_current_preset(preset);
    }

    fn put_back(&self, kinds: &[BrushKind]) {
        let mut set = self.set();
        for kind in kinds {
            set.reset(*kind);
        }
        let mut board = lock(&self.board);
        let kind = board.current_kind();
        set.take_up(&mut board);
        let kind = match kind {
            BrushKind::Shape(_) => board.shape_brush().kind,
            kind => kind,
        };
        board.set_current_preset(set.preset(kind));
    }
}

/// Keeps what is tuned, also when the page closes right after.
struct Keeper {
    tuning: Tuning,
    kept: BrushSet,
}

impl Keeper {
    fn keep(&mut self) {
        let set = self.tuning.set();
        if set == self.kept {
            return;
        }
        // The figures are as thick as each other, whichever comes next.
        lock(&self.tuning.board).set_size_scales(set.sizes.iter().copied());
        set_defaults(set.clone());
        self.kept = set;
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.keep();
    }
}

/// The brushes a new document starts with, each opening its options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct NewDocumentBrushes;

impl Component for NewDocumentBrushes {
    #[sismo::function("settings::new_document_brushes")]
    fn render(&self) -> impl IntoElement {
        let changes = use_state(|| 0u32);
        let mut open = use_state(|| None::<BrushKind>);
        let tuning = use_hook(|| Tuning::start(changes));
        let changed = *changes.read();
        let opened = *open.read();
        let set = tuning.set();
        let mut group = Group::default().divided();
        for kind in TOOLS {
            let shown = match kind {
                BrushKind::Shape(_) => BrushKind::Shape(set.figure.unwrap_or_default()),
                kind => kind,
            };
            let on = opened == Some(kind);
            let row = ListRow::new(name(kind))
                .trailing(Trailing::Element(
                    rect()
                        .horizontal()
                        .cross_align(Alignment::Center)
                        .spacing(10.0)
                        .child(Sample {
                            set: set.clone(),
                            kind: shown,
                        })
                        .child(
                            Icon::new(if on {
                                freya::icons::lucide::chevron_up()
                            } else {
                                freya::icons::lucide::chevron_down()
                            })
                            .size(18.0)
                            .color(palette().t3),
                        )
                        .into_element(),
                ))
                .on_press({
                    let tuning = tuning.clone();
                    move |_| {
                        if on {
                            open.set(None);
                        } else {
                            tuning.pick(shown);
                            open.set(Some(kind));
                        }
                    }
                });
            let options = on.then(|| {
                let tuning = tuning.clone();
                rect()
                    .width(Size::fill())
                    .max_width(Size::px(OPTIONS_WIDTH))
                    .child(BrushPopover::alone(Arc::clone(&tuning.board), changed))
                    .child(
                        rect().padding((0.0, 16.0, 16.0, 16.0)).child(
                            Button::new(tr!("settings-brushes-reset"))
                                .small()
                                .enabled(!set.is_factory(kind))
                                .on_press(move |_| tuning.put_back(&[kind])),
                        ),
                    )
            });
            group = group.child(
                rect()
                    .width(Size::fill())
                    .key(name(kind))
                    .child(row)
                    .maybe_child(options),
            );
        }
        let factory = TOOLS.iter().all(|kind| set.is_factory(*kind));
        rect()
            .width(Size::fill())
            .spacing(16.0)
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(6.0)
                    .child(Text::new(tr!("settings-brushes-hint")).role(TextRole::Hint))
                    .child(
                        rect()
                            .horizontal()
                            .cross_align(Alignment::Center)
                            .spacing(6.0)
                            .child(
                                Icon::new(freya::icons::lucide::monitor_smartphone())
                                    .size(12.0)
                                    .color(palette().t3),
                            )
                            .child(Text::new(tr!("settings-stays-here")).role(TextRole::Meta)),
                    ),
            )
            .child(group)
            .child(
                Group::default().child(
                    ListRow::new(tr!("settings-brushes-reset-all"))
                        .subtitle(tr!("settings-brushes-reset-all-hint"))
                        .explained()
                        .trailing(Trailing::Element(
                            Button::new(tr!("settings-brushes-reset-all-action"))
                                .in_row()
                                .enabled(!factory)
                                .on_press(move |_| tuning.put_back(&TOOLS))
                                .into_element(),
                        )),
                ),
            )
    }
}

/// A stroke of a brush, on paper.
#[derive(Clone, PartialEq)]
struct Sample {
    set: BrushSet,
    kind: BrushKind,
}

impl Component for Sample {
    #[sismo::function("settings::brush_sample")]
    fn render(&self) -> impl IntoElement {
        const SIZE: (f32, f32) = (104.0, 36.0);
        // Only when the brush changes, not per frame.
        let ink = self.set.sample(self.kind, SIZE);
        rect()
            .width(Size::px(SIZE.0))
            .height(Size::px(SIZE.1))
            .corner_radius(tokens::radius::MD)
            .overflow(Overflow::Clip)
            .background(palette().paper)
            .a11y_role(AccessibilityRole::Image)
            .a11y_alt(tr!("settings-brushes-sample", "tool" => name(self.kind)))
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::fill())
                    .background(RenderCallback::new(move |ctx| {
                        let RenderTarget::Background { canvas, .. } = &ctx.target else {
                            return;
                        };
                        for stroke in &ink {
                            canvas.draw_path(&stroke.path, &stroke.paint);
                        }
                    })),
            )
    }
}
