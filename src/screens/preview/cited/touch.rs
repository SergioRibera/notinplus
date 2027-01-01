//! A note on a phone: it opens to be read, a tap starts writing there,
//! and the row at its foot changes with what the caret is in.

#![allow(
    clippy::significant_drop_tightening,
    reason = "the desk stays open for the whole test"
)]

use super::find::{button, paragraph_at};
use super::visit::Desk;
use super::*;

const NOTE: &str = "# Efesios 6\n\nEl contexto de la carta, con un [enlace](https://ejemplo.org).\n\n\
    - [ ] Leer el pasaje\n- [ ] Subrayar los verbos\n    - [ ] Anotar dudas\n\n\
    > Fortaleceos en el Señor.\n\n\
    | Pieza | Uso |\n| --- | --- |\n| Yelmo | Salvación |\n| Escudo | Fe |\n\n\
    Un párrafo más para cerrar la nota.\n";

/// As on a phone, until dropped.
struct Pretended;

impl Pretended {
    fn phone() -> Self {
        crate::soft_keyboard::PRETENDED.set(true);
        Self
    }
}

impl Drop for Pretended {
    fn drop(&mut self) {
        crate::soft_keyboard::PRETENDED.set(false);
    }
}

fn tap(desk: &mut Desk, (x, y): (f64, f64)) {
    desk.runner.press_touch((x, y));
    desk.runner.release_touch((x, y));
    desk.settle();
}

fn tap_text(desk: &mut Desk, text: &str) {
    desk.until(text, |desk| paragraph_at(desk, text).is_some());
    let area = paragraph_at(desk, text).expect("shown");
    tap(
        desk,
        (
            f64::from(area.min_x() + 30.0),
            f64::from(area.min_y() + 10.0),
        ),
    );
}

fn press(desk: &mut Desk, name: &str) {
    desk.until(name, |desk| button(desk, name).is_some());
    let at = button(desk, name).expect("shown");
    tap(desk, at);
}

fn shot(desk: &mut Desk, name: &str) {
    desk.runner
        .render_to_file(out(&format!("note-touch-{name}")));
}

#[test]
fn a_note_opens_to_be_read_and_a_tap_writes_in_it() {
    let _phone = Pretended::phone();
    let mut desk = Desk::new(PHONE, NOTE);
    desk.until("the pencil", |desk| button(desk, "Write").is_some());
    assert!(button(&desk, "Insert").is_none(), "no bar while reading");
    shot(&mut desk, "reading");
    let before = paragraph_at(&desk, "El contexto").expect("shown");
    let cell = paragraph_at(&desk, "Yelmo").expect("shown");
    tap_text(&mut desk, "El contexto");
    desk.until("the row", |desk| button(desk, "Insert").is_some());
    let after = paragraph_at(&desk, "El contexto").expect("shown");
    assert_eq!(before, after, "the text stays where it was");
    let table = paragraph_at(&desk, "Yelmo").expect("shown");
    assert_eq!(cell, table, "and the table keeps its width");
    shot(&mut desk, "writing");
    for (name, file) in [("Insert", "insert"), ("Format", "format")] {
        press(&mut desk, name);
        shot(&mut desk, file);
    }
    press(&mut desk, "Other color");
    shot(&mut desk, "color");
    press(&mut desk, "Back");
    tap_label(&mut desk, "Font, size");
    shot(&mut desk, "more");
    press(&mut desk, "Done");
    press(&mut desk, "Reference");
    desk.write("ran");
    shot(&mut desk, "mention");
    desk.key(&Key::Named(NamedKey::Escape), Modifiers::empty());
}

fn tap_label(desk: &mut Desk, text: &str) {
    desk.until(text, |desk| desk.find(text).is_some());
    let at = desk.find(text).expect("shown");
    tap(desk, at);
}

#[test]
fn the_row_follows_the_caret() {
    let _phone = Pretended::phone();
    let mut desk = Desk::new(PHONE, NOTE);
    desk.until("the pencil", |desk| button(desk, "Write").is_some());
    tap_text(&mut desk, "Subrayar");
    desk.until("the indent", |desk| button(desk, "Indent").is_some());
    shot(&mut desk, "list");
    tap_text(&mut desk, "Yelmo");
    tap_label(&mut desk, "Row");
    shot(&mut desk, "row");
    tap_label(&mut desk, "Column");
    shot(&mut desk, "column");
    tap_link(&mut desk);
    shot(&mut desk, "link");
    desk.key(&Key::Character("a".into()), Modifiers::CONTROL);
    shot(&mut desk, "selection");
    press(&mut desk, "Highlight");
    shot(&mut desk, "inks");
    desk.key(&Key::Named(NamedKey::BrowserBack), Modifiers::empty());
    assert!(button(&desk, "Insert").is_none(), "the panel closed");
    desk.key(&Key::Named(NamedKey::BrowserBack), Modifiers::empty());
    desk.until("the pencil", |desk| button(desk, "Write").is_some());
}

