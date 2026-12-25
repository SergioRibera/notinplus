//! Links of a note that do not open, repaired and taken away by pressing.

use super::*;
use crate::library::NotebookFate;
use notin_i18n::tr;

const SIZES: [((f32, f32), &str); 3] = [
    ((1440.0, 860.0), "desktop"),
    ((820.0, 1180.0), "tablet"),
    (PHONE, "phone"),
];

fn to_note(item: ItemId) -> SourceRef {
    SourceRef::Plugin {
        plugin_id: notin_notes::kind::KIND.to_owned(),
        item: item.0,
        anchor: Vec::new(),
        selection: None,
    }
}

/// A note deleted for good and another one in the trash.
fn lost() -> (SourceRef, SourceRef) {
    cited();
    let handle = scratch::enter();
    let mut lib = pollster::block_on(handle.lock());
    let mut made = |name: &str| {
        pollster::block_on(lib.create_item(
            ROOT_FOLDER,
            DocKind::plugin(notin_notes::kind::KIND),
            name,
            None,
            Vec::new(),
            BackgroundStyle::Grid,
        ))
        .expect("created")
    };
    let (dead, trashed) = (made("Muerta"), made("Tirada"));
    pollster::block_on(lib.purge_item(dead)).expect("purged");
    pollster::block_on(lib.trash_items(&[trashed], NotebookFate::Keep)).expect("trashed");
    drop(lib);
    (to_note(dead), to_note(trashed))
}

fn written() -> String {
    let c = *cited();
    let (dead, trashed) = lost();
    format!(
        "Ver {} y {} y {}.\n\nTambién {}.",
        references::chip_markdown("Apuntes viejos", &dead),
        references::chip_markdown("Tirada", &trashed),
        chip(c.zone, "Lado"),
        references::chip_markdown("Apuntes viejos", &dead),
    )
}

/// The last label that says `text`: what opened over the rest.
fn press(note: &mut Note, text: &str) {
    note.until(text, |note| note.at(text).is_some());
    let all = note.runner.find_many(|node, element| {
        Label::try_downcast(element)
            .filter(|label| label.text.contains(text))
            .map(|_| node.layout().area.center())
    });
    let at = all.last().expect("found");
    note.runner.click_cursor((f64::from(at.x), f64::from(at.y)));
    note.settle();
}

#[test]
fn a_broken_link_is_removed_and_brought_back_from_the_link_itself() {
    for (size, name) in SIZES {
        let text = written();
        let mut note = Note::new(size, &text);
        let before = note.text();
        note.shot(&format!("broken-{name}-note"));
        note.click("Apuntes viejos");
        note.until("the menu", |note| note.at(&tr!("broken-remove")).is_some());
        note.runner.poll_n(Duration::from_millis(20), 20);
        note.shot(&format!("broken-{name}-menu"));
        assert!(note.at(&tr!("broken-relink")).is_some(), "{name}");
        assert_eq!(
            note.text().trim_end(),
            before.trim_end(),
            "nothing changes by looking"
        );
        press(&mut note, &tr!("broken-remove"));
        let after = note.text();
        assert_eq!(after.matches("Apuntes viejos").count(), 2, "{after}");
        assert_eq!(after.matches("notein://").count(), 2, "{after}");
        press(&mut note, &tr!("flows-undo"));
        assert_eq!(
            note.text().trim_end(),
            before.trim_end(),
            "{name}: brought back"
        );
    }
}

#[test]
fn a_broken_link_leads_to_another_place_that_is_chosen() {
    for (size, name) in SIZES {
        let text = written();
        let mut note = Note::new(size, &text);
        note.click("Apuntes viejos");
        press(&mut note, &tr!("broken-relink"));
        note.write("entra la tur");
        note.until("the place", |note| note.at("Entra la turbina").is_some());
        note.runner.poll_n(Duration::from_millis(20), 20);
        note.shot(&format!("broken-{name}-choose"));
        press(&mut note, "Entra la turbina");
        let after = note.text();
        // Another canvas may have a point called the same.
        assert_eq!(
            after.matches("[Entra la turbina](").count(),
            2,
            "{name}: {after}"
        );
        assert!(!after.contains("Apuntes viejos"), "{after}");
    }
}

#[test]
fn the_list_of_a_note_tells_apart_what_is_gone_and_removes_all_of_it() {
    LISTED.set(true);
    for (size, name) in SIZES {
        let c = *cited();
        let text = format!("{}\n\nCae {}.", written(), chip(c.gone, "la presión"));
        let mut note = Note::new(size, &text);
        note.until("the list", |note| {
            note.at(&tr!("broken-section").to_uppercase()).is_some()
                && note
                    .at(&tr!("broken-section-unsure").to_uppercase())
                    .is_some()
        });
        note.shot(&format!("broken-{name}-list"));
        assert!(note.at(&tr!("broken-short-trashed")).is_some());
        assert!(note.at(&tr!("broken-short-place-deleted")).is_some());
        let before = note.text();
        press(&mut note, &tr!("broken-remove-all"));
        let after = note.text();
        // The one in the trash and the one that opens stay.
        assert_eq!(after.matches("notein://").count(), 2, "{name}: {after}");
        assert!(after.contains("la presión"), "{after}");
        note.until("the list without them", |note| {
            note.at(&tr!("broken-remove-all")).is_none()
        });
        assert!(
            note.at(&tr!("broken-section-unsure").to_uppercase())
                .is_some()
        );
        press(&mut note, &tr!("flows-undo"));
        assert_eq!(
            note.text().trim_end(),
            before.trim_end(),
            "{name}: one step"
        );
        note.until("the list again", |note| {
            note.at(&tr!("broken-remove-all")).is_some()
        });
    }
    LISTED.set(false);
}

