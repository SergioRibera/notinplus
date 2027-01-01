//! Formulas that use values from elsewhere: what they give, and that they
//! are stored and read back whole.

use freya_markdown_editor::document::{
    Aggregate, Atom, BlockId, BlockKind, Calculation, Column, Document, Expr, FormulaPlace, Listed,
    MarkKind, NamedValue, NoTable, Outside, OutsideDocument, Pinned, Source, TextTarget, ValueRef,
    ValueState,
};
use freya_markdown_editor::markdown::Dialect;

const TABLES: &str = "\
## Gastos

| Gasto | Costo |
| --- | --- |
| Pan | 12,50 |
| Transporte | 470,14 |
|  | 482,64 |

<!-- notein:table
calc: Costo = sum
-->

## Grupos

| Grupo | Personas |
| --- | --- |
| Jóvenes | 2 |
| Niños | 4 |

La ofrenda fue de 900 en total.
";

fn result(source: &str) -> Option<String> {
    Expr::parse(source)
        .unwrap_or_else(|err| panic!("{source}: {err}"))
        .evaluate(&NoTable)
        .map(|number| number.to_string())
}

fn tables(document: &Document) -> Vec<BlockId> {
    document
        .blocks()
        .iter()
        .filter(|block| matches!(block.kind, BlockKind::Table(_)))
        .map(|block| block.id)
        .collect()
}

fn table_mut(
    document: &mut Document,
    block: BlockId,
) -> &mut freya_markdown_editor::document::Table {
    match &mut document.block_mut(block).expect("block").kind {
        BlockKind::Table(table) => table,
        other => panic!("{other:?}"),
    }
}

fn sum() -> Pinned {
    Pinned::Total(Aggregate::Sum.into())
}

/// The total of `column`, pinned.
fn pinned(document: &mut Document, block: BlockId, column: Column, what: Pinned) -> ValueRef {
    let id: String = format!("{block:?}{column:?}{what:?}")
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    table_mut(document, block).pin(column, what, || id);
    document
        .listed(block, column, what)
        .map(|listed: Listed| listed.reference())
        .expect("value")
}

fn cell_of(document: &Document, block: BlockId, column: usize, row: usize) -> Option<String> {
    document.table(block)?.evaluate().computed_text(column, row)
}

/// `TABLES` with the cost shared out among the people of each group.
fn shared_out() -> (Document, BlockId, BlockId) {
    let mut document = Document::parse(TABLES);
    let [costs, groups] = tables(&document)[..] else {
        panic!("two tables");
    };
    let total = pinned(&mut document, costs, Column::Data(1), sum());
    table_mut(&mut document, groups)
        .add_computed("Por persona", format!("{{{total}}} / [Personas]"));
    document.settle(None);
    (document, costs, groups)
}

#[test]
fn functions_read_in_any_language() {
    assert_eq!(result("suma(1; 2; 3)").as_deref(), Some("6"));
    assert_eq!(result("max(1, 2)").as_deref(), Some("2"));
    assert_eq!(result("redondear(2,345; 1)").as_deref(), Some("2345.0"));
    assert_eq!(result("round(2.3456; 2)").as_deref(), Some("2.35"));
    assert_eq!(result("porcentaje(1; 4)").as_deref(), Some("25"));
    assert_eq!(result("si(2 > 1; 10; 1/0)").as_deref(), Some("10"));
    assert_eq!(result("(1 + 2) * -3").as_deref(), Some("-9"));
    assert!(Expr::parse("nada(1)").is_err());
    assert!(Expr::parse("porcentaje(1)").is_err());
    let odd = Expr::parse("round(1.1250 * 2; 1)").expect("formula");
    assert_eq!(Expr::parse(&odd.to_string()), Ok(odd));
}

#[test]
fn a_total_of_another_table_is_used_and_follows_it() {
    let (mut document, costs, groups) = shared_out();
    assert_eq!(cell_of(&document, groups, 0, 0).as_deref(), Some("241,32"));

    let markdown = document.to_markdown(Dialect::Rich);
    let read = Document::parse(&markdown);
    assert_eq!(read.to_markdown(Dialect::Rich), markdown);
    assert_eq!(
        cell_of(&read, tables(&read)[1], 0, 1).as_deref(),
        Some("120,66")
    );

    // Its column and its name change, and so does a cost.
    let table = table_mut(&mut document, costs);
    *table.cell_mut(0, 1).expect("cell") = "Precio".into();
    table.insert_column(0);
    *table.cell_mut(1, 2).expect("cell") = "29,86".into();
    table.set_name("Compras");
    assert!(document.settle(None));
    assert_eq!(cell_of(&document, groups, 0, 0).as_deref(), Some("250,00"));
    let formula = document.table(groups).expect("table").computed()[0]
        .formula
        .clone();
    assert!(formula.contains("total/Compras/Precio/sum"), "{formula}");
    assert_eq!(document.uses_of_table(costs), 1);
    assert!(!document.settle(None));
}

#[test]
fn what_is_gone_keeps_its_last_number() {
    let (mut document, costs, groups) = shared_out();
    let kept: Vec<_> = document
        .blocks()
        .iter()
        .filter(|block| block.id != costs)
        .cloned()
        .collect();
    document = Document::from(kept);
    document.settle(None);
    assert_eq!(cell_of(&document, groups, 0, 0).as_deref(), Some("241,32"));
    let expr = document.table(groups).expect("table").computed()[0]
        .expr()
        .expect("formula");
    assert_eq!(expr.values()[0].state, ValueState::Gone);
}

