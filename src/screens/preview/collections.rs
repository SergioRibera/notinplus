//! Collections: on Home, their page and the picker that adds to them.

use std::sync::OnceLock;
use std::time::Duration;

use freya::prelude::*;
use freya_testing::prelude::*;
use notin_plugin::bookmark::SourceRef;

use super::{demo_with, item, out, sandbox, shell_with};
use crate::collections::relations::{self, relate};
use crate::collections::{self, Collection, End, KIND, Phrase, Piece, PieceId, Saved};
use crate::library::{DocKind, ItemId, LibraryData, ROOT_FOLDER};
use crate::screens::collections::pick::{self, Place};
use crate::screens::home::Browse;
use crate::screens::home::tabs::HomeTab;

const DESKTOP: (f32, f32) = (1440.0, 900.0);
const TABLET: (f32, f32) = (820.0, 1180.0);
const PHONE: (f32, f32) = (390.0, 844.0);

const MATHS: ItemId = ItemId([0x41; 16]);
const THERMO: ItemId = ItemId([0x42; 16]);
const PHYSICS: ItemId = ItemId([0x43; 16]);
const CODE: ItemId = ItemId([0x44; 16]);

fn source(library: &LibraryData, name: &str) -> SourceRef {
    let found = library.live_items().find(|i| i.name == name).unwrap();
    SourceRef::Plugin {
        plugin_id: found.kind.plugin_id.clone(),
        item: found.id.0,
        anchor: Vec::new(),
        selection: None,
    }
}

fn fragment(library: &LibraryData, name: &str, page: u32, text: &str) -> SourceRef {
    use notin_plugin::Payload;
    let mut place = source(library, name);
    if let SourceRef::Plugin { anchor, .. } = &mut place {
        *anchor = crate::plugins::builtin::pdf::PdfAnchor {
            text: Some(text.to_owned()),
            ..crate::plugins::builtin::pdf::PdfAnchor::page(page)
        }
        .to_bytes();
    }
    place
}

fn piece(source: SourceRef, topic: Option<collections::TopicId>, text: &str, at: u64) -> Piece {
    Piece {
        id: PieceId::fresh(),
        source,
        topic,
        saved: Saved::new(text, "Çengel p. 71"),
        color: None,
        note: String::new(),
        added_at: at,
    }
}

fn thermo(library: &LibraryData) -> Collection {
    let now = crate::format::now();
    let mut held = Collection::default();
    let first = held.topic_named("Primera ley", 1);
    let entropy = held.topic_named("Entropía", 2);
    let pdf = "Comentario de Romanos";
    let law = "El cambio en la energía interna es igual al calor recibido menos el trabajo.";
    held.add(Piece {
        color: Some([0xE0, 0xB8, 0x40]),
        note: "Es una ecuación diferencial: ver Maths".to_owned(),
        ..piece(fragment(library, pdf, 70, law), Some(first), law, now)
    });
    held.add(piece(
        SourceRef::Canvas {
            bookmark: notin_plugin::BookmarkId::from_bytes([9; 16]),
        },
        Some(first),
        "dU no depende del camino, δQ y δW sí",
        now - 10,
    ));
    let isolated = "La entropía de un sistema aislado nunca disminuye.";
    held.add(Piece {
        color: Some([0xD0, 0x6B, 0x9B]),
        note: "Vale para **todo** sistema aislado\n\n> [!notein:live]\n>\n> Entonces Melquisedec, rey de Salem y sacerdote del Dios Altísimo, sacó pan y vino;\n>\n> — [Génesis 14:18 (Reina Valera 1960)](notein://plugin/io.notein.bible/00000000-0000-0000-0000-000000000000/0a7370615f7276313936300367656e0e120e120000)\n\nSalem significa *pacífico*".to_owned(),
        ..piece(
            fragment(library, pdf, 317, isolated),
            Some(entropy),
            isolated,
            now - 20,
        )
    });
    held.add(piece(
        source(library, "Plan de lectura"),
        Some(entropy),
        "",
        now - 30,
    ));
    held.add(piece(
        SourceRef::Plugin {
            plugin_id: notin_notes::kind::KIND.to_owned(),
            item: [0xEE; 16],
            anchor: Vec::new(),
            selection: None,
        },
        None,
        "El calor fluye del cuerpo caliente al frío.",
        now - 40,
    ));
    held
}

