//! The map: at rest, with a document selected, up close, as a list.

use std::time::Duration;

use freya::prelude::*;
use freya_testing::prelude::*;

use super::{folder, item, out, sandbox, shell_with};
use crate::library::{
    Item, LibraryData, LibraryIndex, Link, LinkId, LinkIndex, LinkKind, ROOT_FOLDER, WorkspaceIndex,
};
use crate::plugins::builtin::{canvas, pdf};

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const TABLET: (f32, f32) = (820.0, 1180.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn library() -> LibraryData {
    let now = crate::format::now();
    let note = notin_notes::kind::KIND;
    let thermo = folder("Termodinámica", [0xE8, 0x72, 0x5C, 0xFF]);
    let sermons = folder("Sermones", [0x5F, 0xB3, 0x8A, 0xFF]);
    let cengel = item("Çengel, cap. 1 a 7", pdf::KIND, thermo.id, 0);
    let diagrams = item("Diagramas PV", canvas::KIND, thermo.id, 1);
    let class = item("Apuntes de clase", note, thermo.id, 1);
    let carnot = item("Ciclo de Carnot", note, thermo.id, 2);
    let romans = item("Romanos", notin_bible::kind::KIND, sermons.id, 3);
    let romans_book = item("Cuaderno de Romanos", canvas::KIND, sermons.id, 3);
    let sunday = item("Sermón del domingo", note, sermons.id, 4);
    let stewart = item("Cálculo, Stewart", pdf::KIND, ROOT_FOLDER, 5);
    let exercises = item("Ejercicios", canvas::KIND, ROOT_FOLDER, 5);
    let link = |from: &Item, to: &Item, kind: LinkKind| Link {
        id: LinkId::new_v4(),
        from: from.id,
        to: to.id,
        kind,
        created_at: now,
        updated_at: now,
        deleted: false,
    };
    let links = LinkIndex {
        version: 1,
        links: vec![
            link(&cengel, &diagrams, LinkKind::Companion),
            link(&cengel, &class, LinkKind::Related),
            link(&diagrams, &carnot, LinkKind::Related),
            link(&class, &carnot, LinkKind::Related),
            link(&romans, &romans_book, LinkKind::Companion),
            link(&romans, &sunday, LinkKind::Related),
            link(&stewart, &exercises, LinkKind::Companion),
        ],
    };
    let index = LibraryIndex {
        version: crate::library::INDEX_VERSION,
        folders: vec![thermo, sermons],
        items: vec![
            cengel,
            diagrams,
            class,
            carnot,
            romans,
            romans_book,
            sunday,
            stewart,
            exercises,
            item("Mapa de Pablo", canvas::KIND, ROOT_FOLDER, 6),
            item("Plan de lectura", note, ROOT_FOLDER, 7),
            item("Efesios 6", canvas::KIND, ROOT_FOLDER, 8),
            item("Manual de griego koiné", pdf::KIND, ROOT_FOLDER, 9),
        ],
        ..LibraryIndex::default()
    };
    LibraryData::from_parts(index, WorkspaceIndex::default(), links)
}

fn map() -> Element {
    use_hook(crate::screens::map::open);
    rect().into_element()
}

fn runner(size: (f32, f32)) -> TestingRunner {
    sandbox();
    let app = shell_with(library, map, size, notin_ui_kit::Gutters::default());
    let (mut runner, ()) = TestingRunner::new(app, size.into(), |_| (), 1.0);
    settle(&mut runner);
    runner
}

fn settle(runner: &mut TestingRunner) {
    runner.poll_n(Duration::from_millis(40), 8);
    runner.sync_and_update();
    runner.poll_n(Duration::from_millis(40), 4);
    runner.sync_and_update();
}

/// Whether `text` is on screen.
fn shows(runner: &TestingRunner, text: &str) -> bool {
    runner
        .find(|_, element| Label::try_downcast(element).filter(|l| l.text.contains(text)))
        .is_some()
}

#[test]
fn map_desktop() {
    let mut runner = runner(DESKTOP);
    assert!(shows(&runner, "No connections"));
    runner.render_to_file(out("map-desktop"));
}

#[test]
fn map_tablet() {
    runner(TABLET).render_to_file(out("map-tablet"));
}

#[test]
fn map_phone() {
    runner(PHONE).render_to_file(out("map-phone"));
}

#[test]
fn map_selection() {
    let mut runner = runner(DESKTOP);
    find(&mut runner, "Çengel");
    assert!(shows(&runner, "Its notebook"));
    runner.render_to_file(out("map-selection"));
    // Escape leaves the document, then the map.
    runner.press_key(Key::Named(NamedKey::Escape));
    settle(&mut runner);
    assert!(!shows(&runner, "Its notebook") && shows(&runner, "No connections"));
    runner.press_key(Key::Named(NamedKey::Escape));
    settle(&mut runner);
    assert!(!shows(&runner, "No connections"));
}

/// Search for `text` and go to the first document that has it.
fn find(runner: &mut TestingRunner, text: &str) {
    runner.click_cursor((1240.0, 36.0));
    settle(runner);
    runner.write_text(text);
    settle(runner);
    runner.press_key(Key::Named(NamedKey::Enter));
    settle(runner);
}

#[test]
fn dragging_a_card_keeps_it_there() {
    use crate::library::places::{MapId, of};
    let mut runner = runner(DESKTOP);
    runner.render_to_file(out("map-before-drag"));
    let before = of(MapId::Documents).len();
    let from = CursorPoint::new(700.0, 244.0);
    runner.press_cursor(from);
    for step in 1..=5 {
        runner.move_cursor((f64::from(step).mul_add(10.0, from.x), from.y));
        runner.sync_and_update();
    }
    runner.release_cursor((from.x + 50.0, from.y));
    settle(&mut runner);
    runner.render_to_file(out("map-after-drag"));
    // The first drag keeps every connected card where it is.
    assert!(of(MapId::Documents).len() >= before + 9);
}

#[test]
fn a_finger_pushes_the_map_and_taps_a_card() {
    let mut runner = runner(PHONE);
    let from = CursorPoint::new(120.0, 640.0);
    runner.press_touch(from);
    for step in 1..=5 {
        runner.move_touch((f64::from(step).mul_add(-30.0, from.x), from.y));
        runner.sync_and_update();
    }
    runner.release_touch((from.x - 150.0, from.y));
    settle(&mut runner);
    runner.render_to_file(out("map-phone-pushed"));
    runner.press_touch((200.0, 240.0));
    runner.release_touch((200.0, 240.0));
    settle(&mut runner);
    runner.render_to_file(out("map-phone-selection"));
    assert!(shows(&runner, "See only this"));
}

#[test]
fn map_list_phone() {
    let mut runner = runner(PHONE);
    runner.click_cursor((362.0, 30.0));
    settle(&mut runner);
    runner.render_to_file(out("map-phone-menu"));
    let at = label_at(&runner, "See as a list").expect("the entry");
    runner.click_cursor(at);
    settle(&mut runner);
    runner.render_to_file(out("map-phone-list"));
    assert!(shows(&runner, "Diagramas PV, its notebook"));
}

/// Middle of the label that says `text`.
fn label_at(runner: &TestingRunner, text: &str) -> Option<(f64, f64)> {
    runner.find(|node, element| {
        Label::try_downcast(element)
            .filter(|l| l.text.contains(text))
            .map(|_| {
                let area = node.layout().area;
                (f64::from(area.center().x), f64::from(area.center().y))
            })
    })
}

/// Middle of the stage on a desktop, clear of everything over it.
const ON_THE_STAGE: (f64, f64) = (640.0, 420.0);

#[test]
fn the_wheel_zooms_the_map() {
    let mut runner = runner(DESKTOP);
    for delta in [-120.0, -120.0, 240.0, 9_000.0, -90_000.0] {
        runner.scroll(ON_THE_STAGE, (0.0, delta));
    }
    settle(&mut runner);
    assert!(shows(&runner, "No connections"));
}

#[test]
fn the_minimap_can_be_dragged() {
    let mut runner = runner(DESKTOP);
    runner.scroll(ON_THE_STAGE, (0.0, -600.0));
    let from = (1440.0 - 130.0, 900.0 - 80.0);
    runner.press_cursor(from);
    for step in 1..=5 {
        runner.move_cursor((f64::from(step).mul_add(-12.0, from.0), from.1));
    }
    runner.release_cursor(from);
    settle(&mut runner);
    assert!(shows(&runner, "No connections"));
}

#[test]
fn the_keyboard_moves_and_zooms_the_map() {
    let mut runner = runner(DESKTOP);
    let keys = ["+", "+", "-", "0", "+"].map(|k| Key::Character(k.to_owned()));
    let arrows = [NamedKey::ArrowLeft, NamedKey::ArrowDown].map(Key::Named);
    for key in keys.into_iter().chain(arrows) {
        runner.press_key(key);
    }
    settle(&mut runner);
    assert!(shows(&runner, "No connections"));
}