#[test]
fn a_cell_is_followed_wherever_its_row_goes() {
    let mut document = Document::parse(TABLES);
    let costs = tables(&document)[0];
    let cell = pinned(&mut document, costs, Column::Data(1), Pinned::Cell(1));
    table_mut(&mut document, costs).move_row(1, 2);
    table_mut(&mut document, costs).insert_row(1);
    let read = Document::parse(&document.to_markdown(Dialect::Rich));
    let place = read.find_value(&cell).expect("place");
    let listed = read.values().into_iter().find(|value| value.place == place);
    assert_eq!(listed.map(|value| value.text).as_deref(), Some("12,50"));
}

#[test]
fn numbers_and_results_of_the_text_are_plain_text_elsewhere() {
    let mut document = Document::parse(TABLES);
    let text = document
        .blocks()
        .iter()
        .find(|block| {
            block
                .kind
                .content()
                .is_some_and(|text| text.text().starts_with("La"))
        })
        .map(|block| block.id)
        .expect("text");
    let named = NamedValue::new("Ofrenda \"de hoy\"");
    let target = TextTarget::from(text);
    let inline = document.inline_mut(target).expect("text");
    inline.add_mark(18..21, MarkKind::Value(named));
    let value = document.text_values()[0].reference();
    let mut expr =
        Expr::parse(&format!("{{{value}}} * 2 | 1").replace(" | 1", "")).expect("formula");
    expr.change_values(&mut |value| assert_eq!(value.last.map(|n| n.value), Some(900.)));
    document
        .inline_mut(target)
        .expect("text")
        .insert_atom(0, Atom::Result(Box::new(Calculation::new(&expr))));
    assert!(document.settle(None));

    let markdown = document.to_markdown(Dialect::Rich);
    assert!(markdown.contains("[1800](notein-result:"), "{markdown}");
    let mut read = Document::parse(&markdown);
    assert_eq!(read.to_markdown(Dialect::Rich), markdown);
    assert!(
        document
            .to_markdown(Dialect::Portable)
            .contains("1800La ofrenda fue de 900 en")
    );

    // Typing more digits at its end makes the named number grow.
    let target = TextTarget::from(
        read.blocks()
            .iter()
            .find(|b| b.kind.content().is_some_and(|t| !t.atoms().is_empty()))
            .expect("text")
            .id,
    );
    let inline = read.inline_mut(target).expect("text");
    inline.replace(22..22, "0");
    read.settle(None);
    assert_eq!(
        read.calculation(target, 0)
            .map(|result| result.result.as_str()),
        Some("18000")
    );
}

#[test]
fn a_formula_that_needs_itself_is_told_apart() {
    let (mut document, costs, groups) = shared_out();
    let shared = pinned(&mut document, groups, Column::Computed(0), sum());
    let loops = Expr::parse(&format!("[Costo] * {{{shared}}}")).expect("formula");
    table_mut(&mut document, costs).add_computed("Parte", "[Costo]");
    let place = FormulaPlace::Column {
        block: costs,
        index: 0,
    };
    // The other table only needs the typed column: nothing loops.
    assert!(
        !document
            .try_formula(Some(place), &loops, None)
            .is_circular()
    );

    let part = pinned(&mut document, costs, Column::Computed(0), sum());
    let back = FormulaPlace::Column {
        block: groups,
        index: 0,
    };
    let uses_part = Expr::parse(&format!("{{{part}}} / [Personas]")).expect("formula");
    document.set_formula(place, &loops);
    assert!(
        document
            .try_formula(Some(back), &uses_part, None)
            .is_circular()
    );
    document.set_formula(back, &uses_part);
    document.settle(None);
}

#[test]
fn another_document_is_asked_only_when_it_is_at_hand() {
    let other = Document::parse(TABLES);
    let total = other.values()[0].reference().from_source(Some(Source {
        key: "n1".into(),
        title: "Presupuesto".into(),
    }));
    let mut document = Document::from(vec![freya_markdown_editor::document::Block::paragraph("")]);
    let target = TextTarget::from(document.blocks()[0].id);
    let expr = Expr::parse(&format!("{{{total}}}")).expect("formula");
    document
        .inline_mut(target)
        .expect("text")
        .insert_atom(0, Atom::Result(Box::new(Calculation::new(&expr))));
    assert_eq!(document.outside_keys(), ["n1"]);
    assert!(!document.settle(None) || document.calculation(target, 0).is_some());

    let state = |document: &Document| {
        document
            .calculation(target, 0)
            .expect("result")
            .expr()
            .expect("formula")
            .values()[0]
            .state
    };
    document.settle(Some(&Outside::default()));
    assert_eq!(state(&document), ValueState::Away);
    assert_eq!(
        document.calculation(target, 0).expect("result").result,
        "482,64"
    );

    let mut outside = Outside::default();
    outside.insert(
        "n1",
        OutsideDocument {
            title: "Presupuesto 2026".into(),
            values: other.values(),
            partial: false,
        },
    );
    document.settle(Some(&outside));
    assert_eq!(state(&document), ValueState::Current);
    // Held back is not deleted.
    outside.insert(
        "n1",
        OutsideDocument {
            partial: true,
            ..OutsideDocument::default()
        },
    );
    document.settle(Some(&outside));
    assert_eq!(state(&document), ValueState::Away);
    outside.insert("n1", OutsideDocument::default());
    document.settle(Some(&outside));
    assert_eq!(state(&document), ValueState::Gone);
}
