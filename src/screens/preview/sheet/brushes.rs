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
