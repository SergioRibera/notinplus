//! Each document goes on with its own brushes, and new ones start with
//! those of Settings.

use super::*;
use crate::brush::{BrushKind, ShapeMode};
use crate::brushes::BrushSet;
use crate::canvas::InputMode;
use crate::library::bodies;

const RED: [u8; 4] = [200, 30, 30, 255];
const BLUE: [u8; 4] = [30, 30, 200, 255];

/// The canvas of `item`, as it opens.
fn opened(item: ItemId) -> (TestingRunner, Arc<Mutex<Board>>) {
    ITEM.set(Some(item));
    runner(DESKTOP)
}

fn tools(board: &Arc<Mutex<Board>>) -> BrushSet {
    BrushSet::of(&lock(board))
}

#[test]
fn each_document_goes_on_with_its_own_brushes() {
    let (one, other) = (ItemId::new_v4(), ItemId::new_v4());
    let (mut first, board) = opened(one);
    let first_mount = MOUNT.get();
    let first_open = OPEN.get();
    let fresh = tools(&board);
    {
        let mut board = lock(&board);
        board.choose_preset(BrushPreset::shape(ShapeMode::Arrow));
        board.choose_preset(BrushPreset::pencil());
        board.set_current_color(RED);
        board.set_current_size(2.5);
        board.set_highlights_straight(true);
        // Neither of these is what it opens with.
        board.choose_preset(BrushPreset::eraser());
        board.set_input_mode(InputMode::Lasso);
    }
    let kept = tools(&board);

    // Another one opens with that still on its way to disk.
    let (mut second, beside) = opened(other);
    assert_eq!(tools(&beside), fresh);
    {
        let mut beside = lock(&beside);
        beside.choose_preset(BrushPreset::marker());
        beside.set_current_color(BLUE);
    }
    settle(&mut second);
    close(&mut second);
    MOUNT.set(first_mount);
    OPEN.set(first_open);
    settle(&mut first);
    assert_eq!(tools(&board), kept, "the other changes nothing here");
    close(&mut first);
    drop((board, beside));

    // Back at once, before anything had to be written.
    let (mut again, board) = opened(one);
    assert_eq!(tools(&board), kept);
    assert_eq!(lock(&board).current_kind(), BrushKind::Pencil);
    assert_eq!(lock(&board).current_color(), RED);
    assert_eq!(lock(&board).input_mode(), InputMode::Draw);
    close(&mut again);
    crate::deferred::flush();
    // The document itself is as it was: nothing to send, nothing edited.
    let files: Vec<_> = std::fs::read_dir(bodies::item_root(one))
        .expect("its folder")
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .collect();
    assert_eq!(files, ["brushes.bin"]);

    let (_third, board) = opened(other);
    assert_eq!(lock(&board).current_kind(), BrushKind::Marker);
    assert_eq!(lock(&board).current_color(), BLUE);
    assert!(!lock(&board).highlights_straight());
}

#[test]
fn looking_around_leaves_a_document_without_brushes_of_its_own() {
    let item = ItemId::new_v4();
    let (mut runner, board) = opened(item);
    {
        let mut board = lock(&board);
        board.set_input_mode(InputMode::Lasso);
        board.choose_preset(BrushPreset::eraser());
        board.choose_preset(BrushPreset::highlighter());
    }
    settle(&mut runner);
    close(&mut runner);
    crate::deferred::flush();
    assert!(!bodies::item_root(item).exists());
}

fn settings() -> Element {
    use_hook(|| {
        spawn(async {
            crate::screens::settings::open_at(crate::screens::settings::Section::Pen);
        });
    });
    crate::screens::home::Home.into_element()
}

