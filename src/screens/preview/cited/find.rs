//! Looking for words in the open document (Ctrl+F): the same bar over a
//! note, a PDF and a Bible.

use std::fmt::Write as _;

use notin_i18n::tr;
use notin_plugin::DocMeta;
use notin_plugin::catalog::Origin;
use notin_plugin::face::{Face, FaceContext};
use notin_plugin::find::{FindReply, FindStep};
use notin_plugin::kind::{ChipView, DocumentKind, Hit, KindColor, KindInfo, SearchQuery};
use notin_plugin::plugin::{Plugin, Registrar};

use super::visit::{Desk, SIZES, written_note};
use super::*;
use crate::app::CanvasMount;
use crate::canvas::lock;
use crate::library::PaneId;

const CONTROL: Modifiers = Modifiers::CONTROL;

/// A PDF with a line of text on each page; none for an empty one.
fn pdf_saying(pages: &[&str]) -> Vec<u8> {
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Count {} /Kids [{}] >>",
            pages.len(),
            (0..pages.len())
                .map(|page| format!("{} 0 R", 4 + page * 2))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_owned(),
    ];
    for (page, text) in pages.iter().enumerate() {
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents {} 0 R \
             /Resources << /Font << /F1 3 0 R >> >> >>",
            5 + page * 2
        ));
        let drawn = if text.is_empty() {
            String::new()
        } else {
            format!("BT /F1 18 Tf 72 400 Td ({text}) Tj ET")
        };
        objects.push(format!(
            "<< /Length {} >>\nstream\n{drawn}\nendstream",
            drawn.len()
        ));
    }
    let mut pdf = "%PDF-1.4\n".to_owned();
    let mut starts = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        starts.push(pdf.len());
        writeln!(pdf, "{} 0 obj\n{object}\nendobj", index + 1).expect("written");
    }
    let xref = pdf.len();
    writeln!(pdf, "xref\n0 {}\n0000000000 65535 f ", objects.len() + 1).expect("written");
    for start in starts {
        writeln!(pdf, "{start:010} 00000 n ").expect("written");
    }
    writeln!(
        pdf,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF",
        objects.len() + 1
    )
    .expect("written");
    pdf.into_bytes()
}

fn made(kind: &str, name: &str) -> ItemId {
    let handle = scratch::enter();
    let mut lib = pollster::block_on(handle.lock());
    pollster::block_on(lib.create_item(
        ROOT_FOLDER,
        DocKind::plugin(kind),
        name,
        None,
        Vec::new(),
        BackgroundStyle::Blank,
    ))
    .expect("created")
}

fn pdf(pages: &[&str]) -> ItemId {
    crate::paths::sandbox();
    let item = made(crate::plugins::builtin::pdf::KIND, "Manual");
    let path = crate::library::bodies::pdf_path(item);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
    std::fs::write(path, pdf_saying(pages)).expect("the file");
    item
}

fn named(desk: &mut Desk, key: NamedKey) {
    desk.key(&Key::Named(key), Modifiers::empty());
}

/// Ctrl+F, `words`, and wait for the bar to say `count`.
fn look_for(desk: &mut Desk, words: &str, count: &str) {
    desk.key(&Key::Character("f".into()), CONTROL);
    desk.write(words);
    desk.until(count, |desk| desk.find(count).is_some());
}

/// Let what is on its way arrive.
fn linger(desk: &mut Desk) {
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(10));
        desk.settle();
    }
}

/// Where the button called `name` is.
fn button(desk: &Desk, name: &str) -> Option<(f64, f64)> {
    desk.runner.find(|node, element| {
        let accessibility = element.accessibility();
        (accessibility.builder.label()? == name).then(|| {
            let at = node.layout().area.center();
            (f64::from(at.x), f64::from(at.y))
        })
    })
}

/// Whether the bar is open.
fn open(desk: &Desk) -> bool {
    button(desk, &tr!("find-bar-close")).is_some()
}

/// Where a paragraph that says `text` is drawn.
fn paragraph_at(desk: &Desk, text: &str) -> Option<Area> {
    desk.runner.find(|node, element| {
        Paragraph::try_downcast(element)
            .filter(|paragraph| {
                paragraph
                    .spans
                    .iter()
                    .map(|span| span.text.as_ref())
                    .collect::<String>()
                    .contains(text)
            })
            .map(|_| node.layout().area)
    })
}

