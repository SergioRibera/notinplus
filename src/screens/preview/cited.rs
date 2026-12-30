//! Points and zones of a canvas inside a note: written, pasted, chosen,
//! and what becomes of them when the canvas changes.

use std::cell::{Cell, RefCell};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use freya::prelude::*;
use freya_markdown_editor::prelude::{EditorController, use_editor_controller};
use freya_testing::prelude::*;
use notin_plugin::bookmark::SourceRef;

use super::{out, shell_with};
use crate::brush::{BrushPreset, InkPoint};
use crate::canvas::{Board, HeldTool, PlaceFace, Pointer};
use crate::doc::Doc;
use crate::ids::BookmarkId;
use crate::library::{BackgroundStyle, DocKind, ItemId, LibraryData, ROOT_FOLDER, scratch};
use crate::place::{Frame, PLACE_COLORS};
use crate::references;

mod broken;
mod find;
mod marks;
mod once;
mod opened;
mod touch;
mod visit;

const DESKTOP: (f32, f32) = (900.0, 760.0);
const PHONE: (f32, f32) = (390.0, 844.0);

/// The only translation these tests have: a verse is cited from the first
/// one there is, so two of them would step on each other.
const BIBLE: &str = "spa_prueba";

const SCRIPTURE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<osis><osisText osisIDWork="Test">
<div type="book" osisID="Mark"><chapter osisID="Mark.1">
<verse osisID="Mark.1.1">Principio del zurrapastro.</verse>
</chapter></div>
<div type="book" osisID="Luke"><chapter osisID="Luke.1">
<verse osisID="Luke.1.1">Puesto que ya muchos.</verse>
<verse osisID="Luke.1.2">El zurrapastro zurrapastro zurrapastro.</verse>
</chapter><chapter osisID="Luke.2">
<verse osisID="Luke.2.1">Aconteció sin zurrapastro.</verse>
</chapter></div>
<div type="book" osisID="EPH"><chapter osisID="EPH.6">
<verse osisID="EPH.6.1">Hijos, obedeced en el Señor a vuestros padres, porque esto es justo.</verse>
<verse osisID="EPH.6.2">Honra a tu padre y a tu madre.</verse>
</chapter></div>
</osisText></osis>"#;

/// The scratch database with [`BIBLE`] in it.
fn scripture() -> notin_bible::Db {
    static ONCE: std::sync::Once = std::sync::Once::new();
    let db = notin_bible::Db::open_default().expect("the scratch database");
    ONCE.call_once(|| {
        notin_bible::import::osis::import_osis_xml(&db, BIBLE, SCRIPTURE.as_bytes())
            .expect("imported");
    });
    db
}

/// The canvas every test cites, and its places.
#[derive(Clone, Copy)]
struct Cited {
    canvas: ItemId,
    note: ItemId,
    zone: BookmarkId,
    point: BookmarkId,
    gone: BookmarkId,
}

fn cited() -> &'static Cited {
    static CITED: OnceLock<Cited> = OnceLock::new();
    CITED.get_or_init(|| make("Ciclo Rankine"))
}

/// A canvas called `name` with everything in it, and a note.
fn make(name: &str) -> Cited {
    let handle = scratch::enter();
    let mut lib = pollster::block_on(handle.lock());
    let mut made = |kind: &str, name: &str| {
        pollster::block_on(lib.create_item(
            ROOT_FOLDER,
            DocKind::plugin(kind),
            name,
            None,
            Vec::new(),
            BackgroundStyle::Grid,
        ))
        .expect("created")
    };
    let canvas = made(crate::plugins::builtin::canvas::KIND, name);
    let note = made(notin_notes::kind::KIND, "Apuntes");
    let (doc, [zone, point, gone]) = drawing();
    pollster::block_on(lib.save_doc(canvas, &doc)).expect("saved");
    drop(lib);
    // As its autosave does.
    crate::plugins::builtin::canvas::after_save(
        canvas,
        &crate::plugins::builtin::canvas::CanvasContent::of(&doc),
        &crate::doc::Words::of(&doc),
        &doc.snapshot_bytes().expect("exported"),
    );
    Cited {
        canvas,
        note,
        zone,
        point,
        gone,
    }
}

