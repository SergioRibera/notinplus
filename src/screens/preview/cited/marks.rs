//! The list of the bookmarks of a canvas.

use notin_i18n::tr;
use notin_plugin::services::Placement;

use super::visit::{Desk, SIZES};
use super::*;

/// Middle and size of the round marks of a colour, top to bottom.
fn dots(desk: &Desk) -> Vec<(f32, f32)> {
    let mut found = desk.runner.find_many(|node, element| {
        let area = node.layout().area;
        Rect::try_downcast(element)
            .filter(|_| (area.width() - 10.0).abs() < 0.1 && (area.height() - 10.0).abs() < 0.1)
            .map(|_| (area.center().x, area.center().y))
    });
    found.sort_by(|a, b| a.1.total_cmp(&b.1));
    found
}

/// Areas of what is called `name` for a screen reader.
fn called(desk: &Desk, name: &str) -> Vec<Area> {
    desk.runner.find_many(|node, element| {
        let a11y = element.accessibility();
        (a11y.builder.label()? == name).then(|| node.layout().area)
    })
}

/// Points with and without a note, short and long, in three colours.
fn many() -> ItemId {
    let made = make("Muchos marcadores");
    let mut board = Board::default();
    let doc = crate::library::bodies::read_doc(made.canvas).expect("saved");
    board.replace_doc(doc);
    for (at, name, note, color) in [
        (1_u8, "Caldera", "", 0),
        (
            2,
            "El condensador cede el calor que queda al agua del río",
            "",
            1,
        ),
        (3, "Bomba", "Trabajo pequeño frente a la turbina", 2),
        (
            4,
            "Recalentador intermedio entre las dos etapas de la turbina",
            "Sube el título del vapor a la salida y con eso cuida los álabes de la última etapa",
            0,
        ),
    ] {
        board.drop_point((100.0 * f32::from(at), 640.0));
        let id = board.picked_place().expect("dropped");
        board.describe_place(
            id,
            PlaceFace {
                name: name.to_owned(),
                note: note.to_owned(),
                color: Some(PLACE_COLORS[color]),
                ..PlaceFace::default()
            },
        );
    }
    let doc = board.doc().clone();
    let handle = scratch::enter();
    pollster::block_on(async { handle.lock().await.save_doc(made.canvas, &doc).await })
        .expect("saved");
    crate::plugins::builtin::canvas::after_save(
        made.canvas,
        &crate::plugins::builtin::canvas::CanvasContent::of(&doc),
        &crate::doc::Words::of(&doc),
        &doc.snapshot_bytes().expect("exported"),
    );
    made.canvas
}

#[test]
fn bookmarks_line_up_with_their_colour_and_their_button() {
    let canvas = many();
    for (size, name) in SIZES.into_iter().zip(["desktop", "tablet", "phone"]) {
        let mut desk = Desk::new(size, "x");
        desk.runner.run_in(|| {
            crate::plugins::navigate::open(
                &SourceRef::Plugin {
                    plugin_id: crate::plugins::builtin::canvas::KIND.to_owned(),
                    item: canvas.0,
                    anchor: Vec::new(),
                    selection: None,
                },
                Placement::Here,
            );
        });
        desk.until("the canvas", |desk| {
            desk.find("Muchos marcadores").is_some()
        });
        desk.runner.send_event(PlatformEvent::Keyboard {
            name: KeyboardEventName::KeyDown,
            key: Key::Character("b".to_owned()),
            code: Code::KeyB,
            modifiers: Modifiers::CONTROL,
        });
        desk.settle();
        desk.press(&tr!("mesa-panel-bookmarks"));
        desk.until("the list", |desk| desk.find("Caldera").is_some());
        for _ in 0..4 {
            desk.settle();
        }
        desk.runner.render_to_file(out(&format!("marks-{name}")));

        let dots = dots(&desk);
        let button = called(&desk, &tr!("collections-add-to"));
        for title in ["Caldera", "El condensador", "Entra la turbina"] {
            let y = desk
                .runner
                .find(|node, element| {
                    Label::try_downcast(element)
                        .filter(|label| label.text.starts_with(title))
                        .map(|_| node.layout().area.center().y)
                })
                .expect("shown");
            assert!(
                dots.iter().any(|dot| (dot.1 - y).abs() < 1.0),
                "{name} «{title}» at {y}: {dots:?}"
            );
            assert!(
                button.iter().any(|b| (b.center().y - y).abs() < 1.0),
                "{name} «{title}» at {y}: {button:?}"
            );
        }
        let all = called(&desk, &tr!("mesa-panel-bookmarks-all"))[0];
        for n in 1..=3 {
            let pill = called(&desk, &tr!("mesa-panel-bookmarks-color", "n" => n))[0];
            assert!((pill.height() - all.height()).abs() < 0.1);
            assert!((pill.min_y() - all.min_y()).abs() < 0.1, "{name}: one line");
            assert!(
                dots.iter().any(|dot| (dot.0 - pill.center().x).abs() < 0.6
                    && (dot.1 - pill.center().y).abs() < 0.6),
                "{name}: its dot is in the middle of {pill:?}"
            );
        }
    }
}
