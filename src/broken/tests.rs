use super::text::{links_in, rewrite_markdown};
use super::*;
use crate::doc_op::DocOp;
use crate::library::{BackgroundStyle, DocKind, NotebookFate, ROOT_FOLDER, scratch};
use crate::references::chip_markdown;
use crate::text_box::{AUTO_TEXT_COLOR, TextBox, TextBoxId, TextFrame};

fn note(item: [u8; 16]) -> SourceRef {
    SourceRef::Plugin {
        plugin_id: notin_notes::kind::KIND.to_owned(),
        item,
        anchor: Vec::new(),
        selection: None,
    }
}

const GONE: [u8; 16] = [7; 16];
const OTHER: [u8; 16] = [9; 16];

fn gone() -> SourceRef {
    note(GONE)
}

fn urls() -> Vec<String> {
    vec![gone().to_url()]
}

fn to_other() -> Swap {
    Swap::To {
        target: note(OTHER),
        label: "Termo".to_owned(),
        quote: None,
    }
}

#[test]
fn removing_a_link_keeps_its_text_and_every_other_word() {
    let (dead, alive) = (
        chip_markdown("Apuntes viejos", &gone()),
        chip_markdown("Termo", &note(OTHER)),
    );
    let text = format!(
        "# Ver {dead}\n\nAntes **{dead} y más**, {alive}, {dead}.\n\n| A | B |\n| --- | --- |\n| {dead} | {alive} |"
    );
    let left = rewrite_markdown(&text, &urls(), &Swap::Unlink).expect("changed");
    let links = links_in(&left);
    assert_eq!(links.len(), 2, "{left}");
    assert!(links.iter().all(|link| link.target == note(OTHER)));
    assert_eq!(left.matches("Apuntes viejos").count(), 4, "{left}");
    assert!(left.contains("**Apuntes viejos y más**"), "{left}");
    assert_eq!(rewrite_markdown(&left, &urls(), &Swap::Unlink), None);
}

#[test]
fn another_target_takes_the_place_of_the_link() {
    let text = format!("Ver {} hoy", chip_markdown("Viejo", &gone()));
    let next = rewrite_markdown(&text, &urls(), &to_other()).expect("changed");
    assert_eq!(
        next,
        format!("Ver {} hoy", chip_markdown("Termo", &note(OTHER)))
    );
}

#[test]
fn a_quote_that_lost_its_source_stays_as_text() {
    let quote = notin_plugin::Quote::new("Primera *idea*.\n\nSegunda idea.", "Viejo p. 3");
    let text = format!(
        "Antes\n\n{}\n\nDespués",
        references::live_quote_markdown(&quote, &gone())
    );
    assert_eq!(links_in(&text).len(), 1, "{text}");
    let left = rewrite_markdown(&text, &urls(), &Swap::Unlink).expect("changed");
    assert!(links_in(&left).is_empty(), "{left}");
    for kept in [
        "Antes",
        "Primera *idea*.",
        "Segunda idea.",
        "Viejo p. 3",
        "Después",
    ] {
        assert!(left.contains(kept), "{kept}: {left}");
    }
    let next = rewrite_markdown(&text, &urls(), &to_other()).expect("changed");
    assert_eq!(links_in(&next).len(), 1, "{next}");
    assert_eq!(links_in(&next)[0].target, note(OTHER));
}

#[test]
fn a_canvas_changes_all_its_texts_as_one_step() {
    let chip = chip_markdown("Viejo", &gone());
    let mut board = Board::default();
    board.set_surface_size(800.0, 600.0);
    let zone = board
        .put_zone_around(crate::place::Frame::between((100.0, 180.0), (360.0, 420.0)))
        .expect("a zone");
    board.drop_point((500.0, 500.0));
    let point = board.picked_place().expect("a point");
    let mut doc = board.doc().clone();
    let id = TextBoxId::new_v4();
    doc.emit(DocOp::AddText {
        layer_id: doc.active_layer,
        text: TextBox {
            id,
            frame: TextFrame::at(10.0, 20.0),
            markdown: format!("Ver {chip}"),
            color: AUTO_TEXT_COLOR,
        },
    });
    let mut around = doc
        .zones()
        .iter()
        .find(|z| z.id == zone)
        .expect("it")
        .clone();
    around.note = format!("Zona {chip}");
    doc.emit(DocOp::PutZone { zone: around });
    doc.emit(DocOp::UpdateBookmark {
        id: point,
        body: format!("Punto {chip}"),
        refs: vec![gone(), note(OTHER)],
        color: None,
        updated_at: crate::format::now(),
    });
    board.replace_doc(doc);
    let before = board.doc().clone();
    let board = Arc::new(Mutex::new(board));
    let home = Home::Board(Arc::clone(&board));
    assert_eq!(home.times(&gone()), 4);

    let undo = home.change(&[gone()], &Swap::Unlink).expect("changed");
    assert_eq!(home.times(&gone()), 0);
    assert_eq!(home.times(&note(OTHER)), 1, "the other reference stays");
    {
        let board = lock(&board);
        assert_eq!(board.doc().text(id).expect("kept").markdown, "Ver Viejo");
    }
    assert!(undo.run());
    assert_eq!(home.times(&gone()), 4, "one step");
    assert_eq!(lock(&board).doc().layers, before.layers);

    // Something else since: its own undo knows the order.
    let undo = home.change(&[gone()], &Swap::Unlink).expect("changed");
    lock(&board).drop_point((300.0, 100.0));
    assert!(!undo.run());
    assert_eq!(home.times(&gone()), 0);
}

#[test]
fn only_what_is_surely_gone_is_broken() {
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
    let (alive, dead, trashed) = (made("Viva"), made("Borrada"), made("Papelera"));
    pollster::block_on(lib.purge_item(dead)).expect("purged");
    pollster::block_on(lib.trash_items(&[trashed], NotebookFate::Keep)).expect("trashed");
    let data = LibraryData::clone(&lib);
    drop(lib);
    let now = |target: &SourceRef| standing(target, Some(&data));
    assert_eq!(now(&note(alive.0)), Standing::Fine);
    assert_eq!(now(&note(dead.0)), Standing::Deleted);
    assert_eq!(now(&note(trashed.0)), Standing::Trashed);
    assert_eq!(now(&note([3; 16])), Standing::NotHere);
    assert_eq!(
        now(&SourceRef::Plugin {
            plugin_id: "dev.nobody.kind".to_owned(),
            item: [3; 16],
            anchor: Vec::new(),
            selection: None,
        }),
        Standing::NeedsPlugin
    );
    assert_eq!(
        now(&SourceRef::External {
            url: "https://example.com".to_owned()
        }),
        Standing::Fine
    );
    assert_eq!(standing(&note(dead.0), None), Standing::Fine);
    for (one, broken) in [
        (Standing::Deleted, true),
        (Standing::PlaceDeleted, true),
        (Standing::Trashed, false),
        (Standing::NotHere, false),
        (Standing::PlaceNotFound, false),
        (Standing::NeedsPlugin, false),
    ] {
        assert_eq!(one.is_broken(), broken, "{one:?}");
    }
}