/// The demo library with four collections in it.
fn library() -> LibraryData {
    static HELD: OnceLock<LibraryData> = OnceLock::new();
    HELD.get_or_init(|| {
        let made = [
            (MATHS, "Maths", 0),
            (THERMO, "Termodinámica", 1),
            (PHYSICS, "Física", 2),
            (CODE, "Programación", 3),
        ];
        let data = demo_with(
            made.into_iter()
                .map(|(id, name, days)| crate::library::Item {
                    id,
                    ..item(name, KIND, ROOT_FOLDER, days)
                })
                .chain([crate::library::Item {
                    id: NOTE,
                    ..item("Apuntes", notin_notes::kind::KIND, ROOT_FOLDER, 4)
                }])
                .collect(),
        );
        let held = thermo(&data);
        collections::edit(THERMO, |c| *c = held);
        let plan = source(&data, "Plan de lectura");
        collections::edit(MATHS, |c| {
            for (i, name) in [
                "Integrales",
                "Derivadas",
                "Ecuaciones diferenciales",
                "Series",
            ]
            .into_iter()
            .enumerate()
            {
                c.topic_named(name, i as u64);
            }
            c.add(piece(plan.clone(), None, "", 7));
        });
        collections::edit(PHYSICS, |c| {
            c.topic_named("Mecánica", 1);
            c.topic_named("Ondas", 2);
        });
        // Shared with Maths and Thermodynamics, so it is proposed.
        collections::edit(CODE, |c| {
            c.topic_named("Simulación", 1);
            c.add(piece(plan, None, "", 7));
        });
        let end = |id: ItemId, topic: usize| End {
            topic: Some(collections::get(id).topics[topic].id),
            ..End::whole(id)
        };
        relate(end(MATHS, 1), end(THERMO, 0), Phrase::UsedIn, true);
        relate(
            End::whole(PHYSICS),
            End::whole(THERMO),
            Phrase::Plain,
            false,
        );
        relate(end(MATHS, 0), end(PHYSICS, 1), Phrase::BasisOf, true);
        data
    })
    .clone()
}

fn face(id: ItemId) -> Element {
    crate::plugins::faces::render(id, &DocKind::plugin(KIND), None)
}

fn page() -> Element {
    face(THERMO)
}

fn empty_page() -> Element {
    face(CODE)
}

fn home() -> Element {
    use_hook(|| Browse::get().preview(HomeTab::Collections));
    crate::screens::home::Home.into_element()
}

fn picker() -> Element {
    use_hook(|| {
        let text = "El calor es energía en tránsito";
        let place = Place::new(fragment(&library(), "Comentario de Romanos", 60, text));
        pick::open(
            place,
            Some(Area::new((420.0, 260.0).into(), (1.0, 1.0).into())),
        );
    });
    page()
}

fn snap(name: &str, size: (f32, f32), body: fn() -> Element) -> TestingRunner {
    sandbox();
    let app = shell_with(library, body, size, notin_ui_kit::Gutters::default());
    let (mut runner, ()) = TestingRunner::new(app, size.into(), |_| (), 1.0);
    for _ in 0..3 {
        runner.poll_n(Duration::from_millis(40), 8);
        runner.sync_and_update();
    }
    runner.render_to_file(out(name));
    runner
}

#[test]
fn collections_on_home() {
    snap("collections-home-desktop", DESKTOP, home);
    snap("collections-home-tablet", TABLET, home);
    snap("collections-home-phone", PHONE, home);
}

#[test]
fn collection_page() {
    snap("collections-page-desktop", (900.0, 860.0), page);
    snap("collections-page-phone", PHONE, page);
    snap("collections-page-empty", (700.0, 600.0), empty_page);
}

fn map() -> Element {
    use_hook(crate::screens::map::open_collections);
    rect().into_element()
}

