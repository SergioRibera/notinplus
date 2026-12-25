//! Citing anything from a note: it is listed once, and how it goes in is
//! asked after it is picked.

use std::sync::{Arc, OnceLock};

use freya::prelude::*;
use notin_bible::Db;
use notin_i18n::tr;
use notin_plugin::DocMeta;
use notin_plugin::bookmark::SourceRef;
use notin_plugin::catalog::Origin;
use notin_plugin::kind::{ChipView, DocumentKind, Hit, KindColor, KindInfo, Quote, SearchQuery};
use notin_plugin::plugin::{Plugin, Registrar};

use super::{DESKTOP, Note, PHONE};
use crate::library::{BackgroundStyle, DocKind, ItemId, ROOT_FOLDER, scratch};
use crate::references;

const TABLET: (f32, f32) = (820.0, 1180.0);

const EPHESIANS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<osis><osisText osisIDWork="Test"><div type="book" osisID="EPH"><chapter osisID="EPH.6">
<verse osisID="EPH.6.1">Hijos, obedeced en el Señor a vuestros padres, porque esto es justo.</verse>
<verse osisID="EPH.6.2">Honra a tu padre y a tu madre.</verse>
</chapter></div></osisText></osis>"#;

const NOTE: &str = "Intro.\n\n## Xerotermia\n\nCeden el calor al agua.\n";

/// A kind written before any of this, by somebody else: recipes shared by
/// every document, which it only knows how to quote.
struct Recipes;

impl DocumentKind for Recipes {
    type Anchor = String;
    type Content = String;
    type Hits<'a> = std::vec::IntoIter<Hit<String>>;

    fn info(&self) -> KindInfo {
        KindInfo {
            id: "test.recipes".into(),
            label: "Receta".into(),
            plural: "Recetas".into(),
            search_group: "Recetas".into(),
            icon: freya::icons::lucide::utensils(),
            color: KindColor::Pdf,
            supports_ink: false,
            has_paper: false,
            attachment: None,
            shared_refs: true,
            tint: false,
            notebook: false,
            body: false,
            records: false,
        }
    }

    fn search<'a>(&'a self, query: &'a SearchQuery) -> Self::Hits<'a> {
        let hit = |anchor: &str, snippet: &str| Hit {
            doc: None,
            anchor: anchor.to_owned(),
            title: "Chipá asada".to_owned(),
            snippet: snippet.to_owned(),
            score: 1.0,
        };
        // It finds the same recipe by its name and by what it says.
        if query.folded().starts_with("chipa") {
            vec![hit("chipa", "Queso y almidón"), hit("chipa", "almidón")]
        } else {
            Vec::new()
        }
        .into_iter()
    }

    fn chip(&self, _doc: DocMeta<'_>, _anchor: &String) -> ChipView {
        ChipView::new("Chipá asada")
    }

    fn quotes(&self) -> bool {
        true
    }

    fn quote(&self, _doc: DocMeta<'_>, _anchor: &String) -> Option<Quote> {
        Some(Quote::new("Queso, almidón y leche.", "Chipá asada"))
    }
}

struct RecipesPlugin;

impl Plugin for RecipesPlugin {
    fn info(&self) -> notin_plugin::info::PluginInfo {
        notin_plugin::info::PluginInfo::new("test.recipes", "Recetas")
    }

    fn register(&self, registrar: &mut Registrar) {
        registrar.kind(Recipes);
    }
}

/// A note with a section, a PDF with text on its first page only, a verse
/// and a plugin's recipe.
fn sources() -> [ItemId; 2] {
    static SOURCES: OnceLock<[ItemId; 2]> = OnceLock::new();
    *SOURCES.get_or_init(|| {
        crate::paths::sandbox();
        crate::plugins::catalog::catalog_mut()
            .add(Arc::new(RecipesPlugin), Origin::Builtin)
            .expect("registered");
        let db = Db::open_default().expect("the scratch database");
        notin_bible::import::osis::import_osis_xml(&db, "spa_prueba", EPHESIANS.as_bytes())
            .expect("imported");

        let handle = scratch::enter();
        let mut lib = pollster::block_on(handle.lock());
        let mut made = |kind: &str, name: &str| {
            pollster::block_on(lib.create_item(
                ROOT_FOLDER,
                DocKind::plugin(kind),
                name,
                None,
                Vec::new(),
                BackgroundStyle::Blank,
            ))
            .expect("created")
        };
        let note = made(notin_notes::kind::KIND, "Termodinámica");
        let pdf = made(crate::plugins::builtin::pdf::KIND, "Manual Xilotec");
        drop(lib);
        let meta = DocMeta {
            id: notin_plugin::DocId(note.0),
            name: "Termodinámica",
            updated_at: 0,
            tint: None,
            paper: notin_plugin::create::Paper::default(),
        };
        crate::plugins::kind(notin_notes::kind::KIND)
            .expect("notes")
            .index(meta, &notin_notes::kind::NoteContent::encode(NOTE), None);
        crate::plugins::builtin::pdf_kind().store_text(
            notin_plugin::DocId(pdf.0),
            "Manual Xilotec",
            vec![
                "Purgar el xilotecnio antes de encender.".to_owned(),
                String::new(),
            ],
            &[],
        );
        [note, pdf]
    })
}

impl Note {
    fn times(&self, text: &str) -> usize {
        self.runner
            .find_many(|_, element| Label::try_downcast(element).filter(|label| label.text == text))
            .len()
    }