/// Only the marker is touched: other tests draw with the rest meanwhile.
#[test]
fn new_documents_start_with_the_brushes_of_settings() {
    let drawn_on = ItemId::new_v4();
    let (mut before, board) = opened(drawn_on);
    lock(&board).set_highlights_straight(true);
    settle(&mut before);
    close(&mut before);
    drop(board);

    for (size, name) in [(DESKTOP, "desktop"), (TABLET, "tablet"), (PHONE, "phone")] {
        sandbox();
        let app = shell_with(demo, settings, size, notin_ui_kit::Gutters::default());
        let (mut runner, ()) = TestingRunner::new(app, size.into(), |_| (), 1.0);
        settle(&mut runner);
        settle(&mut runner);
        if size.0 < 600.0 {
            press(&mut runner, &tr!("settings-section-pen"));
        }
        // Down to the section, then to the options that open under it.
        for _ in 0..3 {
            runner.scroll(
                (f64::from(size.0) / 2.0, f64::from(size.1) / 2.0),
                (0.0, -250.0),
            );
            settle(&mut runner);
        }
        runner.render_to_file(out(&format!("settings-brushes-{name}")));
        press(&mut runner, &tr!("ink-tool-marker"));
        settle(&mut runner);
        runner.render_to_file(out(&format!("settings-brushes-{name}-open")));
        // The first ink of the row under its title.
        let title = tr!("ink-color").to_uppercase();
        let (left, below) = runner
            .find(|node, element| {
                Label::try_downcast(element)
                    .filter(|l| l.text == *title)
                    .map(|_| node.layout().area)
            })
            .map(|area| (f64::from(area.min_x()), f64::from(area.max_y())))
            .expect("its colours");
        runner.click_cursor((left + 14.0, below + 22.0));
        settle(&mut runner);
        runner.render_to_file(out(&format!("settings-brushes-{name}-changed")));
        let set = crate::brushes::defaults();
        assert_eq!(
            set.colors,
            [(BrushKind::Marker, [0x26, 0x25, 0x2A, 0xFF])],
            "{name}"
        );
        assert_eq!(set.writing, None, "tuning it is not writing with it");
        press(&mut runner, &tr!("settings-brushes-reset"));
        settle(&mut runner);
        assert_eq!(crate::brushes::defaults(), BrushSet::default(), "{name}");
        crate::brushes::set_defaults(set);
        drop(runner);

        let (_new, board) = opened(ItemId::new_v4());
        lock(&board).choose_preset(BrushPreset::marker());
        assert_eq!(lock(&board).current_color(), [0x26, 0x25, 0x2A, 0xFF]);
        let (_drawn, board) = opened(drawn_on);
        lock(&board).choose_preset(BrushPreset::marker());
        assert_eq!(
            lock(&board).current_color(),
            BrushPreset::marker().color,
            "one with its own stays as it is"
        );
        crate::brushes::set_defaults(BrushSet::default());
    }
}

/// Whether there is ink at each of `spots` when `doc`, the canvas `item`,
/// is drawn away from its board.
fn painted_at(doc: &crate::doc::Doc, item: ItemId, spots: &[(i32, i32)]) -> Vec<bool> {
    use freya_engine::prelude::{SkColor, raster_n32_premul};
    let mut surface = raster_n32_premul((300, 300)).expect("a surface");
    surface.canvas().clear(SkColor::WHITE);
    crate::flatten::paint(surface.canvas(), doc, item, [255; 4]);
    let image = surface.image_snapshot();
    let pixels = image.peek_pixels().expect("pixels in memory");
    spots
        .iter()
        .map(|at| pixels.get_color(*at) != SkColor::WHITE)
        .collect()
}

