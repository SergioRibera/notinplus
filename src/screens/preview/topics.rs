//! Topics on the map of collections: the summary, what choosing one
//! opens, and drawing lines from one to another.

use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use freya::prelude::*;
use freya_testing::prelude::*;
use notin_i18n::tr;

use super::{demo_with, item, out, sandbox, shell_with};
use crate::collections::relations::{self, relate};
use crate::collections::{self, End, KIND, Phrase};
use crate::library::places::{self, MapId};
use crate::library::{ItemId, LibraryData, ROOT_FOLDER};
use crate::screens::map::probe;

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const TABLET: (f32, f32) = (1180.0, 844.0);
const PHONE: (f32, f32) = (390.0, 844.0);

const MATHS: ItemId = ItemId([0x71; 16]);
const THERMO: ItemId = ItemId([0x72; 16]);
const ENGINE: ItemId = ItemId([0x73; 16]);
const HISTORY: ItemId = ItemId([0x74; 16]);
const FLUIDS: ItemId = ItemId([0x75; 16]);
const SERMONS: ItemId = ItemId([0x76; 16]);

/// A collection, its topics, and where its card is.
type Made = (ItemId, &'static str, &'static [&'static str], (f32, f32));

const MADE: [Made; 6] = [
    (
        MATHS,
        "Cálculo",
        &[
            "Integrales",
            "Derivadas parciales",
            "Ecuaciones diferenciales",
        ],
        (0.0, 10.0),
    ),
    // Those with relations are not the first ones.
    (
        THERMO,
        "Termodinámica",
        &[
            "Propiedades",
            "Ciclos",
            "Entropía",
            "Gases ideales",
            "Segunda ley",
            "Exergía",
            "Primera ley",
            "Tablas",
        ],
        (390.0, 30.0),
    ),
    (
        ENGINE,
        "Motor Stirling",
        &["Diseño", "Pruebas"],
        (780.0, 0.0),
    ),
    (
        HISTORY,
        "Historia de la ciencia",
        &["Carnot y Clausius", "Revolución industrial"],
        (0.0, 240.0),
    ),
    (
        FLUIDS,
        "Mecánica de fluidos",
        &["Bernoulli", "Viscosidad", "Flujo en tuberías"],
        (780.0, 280.0),
    ),
    (
        SERMONS,
        "Sermones 2026",
        &["Romanos", "Gracia", "Esperanza"],
        (390.0, 332.0),
    ),
];

/// These tests share their collections, so they take turns.
fn alone() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn topic(of: ItemId, name: &str) -> End {
    let held = collections::get(of);
    let topic = held.topics.iter().find(|t| t.name == name);
    End {
        topic: Some(topic.expect("the topic").id),
        ..End::whole(of)
    }
}

fn library() -> LibraryData {
    static HELD: OnceLock<LibraryData> = OnceLock::new();
    HELD.get_or_init(|| {
        demo_with(
            MADE.iter()
                .map(|(id, name, ..)| crate::library::Item {
                    id: *id,
                    ..item(name, KIND, ROOT_FOLDER, 1)
                })
                .collect(),
        )
    })
    .clone()
}

/// The six collections as they start, whatever another test did to them.
fn start() {
    for (id, _, topics, corner) in MADE {
        collections::edit(id, |held| {
            *held = collections::Collection::default();
            for (i, name) in topics.iter().enumerate() {
                held.topic_named(name, i as u64);
            }
        });
        places::put(MapId::Collections, [(id.0, Some(corner))]).expect("a place");
    }
    let whole = End::whole;
    relate(whole(THERMO), whole(ENGINE), Phrase::UsedIn, true);
    let says = |words: &str| Phrase::Custom(words.to_owned());
    for (from, to, phrase) in [
        (
            topic(THERMO, "Ciclos"),
            topic(ENGINE, "Diseño"),
            Phrase::BasisOf,
        ),
        (
            topic(THERMO, "Entropía"),
            topic(ENGINE, "Pruebas"),
            says("explica"),
        ),
        (
            topic(THERMO, "Exergía"),
            topic(ENGINE, "Pruebas"),
            Phrase::Plain,
        ),
        (
            topic(MATHS, "Integrales"),
            topic(THERMO, "Ciclos"),
            Phrase::UsedIn,
        ),
        (
            topic(MATHS, "Derivadas parciales"),
            topic(THERMO, "Entropía"),
            Phrase::UsedIn,
        ),
        (
            topic(HISTORY, "Carnot y Clausius"),
            topic(THERMO, "Segunda ley"),
            says("explica"),
        ),
        (
            topic(THERMO, "Primera ley"),
            topic(FLUIDS, "Bernoulli"),
            Phrase::BasisOf,
        ),
    ] {
        let arrow = phrase != Phrase::Plain;
        relate(from, to, phrase, arrow).expect("a line");
    }
}

fn map() -> Element {
    use_hook(crate::screens::map::open_collections);
    rect()
        .expanded()
        .child(notin_ui_kit::ToastHost::new(0.0))
        .into_element()
}

fn runner_of(library: fn() -> LibraryData, size: (f32, f32)) -> TestingRunner {
    let app = shell_with(library, map, size, notin_ui_kit::Gutters::default());
    let (mut runner, ()) = TestingRunner::new(app, size.into(), |_| (), 1.0);
    settle(&mut runner);
    runner
}

fn runner(size: (f32, f32)) -> TestingRunner {
    sandbox();
    library();
    start();
    runner_of(library, size)
}

fn settle(runner: &mut TestingRunner) {
    for _ in 0..2 {
        runner.poll_n(Duration::from_millis(30), 6);
        runner.sync_and_update();
    }
}

fn shows(runner: &TestingRunner, text: &str) -> bool {
    label_at(runner, text).is_some()
}

fn label_at(runner: &TestingRunner, text: &str) -> Option<(f64, f64)> {
    runner.find(|node, element| {
        Label::try_downcast(element)
            .filter(|l| l.text == text)
            .map(|_| node.layout().area.center().to_f64().to_tuple())
    })
}

fn press(runner: &mut TestingRunner, text: &str) {
    let at = label_at(runner, text).unwrap_or_else(|| panic!("{text} on screen"));
    runner.click_cursor(at);
    settle(runner);
}

fn row(end: End) -> ([u8; 16], Option<[u8; 16]>) {
    (end.collection, end.topic.map(|t| t.0))
}

fn at(runner: &TestingRunner, end: End) -> (f64, f64) {
    let (card, row) = row(end);
    runner
        .run_in(|| probe::at(card, row))
        .expect("the row on its card")
}

fn handle(runner: &TestingRunner, end: End) -> Option<(f64, f64)> {
    let (card, row) = row(end);
    runner.run_in(|| probe::handle(card, row))
}

fn choose(runner: &mut TestingRunner, end: End) {
    let point = at(runner, end);
    runner.click_cursor(point);
    settle(runner);
}

fn words(runner: &TestingRunner) -> Vec<String> {
    let mut words: Vec<String> = runner
        .run_in(probe::labels)
        .into_iter()
        .map(|(words, _)| words)
        .collect();
    words.sort();
    words
}

fn many(count: usize) -> String {
    tr!("collections-over-many", "count" => count)
}

/// Whether there is a relation between two places now.
fn related(a: End, b: End) -> bool {
    let all = collections::all(&library());
    relations::between(&relations::lines(&all), a, b).is_some()
}

/// From one point to another in steps, still down at the end.
fn drag(runner: &mut TestingRunner, from: (f64, f64), to: (f64, f64)) {
    runner.press_cursor(from);
    for step in 1..=6 {
        let t = f64::from(step) / 6.0;
        runner.move_cursor((
            (to.0 - from.0).mul_add(t, from.0),
            (to.1 - from.1).mul_add(t, from.1),
        ));
    }
    settle(runner);
}

#[test]
fn a_map_at_rest_is_a_summary() {
    let _alone = alone();
    let mut runner = runner(DESKTOP);
    runner.render_to_file(out("topics-desktop-rest"));
    let mut wanted = vec![
        many(4),
        many(2),
        "explica".to_owned(),
        tr!("collections-over-basis"),
    ];
    wanted.sort();
    assert_eq!(words(&runner), wanted);
    // Topics with relations come first; the other three are counted.
    for (name, shown) in [
        ("Primera ley", true),
        ("Propiedades", false),
        ("Tablas", false),
    ] {
        let (card, row) = row(topic(THERMO, name));
        let on_card = runner.run_in(|| probe::at(card, row)).is_some();
        assert_eq!(on_card, shown, "{name}");
    }
}

#[test]
fn choosing_opens_the_relations_and_moves_nothing() {
    let _alone = alone();
    let mut runner = runner(DESKTOP);
    let shape = runner.run_in(probe::shape);
    let kept = places::of(MapId::Collections);
    choose(&mut runner, End::whole(THERMO));
    runner.render_to_file(out("topics-desktop-collection"));
    assert!(shows(
        &runner,
        "The whole collection is used in Motor Stirling"
    ));
    assert!(shows(&runner, "Entropía explica Pruebas"));
    assert!(!words(&runner).contains(&many(4)));
    assert_eq!(runner.run_in(probe::shape), shape);
    assert_eq!(places::of(MapId::Collections), kept);

    // Where the unfolded card covers its neighbour, it is the one pressed.
    choose(&mut runner, topic(THERMO, "Tablas"));
    assert!(shows(&runner, "Tablas"));
    assert!(shows(&runner, &tr!("collections-unrelated-title")));

    choose(&mut runner, topic(THERMO, "Entropía"));
    runner.render_to_file(out("topics-desktop-topic"));
    let wanted = [tr!("collections-over-used"), "explica".to_owned()];
    let mut found = words(&runner);
    found.sort_by_key(|w| w == "explica");
    assert_eq!(found, wanted);
    assert!(shows(&runner, "Motor Stirling, Pruebas"));
    press(&mut runner, &tr!("collections-map-whole"));
    assert!(shows(&runner, "Entropía explica Pruebas"));

    // Escape: from the topic to its collection, to the map, and out.
    choose(&mut runner, topic(THERMO, "Entropía"));
    for left in [true, true, false] {
        runner.press_key(Key::Named(NamedKey::Escape));
        settle(&mut runner);
        assert_eq!(shows(&runner, &tr!("map-title")), left);
    }
    assert_eq!(places::of(MapId::Collections), kept);
}

#[test]
fn the_line_of_several_relations_opens_them() {
    let _alone = alone();
    let mut runner = runner(DESKTOP);
    let (_, point) = runner
        .run_in(probe::labels)
        .into_iter()
        .find(|(words, _)| *words == many(4))
        .expect("the four");
    runner.click_cursor(point);
    settle(&mut runner);
    assert!(shows(&runner, "Entropía explica Pruebas"));
}

#[test]
fn a_topic_is_dragged_to_a_topic_and_to_a_collection() {
    let _alone = alone();
    let mut runner = runner(DESKTOP);
    let (gas, tests) = (topic(THERMO, "Primera ley"), topic(ENGINE, "Pruebas"));
    // At rest it has no handle to press, until the mouse is over it.
    let over = at(&runner, gas);
    assert_eq!(runner.run_in(probe::hovered), None);
    runner.move_cursor(over);
    settle(&mut runner);
    assert_eq!(runner.run_in(probe::hovered), gas.topic.map(|t| t.0));
    runner.render_to_file(out("topics-desktop-hover"));
    let from = handle(&runner, gas).expect("its handle");
    runner.move_cursor(from);
    let to = at(&runner, tests);
    drag(&mut runner, from, to);
    runner.render_to_file(out("topics-desktop-drag-topic"));
    assert!(!related(gas, tests));
    runner.release_cursor(to);
    settle(&mut runner);
    assert!(related(gas, tests));
    assert!(shows(&runner, "Primera ley and Pruebas are related"));
    // Escape closes the sheet, and only the sheet.
    runner.press_key(Key::Named(NamedKey::Escape));
    settle(&mut runner);
    assert!(shows(&runner, &tr!("map-title")));

    choose(&mut runner, gas);
    let from = handle(&runner, gas).expect("its handle");
    let whole = End::whole(SERMONS);
    // Its last row is not under the unfolded card; just below it there is
    // only the card.
    let last = at(&runner, topic(SERMONS, "Esperanza"));
    let to = (last.0, last.1 + 18.0);
    drag(&mut runner, from, to);
    runner.release_cursor(to);
    settle(&mut runner);
    assert!(related(gas, whole));
}

#[test]
fn dropping_on_what_is_related_opens_it_and_inside_says_why_not() {
    let _alone = alone();
    let mut runner = runner(DESKTOP);
    let count = || relations::lines(&collections::all(&library())).len();
    let before = count();
    let (entropy, tests) = (topic(THERMO, "Entropía"), topic(ENGINE, "Pruebas"));
    choose(&mut runner, entropy);
    let from = handle(&runner, entropy).expect("its handle");
    let to = at(&runner, tests);
    drag(&mut runner, from, to);
    runner.release_cursor(to);
    settle(&mut runner);
    assert_eq!(count(), before);
    assert!(shows(&runner, &tr!("collections-line-title")), "its sheet");
    runner.press_key(Key::Named(NamedKey::Escape));
    settle(&mut runner);

    let to = at(&runner, topic(THERMO, "Tablas"));
    drag(&mut runner, from, to);
    runner.render_to_file(out("topics-desktop-drag-inside"));
    runner.release_cursor(to);
    settle(&mut runner);
    assert_eq!(count(), before);
    assert!(shows(&runner, &tr!("collections-map-same-topics")));
}

#[test]
fn a_topic_too_small_to_read_is_its_collection() {
    let _alone = alone();
    let mut runner = runner(DESKTOP);
    let entropy = topic(THERMO, "Entropía");
    choose(&mut runner, entropy);
    for (scale, name) in [(0.6, "small"), (0.3, "far")] {
        runner.run_in(|| probe::look_from(scale));
        settle(&mut runner);
        runner.render_to_file(out(&format!("topics-desktop-{name}")));
        assert_eq!(handle(&runner, entropy), None, "{scale}");
    }
    runner.run_in(|| probe::look_from(0.6));
    settle(&mut runner);
    let over = at(&runner, topic(THERMO, "Ciclos"));
    runner.move_cursor(over);
    assert_eq!(runner.run_in(probe::hovered), None);
    runner.click_cursor(over);
    settle(&mut runner);
    assert!(shows(&runner, "Entropía explica Pruebas"), "the collection");
}

#[test]
fn the_keyboard_reaches_topics_and_relates_them() {
    let _alone = alone();
    let mut runner = runner(DESKTOP);
    let alt = |runner: &mut TestingRunner, key| {
        runner.send_event(PlatformEvent::Keyboard {
            name: KeyboardEventName::KeyDown,
            key: Key::Named(key),
            code: Code::Unidentified,
            modifiers: Modifiers::ALT,
        });
        settle(runner);
    };
    // Until the one with eight topics is chosen.
    let title = "The whole collection is used in Motor Stirling";
    for _ in 0..12 {
        if shows(&runner, title) {
            break;
        }
        alt(&mut runner, NamedKey::ArrowRight);
    }
    assert!(shows(&runner, title));
    alt(&mut runner, NamedKey::ArrowDown);
    assert!(shows(&runner, "Cálculo, Integrales"), "Ciclos comes first");
    alt(&mut runner, NamedKey::ArrowDown);
    assert!(shows(&runner, "Motor Stirling, Pruebas"));
    alt(&mut runner, NamedKey::ArrowUp);
    alt(&mut runner, NamedKey::ArrowUp);
    assert!(shows(&runner, "Tablas"), "around the end");
    runner.press_key(Key::Character("r".into()));
    settle(&mut runner);
    assert!(shows(
        &runner,
        &tr!("collections-relate-title", "name" => "Tablas")
    ));
    runner.render_to_file(out("topics-desktop-relate"));
}

#[test]
fn on_a_phone_and_a_tablet() {
    let _alone = alone();
    for (name, size) in [("phone", PHONE), ("tablet", TABLET)] {
        let mut runner = runner(size);
        runner.render_to_file(out(&format!("topics-{name}-rest")));
        runner.run_in(|| probe::look_from(0.8));
        settle(&mut runner);
        let touch = |runner: &mut TestingRunner, end| {
            let point = at(runner, end);
            runner.press_touch(point);
            runner.release_touch(point);
            settle(runner);
        };
        // A row in sight at this size.
        let first = topic(MATHS, "Derivadas parciales");
        touch(&mut runner, End::whole(MATHS));
        runner.render_to_file(out(&format!("topics-{name}-collection")));
        assert!(shows(&runner, "Integrales is used in Ciclos"));
        touch(&mut runner, first);
        runner.render_to_file(out(&format!("topics-{name}-topic")));
        assert!(shows(&runner, "Termodinámica, Entropía"));

        // With the finger, from its large handle.
        let from = handle(&runner, first).expect("its handle");
        let edge = (from.0 + 18.0, from.1 + 12.0);
        runner.press_touch(edge);
        runner.move_touch((edge.0 + 40.0, edge.1 + 10.0));
        runner.move_touch((edge.0 + 60.0, edge.1 + 10.0));
        settle(&mut runner);
        runner.render_to_file(out(&format!("topics-{name}-drag")));
        runner.release_touch((edge.0 + 60.0, edge.1 + 10.0));
        settle(&mut runner);
        assert!(shows(&runner, "Termodinámica, Entropía"), "still chosen");

        // From the list.
        press(&mut runner, &tr!("collections-relate-with"));
        runner.render_to_file(out(&format!("topics-{name}-list")));
        assert!(shows(
            &runner,
            &tr!("collections-relate-title", "name" => "Derivadas parciales")
        ));
    }
}

/// Everything at once: a line on its way while the map zooms, what it
/// starts at goes, and the map closes.
#[test]
fn what_changes_under_a_line_does_not_break_it() {
    let _alone = alone();
    let mut runner = runner(DESKTOP);
    let entropy = topic(THERMO, "Entropía");
    choose(&mut runner, entropy);
    let from = handle(&runner, entropy).expect("its handle");
    let to = at(&runner, topic(FLUIDS, "Viscosidad"));
    drag(&mut runner, from, to);
    for delta in [240.0, -600.0, 120.0, -4000.0, 4000.0] {
        runner.scroll(to, (0.0, delta));
        runner.move_cursor((to.0 - 5.0, to.1));
    }
    settle(&mut runner);
    // Another device takes the topic away, then the collection changes.
    let gone = entropy.topic.expect("a topic");
    runner.run_in(|| collections::edit(THERMO, |held| held.remove_topic(gone)));
    settle(&mut runner);
    runner.move_cursor(to);
    runner.run_in(|| {
        collections::edit(FLUIDS, |held| {
            held.topic_named("Turbulencia", 9);
        })
    });
    settle(&mut runner);
    runner.release_cursor(to);
    settle(&mut runner);
    runner.press_key(Key::Named(NamedKey::Escape));
    settle(&mut runner);

    // A card dragged while it is unfolded, and gone before it lands.
    runner.press_key(Key::Character("0".into()));
    settle(&mut runner);
    let card = at(&runner, End::whole(THERMO));
    drag(&mut runner, card, (card.0 + 60.0, card.1 + 40.0));
    runner.run_in(|| crate::state::LibraryView::get().replace(demo_with(Vec::new())));
    settle(&mut runner);
    runner.move_cursor((card.0, card.1 + 10.0));
    runner.release_cursor((card.0, card.1 + 10.0));
    settle(&mut runner);
    runner.run_in(|| crate::state::LibraryView::get().replace(library()));
    settle(&mut runner);

    // Closed in the middle of a line.
    choose(&mut runner, End::whole(THERMO));
    let from = handle(&runner, End::whole(THERMO)).expect("its handle");
    drag(&mut runner, from, to);
    runner.run_in(|| notin_ui_kit::ModalController::get().close());
    runner.move_cursor(from);
    runner.release_cursor(from);
    settle(&mut runner);
    assert!(!shows(&runner, &tr!("map-title")));
}

/// Where the control called `name` is.
fn control(runner: &TestingRunner, name: &str) -> Option<(f64, f64)> {
    let area = runner.find(|node, element| {
        let a11y = element.accessibility();
        (a11y.builder.label()? == name).then(|| node.layout().area)
    })?;
    Some((f64::from(area.center().x), f64::from(area.center().y)))
}

/// Drawing around cards picks them, a tap adds one, and the sheet comes
/// back with them; Escape only leaves the drawing.
#[test]
fn part_of_the_map_is_drawn_around_to_export_it() {
    let _alone = alone();
    for (name, size) in [("desktop", DESKTOP), ("phone", PHONE)] {
        let mut runner = runner(size);
        let ask = |runner: &mut TestingRunner| {
            let button = control(runner, &tr!("map-export")).expect("the button");
            runner.click_cursor(button);
            settle(runner);
        };
        ask(&mut runner);
        assert!(shows(&runner, &tr!("map-export-whole")));
        runner.render_to_file(out(&format!("export-{name}-sheet")));
        press(&mut runner, &tr!("map-export-area"));
        assert!(shows(&runner, &tr!("map-export-area-how")));

        // Around the first collection.
        let (x, y) = at(&runner, End::whole(MATHS));
        let reach: f64 = if size == PHONE { 45.0 } else { 150.0 };
        let around = [(-1.0, -0.4), (1.0, -0.4), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(dx, dy)| (reach.mul_add(dx, x), reach.mul_add(dy, y)));
        runner.press_cursor(around[0]);
        for at in around {
            runner.move_cursor(at);
        }
        settle(&mut runner);
        runner.render_to_file(out(&format!("export-{name}-drawing")));
        runner.release_cursor(around[3]);
        settle(&mut runner);
        assert!(shows(&runner, &tr!("map-export-picked", "count" => 1)));
        let other = at(&runner, End::whole(HISTORY));
        runner.click_cursor(other);
        settle(&mut runner);
        assert!(shows(&runner, &tr!("map-export-picked", "count" => 2)));
        runner.render_to_file(out(&format!("export-{name}-picked")));
        press(&mut runner, &tr!("map-export-area-use"));
        assert!(shows(&runner, &tr!("map-export-area-change")));
        runner.render_to_file(out(&format!("export-{name}-back")));

        press(&mut runner, &tr!("map-export-area-change"));
        runner.press_key(Key::Named(NamedKey::Escape));
        settle(&mut runner);
        assert!(!shows(&runner, &tr!("map-export-picked", "count" => 2)));
        assert!(
            control(&runner, &tr!("map-export")).is_some(),
            "still there"
        );
    }
}