fn figure(board: &mut Board, from: (f32, f32), to: (f32, f32)) {
    board.choose_preset(BrushPreset::shape(crate::brush::ShapeMode::Rect));
    let at = |(x, y): (f32, f32)| InkPoint::new(x, y, 128, 0, 0);
    board.press_down(Pointer::Mouse, HeldTool::Own, at(from));
    board.press_move(Pointer::Mouse, at(to));
    board.press_up(Pointer::Mouse, to);
}

/// Two figures with a zone around them, a point, and a point deleted.
fn drawing() -> (Doc, [BookmarkId; 3]) {
    let mut board = Board::default();
    figure(&mut board, (120.0, 200.0), (260.0, 260.0));
    figure(&mut board, (200.0, 340.0), (340.0, 400.0));
    figure(&mut board, (520.0, 480.0), (640.0, 560.0));
    let zone = board
        .put_zone_around(Frame::between((100.0, 180.0), (360.0, 420.0)))
        .expect("a zone");
    let named = |name: &str, color| PlaceFace {
        name: name.to_owned(),
        color: Some(color),
        ..PlaceFace::default()
    };
    board.describe_place(zone, named("Lado de alta presión", PLACE_COLORS[1]));
    let mut drop = |at, name: &str, color| {
        board.drop_point(at);
        let id = board.picked_place().expect("dropped");
        board.describe_place(id, named(name, color));
        id
    };
    let point = drop((520.0, 480.0), "Entra la turbina", PLACE_COLORS[2]);
    let gone = drop((700.0, 300.0), "Cae la presión", PLACE_COLORS[0]);
    board.delete_place(gone);
    (board.doc().clone(), [zone, point, gone])
}

fn link(id: BookmarkId) -> SourceRef {
    references::canvas_place(cited().canvas, id.0)
}

/// The text of the note on screen, its editor and whether it is open.
type Shown = (State<String>, EditorController, State<bool>);

thread_local! {
    static TEXT: RefCell<String> = const { RefCell::new(String::new()) };
    static NOTE: Cell<Option<Shown>> =
        const { Cell::new(None) };
    /// The links that do not open are listed under the note.
    static LISTED: Cell<bool> = const { Cell::new(false) };
}

/// A note open until its last state says otherwise.
fn note() -> Element {
    let open = use_state(|| true);
    rect()
        .expanded()
        .maybe_child(open.read().then(|| Page { open }))
        .child(notin_ui_kit::ToastHost::new(0.0))
        .into_element()
}

#[derive(PartialEq)]
struct Page {
    open: State<bool>,
}

impl Component for Page {
    fn render(&self) -> impl IntoElement {
        let controller = use_editor_controller();
        let value = use_state(|| TEXT.with_borrow(Clone::clone));
        let open = self.open;
        use_hook(|| NOTE.set(Some((value, controller, open))));
        rect()
            .expanded()
            .padding(24.0)
            .spacing(24.0)
            .child(
                crate::editor::configure_for(
                    freya_markdown_editor::prelude::MarkdownEditor::new(value)
                        .controller(controller),
                    cited().note,
                )
                .slash_menu()
                .width(Size::fill()),
            )
            .maybe_child(LISTED.get().then(|| {
                rect()
                    .width(Size::px(330.0))
                    .child(crate::screens::mesa::panel::broken::BrokenLinks { item: cited().note })
            }))
    }
}

fn library() -> LibraryData {
    let handle = scratch::enter();
    pollster::block_on(handle.lock()).snapshot()
}

/// The library, for a test with a window open on this thread. A task of
/// that window may be next in line for it: only waiting would leave it with
/// what nobody runs any more, and everybody else behind it for good.
fn library_beside(
    runner: &mut TestingRunner,
) -> async_lock::MutexGuardArc<crate::library::Library> {
    let mut held = std::pin::pin!(scratch::enter().lock_arc());
    let mut look = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(library) = held.as_mut().poll(&mut look) {
            return library;
        }
        runner.poll_n(Duration::from_millis(2), 1);
    }
}

struct Note {
    runner: TestingRunner,
    value: State<String>,
    controller: EditorController,
    open: State<bool>,
}

