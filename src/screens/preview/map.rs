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

/// Taken by the tests that look at where the cards of the map are kept.
static KEPT: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn dragging_a_card_keeps_it_there() {
    use crate::library::places::{MapId, of};
    let _alone = KEPT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut runner = runner(DESKTOP);
    runner.render_to_file(out("map-before-drag"));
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
    assert!(of(MapId::Documents).len() >= 9);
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
fn the_wheel_zooms_as_on_a_canvas() {
    let mut runner = runner(DESKTOP);
    let zoom = |runner: &TestingRunner| -> i32 {
        let text = percent(runner);
        text.trim_end_matches('%').trim().parse().expect("a number")
    };
    let start = zoom(&runner);
    runner.scroll(ON_THE_STAGE, (0.0, 240.0));
    settle(&mut runner);
    let closer = zoom(&runner);
    assert!(closer > start, "up is closer: {start} to {closer}");
    runner.scroll(ON_THE_STAGE, (300.0, 0.0));
    settle(&mut runner);
    assert_eq!(zoom(&runner), closer, "sideways is not a zoom");
    runner.scroll(ON_THE_STAGE, (0.0, -480.0));
    settle(&mut runner);
    assert!(zoom(&runner) < closer, "down is farther");
    runner.press_key(Key::Character("+".to_owned()));
    settle(&mut runner);
    let keyed = zoom(&runner);
    runner.press_key(Key::Character("-".to_owned()));
    settle(&mut runner);
    assert!(zoom(&runner) < keyed, "the keys go the same ways");
}

#[test]
fn the_minimap_can_be_dragged() {
    let mut runner = runner(DESKTOP);
    runner.scroll(ON_THE_STAGE, (0.0, 600.0));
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

/// The connected documents of [`library`] and `N` that nothing connects,
/// some with names far too long for any list.
fn crowded<const N: usize>() -> LibraryData {
    let base = library();
    let links = base.links().clone();
    let joined = base
        .live_items()
        .filter(|i| links.links.iter().any(|l| l.from == i.id || l.to == i.id))
        .cloned();
    let long = "Apuntes de la clase de termodinámica aplicada a máquinas térmicas y refrigeración";
    let kinds = [canvas::KIND, pdf::KIND, notin_notes::kind::KIND];
    let more = (0..N).map(|i| {
        let name = match i % 4 {
            0 => format!("{long} {i}"),
            1 => format!("Supercalifragilisticoespialidoso{i:0>40}"),
            _ => format!("Hoja {i}"),
        };
        item(&name, kinds[i % kinds.len()], ROOT_FOLDER, 3)
    });
    let index = LibraryIndex {
        version: crate::library::INDEX_VERSION,
        folders: base.live_folders().cloned().collect(),
        items: joined.chain(more).collect(),
        ..LibraryIndex::default()
    };
    LibraryData::from_parts(index, WorkspaceIndex::default(), links)
}

/// One document and nothing to connect it to.
fn alone() -> LibraryData {
    only(vec![item("Romanos", canvas::KIND, ROOT_FOLDER, 1)])
}

fn nothing() -> LibraryData {
    only(Vec::new())
}

fn only(items: Vec<Item>) -> LibraryData {
    let index = LibraryIndex {
        version: crate::library::INDEX_VERSION,
        items,
        ..LibraryIndex::default()
    };
    LibraryData::from_parts(index, WorkspaceIndex::default(), LinkIndex::default())
}

fn runner_of(library: fn() -> LibraryData, size: (f32, f32)) -> TestingRunner {
    sandbox();
    let app = shell_with(library, map, size, notin_ui_kit::Gutters::default());
    let (mut runner, ()) = TestingRunner::new(app, size.into(), |_| (), 1.0);
    settle(&mut runner);
    runner
}

/// Areas of the labels that say `text`.
fn labels(runner: &TestingRunner, text: &str) -> Vec<Area> {
    runner.find_many(|node, element| {
        Label::try_downcast(element)
            .filter(|l| l.text.contains(text))
            .map(|_| node.layout().area)
    })
}

const LANDSCAPE: (f32, f32) = (1180.0, 820.0);
const LOW: (f32, f32) = (1280.0, 560.0);

#[test]
fn the_tray_stays_inside_its_place() {
    type Library = fn() -> LibraryData;
    let maps: [(&str, Library); 6] = [
        ("none", crowded::<0>),
        ("one", crowded::<1>),
        ("twelve", crowded::<12>),
        ("many", crowded::<300>),
        ("alone", alone),
        ("empty", nothing),
    ];
    let sizes = [
        ("desktop", DESKTOP),
        ("low", LOW),
        ("landscape", LANDSCAPE),
        ("tablet", TABLET),
        ("phone", PHONE),
    ];
    for (count, library) in maps {
        for (device, size) in sizes {
            let mut runner = runner_of(library, size);
            runner.render_to_file(out(&format!("map-tray-{count}-{device}")));
            let rows = labels(&runner, "Apuntes de la clase");
            // Built as they scroll into view, never all of them.
            assert!(rows.len() < 20, "{count} {device}: {}", rows.len());
            let wide = size.0 >= LANDSCAPE.0;
            if !wide || count == "none" || count == "empty" {
                continue;
            }
            let legend = labels(&runner, "Its notebook").len();
            assert_eq!(legend, 0, "nothing is selected");
            let hint = label_at(&runner, "No connections").expect("the tray");
            assert!(hint.0 > f64::from(size.0) - 280.0);
        }
    }
}

#[test]
fn the_sheet_of_many_loose_documents_scrolls() {
    let mut runner = runner_of(crowded::<300>, PHONE);
    let row = label_at(&runner, "No connections").expect("the row");
    runner.click_cursor(row);
    settle(&mut runner);
    runner.render_to_file(out("map-loose-sheet"));
    let built = labels(&runner, "Apuntes de la clase").len();
    assert!(built > 2 && built < 40, "{built}");
}

#[test]
fn the_wheel_over_the_tray_scrolls_it_and_not_the_map() {
    let mut runner = runner_of(crowded::<300>, DESKTOP);
    let before = percent(&runner);
    let over = label_at(&runner, "Apuntes de la clase").expect("a row");
    assert!(!shows(&runner, "Hoja"), "they come after");
    for _ in 0..30 {
        runner.scroll(over, (0.0, -400.0));
        settle(&mut runner);
    }
    assert_eq!(percent(&runner), before);
    runner.render_to_file(out("map-tray-scrolled"));
    assert!(shows(&runner, "Hoja"), "it scrolled");
}

/// What the zoom bar says.
fn percent(runner: &TestingRunner) -> String {
    runner
        .find(|_, element| {
            Label::try_downcast(element)
                .filter(|l| l.text.ends_with('%'))
                .map(|l| l.text.to_string())
        })
        .expect("the zoom bar")
}

/// A tap on the tray over a card it covers opens that document; it does
/// not link the two.
#[test]
fn a_tap_on_the_tray_does_not_link_what_is_under_it() {
    let mut runner = runner_of(crowded::<12>, DESKTOP);
    let row = label_at(&runner, "Hoja 2").expect("a row");
    // Push the map to the right until its cards are under the tray.
    let from = (640.0, 700.0);
    for push in 1..=8 {
        runner.press_cursor(from);
        runner.move_cursor((f64::from(push).mul_add(20.0, from.0), from.1));
        runner.move_cursor((from.0 + 160.0, from.1));
        runner.release_cursor((from.0 + 160.0, from.1));
        settle(&mut runner);
        let row = label_at(&runner, "Hoja 2").unwrap_or(row);
        runner.click_cursor(row);
        settle(&mut runner);
        assert!(!shows(&runner, "Linked"), "after {push} pushes");
        runner.press_key(Key::Named(NamedKey::Escape));
        settle(&mut runner);
    }
    runner.render_to_file(out("map-pushed-under-the-tray"));
}

/// Pushed as far as it goes, and brought back by "show everything".
#[test]
fn the_map_can_be_pushed_far_and_found_again() {
    let mut runner = runner(DESKTOP);
    // Another map may have left its view behind.
    runner.press_key(Key::Character("0".into()));
    settle(&mut runner);
    let whole = percent(&runner);
    for (name, way) in [("right", (1.0, 0.0)), ("corner", (-1.0, -1.0))] {
        for _ in 0..12 {
            let from: (f64, f64) = (640.0, 760.0);
            let at = |by: f64| (by.mul_add(way.0, from.0), by.mul_add(way.1, from.1));
            runner.press_cursor(from);
            for step in 1..=4 {
                let by = f64::from(step) * 90.0;
                runner.move_cursor(at(by));
            }
            runner.release_cursor(at(360.0));
        }
        settle(&mut runner);
        runner.render_to_file(out(&format!("map-pushed-{name}")));
    }
    runner.press_key(Key::Character("0".into()));
    settle(&mut runner);
    assert_eq!(percent(&runner), whole);
}

/// The library changes, by hand or from another device, while a card is
/// on its way; and what was selected is no longer there.
#[test]
fn the_library_changes_under_a_drag() {
    let mut runner = runner(DESKTOP);
    runner.press_cursor((700.0, 244.0));
    runner.move_cursor((740.0, 260.0));
    for next in [
        crowded::<12> as fn() -> LibraryData,
        alone,
        nothing,
        library,
    ] {
        runner.run_in(|| crate::state::LibraryView::get().replace(next()));
        settle(&mut runner);
        runner.move_cursor((760.0, 280.0));
        runner.scroll(ON_THE_STAGE, (0.0, 120.0));
    }
    runner.release_cursor((760.0, 280.0));
    settle(&mut runner);
    find(&mut runner, "Çengel");
    runner.run_in(|| crate::state::LibraryView::get().replace(alone()));
    settle(&mut runner);
    // Nothing is selected any more: the first Escape closes the map.
    runner.press_key(Key::Named(NamedKey::Escape));
    settle(&mut runner);
    runner.press_key(Key::Named(NamedKey::Escape));
    settle(&mut runner);
    assert!(!shows(&runner, "No connections"));
}

fn map_and_toasts() -> Element {
    rect()
        .expanded()
        .child(map())
        .child(notin_ui_kit::ToastHost::new(0.0))
        .into_element()
}

/// The toast that puts the cards back outlives the map.
#[test]
fn undoing_after_the_map_closed_still_puts_the_cards_back() {
    use crate::library::places::{MapId, of, put};
    let _alone = KEPT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    sandbox();
    let key = [0xAB; 16];
    put(MapId::Documents, [(key, Some((10.0, 20.0)))]).expect("a place");
    let app = shell_with(
        library,
        map_and_toasts,
        DESKTOP,
        notin_ui_kit::Gutters::default(),
    );
    let (mut runner, ()) = TestingRunner::new(app, DESKTOP.into(), |_| (), 1.0);
    settle(&mut runner);
    let menu = label_at(&runner, "Show").expect("its button");
    runner.click_cursor(menu);
    settle(&mut runner);
    let tidy = label_at(&runner, "Tidy").expect("the entry");
    runner.click_cursor(tidy);
    settle(&mut runner);
    runner.run_in(|| notin_ui_kit::ModalController::get().close());
    settle(&mut runner);
    assert!(!shows(&runner, "No connections"), "it closed");
    assert!(of(MapId::Documents).iter().all(|(k, _)| *k != key));
    let undo = label_at(&runner, "Undo").expect("the way back");
    runner.click_cursor(undo);
    settle(&mut runner);
    assert!(of(MapId::Documents).contains(&(key, (10.0, 20.0))));
}

#[test]
fn two_maps_and_a_window_that_shrinks() {
    let mut runner = runner(DESKTOP);
    runner.run_in(crate::screens::map::open);
    runner.run_in(crate::screens::map::open_collections);
    settle(&mut runner);
    runner.scroll(ON_THE_STAGE, (0.0, -240.0));
    settle(&mut runner);
    for size in [(300.0, 90.0), (1.0, 1.0), (820.0, 1180.0), (1440.0, 900.0)] {
        runner.run_in(|| {
            let mut root = Platform::get().current_window().root_size;
            root.set(Size2D::from(size));
        });
        settle(&mut runner);
        runner.scroll((10.0, 10.0), (0.0, 240.0));
    }
}