fn targets() -> Element {
    use_hook(|| crate::screens::collections::relate::open(End::whole(THERMO)));
    page()
}

fn line_sheet() -> Element {
    use_hook(|| {
        let line = relations::of(MATHS, &collections::all(&library()))
            .remove(0)
            .line;
        crate::screens::collections::relate::edit_line(&line);
    });
    page()
}

fn settle(runner: &mut TestingRunner) {
    runner.poll_n(Duration::from_millis(40), 8);
    runner.sync_and_update();
    runner.poll_n(Duration::from_millis(40), 4);
    runner.sync_and_update();
}

/// Middle of the label that says `text`.
fn label_at(runner: &TestingRunner, text: &str) -> Option<(f64, f64)> {
    runner.find(|node, element| {
        Label::try_downcast(element)
            .filter(|l| l.text.contains(text))
            .map(|_| node.layout().area.center().to_f64().to_tuple())
    })
}

#[test]
fn collections_map() {
    snap("collections-map-tablet", TABLET, map);
    snap("collections-map-phone", PHONE, map);
    let mut desktop = snap("collections-map-desktop", DESKTOP, map);
    // The other map is one tap away, and back.
    let documents = label_at(&desktop, "Documents").expect("the switch");
    desktop.click_cursor(documents);
    settle(&mut desktop);
    desktop.render_to_file(out("collections-map-documents"));
    assert!(label_at(&desktop, "Show").is_some());
}

const BREAD: ItemId = ItemId([0x61; 16]);
const OVEN: ItemId = ItemId([0x62; 16]);

/// Two collections that keep the same document.
fn kitchen() -> LibraryData {
    static HELD: OnceLock<LibraryData> = OnceLock::new();
    HELD.get_or_init(|| {
        let made = [(BREAD, "Pan"), (OVEN, "Horno")].map(|(id, name)| crate::library::Item {
            id,
            ..item(name, KIND, ROOT_FOLDER, 1)
        });
        let data = demo_with(made.into());
        let plan = source(&data, "Plan de lectura");
        for id in [BREAD, OVEN] {
            collections::edit(id, |c| {
                c.add(piece(plan.clone(), None, "", 7));
            });
        }
        data
    })
    .clone()
}

/// Tapping what the app proposes says why, and relating the two asks
/// what the relation says.
#[test]
fn a_proposal_is_answered_on_the_map() {
    sandbox();
    let app = shell_with(kitchen, map, DESKTOP, notin_ui_kit::Gutters::default());
    let (mut runner, ()) = TestingRunner::new(app, DESKTOP.into(), |_| (), 1.0);
    settle(&mut runner);
    runner.render_to_file(out("collections-map-two"));
    runner.click_cursor((843.0, 486.0));
    settle(&mut runner);
    runner.render_to_file(out("collections-map-proposal"));
    assert!(label_at(&runner, "They share 1 piece").is_some());
    let relate = runner
        .find(|node, element| {
            Label::try_downcast(element)
                .filter(|l| l.text == "Relate")
                .map(|_| node.layout().area.center().to_f64().to_tuple())
        })
        .expect("the button");
    runner.click_cursor(relate);
    settle(&mut runner);
    let used = label_at(&runner, "Is used in").expect("the phrases");
    runner.click_cursor(used);
    settle(&mut runner);
    runner.render_to_file(out("collections-map-related"));
    let line = relations::of(BREAD, &collections::all(&kitchen()))
        .remove(0)
        .line;
    assert_eq!(line.relation.phrase, Phrase::UsedIn);
    assert!(line.relation.arrow);
}

