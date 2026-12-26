//! Looking for words in a file opened from outside, over the app as on
//! phones and tablets.

use std::cell::RefCell;

use notin_i18n::tr;

use super::find::{
    button, linger, long_note, look_for, named, open, paragraph_at, pdf_saying, tinted, washed,
};
use super::visit::{Desk, SIZES, body, written_note};
use super::*;
use crate::external_files::{ExternalOverlay, Session, cover, listen, use_external_root};

thread_local! {
    static FILE: RefCell<Option<Session>> = const { RefCell::new(None) };
}

fn covered() -> Element {
    use_external_root();
    use_hook(|| {
        if let Some(session) = FILE.take() {
            cover(session);
        }
    });
    rect()
        .expanded()
        .child(body())
        .child(ExternalOverlay)
        .into_element()
}

/// The file `name` over a mesa with a note that says "debajo".
fn opened(size: (f32, f32), name: &str, contents: &[u8]) -> Desk {
    FILE.set(Some(super::super::external(name, contents)));
    Desk::under(size, written_note("Nota de debajo.\n"), None, covered)
}

/// How many bars are open.
fn bars(desk: &Desk) -> usize {
    let close = tr!("find-bar-close");
    desk.runner
        .find_many(|_, element| (element.accessibility().builder.label()? == close).then_some(()))
        .len()
}

#[test]
fn words_of_a_file_are_shown_one_after_another() {
    let files = [
        ("larga.md", "desktop"),
        ("larga.txt", "tablet"),
        ("larga.md", "phone"),
    ];
    for (size, (file, name)) in SIZES.into_iter().zip(files) {
        let mut desk = opened(size, file, long_note().as_bytes());
        desk.until("the file", |desk| {
            paragraph_at(desk, "Un xilófono").is_some()
        });
        look_for(&mut desk, "xilof", "1 of 2");
        assert_eq!(bars(&desk), 1, "the mesa under it keeps quiet");
        linger(&mut desk);
        desk.runner
            .render_to_file(out(&format!("find-opened-{name}")));
        named(&mut desk, NamedKey::Enter);
        desk.until("the second", |desk| desk.find("2 of 2").is_some());
        let height = size.1;
        desk.until("it in view", |desk| {
            paragraph_at(desk, "Otro XILOFONO")
                .is_some_and(|at| at.min_y() > 100.0 && at.max_y() < height - 20.0)
        });
        linger(&mut desk);
        let shot = out(&format!("find-opened-{name}-last"));
        desk.runner.render_to_file(shot.clone());
        let at = paragraph_at(&desk, "Otro XILOFONO").expect("shown");
        assert!(washed(&shot, at), "the words found are washed");
        named(&mut desk, NamedKey::Escape);
        desk.until("closed", |desk| !open(desk));
    }
}

#[test]
fn words_of_an_opened_pdf_are_washed_and_brought_into_view() {
    let pages = [
        "Purgar antes de encender",
        "",
        "Limpiar con purgado y purga",
    ];
    for (size, name) in SIZES.into_iter().zip(["desktop", "tablet", "phone"]) {
        let mut desk = opened(size, "manual.pdf", &pdf_saying(&pages));
        let first_page = tr!("external-files-page", "page" => 1, "total" => 3);
        desk.until("the pages", |desk| desk.find(&first_page).is_some());
        look_for(&mut desk, "PÚRG", "1 of 3");
        named(&mut desk, NamedKey::Enter);
        desk.until("the second", |desk| desk.find("2 of 3").is_some());
        // On a phone the page before is still in sight.
        desk.until("away from the first", |desk| {
            desk.find(&first_page).is_none()
        });
        linger(&mut desk);
        let shot = out(&format!("find-opened-pdf-{name}"));
        desk.runner.render_to_file(shot.clone());
        let page = Area::new((0.0, 170.0).into(), (size.0, size.1 - 300.0).into());
        assert!(tinted(&shot, page, 30), "the words found are washed");
        named(&mut desk, NamedKey::Escape);
        desk.until("closed", |desk| !open(desk));
        desk.runner.render_to_file(shot.clone());
        assert!(!tinted(&shot, page, 30), "nothing stays marked");
    }
}

#[test]
fn an_opened_scan_says_it_has_no_text() {
    let mut desk = opened(SIZES[0], "escaneo.pdf", &pdf_saying(&["", ""]));
    let pages = tr!("external-files-page", "page" => 1, "total" => 2);
    desk.until("the pages", |desk| desk.find(&pages).is_some());
    look_for(&mut desk, "", &tr!("find-bar-no-text"));
}

#[test]
fn the_menu_of_a_file_opens_the_bar() {
    let mut desk = opened(SIZES[2], "nota.md", b"Uno y nada mas.\n");
    desk.until("the file", |desk| paragraph_at(desk, "Uno y").is_some());
    let at = button(&desk, &tr!("external-files-more")).expect("the menu");
    desk.runner.click_cursor(at);
    desk.settle();
    desk.press(&tr!("find-bar-open"));
    desk.until("the bar", open);
    desk.write("uno");
    desk.until("found", |desk| desk.find("1 of 1").is_some());
    assert_eq!(bars(&desk), 1);
}

#[test]
fn everywhere_is_offered_only_with_the_app_at_hand() {
    let everywhere = tr!("find-bar-everywhere");
    for size in SIZES {
        let mut desk = opened(size, "nota.md", b"Nada por aqui.\n");
        desk.until("the file", |desk| paragraph_at(desk, "Nada por").is_some());
        look_for(&mut desk, "qwertz", &tr!("find-bar-none"));
        assert!(desk.find(&everywhere).is_none(), "no window to search in");
    }
    let mut desk = opened(SIZES[0], "nota.md", b"Nada por aqui.\n");
    desk.runner.run_in(listen);
    desk.until("the file", |desk| paragraph_at(desk, "Nada por").is_some());
    look_for(&mut desk, "qwertz", &tr!("find-bar-none"));
    desk.press(&everywhere);
    desk.until("the bar gone", |desk| !open(desk));
    desk.until("the search with it typed", |desk| {
        paragraph_at(desk, "qwertz").is_some()
    });
}
