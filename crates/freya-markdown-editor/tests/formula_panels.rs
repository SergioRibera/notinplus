//! The panels of formulas: writing one, choosing its values in the lists
//! and in the page, and what a result opens.
//!
//! Each step also leaves a picture in `NOTEIN_PREVIEW_DIR`, or in the
//! scratch folder of the build.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use freya::prelude::*;
use freya_core::elements::label::LabelElement;
use freya_core::elements::paragraph::ParagraphElement;
use freya_markdown_editor::document::{OutsideDocument, Source, ValueRef};
use freya_markdown_editor::prelude::*;
use freya_markdown_editor::{Ledger, LedgerDocument, LedgerPin};
use freya_testing::prelude::*;

const NOTE: &str = "\
## Gastos

| Gasto | Costo |
| --- | --- |
| Comida | 12,50 |
| Transporte | 470,14 |
|  | 482,64 |

<!-- notein:table
calc: Costo = sum
-->

## Grupos

| Grupo | Personas | Por persona |
| --- | --- | --- |
| Jóvenes | 2 | 4 |
| Niños | 4 | 8 |

<!-- notein:table
column: Por persona = [Personas] * 2
-->

La ofrenda fue de 900 en total.
";

const OTHER: &str = "\
## Ingresos

| Mes | Monto |
| --- | --- |
| Marzo | 1200 |
|  | 1200 |

<!-- notein:table
calc: Monto = sum
-->
";

/// Another note, at hand.
#[derive(Default)]
struct Budget(RefCell<Vec<LedgerPin>>);

impl Ledger for Budget {
    fn documents(&self) -> Vec<LedgerDocument> {
        vec![LedgerDocument {
            source: Source {
                key: "n1".into(),
                title: "Presupuesto".into(),
            },
            values: Document::parse(OTHER).values(),
        }]
    }

    fn document(&self, _key: &str) -> Option<Rc<Document>> {
        Some(Rc::new(Document::parse(OTHER)))
    }

    fn values(&self, _key: &str) -> Option<OutsideDocument> {
        Some(OutsideDocument {
            title: "Presupuesto".into(),
            values: Document::parse(OTHER).values(),
            partial: false,
        })
    }

    fn pin(&self, pin: &LedgerPin) {
        self.0.borrow_mut().push(pin.clone());
    }

    fn show(&self, _value: &ValueRef) {}

    fn exposes(&self, _value: &ValueRef) -> bool {
        true
    }
}

fn app() -> impl IntoElement {
    let value = use_consume::<State<String>>();
    let controller = use_consume::<EditorController>();
    let phone = *use_consume::<State<bool>>().read();
    let panels = use_compact_panels();
    let ledger = use_hook(|| Rc::new(Budget::default()));
    let theme = EditorTheme::dark();
    let keyboard = SoftKeyboard::new(|| (), || ()).covered(0.);
    rect()
        .expanded()
        .content(Content::flex())
        .background(theme.colors.surface)
        .child(
            rect()
                .width(Size::fill())
                .height(Size::flex(1.))
                .overflow(Overflow::Clip)
                .padding(if phone { 14. } else { 32. })
                .child(
                    MarkdownEditor::new(value)
                        .controller(controller)
                        .theme(theme.clone())
                        .slash_menu()
                        .ledger(ledger)
                        .width(if phone { Size::fill() } else { Size::px(620.) }),
                ),
        )
        .maybe(phone, |page| {
            page.child(
                CompactToolbar::new(controller, panels)
                    .theme(theme)
                    .keyboard(keyboard),
            )
        })
}

struct Page {
    runner: TestingRunner,
    value: State<String>,
    controller: EditorController,
    name: &'static str,
    step: usize,
}