/// Whether something behind the text of `area` is painted in the accent.
fn washed(shot: &std::path::Path, area: Area) -> bool {
    let picture = image::open(shot).expect("a picture").to_rgba8();
    picture
        .enumerate_pixels()
        .filter(|(x, y, _)| {
            #[expect(clippy::cast_precision_loss, reason = "pixels of a screen")]
            area.contains((*x as f32, *y as f32).into())
        })
        .filter(|(_, _, pixel)| pixel[2] > pixel[0].saturating_add(50))
        .count()
        > 100
}

fn long_note() -> String {
    let mut text = String::from("Un xilófono al empezar.\n\n");
    for line in 0..160 {
        write!(text, "Párrafo {line} de relleno, sin nada que buscar.\n\n").expect("written");
    }
    text.push_str("Otro XILOFONO al final.\n\nY nada más.\n");
    text
}

#[test]
fn words_of_a_long_note_are_shown_one_after_another() {
    for (size, name) in SIZES.into_iter().zip(["desktop", "tablet", "phone"]) {
        let item = written_note(&long_note());
        let mut desk = Desk::showing(size, item, None);
        desk.until("the note", |desk| {
            paragraph_at(desk, "Un xilófono").is_some()
        });
        look_for(&mut desk, "xilof", "1 of 2");
        linger(&mut desk);
        desk.runner
            .render_to_file(out(&format!("find-note-{name}")));
        named(&mut desk, NamedKey::Enter);
        desk.until("the second", |desk| desk.find("2 of 2").is_some());
        let height = size.1;
        desk.until("it in view", |desk| {
            paragraph_at(desk, "Otro XILOFONO")
                .is_some_and(|at| at.min_y() > 100.0 && at.max_y() < height - 20.0)
        });
        linger(&mut desk);
        let shot = out(&format!("find-note-{name}-last"));
        desk.runner.render_to_file(shot.clone());
        let at = paragraph_at(&desk, "Otro XILOFONO").expect("shown");
        assert!(washed(&shot, at), "the words found are washed");
        named(&mut desk, NamedKey::Escape);
        desk.until("closed", |desk| !open(desk));
        let kept = crate::plugins::content::read(item, notin_notes::kind::KIND);
        assert!(
            !String::from_utf8_lossy(&kept.unwrap_or_default()).contains("xilofxilo"),
            "nothing was typed in the note"
        );
    }
}

#[test]
fn closing_gives_the_keyboard_back() {
    let mut desk = Desk::showing(SIZES[0], written_note("Primera línea.\n"), None);
    desk.until("the note", |desk| paragraph_at(desk, "Primera").is_some());
    let at = paragraph_at(&desk, "Primera").expect("shown").center();
    desk.runner.click_cursor((f64::from(at.x), f64::from(at.y)));
    desk.settle();
    look_for(&mut desk, "prim", "1 of 1");
    named(&mut desk, NamedKey::Escape);
    desk.until("closed", |desk| !open(desk));
    desk.write("Z");
    desk.until("typed where it was", |desk| {
        paragraph_at(desk, "Z").is_some()
    });
}

#[test]
fn what_is_not_here_is_looked_for_everywhere() {
    for size in SIZES {
        let mut desk = Desk::showing(size, written_note("Nada por aquí.\n"), None);
        desk.until("the note", |desk| paragraph_at(desk, "Nada por").is_some());
        look_for(&mut desk, "qwertz", &tr!("find-bar-none"));
        desk.press(&tr!("find-bar-everywhere"));
        assert!(!open(&desk));
        let said = tr!("mesa-palette-no-results", "query" => "qwertz");
        desk.until("the palette with it typed", |desk| {
            desk.find(&said).is_some()
        });
    }
}

#[test]
fn each_pane_has_its_own_bar_and_the_menu_opens_it() {
    let left = written_note("Izquierda uno.\n");
    let right = written_note("Derecha uno, derecha dos.\n");
    let mut desk = Desk::showing(SIZES[0], left, Some(right));
    desk.until("both", |desk| {
        paragraph_at(desk, "Izquierda").is_some() && paragraph_at(desk, "Derecha").is_some()
    });
    look_for(&mut desk, "derecha", &tr!("find-bar-none"));
    named(&mut desk, NamedKey::Escape);
    let at = paragraph_at(&desk, "Derecha").expect("shown").center();
    desk.runner.click_cursor((f64::from(at.x), f64::from(at.y)));
    linger(&mut desk);
    look_for(&mut desk, "derecha", "1 of 2");

    // A finger has no Ctrl.
    let mut desk = {
        drop(desk);
        Desk::showing(SIZES[2], left, None)
    };
    desk.until("the note", |desk| paragraph_at(desk, "Izquierda").is_some());
    let at = button(&desk, &tr!("mesa-more-actions")).expect("the menu");
    desk.runner.click_cursor(at);
    desk.settle();
    desk.press(&tr!("find-bar-open"));
    desk.until("the bar", open);
    desk.write("uno");
    desk.until("found", |desk| desk.find("1 of 1").is_some());
}