#[test]
fn straight_highlights_are_as_wide_at_every_angle_also_when_exported() {
    use crate::brush::{BrushConfig, HighlighterTip};
    let item = ItemId::new_v4();
    let (mut runner, board) = opened(item);
    let mount = MOUNT.get().expect("mounted");
    let point = |x: f32, y: f32| InkPoint::new(x, y, 128, 0, 8_000);
    {
        let mut board = lock(&board);
        board.set_brush_config(
            BrushKind::Highlighter,
            BrushConfig::Highlighter {
                tip: HighlighterTip::Bevel { angle_deg: 30.0 },
                straight: true,
            },
        );
        board.choose_preset(BrushPreset::highlighter());
        for (center, from, to) in [((330.0, 400.0), 60.0, 250.0), ((760.0, 250.0), 60.0, 72.0)] {
            for step in 0..24u16 {
                let (sin, cos) = (f32::from(step) * 15.0).to_radians().sin_cos();
                let at = |r: f32| point(cos.mul_add(r, center.0), sin.mul_add(r, center.1));
                // Every other one from the outside in.
                let (a, b) = if step % 2 == 0 {
                    (from, to)
                } else {
                    (to, from)
                };
                board.begin(at(a));
                board.extend(at(b));
                board.end();
            }
        }
        board.set_highlights_straight(false);
        board.begin(point(660.0, 500.0));
        for step in 1..=60u16 {
            let along = f32::from(step) / 60.0;
            let y = (along * 12.0).sin().mul_add(60.0, 500.0);
            board.extend(point(along.mul_add(300.0, 660.0), y));
        }
        board.end();
        board.set_highlights_straight(true);
        // The one still under the pen.
        board.begin(point(660.0, 640.0));
        board.extend(point(960.0, 700.0));
    }
    settle(&mut runner);
    runner.render_to_file(out("canvas-highlighter-angles"));
    lock(&board).end();
    let set = tools(&board);
    crate::brushes::keep(mount, set);
    let doc = lock(&board).doc().clone();
    let cover = crate::thumbnail::canvas(&doc, item, [255; 4]).expect("a cover");
    std::fs::write(out("canvas-highlighter-angles-cover"), cover).expect("written");

    let mut alone = Board::default();
    alone.set_brush_config(
        BrushKind::Highlighter,
        BrushConfig::Highlighter {
            tip: HighlighterTip::Bevel { angle_deg: 30.0 },
            straight: true,
        },
    );
    alone.set_current_preset(BrushPreset::highlighter());
    alone.begin(point(100.0, 100.0));
    alone.extend(point(200.0, 100.0));
    alone.end();
    // The middle of the line up to its edges, then what the slant leaves
    // out of one corner and adds to the other.
    let spots = [
        (150, 93),
        (150, 106),
        (150, 90),
        (150, 109),
        (103, 93),
        (197, 93),
    ];
    let mut doc = alone.doc().clone();
    let own = painted_at(&doc, ItemId::new_v4(), &spots);
    assert_eq!(own[..4], [true, true, false, false]);
    assert_ne!(own[4], own[5], "slanted ends, whatever the document has");
    // One that does not say its tip goes by the document.
    let id = doc.strokes().next().expect("a highlight").id;
    doc.emit(crate::doc_op::DocOp::SetStrokeTip { id, tip: None });
    let there = painted_at(&doc, item, &spots);
    assert_eq!(there[..4], [true, true, false, false]);
    assert_ne!(there[4], there[5], "slanted ends");
    let round = painted_at(&doc, ItemId::new_v4(), &[(150, 93), (150, 106), (97, 100)]);
    assert_eq!(round, [true, true, true], "as wide with a round tip");
}

#[test]
fn round_and_slanted_highlights_look_the_same_after_reopening() {
    use crate::brush::{BrushConfig, HighlighterTip};
    let item = ItemId::new_v4();
    let (mut runner, board) = opened(item);
    {
        let mut board = lock(&board);
        board.choose_preset(BrushPreset::highlighter());
        let tips = [
            HighlighterTip::Round,
            HighlighterTip::Bevel { angle_deg: 30.0 },
            HighlighterTip::Bevel { angle_deg: -45.0 },
        ];
        for (row, y) in [220.0_f32, 330.0, 440.0, 550.0].into_iter().enumerate() {
            let tip = tips[row % tips.len()];
            board.set_brush_config(
                BrushKind::Highlighter,
                BrushConfig::Highlighter {
                    tip,
                    straight: false,
                },
            );
            board.begin(InkPoint::new(200.0, y, 128, 0, 0));
            for step in 1..=60_u8 {
                let x = f32::from(step).mul_add(10.0, 200.0);
                let y = (x / 60.0).sin().mul_add(30.0, y);
                board.extend(InkPoint::new(x, y, 128, 0, 8_000));
            }
            board.end();
        }
    }
    settle(&mut runner);
    runner.render_to_file(out("canvas-highlighter-tips"));
    let doc = lock(&board).doc().clone();
    let bytes = doc.snapshot_bytes().expect("saves");
    drop(runner);

    // Another device, which highlights with a round tip.
    let (mut runner, board) = opened(ItemId::new_v4());
    {
        let mut board = lock(&board);
        board.set_brush_config(
            BrushKind::Highlighter,
            BrushConfig::Highlighter {
                tip: HighlighterTip::Round,
                straight: true,
            },
        );
        board.replace_doc(crate::doc::Doc::from_snapshot(&bytes).expect("opens"));
    }
    settle(&mut runner);
    runner.render_to_file(out("canvas-highlighter-tips-reopened"));
    let again = lock(&board).doc().clone();
    assert_eq!(again, doc);
    let cover = |item| crate::thumbnail::canvas(&again, item, [255; 4]).expect("a cover");
    let (here, there) = (cover(item), cover(ItemId::new_v4()));
    assert_eq!(here, there);
    std::fs::write(out("canvas-highlighter-tips-cover"), here).expect("written");
}
