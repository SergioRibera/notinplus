//! Formulas of a note that use the values of another one.

use std::time::Duration;

use super::{demo_with, item, out, sandbox, shell_with};
use crate::library::{DocKind, Item, ItemId, LibraryData, ROOT_FOLDER};
use crate::note_text::NoteText;
use freya::prelude::*;
use freya_core::elements::label::LabelElement;
use freya_core::elements::paragraph::ParagraphElement;
use freya_testing::prelude::*;

const BUDGET: ItemId = ItemId([0x61; 16]);
const CAMP: ItemId = ItemId([0x62; 16]);

const BUDGET_TEXT: &str = "\
# Ingresos

| Mes | Monto |
| --- | --- |
| Marzo | 1200 |
| Abril | 300 |
|  | 1500 |

<!-- notein:table
calc: Monto = sum
-->
";

const CAMP_TEXT: &str = "\
# Campamento

| Grupo | Parte | Le toca |
| --- | --- | --- |
| Jóvenes | 2 | 2 |
| Niños | 3 | 3 |

<!-- notein:table
column: Le toca = [Parte]
-->
";

fn library() -> LibraryData {
    demo_with(
        [(BUDGET, "Presupuesto"), (CAMP, "Campamento")]
            .map(|(id, name)| Item {
                id,
                ..item(name, notin_notes::KIND_ID, ROOT_FOLDER, 1)
            })
            .into(),
    )
}

fn note() -> Element {
    crate::plugins::faces::render(CAMP, &DocKind::plugin(notin_notes::KIND_ID), None)
}

/// Save `text` in the note `item`, as its editor does.
fn write(item: ItemId, text: &str) {
    NoteText::of(item).write(text);
    crate::deferred::flush();
    crate::plugins::content::index(library().item(item).expect("in the library"));
}

fn settle(runner: &mut TestingRunner) {
    runner.poll_n(Duration::from_millis(40), 12);
    runner.sync_and_update();
}

fn at(runner: &TestingRunner, text: &str) -> Option<(f64, f64)> {
    runner
        .find_many(|node, element| {
            let element = element as &dyn std::any::Any;
            let same = element
                .downcast_ref::<LabelElement>()
                .is_some_and(|label| label.text == text)
                || element
                    .downcast_ref::<ParagraphElement>()
                    .is_some_and(|shown| shown.to_string().trim() == text);
            same.then(|| node.layout().area.center())
        })
        .last()
        .map(|center| (f64::from(center.x), f64::from(center.y)))
}

fn click(runner: &mut TestingRunner, text: &str) {
    let at = at(runner, text).unwrap_or_else(|| panic!("no «{text}»"));
    runner.click_cursor(at);
    settle(runner);
}

/// The total of another note goes in a column, which follows it.
#[test]
fn a_column_follows_the_total_of_another_note() {
    sandbox();
    notin_i18n::Lang::Es.on_this_thread();
    write(BUDGET, BUDGET_TEXT);
    write(CAMP, CAMP_TEXT);

    let size = (1280.0, 760.0);
    let app = shell_with(library, note, size, notin_ui_kit::Gutters::default());
    let (mut runner, ()) = TestingRunner::new(app, size.into(), |_| (), 1.0);
    settle(&mut runner);
    click(&mut runner, "Le toca");
    runner.press_key(Key::Character("*".into()));
    click(&mut runner, "Insertar valor");
    click(&mut runner, "Otras notas");
    runner.render_to_file(out("formulas-other-notes"));
    click(&mut runner, "Ingresos, Suma de Monto");
    runner.render_to_file(out("formulas-written"));
    click(&mut runner, "Guardar");
    let text = NoteText::of(CAMP).text();
    assert!(text.contains("| 3000"), "{text}");
    let budget = NoteText::of(BUDGET).text();
    assert!(budget.contains("\nvalue: "), "{budget}");

    let changed = budget
        .replace("| 300 ", "| 800 ")
        .replace("# Ingresos", "# Entradas");
    write(BUDGET, &changed);
    settle(&mut runner);
    runner.render_to_file(out("formulas-followed"));
    assert!(
        at(&runner, "4000").is_some(),
        "the column shows the new total"
    );
}