    /// Type `/ref query` and wait for `shown`, listed once.
    fn cite(&mut self, query: &str, shown: &str) {
        self.focus();
        self.write(&format!("/ref {query}"));
        self.until(shown, |note| note.times(shown) > 0);
        assert_eq!(self.times(shown), 1, "«{shown}» comes once");
    }

    fn asked(&self, ways: &[String]) {
        for way in ways {
            assert_eq!(self.times(way), 1, "«{way}» is offered");
        }
        for way in all_ways() {
            assert!(
                ways.contains(&way) || self.times(&way) == 0,
                "«{way}» is not"
            );
        }
    }

    fn named(&mut self, key: NamedKey) {
        self.key(&Key::Named(key));
    }
}

fn all_ways() -> [String; 4] {
    [
        tr!("cite-live"),
        tr!("cite-reference"),
        tr!("cite-copy"),
        tr!("cite-picture"),
    ]
}

#[test]
fn every_kind_is_listed_once_and_asks_how() {
    sources();
    let [live, reference, copy, picture] = all_ways();
    let text = [live.clone(), reference.clone(), copy.clone()];
    // What is typed, what is listed, the ways it has, and what it holds.
    let cases = [
        ("xerot", "Termodinámica › Xerotermia", &text[..], "calor"),
        ("eph 6:1", "EPH 6:1", &text[..], "obedeced"),
        ("chipa", "Chipá asada", &text[..], "leche"),
        (
            "xilotecnio",
            "p. 1",
            &[copy.clone(), reference.clone(), picture.clone()][..],
            "Purgar",
        ),
    ];
    for (size, screen) in [(DESKTOP, "desktop"), (TABLET, "tablet"), (PHONE, "phone")] {
        for (index, (query, shown, ways, holds)) in cases.iter().enumerate() {
            let mut note = Note::new(size, "");
            note.cite(query, shown);
            note.shot(&format!("once-{screen}-{index}-list"));
            note.asked(&[]);
            note.named(NamedKey::Enter);
            note.asked(ways);
            note.shot(&format!("once-{screen}-{index}-ways"));
            assert_eq!(note.text().trim(), format!("/ref {query}"), "nothing yet");

            // Back, and in again by the reference, which goes second.
            note.named(NamedKey::Backspace);
            note.asked(&[]);
            assert_eq!(note.times(shown), 1);
            note.named(NamedKey::Enter);
            note.named(NamedKey::ArrowDown);
            note.named(NamedKey::Enter);
            let written = note.text();
            assert!(written.trim().starts_with('['), "a link alone: {written}");
            assert!(!written.contains(holds), "{written}");

            // The first way holds the text itself.
            let mut note = Note::new(size, "");
            note.cite(query, shown);
            note.click(shown);
            note.click(&ways[0]);
            let written = note.text();
            assert!(written.contains(holds), "{written}");
            assert_eq!(
                written.contains("[!notein:live"),
                ways[0] == live,
                "{written}"
            );
            assert!(!written.contains("/ref"), "{written}");
        }
    }
}

/// A document found by its name and by its kind is one entry.
#[test]
fn a_document_comes_once_and_its_link_stays_the_same() {
    let [item, pdf] = sources();
    let [live, reference, copy, _] = all_ways();
    let mut note = Note::new(DESKTOP, "");
    note.cite("termodin", "Termodinámica");
    note.named(NamedKey::Enter);
    note.asked(&[live, reference, copy]);
    note.named(NamedKey::ArrowDown);
    note.named(NamedKey::Enter);
    let whole = |kind: &str, item: ItemId, name: &str| {
        references::chip_markdown(
            name,
            &SourceRef::Plugin {
                plugin_id: kind.to_owned(),
                item: item.0,
                anchor: Vec::new(),
                selection: None,
            },
        )
    };
    assert_eq!(
        note.text().trim(),
        whole(notin_notes::kind::KIND, item, "Termodinámica")
    );

    // A whole PDF has only its link: nothing to ask.
    let mut note = Note::new(DESKTOP, "");
    note.cite("manual xilo", "Manual Xilotec");
    note.named(NamedKey::Enter);
    assert_eq!(
        note.text().trim(),
        whole(crate::plugins::builtin::pdf::KIND, pdf, "Manual Xilotec")
    );
}

#[test]
fn a_page_without_text_offers_no_text() {
    sources();
    let [_, reference, _, picture] = all_ways();
    let mut note = Note::new(DESKTOP, "");
    note.cite("p. 2", "Manual Xilotec p. 2");
    note.named(NamedKey::Enter);
    note.asked(&[reference, picture]);
}

#[test]
fn places_ask_in_the_list_and_more_text_filters_again() {
    sources();
    super::cited();
    let mut note = Note::new(PHONE, "");
    note.cite("ciclo ran", "Lado de alta presión");
    note.click("Lado de alta presión");
    note.until("the crop is offered", |note| {
        note.times(&tr!("cite-crop")) == 1
    });
    note.shot("once-place-ways");
    note.write("k");
    assert_eq!(note.times(&tr!("cite-crop")), 0);
    assert_eq!(note.times("Lado de alta presión"), 1);
    note.click("Lado de alta presión");
    note.click(&tr!("cite-crop"));
    note.until("the crop", |note| note.pictures() == 1);
    assert!(note.text().contains("[!notein:live"), "{}", note.text());
}