#[test]
fn a_quote_without_its_source_stays_as_text_or_follows_another() {
    let (dead, trashed) = lost();
    let quote = |target: &SourceRef| {
        references::live_quote_markdown(
            &notin_plugin::Quote::new("La entropía nunca baja.", "Apuntes p. 3"),
            target,
        )
    };
    for (size, name) in SIZES {
        let text = format!("Antes\n\n{}\n\nDespués", quote(&dead));
        let mut note = Note::new(size, &text);
        let gone = tr!("broken-name-deleted", "name" => "Apuntes p. 3");
        note.until("the quote", |note| note.at(&gone).is_some());
        note.shot(&format!("broken-{name}-quote"));
        note.click(&gone);
        press(&mut note, &tr!("broken-remove"));
        let after = note.text();
        assert!(!after.contains("notein://"), "{name}: {after}");
        assert!(after.contains("La entropía nunca baja."), "{after}");
        assert!(after.contains("Apuntes p. 3"), "{after}");
        note.shot(&format!("broken-{name}-unquoted"));
        press(&mut note, &tr!("flows-undo"));
        assert_eq!(note.text().trim_end(), text, "{name}");
    }
    // One in the trash does not say it is gone.
    let mut note = Note::new(PHONE, &quote(&trashed));
    let held = tr!("broken-name-trashed", "name" => "Apuntes p. 3");
    note.until("the quote", |note| note.at(&held).is_some());
    note.click(&held);
    note.until("restoring it", |note| {
        note.at(&tr!("broken-restore")).is_some()
    });
}

#[test]
fn a_broken_link_leads_to_a_zone_chosen_on_the_canvas() {
    let c = make("Evaporador");
    for (size, name) in [(DESKTOP, "desktop"), (PHONE, "phone")] {
        let mut note = Note::new(size, &written());
        note.click("Apuntes viejos");
        press(&mut note, &tr!("broken-relink"));
        note.write("evaporador");
        press(&mut note, &tr!("references-choose-place"));
        note.until("the canvas", |note| note.at("Evaporador").is_some());
        note.runner.poll_n(Duration::from_millis(20), 20);
        let (w, h) = (f64::from(size.0), f64::from(size.1));
        let corner = |x: f64, y: f64| (x.mul_add(90.0, w * 0.5), y.mul_add(70.0, h * 0.5));
        note.runner.press_cursor(corner(-1.0, -1.0));
        for at in [(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -0.8)] {
            note.runner.move_cursor(corner(at.0, at.1));
        }
        note.runner.release_cursor(corner(-1.0, -0.8));
        note.settle();
        let cite = if note.at("Cite zone").is_some() {
            "Cite zone"
        } else {
            "Citar zona"
        };
        press(&mut note, cite);
        let canvas = SourceRef::to_url(&references::canvas_place(c.canvas, [0; 16]));
        let canvas = canvas.rsplit_once('/').expect("a path").0.to_owned();
        note.until("the link", |note| {
            note.text().matches(canvas.as_str()).count() == 2
        });
        assert!(!note.text().contains("Apuntes viejos"), "{name}");
    }
}

#[test]
fn a_piece_that_lost_its_source_gets_another_or_goes() {
    use crate::broken::{Home, Swap};
    use crate::collections::{self, Piece, PieceId, Saved};

    let c = *cited();
    let (dead, _) = lost();
    let note = Note::new(DESKTOP, "x");
    let item = {
        let handle = scratch::enter();
        let mut lib = pollster::block_on(handle.lock());
        pollster::block_on(lib.create_item(
            ROOT_FOLDER,
            DocKind::plugin(collections::KIND),
            "Colección",
            None,
            Vec::new(),
            BackgroundStyle::Grid,
        ))
        .expect("created")
    };
    let piece = Piece {
        id: PieceId::fresh(),
        source: dead.clone(),
        topic: None,
        saved: Saved::new("Lo que decía", "Muerta"),
        color: None,
        note: "Por esto".to_owned(),
        added_at: 1,
    };
    assert!(collections::edit(item, |held| held
        .pieces
        .push(piece.clone())));
    let data = library();
    note.runner.run_in(|| {
        let home = Home::of(item, &data).expect("a collection");
        let broken = home.broken(&data);
        assert_eq!(broken.len(), 1);
        assert!(broken[0].standing.is_broken());

        let to = Swap::To {
            target: link(c.zone),
            label: "Lado".to_owned(),
            quote: None,
        };
        let undo = home
            .change(std::slice::from_ref(&dead), &to)
            .expect("changed");
        let now = collections::get(item).pieces[0].clone();
        assert_eq!(now.source, link(c.zone));
        assert_eq!((now.id, now.note.as_str()), (piece.id, "Por esto"));
        assert!(undo.run());
        assert_eq!(collections::get(item).pieces, std::slice::from_ref(&piece));

        let undo = home
            .change(std::slice::from_ref(&dead), &Swap::Unlink)
            .expect("changed");
        assert_eq!(collections::get(item).pieces.len(), 0);
        assert!(undo.run());
        assert_eq!(collections::get(item).pieces, std::slice::from_ref(&piece));
    });
}
