//! A formula while it is written: characters, and the columns, values and
//! functions that go in and out whole.

use crate::document::{Expr, ExprError, Function, ValueRef};

/// Something the caret can be before or after.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Piece {
    Char(char),
    Column(String),
    Value(Box<ValueRef>),
    Function(Function),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Draft {
    pieces: Vec<Piece>,
    caret: usize,
}

impl Draft {
    /// The draft that writes `source` again.
    pub(super) fn read(source: &str) -> Self {
        let mut pieces = Vec::new();
        let mut rest = source;
        while let Some(ch) = rest.chars().next() {
            let whole = |open: char, close: char| {
                (ch == open)
                    .then(|| rest.find(close))
                    .flatten()
                    .map(|end| (&rest[1..end], &rest[end + 1..]))
            };
            if let Some((name, after)) = whole('[', ']') {
                pieces.push(Piece::Column(name.to_owned()));
                rest = after;
                continue;
            }
            if let Some((_, after)) = whole('{', '}') {
                let end = rest.len() - after.len();
                let value = Expr::parse(&rest[..end])
                    .ok()
                    .and_then(|expr| Some((*expr.values().first()?).clone()));
                pieces.extend(value.map(|value| Piece::Value(Box::new(value))));
                rest = after;
                continue;
            }
            let letters = rest
                .find(|ch: char| !ch.is_alphabetic())
                .unwrap_or(rest.len());
            if letters > 0
                && rest[letters..].trim_start().starts_with('(')
                && let Some(function) = Function::named(&rest[..letters])
            {
                pieces.push(Piece::Function(function));
                rest = &rest[letters..];
                continue;
            }
            if !ch.is_whitespace() {
                pieces.push(Piece::Char(ch));
            }
            rest = &rest[ch.len_utf8()..];
        }
        let caret = pieces.len();
        Self { pieces, caret }
    }

    pub(super) fn pieces(&self) -> &[Piece] {
        &self.pieces
    }

    pub(super) const fn caret(&self) -> usize {
        self.caret
    }

    pub(super) fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    pub(super) fn source(&self) -> String {
        self.pieces
            .iter()
            .map(|piece| match piece {
                Piece::Char(ch) => ch.to_string(),
                Piece::Column(name) => format!("[{name}]"),
                Piece::Value(value) => format!("{{{value}}}"),
                Piece::Function(function) => function.key().to_owned(),
            })
            .collect()
    }

    pub(super) fn expr(&self) -> Result<Expr, ExprError> {
        Expr::parse(&self.source())
    }

    pub(super) fn move_to(&mut self, caret: usize) {
        self.caret = caret.min(self.pieces.len());
    }

    pub(super) fn insert(&mut self, piece: Piece) {
        let opens = matches!(piece, Piece::Function(_));
        self.pieces.insert(self.caret, piece);
        self.caret += 1;
        if opens {
            self.pieces
                .splice(self.caret..self.caret, ['(', ')'].map(Piece::Char));
            self.caret += 1;
        }
    }

    /// Type `ch`, turning what it completes into one piece.
    pub(super) fn type_char(&mut self, ch: char) {
        if ch.is_whitespace() || ch.is_control() {
            return;
        }
        if ch == '(' {
            let word = self.word();
            if let Some(function) = Function::named(&word) {
                self.drop_word();
                self.insert(Piece::Function(function));
                return;
            }
        }
        // The parenthesis that closes itself is typed over.
        if ch == ')'
            && self.pieces.get(self.caret) == Some(&Piece::Char(')'))
            && self.open_calls() > 0
        {
            self.caret += 1;
            return;
        }
        self.insert(Piece::Char(ch));
        if matches!(ch, ']' | '}') {
            let before = self.pieces.len() - self.caret;
            let mut read = Self::read(&self.source());
            read.move_to(read.pieces.len().saturating_sub(before));
            *self = read;
        }
    }

    pub(super) fn type_text(&mut self, text: &str) {
        for ch in text.chars() {
            self.type_char(ch);
        }
    }

    /// The letters right before the caret.
    pub(super) fn word(&self) -> String {
        let start = self.word_start();
        self.pieces[start..self.caret]
            .iter()
            .filter_map(|piece| match piece {
                Piece::Char(ch) => Some(*ch),
                _ => None,
            })
            .collect()
    }

    fn word_start(&self) -> usize {
        self.pieces[..self.caret]
            .iter()
            .rposition(|piece| !matches!(piece, Piece::Char(ch) if ch.is_alphabetic()))
            .map_or(0, |at| at + 1)
    }

    pub(super) fn drop_word(&mut self) {
        let start = self.word_start();
        self.pieces.drain(start..self.caret);
        self.caret = start;
    }

    /// How many parentheses are open where the caret is.
    pub(super) fn open_calls(&self) -> usize {
        self.pieces[..self.caret]
            .iter()
            .fold(0, |open: usize, piece| match piece {
                Piece::Char('(') => open + 1,
                Piece::Char(')') => open.saturating_sub(1),
                _ => open,
            })
    }

    pub(super) fn backspace(&mut self) {
        if self.caret == 0 {
            return;
        }
        // A function goes with its parenthesis.
        let function = self.caret > 1
            && self.pieces[self.caret - 1] == Piece::Char('(')
            && matches!(self.pieces[self.caret - 2], Piece::Function(_));
        if function && self.pieces.get(self.caret) == Some(&Piece::Char(')')) {
            self.pieces.remove(self.caret);
        }
        let start = self.caret - if function { 2 } else { 1 };
        self.pieces.drain(start..self.caret);
        self.caret = start;
    }

    pub(super) fn delete(&mut self) {
        if self.caret < self.pieces.len() {
            self.pieces.remove(self.caret);
        }
    }

    /// Show its values as they were `found`; whether any looks different.
    pub(super) fn refresh(&mut self, found: &[ValueRef]) -> bool {
        let mut changed = false;
        for piece in &mut self.pieces {
            if let Piece::Value(value) = piece
                && let Some(now) = found.iter().find(|found| found.same_value(value))
                && (now.state != value.state || now.name != value.name)
            {
                value.state = now.state;
                value.name = now.name.clone();
                changed = true;
            }
        }
        changed
    }

    /// Put `value` in the place of the one that is gone or goes around in
    /// circles, if there is one.
    pub(super) fn replace_broken(&mut self, value: &ValueRef, broken: &ValueRef) -> bool {
        let Some(at) = self
            .pieces
            .iter()
            .position(|piece| matches!(piece, Piece::Value(old) if old.same_value(broken)))
        else {
            return false;
        };
        self.pieces[at] = Piece::Value(Box::new(value.clone()));
        self.caret = at + 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_becomes_pieces() {
        let mut draft = Draft::default();
        draft.type_text("suma([Costo];2,5)*3");
        assert_eq!(draft.pieces()[0], Piece::Function(Function::Sum));
        assert_eq!(draft.pieces()[2], Piece::Column("Costo".into()));
        assert_eq!(draft.source(), "sum([Costo];2,5)*3");
        assert!(draft.expr().is_ok());
        assert_eq!(Draft::read(&draft.source()), draft);
    }

    #[test]
    fn a_function_goes_out_whole() {
        let mut draft = Draft::default();
        draft.insert(Piece::Function(Function::Round));
        assert_eq!((draft.source().as_str(), draft.caret()), ("round()", 2));
        draft.backspace();
        assert!(draft.is_empty());
    }
}
