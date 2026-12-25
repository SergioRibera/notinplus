//! Collections: on Home, their page and the picker that adds to them.

use std::sync::OnceLock;
use std::time::Duration;

use freya::prelude::*;
use freya_testing::prelude::*;
use notin_plugin::bookmark::SourceRef;

use super::{demo_with, item, out, sandbox, shell_with};
use crate::collections::{self, Collection, KIND, Piece, PieceId, Saved};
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
            c.add(piece(plan, None, "", 7));
        });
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
    let line = (127.0, 112.0);
    runner.press_cursor(line);
    runner.sync_and_update();
    runner.move_cursor((212.0, 112.0));
    runner.sync_and_update();
    runner.release_cursor((212.0, 112.0));
    runner.poll_n(Duration::from_millis(40), 20);
    runner.sync_and_update();
    runner.render_to_file(out("collections-note-bar"));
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
    assert!(!piece.saved.text.is_empty());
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
