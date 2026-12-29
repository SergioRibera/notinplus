//! How wide the columns of a table are, from what they hold.
//!
//! Widths are estimated from the characters instead of measured, so the
//! editor and the drawn copies of a note agree without laying text out twice.

use crate::document::{Evaluated, Inline, Table};
use crate::theme::EditorTheme;

/// Space at each side of the text of a cell.
pub(crate) const CELL_PADDING: f32 = 8.0;
/// Least width of a column, so a finger can hit its cells.
const MIN_COLUMN: f32 = 72.0;
/// A column of check marks.
const CHECK_COLUMN: f32 = 48.0;
/// Least width under which a total and its name still read.
const TOTAL_COLUMN: f32 = 92.0;
/// Past this a column of a table wider than its place wraps.
const WRAP_WIDE_TABLE: f32 = 190.0;
/// Columns grow in steps, so they do not shift with every letter typed.
const STEP: f32 = 12.0;

/// Whether columns may add up to more than there is room for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Overflowing {
    /// The table slides sideways.
    Scrolls,
    /// Everything has to fit, as on paper.
    Squeezes,
}

/// Width of a column whose text is on one line, and the least it takes.
#[derive(Clone, Copy)]
struct Wish {
    whole: f32,
    least: f32,
}

/// Width in ems of `text` set in one line of a proportional face.
fn ems(text: &str) -> f32 {
    text.chars()
        .map(|ch| match ch {
            'i' | 'j' | 'l' | 'I' | '.' | ',' | ':' | ';' | '\'' | '|' | '!' | ' ' | '(' | ')'
            | '[' | ']' => 0.32,
            'f' | 'r' | 't' | '-' | '/' => 0.42,
            'm' | 'w' | 'M' | 'W' | '%' | '@' => 0.92,
            ch if ch.is_uppercase() => 0.72,
            ch if u32::from(ch) >= 0x1100 => 1.05,
            _ => 0.6,
        })
        .sum()
}

fn wish(text: &str, size: f32) -> Wish {
    let widest = |parts: &mut dyn Iterator<Item = &str>| parts.map(ems).fold(0.0, f32::max);
    Wish {
        whole: widest(&mut text.lines()) * size,
        least: widest(&mut text.split_whitespace()) * size,
    }
}

/// Widths of the typed columns of `table` and then the computed ones, for a
/// place `room` wide.
#[cfg_attr(feature = "sismo", sismo::function("markdown::column_widths"))]
pub(crate) fn column_widths(
    table: &Table,
    evaluated: &Evaluated,
    theme: &EditorTheme,
    room: f32,
    overflowing: Overflowing,
) -> Vec<f32> {
    let data = table.columns().len();
    let columns = data + table.computed().len();
    let size = theme.body_size;
    let padding = theme.px(CELL_PADDING).mul_add(2., 2.);
    let wishes: Vec<Wish> = (0..columns)
        .map(|column| {
            let header = |text: &str| wish(text, size * 1.06);
            let mut column_wish = Wish {
                whole: 0.,
                least: 0.,
            };
            let mut take = |cell: Wish| {
                column_wish.whole = column_wish.whole.max(cell.whole);
                column_wish.least = column_wish.least.max(cell.least);
            };
            if column < data {
                take(header(&table.header(column)));
                for row in 1..table.rows().len() {
                    if !table.is_check_cell(row, column) {
                        let text = table.cell(row, column).map(Inline::plain_text);
                        take(wish(&text.unwrap_or_default(), size));
                    }
                }
            } else {
                // The header has its formula mark beside it.
                let mark = theme.px(18.);
                let name = header(&table.computed()[column - data].header);
                take(Wish {
                    whole: name.whole + mark,
                    least: name.least + mark,
                });
                for row in 0..table.rows().len() - 1 {
                    let text = evaluated.computed_text(column - data, row);
                    take(wish(&text.unwrap_or_default(), size));
                }
            }
            let total = evaluated.totals.get(column).is_some_and(Option::is_some);
            let floor = theme.px(if total {
                TOTAL_COLUMN
            } else if table.is_check_column(column) {
                CHECK_COLUMN
            } else {
                MIN_COLUMN
            });
            let step = theme.px(STEP);
            let stepped = |width: f32| ((width + padding) / step).ceil() * step;
            let least = stepped(column_wish.least)
                .min(theme.px(WRAP_WIDE_TABLE))
                .max(floor);
            Wish {
                whole: stepped(column_wish.whole).max(least),
                least,
            }
        })
        .collect();
    let whole: f32 = wishes.iter().map(|wish| wish.whole).sum();
    let least: f32 = wishes.iter().map(|wish| wish.least).sum();
    if whole <= room {
        // Check marks gain nothing from more room.
        let grows = |column: usize| !table.is_check_column(column) || columns == 1;
        let growing: f32 = (0..columns)
            .filter(|column| grows(*column))
            .map(|column| wishes[column].whole)
            .sum();
        let extra = (room - whole) / growing.max(1.);
        return wishes
            .iter()
            .enumerate()
            .map(|(column, wish)| {
                if grows(column) {
                    wish.whole * (1. + extra)
                } else {
                    wish.whole
                }
            })
            .collect();
    }
    if least <= room {
        let part = (room - least) / (whole - least).max(1.);
        return wishes
            .iter()
            .map(|wish| (wish.whole - wish.least).mul_add(part, wish.least))
            .collect();
    }
    match overflowing {
        Overflowing::Scrolls => wishes
            .iter()
            .map(|wish| wish.whole.min(theme.px(WRAP_WIDE_TABLE)).max(wish.least))
            .collect(),
        Overflowing::Squeezes => wishes
            .iter()
            .map(|wish| wish.least * room / least)
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::ColumnAlign;

    fn widths(room: f32, overflowing: Overflowing) -> Vec<f32> {
        let table = Table::from_rows(
            vec![ColumnAlign::None; 4],
            vec![
                vec![
                    "Elemento".into(),
                    "Precio".into(),
                    "Cantidad".into(),
                    "Por persona".into(),
                ],
                vec![
                    "Pechuga de pollo sin hueso".into(),
                    "36".into(),
                    "8Kg".into(),
                    "2".into(),
                ],
            ],
        );
        column_widths(
            &table,
            &table.evaluate(),
            &EditorTheme::dark(),
            room,
            overflowing,
        )
    }

    #[test]
    fn columns_fill_the_room_they_have() {
        for room in [360., 480., 900.] {
            let widths = widths(room, Overflowing::Scrolls);
            let sum: f32 = widths.iter().sum();
            assert!((sum - room).abs() < 0.5, "{room}: {widths:?}");
            assert!(widths[0] > widths[1], "{widths:?}");
        }
    }

    #[test]
    fn a_table_too_wide_keeps_its_columns_readable() {
        let sliding = widths(200., Overflowing::Scrolls);
        assert!(
            sliding.iter().all(|width| *width >= MIN_COLUMN),
            "{sliding:?}"
        );
        assert!(sliding.iter().sum::<f32>() > 200.);
        let squeezed: f32 = widths(200., Overflowing::Squeezes).iter().sum();
        assert!((squeezed - 200.).abs() < 0.5);
    }
}