impl Note {
    fn new(size: (f32, f32), text: &str) -> Self {
        cited();
        scratch::enter();
        TEXT.set(text.to_owned());
        let app = shell_with(library, note, size, notin_ui_kit::Gutters::default());
        let (mut runner, ()) = TestingRunner::new(app, size.into(), |_| (), 1.0);
        runner.run_in(|| {
            GlobalContexts::get().insert_context(freya::clipboard::Clipboard::create(None));
        });
        runner.poll_n(Duration::from_millis(20), 6);
        let (value, controller, open) = NOTE.get().expect("mounted");
        let mut note = Self {
            runner,
            value,
            controller,
            open,
        };
        note.settle();
        note
    }

    fn settle(&mut self) {
        self.runner.poll_n(Duration::from_millis(20), 8);
        self.runner.sync_and_update();
    }

    fn at(&self, text: &str) -> Option<(f64, f64)> {
        self.runner
            .find(|node, element| {
                Label::try_downcast(element)
                    .filter(|label| label.text.contains(text))
                    .map(|_| node.layout().area)
            })
            .map(|area| (f64::from(area.center().x), f64::from(area.center().y)))
    }

    /// Pictures shown in the note.
    fn pictures(&self) -> usize {
        self.runner
            .find_many(|node, element| {
                let area = node.layout().area;
                (element as &dyn std::any::Any)
                    .is::<freya_core::elements::image::ImageElement>()
                    .then_some(())
                    .filter(|()| area.height() > 20.0)
            })
            .len()
    }

    /// Wait for what background work brings.
    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let since = Instant::now();
        while !done(self) {
            assert!(since.elapsed() < Duration::from_secs(20), "waiting: {what}");
            std::thread::sleep(Duration::from_millis(10));
            self.settle();
        }
    }

    fn key(&mut self, key: &Key) {
        for name in [KeyboardEventName::KeyDown, KeyboardEventName::KeyUp] {
            self.runner.send_event(PlatformEvent::Keyboard {
                name,
                key: key.clone(),
                code: Code::Unidentified,
                modifiers: Modifiers::empty(),
            });
            self.runner.sync_and_update();
        }
        self.settle();
    }

    fn write(&mut self, text: &str) {
        for letter in text.chars() {
            self.key(&Key::Character(letter.to_string()));
        }
    }

    /// Put the caret at the end of the first block.
    fn focus(&mut self) {
        let controller = self.controller;
        self.runner.run_in(|| {
            let first = controller.document().blocks()[0].id;
            controller.focus(freya_markdown_editor::document::TextTarget::from(first), 4);
        });
        self.settle();
    }

    fn click(&mut self, text: &str) {
        let at = self.at(text).unwrap_or_else(|| panic!("no «{text}»"));
        self.runner.click_cursor(at);
        self.settle();
    }

    fn text(&self) -> String {
        self.value.peek().clone()
    }

    fn shot(&mut self, name: &str) {
        self.runner.render_to_file(out(name));
    }
}

fn chip(id: BookmarkId, name: &str) -> String {
    references::chip_markdown(name, &link(id))
}

#[test]
fn a_note_shows_places_live_named_and_deleted() {
    let c = *cited();
    let live = crate::cite::CiteForm::Live;
    for (size, name) in [(DESKTOP, "desktop"), (PHONE, "phone")] {
        let note = Note::new(size, "x");
        let zone = note.runner.run_in(|| live.markdown(&link(c.zone)));
        let text = format!(
            "La bomba sube la presión en el {} y luego {}.\n\n{}\n\nDespués {}.",
            chip(c.zone, "antes"),
            chip(c.point, "antes"),
            zone.expect("a live crop"),
            chip(c.gone, "antes"),
        );
        let mut note = Note::new(size, &text);
        note.until("the crop", |note| note.pictures() == 1);
        note.shot(&format!("cited-{name}"));
        for shown in ["Lado de alta presión", "Entra la turbina", "Cae la presión"] {
            assert!(note.at(shown).is_some(), "{shown}");
        }
        assert!(note.at("antes").is_none(), "names are the current ones");
    }
}

#[test]
fn closing_the_note_while_it_draws_a_crop_is_fine() {
    let c = *cited();
    let probe = Note::new(DESKTOP, "x");
    let live = probe
        .runner
        .run_in(|| crate::cite::CiteForm::Live.markdown(&link(c.point)))
        .expect("a live crop");
    let mut note = Note::new(DESKTOP, &live);
    crate::plugins::content::changes().beat();
    let mut open = note.open;
    note.runner.run_in(|| open.set(false));
    note.settle();
    std::thread::sleep(Duration::from_millis(200));
    crate::plugins::content::changes().beat();
    note.settle();
    assert_eq!(note.pictures(), 0);
}