/// What the app proposes can be left out, and a search leaves only what
/// has it, until Escape.
#[test]
fn the_map_shows_less_when_asked() {
    sandbox();
    let runner_of = |size: (f32, f32)| {
        let app = shell_with(crowd, map, size, notin_ui_kit::Gutters::default());
        let (mut runner, ()) = TestingRunner::new(app, size.into(), |_| (), 1.0);
        settle(&mut runner);
        runner
    };
    let words = |runner: &TestingRunner| runner.run_in(crate::screens::map::probe::labels);
    let mut runner = runner_of(DESKTOP);
    runner.render_to_file(out("collections-map-crowd"));
    assert!(!words(&runner).is_empty());
    let button = runner
        .find(|node, element| {
            (element.accessibility().builder.label() == Some("Hide the app's suggestions"))
                .then(|| node.layout().area.center().to_f64().to_tuple())
        })
        .expect("the switch");
    runner.click_cursor(button);
    settle(&mut runner);
    runner.render_to_file(out("collections-map-quiet"));
    assert!(words(&runner).is_empty());

    runner.click_cursor((930.0, 36.0));
    settle(&mut runner);
    runner.write_text("grupo 3");
    settle(&mut runner);
    settle(&mut runner);
    runner.render_to_file(out("collections-map-search"));
    let cards = |runner: &TestingRunner| {
        let at = |n: u8| crate::screens::map::probe::at([0x90 + n; 16], None);
        runner.run_in(|| (0..11).filter(|n| at(*n).is_some()).collect::<Vec<_>>())
    };
    assert_eq!(cards(&runner), [3]);
    runner.press_key(Key::Named(NamedKey::Escape));
    settle(&mut runner);
    assert_eq!(cards(&runner).len(), 11);
    runner_of(TABLET).render_to_file(out("collections-map-crowd-tablet"));
    let mut phone = runner_of(PHONE);
    phone.render_to_file(out("collections-map-crowd-phone"));
}

/// Collections that keep the same document, all proposed to each other.
fn crowd() -> LibraryData {
    static HELD: OnceLock<LibraryData> = OnceLock::new();
    HELD.get_or_init(|| {
        let ids: Vec<ItemId> = (0..11).map(|n| ItemId([0x90 + n; 16])).collect();
        let made = ids.iter().enumerate().map(|(n, id)| crate::library::Item {
            id: *id,
            ..item(&format!("Grupo {n}"), KIND, ROOT_FOLDER, 1)
        });
        let data = demo_with(made.collect());
        let plan = source(&data, "Plan de lectura");
        for id in ids {
            collections::edit(id, |c| {
                for topic in ["Uno", "Dos", "Tres", "Cuatro"] {
                    c.topic_named(topic, 1);
                }
                c.add(piece(plan.clone(), None, "", 7));
            });
        }
        data
    })
    .clone()
}

#[test]
fn collection_relations() {
    let mut phone = snap("collections-page-phone", PHONE, page);
    let tab = label_at(&phone, "Relations").expect("the tab");
    phone.click_cursor(tab);
    settle(&mut phone);
    phone.render_to_file(out("collections-relations-phone"));
    assert!(label_at(&phone, "Derivadas is used in Primera ley").is_some());
    snap("collections-relate-desktop", DESKTOP, targets);
    snap("collections-relate-phone", PHONE, targets);
    snap("collections-line-desktop", DESKTOP, line_sheet);
    snap("collections-line-phone", PHONE, line_sheet);
}

#[test]
fn collection_picker() {
    snap("collections-picker-desktop", DESKTOP, picker);
    snap("collections-picker-phone", PHONE, picker);
}

#[test]
fn a_place_is_kept_moved_to_a_topic_and_let_go() {
    sandbox();
    let id = ItemId::new_v4();
    let place = Place {
        source: SourceRef::External {
            url: "https://example.org".to_owned(),
        },
        text: None,
        color: None,
    };
    collections::edit(id, |c| {
        c.topic_named("Uno", 1);
    });
    let topic = collections::get(id).topics[0].id;
    assert!(place.toggle(id, None, "porque sí"));
    assert!(place.toggle(id, Some(topic), ""));
    let held = collections::get(id);
    assert_eq!(held.pieces.len(), 1, "moved, not kept twice");
    assert_eq!(held.pieces[0].topic, Some(topic));
    assert_eq!(held.pieces[0].note, "porque sí");
    assert!(place.toggle(id, Some(topic), ""));
    assert_eq!(collections::get(id).pieces, []);
}

const NOTE: ItemId = ItemId([0x51; 16]);