const fn sheet(desk: &Desk, item: ItemId, pane: PaneId) -> CanvasMount {
    CanvasMount::Item {
        id: item,
        slot: Some(desk.slot(pane)),
    }
}

#[test]
fn words_of_a_pdf_are_washed_and_brought_into_view() {
    for (size, name) in SIZES.into_iter().zip(["desktop", "tablet", "phone"]) {
        let item = pdf(&[
            "Purgar antes de encender",
            "",
            "Limpiar con purgado y purga",
        ]);
        let mut desk = Desk::showing(size, item, None);
        let mount = sheet(&desk, item, desk.note);
        desk.until("the sheet", |_| crate::active_boards::get(mount).is_some());
        look_for(&mut desk, "PÚRG", "1 of 3");
        named(&mut desk, NamedKey::Enter);
        desk.until("the second", |desk| desk.find("2 of 3").is_some());
        let board = crate::active_boards::get(mount).expect("open");
        desk.until("it in view", |_| {
            let board = lock(&board);
            let Some(words) = board.marked_words().first().copied() else {
                return false;
            };
            let (x, y) = board.world_to_screen(words.0, words.1);
            // Page three starts below two pages of 792.
            words.1 > 1_584.0 && x > 0.0 && x < size.0 && y > 60.0 && y < size.1
        });
        desk.settle();
        desk.runner.render_to_file(out(&format!("find-pdf-{name}")));
        named(&mut desk, NamedKey::Escape);
        desk.until("the wash off", |_| lock(&board).marked_words().is_empty());
    }
}

#[test]
fn a_scan_says_it_has_no_text() {
    let item = pdf(&["", ""]);
    let mut desk = Desk::showing(SIZES[0], item, None);
    let mount = sheet(&desk, item, desk.note);
    desk.until("the sheet", |_| crate::active_boards::get(mount).is_some());
    let said = tr!("find-bar-no-text");
    look_for(&mut desk, "", &said);
    desk.write("algo");
    linger(&mut desk);
    assert!(desk.find(&said).is_some());
    assert!(desk.find(&tr!("find-bar-none")).is_none());
    assert!(desk.find(&tr!("find-bar-everywhere")).is_some());
    desk.runner.render_to_file(out("find-pdf-scan"));
}

const LUKE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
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
</osisText></osis>"#;

#[test]
fn verses_are_listed_and_walked_in_reading_order() {
    crate::paths::sandbox();
    drop(crate::plugins::catalog());
    let db = notin_bible::Db::open_default().expect("the scratch database");
    notin_bible::import::osis::import_osis_xml(&db, "spa_buscar", LUKE.as_bytes())
        .expect("imported");
    let books = db.list_books("spa_buscar").expect("books");
    let luke = books[1].book_id.clone();
    for (size, name) in SIZES.into_iter().zip(["desktop", "tablet", "phone"]) {
        let item = made(notin_bible::kind::KIND, "Biblia");
        let state = notin_bible::state::BibleViewerState::new("spa_buscar", &luke, 1);
        let bytes = notin_bible::state::BibleSnapshot::from_state(&state).encode();
        crate::library::bodies::write_plugin_snapshot(item, notin_bible::kind::KIND, &bytes)
            .expect("saved");
        let mut desk = Desk::showing(size, item, None);
        desk.until("the chapter", |desk| {
            paragraph_at(desk, "Puesto que ya").is_some()
        });
        look_for(&mut desk, "zurrap", &tr!("find-bar-total", "count" => 3));
        assert!(
            paragraph_at(&desk, "Puesto que ya").is_some(),
            "typing leaves the chapter"
        );
        desk.runner
            .render_to_file(out(&format!("find-bible-{name}")));
        // From the chapter being read on, then around.
        named(&mut desk, NamedKey::Enter);
        desk.until("the first here", |desk| desk.find("2 of 3").is_some());
        named(&mut desk, NamedKey::Enter);
        desk.until("the next chapter", |desk| {
            desk.find("3 of 3").is_some() && paragraph_at(desk, "Aconteció").is_some()
        });
        named(&mut desk, NamedKey::Enter);
        desk.until("the book before", |desk| {
            desk.find("1 of 3").is_some() && paragraph_at(desk, "Principio").is_some()
        });
        desk.runner
            .render_to_file(out(&format!("find-bible-{name}-shown")));
        named(&mut desk, NamedKey::Escape);
        desk.until("closed", |desk| !open(desk));
    }
}