#[test]
fn pasting_a_place_asks_how_and_enter_takes_the_live_crop() {
    let c = *cited();
    let mut note = Note::new(DESKTOP, "Mira");
    note.focus();
    note.key(&Key::Character(chip(c.zone, "Lado")));
    note.until("the forms", |note| {
        note.at("Imagen fija").is_some() || note.at("Still picture").is_some()
    });
    note.shot("cited-forms");
    note.key(&Key::Named(NamedKey::Enter));
    note.until("the crop", |note| note.pictures() == 1);
    let text = note.text();
    assert!(text.starts_with("Mira"), "{text}");
    assert!(text.contains("[!notein:live"), "{text}");
    note.shot("cited-forms-live");
}

#[test]
fn leaving_the_forms_keeps_the_reference() {
    let c = *cited();
    let mut note = Note::new(PHONE, "Mira ");
    note.focus();
    note.key(&Key::Character(chip(c.point, "viejo")));
    note.shot("cited-forms-phone");
    note.key(&Key::Named(NamedKey::Escape));
    let text = note.text();
    assert!(text.contains(&chip(c.point, "Entra la turbina")), "{text}");
    assert!(!text.contains("notein:live"), "{text}");
}

#[test]
fn ref_lists_the_places_under_their_canvas() {
    cited();
    let mut note = Note::new(DESKTOP, "");
    note.focus();
    note.write("/ref ciclo ran");
    note.until("the list", |note| note.at("Lado de alta presión").is_some());
    note.shot("cited-ref");
    assert!(note.at("Entra la turbina").is_some());
    assert!(
        note.at("Cae la presión").is_none(),
        "deleted ones are not offered"
    );
}

#[test]
fn a_zone_is_chosen_on_the_canvas_and_cited() {
    let c = make("Compresor");
    for (size, name) in [(DESKTOP, "desktop"), (PHONE, "phone")] {
        let mut note = Note::new(size, "Mira");
        let got = std::rc::Rc::new(RefCell::new(None));
        let then = std::rc::Rc::clone(&got);
        note.runner.run_in(|| {
            crate::ink::choose::open(c.canvas, move |target| *then.borrow_mut() = Some(target));
        });
        note.settle();
        note.shot(&format!("cited-choose-{name}"));
        let (w, h) = (f64::from(size.0), f64::from(size.1));
        // A loop around the middle of the paper.
        let corner = |x: f64, y: f64| (x.mul_add(90.0, w * 0.5), y.mul_add(70.0, h * 0.5));
        note.runner.press_cursor(corner(-1.0, -1.0));
        for at in [(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -0.8)] {
            note.runner.move_cursor(corner(at.0, at.1));
        }
        note.shot(&format!("cited-choose-{name}-loop"));
        note.runner.release_cursor(corner(-1.0, -0.8));
        note.settle();
        note.shot(&format!("cited-choose-{name}-zone"));
        let button = if note.at("Cite zone").is_some() {
            "Cite zone"
        } else {
            "Citar zona"
        };
        note.click(button);
        note.until("the link", |_| got.borrow().is_some());
        let target = got.borrow().clone().expect("a link");
        let id = references::place_of(&target).expect("a place");
        let saved = crate::library::bodies::read_doc(c.canvas).expect("saved");
        assert!(saved.zone(BookmarkId(id)).is_some(), "the canvas has it");
        let shown = note
            .runner
            .run_in(|| references::display(&target, Some(&library())));
        assert!(!shown.broken && !shown.deleted);
    }
}

#[test]
fn leaving_the_choice_changes_nothing() {
    let c = make("Condensador");
    let mut note = Note::new(DESKTOP, "Mira");
    note.runner.run_in(|| {
        crate::ink::choose::open(c.canvas, |_| panic!("nothing was chosen"));
    });
    note.settle();
    let before = crate::library::bodies::read_doc_bytes(c.canvas);
    note.runner.press_cursor((450.0, 380.0));
    // Closing in the middle of the gesture.
    note.runner.move_cursor((520.0, 430.0));
    note.key(&Key::Named(NamedKey::Escape));
    note.runner.release_cursor((520.0, 430.0));
    note.settle();
    assert!(
        crate::library::bodies::read_doc_bytes(c.canvas) == before,
        "the canvas was written"
    );
}