fn note() -> Element {
    crate::plugins::faces::render(NOTE, &DocKind::plugin(notin_notes::kind::KIND), None)
}

const CITING: ItemId = ItemId([0x52; 16]);

fn citing() -> Element {
    crate::plugins::faces::render(CITING, &DocKind::plugin(notin_notes::kind::KIND), None)
}

/// A reference to a whole document, of any kind, reads as its name.
#[test]
fn a_whole_document_is_a_live_reference() {
    sandbox();
    let data = library();
    for found in data.live_items() {
        crate::plugins::content::index(found);
        let place = Place::document(&data, found.id).unwrap();
        let chip = crate::references::display(&place.source, Some(&data));
        assert!(!chip.broken, "{} ({})", found.name, found.kind.plugin_id);
    }
}

/// A topic cited in a note shows its pieces as they are now.
#[test]
fn a_cited_topic_is_live() {
    use notin_plugin::services::TextBody;
    sandbox();
    library();
    let topic = collections::get(THERMO).topics[1].id;
    let target = collections::reference(THERMO, collections::CollectionAnchor::Topic(topic));
    let body = crate::plugins::body::SharedBody::open(CITING);
    let quote = notin_plugin::kind::Quote::new("Lo que decía antes", "Termodinámica, Entropía");
    let quote = crate::references::live_quote_markdown(&quote, &target);
    body.set(&format!("Repaso de hoy.\n\n{quote}\n"));
    snap("collections-cited-topic", (900.0, 600.0), citing);
}

/// Selecting text in a note offers to keep it; kept, the piece follows the
/// phrase as it changes and stays as a copy once the highlight is gone.
#[test]
fn text_of_a_note_is_kept_as_a_live_piece() {
    use notin_plugin::services::TextBody;
    sandbox();
    let body = crate::plugins::body::SharedBody::open(NOTE);
    body.set("La energía total se conserva.\n\nOtro párrafo.\n");
    let library_now = library();
    crate::plugins::content::index(library_now.item(NOTE).unwrap());
    let size = (900.0, 600.0);
    let app = shell_with(library, note, size, notin_ui_kit::Gutters::default());
    let (mut runner, ()) = TestingRunner::new(app, size.into(), |_| (), 1.0);
    runner.poll_n(Duration::from_millis(40), 12);
    runner.sync_and_update();
    let line = (127.0, 40.0);
    runner.press_cursor(line);
    runner.sync_and_update();
    runner.move_cursor((212.0, 40.0));
    runner.sync_and_update();
    runner.release_cursor((212.0, 40.0));
    runner.poll_n(Duration::from_millis(40), 20);
    runner.sync_and_update();
    runner.render_to_file(out("collections-note-bar"));
    // The page is narrow: the rest of what a selection does is behind the
    // last button of its row.
    let more = runner
        .find(|node, element| {
            (element.accessibility().builder.label()? == "More actions")
                .then(|| node.layout().area.center())
        })
        .expect("the row of a selection");
    runner.click_cursor((f64::from(more.x), f64::from(more.y)));
    runner.sync_and_update();
    let menu = runner
        .run_in(crate::selection::showing)
        .expect("the bar over the selection");
    let place = Place::new(menu.reference.expect("a place to keep"));
    runner.run_in(|| place.toggle(CODE, None, ""));
    runner.poll_n(Duration::from_millis(40), 6);
    runner.sync_and_update();
    let written = body.text();
    assert!(written.contains("<mark id="), "{written}");
    let piece = collections::get(CODE).pieces[0].clone();
    assert_ne!(piece.saved.text, "");
    let shown = |text: &str| {
        body.set(text);
        crate::collections::live::show(&piece, Some(&library_now))
    };
    let edited = shown(&written.replace("</mark>", " siempre</mark>"));
    assert_eq!(edited.standing, crate::collections::live::Standing::Current);
    assert!(edited.text.ends_with("siempre"), "{}", edited.text);
    let gone = shown("La energía total se conserva.\n");
    assert_eq!(gone.standing, crate::collections::live::Standing::Copy);
    assert_eq!(gone.text, piece.saved.text);
}