/// A face of somebody else, which can be searched or not.
struct Log<const SEARCHED: bool>;

impl<const SEARCHED: bool> Log<SEARCHED> {
    const KIND: &'static str = if SEARCHED {
        "test.log-find"
    } else {
        "test.log-plain"
    };
}

impl<const SEARCHED: bool> DocumentKind for Log<SEARCHED> {
    type Anchor = String;
    type Content = String;
    type Hits<'a> = std::iter::Empty<Hit<String>>;

    fn info(&self) -> KindInfo {
        KindInfo {
            id: Self::KIND.into(),
            label: "Bitácora".into(),
            plural: "Bitácoras".into(),
            search_group: "Bitácoras".into(),
            icon: freya::icons::lucide::utensils(),
            color: KindColor::Pdf,
            supports_ink: false,
            has_paper: false,
            attachment: None,
            shared_refs: false,
            tint: false,
            notebook: false,
            body: false,
            records: false,
        }
    }

    fn search<'a>(&'a self, _query: &'a SearchQuery) -> Self::Hits<'a> {
        std::iter::empty()
    }

    fn chip(&self, _doc: DocMeta<'_>, _anchor: &String) -> ChipView {
        ChipView::new("Bitácora")
    }
}

impl<const SEARCHED: bool> Face for Log<SEARCHED> {
    type Kind = Self;

    fn render(&self, ctx: FaceContext<Self>) -> Element {
        if SEARCHED {
            LogBody { ctx }.into_element()
        } else {
            label().text("Bitácora muda").into_element()
        }
    }
}

struct LogBody<const SEARCHED: bool> {
    ctx: FaceContext<Log<SEARCHED>>,
}

impl<const SEARCHED: bool> PartialEq for LogBody<SEARCHED> {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl<const SEARCHED: bool> Component for LogBody<SEARCHED> {
    fn render(&self) -> impl IntoElement {
        let mut asked = use_state(String::new);
        self.ctx.use_find(move |request| {
            asked.set(format!("{:?} «{}»", request.step, request.query));
            let reply = match request.step {
                FindStep::Next => FindReply::found(Some(6), 7),
                _ => FindReply::found(Some(0), 7),
            };
            request.answer(reply);
        });
        label().text(format!("Bitácora {}", asked.read()))
    }
}

struct Logs;

impl Plugin for Logs {
    fn info(&self) -> notin_plugin::info::PluginInfo {
        notin_plugin::info::PluginInfo::new("test.logs", "Bitácoras")
    }

    fn register(&self, registrar: &mut Registrar) {
        let kind = registrar.kind(Log::<true>);
        registrar.face(Log::<true>, kind);
        let kind = registrar.kind(Log::<false>);
        registrar.face(Log::<false>, kind);
    }
}

#[test]
fn a_plugin_takes_part_only_when_it_asks_to() {
    crate::paths::sandbox();
    crate::plugins::catalog::catalog_mut()
        .add(std::sync::Arc::new(Logs), Origin::Builtin)
        .expect("registered");
    let mut desk = Desk::showing(SIZES[0], made(Log::<true>::KIND, "Diario"), None);
    look_for(&mut desk, "ayer", "1 of 7");
    named(&mut desk, NamedKey::Enter);
    desk.until("the last", |desk| desk.find("7 of 7").is_some());
    assert!(desk.find("Bitácora Next «ayer»").is_some());
    named(&mut desk, NamedKey::Escape);
    desk.until("told it closed", |desk| {
        desk.find("Bitácora Closed").is_some()
    });
    drop(desk);

    let mut desk = Desk::showing(SIZES[0], made(Log::<false>::KIND, "Mudo"), None);
    desk.until("the face", |desk| desk.find("Bitácora muda").is_some());
    desk.key(&Key::Character("f".into()), CONTROL);
    linger(&mut desk);
    assert!(!open(&desk), "nothing to search with");
    let at = button(&desk, &tr!("mesa-more-actions")).expect("the menu");
    desk.runner.click_cursor(at);
    linger(&mut desk);
    assert!(desk.find(&tr!("find-bar-open")).is_none());
}