#[test]
fn a_new_name_reaches_the_note_that_is_open() {
    let c = make("Turbina");
    let place = references::canvas_place(c.canvas, c.point.0);
    let mut note = Note::new(
        DESKTOP,
        &format!("Ver {}.", references::chip_markdown("antes", &place)),
    );
    note.settle();
    assert!(note.at("Entra la turbina").is_some());

    // As when another device renames it.
    let mut lib = library_beside(&mut note.runner);
    let doc = pollster::block_on(lib.load_doc(c.canvas)).expect("the canvas");
    let mut board = Board::default();
    board.replace_doc(doc);
    board.describe_place(
        c.point,
        PlaceFace {
            name: "Entrada".to_owned(),
            ..PlaceFace::default()
        },
    );
    pollster::block_on(lib.save_doc(c.canvas, board.doc())).expect("saved");
    drop(lib);
    crate::plugins::builtin::canvas::after_save(
        c.canvas,
        &crate::plugins::builtin::canvas::CanvasContent::of(board.doc()),
        &crate::doc::Words::of(board.doc()),
        &board.doc().snapshot_bytes().expect("exported"),
    );
    note.until("the new name", |note| note.at("Entrada").is_some());
}

#[test]
fn places_are_kept_in_collections() {
    use crate::collections::live::{self, Standing};
    use crate::collections::model::same_place;
    use crate::collections::{Piece, PieceId};

    let c = *cited();
    let handle = scratch::enter();
    let data = LibraryData::clone(&pollster::block_on(handle.lock()));
    let shown = |source: SourceRef| {
        let saved = live::capture(&source, None, Some(&data));
        live::show(
            &Piece {
                id: PieceId::fresh(),
                source,
                topic: None,
                saved,
                color: None,
                note: String::new(),
                added_at: 0,
            },
            Some(&data),
        )
    };
    let zone = shown(link(c.zone));
    assert_eq!(live::plain(&zone.text), "Lado de alta presión");
    assert_eq!(zone.source, "Ciclo Rankine");
    assert_eq!(zone.standing, Standing::Current);
    assert_eq!(shown(link(c.gone)).standing, Standing::Copy);

    let old = SourceRef::Canvas { bookmark: c.point };
    assert_eq!(live::plain(&shown(old.clone()).text), "Entra la turbina");
    assert!(same_place(&old, &link(c.point)), "one place, two links");
    assert!(!same_place(&old, &link(c.zone)));
}

/// The library finds what a canvas says; `/ref` offers nothing it could not
/// link to.
#[test]
fn texts_on_a_canvas_are_found_but_not_cited() {
    use crate::plugins::builtin::canvas;
    use crate::text_box::{AUTO_TEXT_COLOR, TextBox, TextBoxId, TextFrame};

    let c = make("Motores");
    let handle = scratch::enter();
    let mut lib = pollster::block_on(handle.lock());
    let mut doc = crate::library::bodies::read_doc(c.canvas).expect("open");
    let id = TextBoxId::new_v4();
    doc.emit(crate::doc_op::DocOp::AddText {
        layer_id: doc.active_layer,
        text: TextBox {
            id,
            frame: TextFrame::at(10.0, 20.0),
            markdown: "Cigüeñal **reforzado**".to_owned(),
            color: AUTO_TEXT_COLOR,
        },
    });
    pollster::block_on(lib.save_doc(c.canvas, &doc)).expect("saved");
    let data = LibraryData::clone(&lib);
    drop(lib);
    canvas::after_save(
        c.canvas,
        &canvas::CanvasContent::of(&doc),
        &crate::doc::Words::of(&doc),
        &doc.snapshot_bytes().expect("exported"),
    );
    let found = crate::search::run("ciguenal reforz", &data);
    let hits: Vec<_> = found.groups.iter().flat_map(|group| &group.hits).collect();
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].title, "Cigüeñal reforzado");
    assert_eq!(hits[0].target, references::canvas_place(c.canvas, id.0));
    assert_eq!(
        references::suggestions("ciguenal", Some(&data), Vec::new()),
        []
    );
    let mut board = crate::canvas::Board::default();
    board.set_surface_size(800.0, 600.0);
    board.replace_doc(doc);
    assert!(board.view_on_place(crate::ids::BookmarkId(id.0)).is_some());
}