#[test]
fn a_new_note_opens_to_be_written() {
    let _phone = Pretended::phone();
    let mut desk = Desk::new(PHONE, "");
    desk.until("the row", |desk| button(desk, "Insert").is_some());
    shot(&mut desk, "new");
}

#[test]
fn a_narrow_pane_floats_its_panels() {
    let mut desk = Desk::new((900.0, 700.0), NOTE);
    desk.until("the row", |desk| button(desk, "Insert").is_some());
    let at = paragraph_at(&desk, "El contexto").expect("shown");
    desk.runner
        .click_cursor((f64::from(at.min_x() + 20.0), f64::from(at.min_y() + 8.0)));
    desk.settle();
    let at = button(&desk, "Format").expect("shown");
    desk.runner.click_cursor(at);
    desk.settle();
    shot(&mut desk, "pane");
}

/// Tap the link, wherever its words were laid out.
fn tap_link(desk: &mut Desk) {
    let area = paragraph_at(desk, "El contexto").expect("shown");
    for x in [250.0, 280.0, 310.0, 330.0] {
        tap(
            desk,
            (f64::from(area.min_x()) + x, f64::from(area.min_y() + 10.0)),
        );
        if desk.find("ejemplo.org").is_some() {
            return;
        }
    }
    panic!("no link under the finger");
}

/// Bigger text leaves fewer pixels: the row still names its buttons.
#[test]
fn large_text_fits_the_row_of_a_table() {
    let _phone = Pretended::phone();
    let mut desk = Desk::new((300.0, 650.0), NOTE);
    desk.until("the pencil", |desk| button(desk, "Write").is_some());
    tap_text(&mut desk, "Yelmo");
    shot(&mut desk, "large");
    for name in ["Row", "Column"] {
        let area = desk
            .runner
            .find(|node, element| {
                Label::try_downcast(element)
                    .filter(|label| label.text == name)
                    .map(|_| node.layout().area)
            })
            .expect("named");
        assert!(area.max_x() < 300.0, "{name} fits");
    }
}

/// Scroll with a finger from `from` up by `by`, and lift it there.
fn swipe(desk: &mut Desk, (x, from): (f64, f64), by: f64) {
    desk.runner.press_touch((x, from));
    for step in 1..=10 {
        desk.runner
            .move_touch((x, (by / 10.0).mul_add(-f64::from(step), from)));
        desk.runner.poll_n(Duration::from_millis(16), 1);
        desk.runner.sync_and_update();
    }
    desk.runner.release_touch((x, from - by));
    desk.settle();
}

/// Scrolling a note never counts as a tap, whatever the finger lifts on.
#[test]
fn a_scroll_does_not_write_in_the_note() {
    use std::fmt::Write as _;
    let _phone = Pretended::phone();
    let long = (0..40).fold(String::new(), |mut text, i| {
        let _ = write!(text, "Párrafo {i}.\n\n- [ ] Tarea {i}\n\n");
        text
    });
    let mut desk = Desk::new(PHONE, &long);
    desk.until("the pencil", |desk| button(desk, "Write").is_some());
    let top = |desk: &Desk| paragraph_at(desk, "Párrafo 5.").map(|area| area.min_y());
    // Text, the space beside it, a box to tick and the edge of the page.
    for x in [60.0, 340.0, 32.0, 6.0] {
        for lift in 0..4 {
            let before = top(&desk);
            swipe(&mut desk, (x, 600.0), f64::from(lift).mul_add(11.0, 40.0));
            assert_ne!(before, top(&desk), "the note scrolled");
            assert!(button(&desk, "Insert").is_none(), "still reading at {x}");
            swipe(&mut desk, (x, 400.0), -f64::from(lift).mul_add(11.0, 40.0));
        }
    }
    tap_text(&mut desk, "Párrafo 2.");
    desk.until("the row", |desk| button(desk, "Insert").is_some());
    for x in [60.0, 340.0, 32.0, 6.0] {
        for lift in 0..4 {
            swipe(&mut desk, (x, 600.0), f64::from(lift).mul_add(11.0, 40.0));
            swipe(&mut desk, (x, 400.0), -f64::from(lift).mul_add(11.0, 40.0));
        }
    }
    // Scrolling lets go of the caret, and it goes nowhere else.
    desk.write("!");
    let written = |desk: &Desk| {
        desk.runner.find(|_, element| {
            Paragraph::try_downcast(element)
                .map(|p| p.spans.iter().map(|s| s.text.as_ref()).collect::<String>())
                .filter(|text| text.contains('!'))
        })
    };
    assert_eq!(written(&desk), None);
    assert!(desk.find("✓").is_none(), "no task was ticked");
    tap_text(&mut desk, "Párrafo 3.");
    desk.write("!");
    desk.until("the letter", |desk| written(desk).is_some());
    let line = written(&desk).expect("typed").replace('!', "");
    assert_eq!(line, "Párrafo 3.");
}