impl Page {
    fn new(name: &'static str, phone: bool) -> Self {
        notin_i18n::Lang::Es.on_this_thread();
        let size = if phone { (390., 780.) } else { (1100., 760.) };
        let (runner, (value, controller)) = TestingRunner::new(
            app,
            size.into(),
            move |runner| {
                runner.provide_root_context(move || State::create(phone));
                let value = runner.provide_root_context(|| State::create(NOTE.to_owned()));
                let controller =
                    runner.provide_root_context(|| EditorController::create(Document::default()));
                (value, controller)
            },
            1.0,
        );
        let mut page = Self {
            runner,
            value,
            controller,
            name,
            step: 0,
        };
        page.settle();
        page
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            self.runner.poll_n(Duration::from_millis(1), 3);
            self.runner.sync_and_update();
        }
    }

    fn picture(&mut self, what: &str) {
        self.step += 1;
        let folder = std::env::var_os("NOTEIN_PREVIEW_DIR")
            .map_or_else(|| PathBuf::from(env!("CARGO_TARGET_TMPDIR")), PathBuf::from);
        let path = folder.join(format!("{}-{:02}-{what}.png", self.name, self.step));
        self.runner.render_to_file(path);
    }

    /// The middle of the last label saying `text`, the one on top.
    fn at(&self, text: &str) -> Option<CursorPoint> {
        self.runner
            .find_many(|node, element| {
                let element = element as &dyn std::any::Any;
                let same = element
                    .downcast_ref::<LabelElement>()
                    .is_some_and(|label| label.text == text)
                    || element
                        .downcast_ref::<ParagraphElement>()
                        .is_some_and(|paragraph| paragraph.to_string().trim() == text);
                same.then(|| node.layout().area.center())
            })
            .last()
            .map(|center| (f64::from(center.x), f64::from(center.y)).into())
    }

    fn click(&mut self, text: &str) {
        let at = self.at(text).unwrap_or_else(|| panic!("no «{text}»"));
        self.runner.click_cursor(at);
        self.settle();
    }

    fn type_text(&mut self, text: &str) {
        for ch in text.chars() {
            self.runner.press_key(Key::Character(ch.to_string()));
        }
        self.settle();
    }
}

#[test]
fn a_column_takes_values_from_the_lists_and_the_page() {
    let mut page = Page::new("panel", false);
    page.click("Por persona");
    page.picture("column");
    page.type_text("+");
    page.click("Insertar valor");
    page.picture("values");
    page.click("Otras notas");
    page.picture("others");
    page.click("Ingresos, Suma de Monto");
    page.picture("exposes");
    page.click("Cancelar");
    page.click("Esta nota");
    page.click("Tomarlo de la página");
    page.picture("picking");
    page.click("12,50");
    page.picture("picked");
    page.click("Guardar");
    page.click("470,14");
    page.picture("saved");
    let saved = page.value.peek().clone();
    assert!(saved.contains("| 16,50"), "{saved}");
    assert!(saved.contains("cell/Gastos/Costo/Comida"), "{saved}");
}

#[test]
fn a_result_of_the_text_opens_what_it_is_made_of() {
    let mut page = Page::new("result", false);
    page.controller.focus_end();
    page.settle();
    page.controller.insert_text(" Son ");
    page.settle();
    page.controller.start_calculation();
    page.settle();
    page.type_text("gas");
    page.picture("offers");
    page.runner.press_key(Key::Named(NamedKey::Enter));
    page.settle();
    page.type_text("/2");
    page.picture("written");
    page.click("Guardar");
    let saved = page.value.peek().clone();
    assert!(saved.contains("Son [241,32](notein-result:"), "{saved}");
    page.click("241,32");
    page.picture("details");
    page.click("Convertir en texto");
    assert!(page.value.peek().contains("Son 241,32"));
}

#[test]
fn on_a_phone_the_panel_takes_the_place_of_the_keyboard() {
    let mut page = Page::new("phone", true);
    page.click("Por persona");
    page.picture("column");
    page.click("+");
    page.click("7");
    page.picture("keys");
    page.click("Funciones");
    page.picture("functions");
    page.click("Promedio");
    page.click("Insertar valor");
    page.picture("values");
    page.click("Tomarlo de la página");
    page.picture("picking");
}

/// Two taps on a number of the text pick it, and then it can have a name.
#[test]
fn a_number_of_the_text_gets_a_name() {
    for (name, phone) in [("name", false), ("name-phone", true)] {
        let mut page = Page::new(name, phone);
        let text = page
            .at("La ofrenda fue de 900 en total.")
            .expect("the text");
        let number = CursorPoint::new(if phone { 154. } else { 172. }, text.y);
        page.runner.click_cursor(number);
        page.runner.click_cursor(number);
        page.settle();
        assert!(page.controller.can_name_value());
        let controller = page.controller;
        page.runner.run_in(|| controller.name_value());
        page.settle();
        page.picture("naming");
        page.type_text("Ofrenda");
        page.click("Guardar");
        let saved = page.value.peek().clone();
        assert!(saved.contains("Ofrenda"), "{saved}");
        page.picture("named");
    }
}
