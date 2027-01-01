//! Numbers as people write them in cells, and the arithmetic behind
//! computed table columns and the inline calculator.

use std::cell::Cell;
use std::fmt;

use super::values::ValueRef;

/// A number read from text, keeping how it was written so results can be
/// shown the same way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Number {
    pub value: f64,
    /// Digits after the decimal separator.
    pub decimals: usize,
    /// Whether the decimal separator was a comma.
    pub comma: bool,
}

impl Number {
    /// The number in `text`, if it is one: an optional sign, digits with
    /// `.` or `,` as decimal or thousands separators, and a currency sign
    /// or `%` around it. `1.250` and `1,250` read as thousands (a lone
    /// separator before exactly three digits), everything else as a
    /// decimal separator.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let trimmed = text
            .trim()
            .trim_matches(|ch: char| ch.is_whitespace() || is_unit(ch));
        let (negative, digits) = match trimmed.chars().next()? {
            '-' | '−' => (true, &trimmed[trimmed.chars().next()?.len_utf8()..]),
            '+' => (false, &trimmed[1..]),
            _ => (false, trimmed),
        };
        let digits = digits.trim_start();
        if digits.is_empty()
            || !digits
                .chars()
                .all(|ch| ch.is_ascii_digit() || matches!(ch, '.' | ','))
            || !digits.chars().any(|ch| ch.is_ascii_digit())
        {
            return None;
        }
        let dots = digits.matches('.').count();
        let commas = digits.matches(',').count();
        let decimal = match (dots, commas) {
            (1, 0) | (0, 1) => {
                let separator = if dots == 1 { '.' } else { ',' };
                let (whole, fraction) = digits.split_once(separator)?;
                let thousands = fraction.len() == 3 && !whole.is_empty() && whole != "0";
                (!thousands).then_some(separator)
            }
            (_, 0) | (0, _) => None,
            _ => digits
                .rfind(['.', ','])
                .and_then(|at| digits[at..].chars().next()),
        };
        let mut normalised = String::with_capacity(digits.len());
        for ch in digits.chars() {
            match ch {
                '.' | ',' if Some(ch) == decimal => normalised.push('.'),
                '.' | ',' => {}
                digit => normalised.push(digit),
            }
        }
        let value: f64 = normalised.parse().ok()?;
        let decimals = normalised
            .split_once('.')
            .map_or(0, |(_, fraction)| fraction.len());
        Some(Self {
            value: if negative { -value } else { value },
            decimals,
            comma: decimal == Some(','),
        })
    }

    /// The number in a table cell, which may name its unit or currency:
    /// `8Kg`, `9 lb`, `20 unidades`, `Bs 15` and `3 (cajas)` read as their
    /// number. A cell that holds more than one number (`7-10`, `36/6.5`)
    /// or starts with other words has none.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        if let Some(number) = Self::parse(text) {
            return Some(number);
        }
        let text = text.trim();
        let start = text.find(|ch: char| ch.is_ascii_digit())?;
        // A sign or a separator right before the digits belongs to them.
        let start = text[..start]
            .trim_end_matches(['-', '−', '+', '.', ','])
            .len();
        // `Bs. 15`: the dot ends the currency.
        let start = start
            + usize::from(is_currency(text[..start].trim()) && text[start..].starts_with(". "));
        let currency = text[..start].trim();
        if !currency.is_empty() && !is_currency(currency) {
            return None;
        }
        let amount = &text[start..];
        let end = amount
            .char_indices()
            .find(|(_, ch)| {
                !(ch.is_ascii_digit() || matches!(ch, '.' | ',' | '-' | '−' | '+' | ' '))
            })
            .map_or(amount.len(), |(at, _)| at);
        is_unit_text(amount[end..].trim())
            .then(|| Self::parse(&amount[..end]))
            .flatten()
    }

    /// A result of arithmetic over numbers with at most `decimals` digits:
    /// it keeps up to two when the value needs them, so `9 / 20` is `0.45`
    /// and not `0`.
    #[must_use]
    pub fn result(value: f64, decimals: usize, comma: bool) -> Self {
        let exact = |digits: &usize| {
            let scale = 10f64.powi(i32::try_from(*digits).unwrap_or(i32::MAX));
            let error = ((value * scale).round() / scale - value).abs();
            error <= value.abs().max(1.) * 1e-9
        };
        let most = decimals.max(2);
        Self {
            value,
            decimals: (decimals..=most).find(exact).unwrap_or(most),
            comma,
        }
    }

    /// `value` written with `decimals` digits and the chosen separator.
    #[must_use]
    pub fn format(value: f64, decimals: usize, comma: bool) -> String {
        let mut text = format!("{value:.decimals$}");
        if text.starts_with("-0") && text[1..].chars().all(|ch| ch == '0' || ch == '.') {
            text.remove(0);
        }
        if comma {
            text = text.replace('.', ",");
        }
        text
    }
}

impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&Self::format(self.value, self.decimals, self.comma))
    }
}

/// Signs people put around an amount that say nothing about its value.
const fn is_unit(ch: char) -> bool {
    matches!(ch, '$' | '€' | '£' | '¥' | '%' | '¢')
}

/// Whether `text` is how people write a currency before an amount.
fn is_currency(text: &str) -> bool {
    const CODES: [&str; 20] = [
        "bs", "s/", "us", "r", "c", "q", "l", "usd", "eur", "gbp", "bob", "ars", "clp", "cop",
        "mxn", "pen", "uyu", "pyg", "ves", "brl",
    ];
    let word = text.trim_matches(|ch: char| ch.is_whitespace() || ch == '.' || is_unit(ch));
    word.is_empty() || CODES.contains(&word.to_lowercase().as_str())
}

/// Whether `text` can follow an amount as its unit: words with no other
/// number, but for the exponent of `m2` and `cm3`.
fn is_unit_text(text: &str) -> bool {
    let mut previous = ' ';
    let mut chars = text.chars().peekable();
    if !chars
        .peek()
        .is_none_or(|ch| ch.is_alphabetic() || matches!(ch, '(' | '°' | '"' | '\'') || is_unit(*ch))
    {
        return false;
    }
    while let Some(ch) = chars.next() {
        let exponent = matches!(ch, '2' | '3')
            && previous.is_alphabetic()
            && chars.peek().is_none_or(|next| !next.is_alphanumeric());
        if ch.is_ascii_digit() && !exponent {
            return false;
        }
        previous = ch;
    }
    true
}

/// How a column is named inside an expression.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ColumnRef {
    /// `[Header text]`.
    Header(String),
    /// `#n`, the n-th column counting from one.
    Index(usize),
}

impl fmt::Display for ColumnRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Header(name) => write!(f, "[{name}]"),
            Self::Index(index) => write!(f, "#{index}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Less,
    AtMost,
    Greater,
    AtLeast,
    Equal,
    Different,
}

impl Op {
    const fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Less => "<",
            Self::AtMost => "<=",
            Self::Greater => ">",
            Self::AtLeast => ">=",
            Self::Equal => "=",
            Self::Different => "!=",
        }
    }

    const fn precedence(self) -> u8 {
        match self {
            Self::Less
            | Self::AtMost
            | Self::Greater
            | Self::AtLeast
            | Self::Equal
            | Self::Different => 1,
            Self::Add | Self::Sub => 2,
            Self::Mul | Self::Div => 3,
        }
    }

    fn apply(self, left: f64, right: f64) -> Option<f64> {
        let value = match self {
            Self::Add => left + right,
            Self::Sub => left - right,
            Self::Mul => left * right,
            Self::Div => {
                if right == 0. {
                    return None;
                }
                left / right
            }
            Self::Less => truth(left < right),
            Self::AtMost => truth(left <= right),
            Self::Greater => truth(left > right),
            Self::AtLeast => truth(left >= right),
            Self::Equal => truth(same(left, right)),
            Self::Different => truth(!same(left, right)),
        };
        value.is_finite().then_some(value)
    }
}

/// What a comparison is worth.
fn truth(holds: bool) -> f64 {
    f64::from(u8::from(holds))
}

/// Whether two results are the same number, sums of cents included.
fn same(left: f64, right: f64) -> bool {
    (left - right).abs() <= left.abs().max(right.abs()).max(1.) * 1e-9
}

/// What a formula can call by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Function {
    Sum,
    Average,
    Min,
    Max,
    /// How many of its values are numbers.
    Count,
    /// `round(value)` or `round(value; decimals)`.
    Round,
    /// `percent(part; total)`.
    Percent,
    /// `if(condition; then; otherwise)`.
    If,
}

impl Function {
    pub const ALL: [Self; 8] = [
        Self::Sum,
        Self::Average,
        Self::Min,
        Self::Max,
        Self::Count,
        Self::Round,
        Self::Percent,
        Self::If,
    ];

    /// Name in a stored formula.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Average => "average",
            Self::Min => "min",
            Self::Max => "max",
            Self::Count => "count",
            Self::Round => "round",
            Self::Percent => "percent",
            Self::If => "if",
        }
    }

    /// The function people call `name`, in any language the app speaks.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Some(match name.to_lowercase().as_str() {
            "sum" | "suma" | "sumar" => Self::Sum,
            "average" | "avg" | "mean" | "promedio" | "media" => Self::Average,
            "min" | "minimum" | "mínimo" | "minimo" => Self::Min,
            "max" | "maximum" | "máximo" | "maximo" => Self::Max,
            "count" | "cantidad" | "contar" => Self::Count,
            "round" | "redondear" | "redondeo" => Self::Round,
            "percent" | "percentage" | "porcentaje" => Self::Percent,
            "if" | "si" | "sí" => Self::If,
            _ => return None,
        })
    }

    /// How many values it takes.
    const fn takes(self, count: usize) -> bool {
        match self {
            Self::Sum | Self::Average | Self::Min | Self::Max | Self::Count => count >= 1,
            Self::Round => count == 1 || count == 2,
            Self::Percent => count == 2,
            Self::If => count == 3,
        }
    }

    /// Whether a column given alone means all of its rows.
    const fn reads_columns(self) -> bool {
        matches!(
            self,
            Self::Sum | Self::Average | Self::Min | Self::Max | Self::Count
        )
    }

    /// The result over `values`, for the functions that read many.
    #[expect(
        clippy::cast_precision_loss,
        reason = "counts of cells are far below 2^52"
    )]
    fn over(self, values: &[f64]) -> Option<f64> {
        match self {
            Self::Sum => Some(values.iter().sum()),
            Self::Count => Some(values.len() as f64),
            Self::Average => {
                (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
            }
            Self::Min => values.iter().copied().min_by(f64::total_cmp),
            Self::Max => values.iter().copied().max_by(f64::total_cmp),
            Self::Round | Self::Percent | Self::If => None,
        }
    }
}

/// Where a formula finds the numbers of the table it is in.
pub trait Operands {
    /// The number of `column` in the row being calculated.
    fn cell(&self, column: &ColumnRef) -> Option<Number>;

    /// Every number of `column`; `None` when there is no such column.
    fn column(&self, column: &ColumnRef) -> Option<Vec<Number>>;
}

/// The operands of a formula with no table around it.
#[derive(Clone, Copy, Debug)]
pub struct NoTable;

impl Operands for NoTable {
    fn cell(&self, _column: &ColumnRef) -> Option<Number> {
        None
    }

    fn column(&self, _column: &ColumnRef) -> Option<Vec<Number>> {
        None
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Node {
    Number(f64),
    Column(ColumnRef),
    Value(Box<ValueRef>),
    Call(Function, Vec<Self>),
    Negate(Box<Self>),
    Binary(Box<Self>, Op, Box<Self>),
}

/// Arithmetic over numbers, columns, values from elsewhere and
/// [`Function`]s: `+ - * /`, comparisons, parentheses and a leading minus.
/// `×`, `÷` and `−` read as their ASCII operators.
#[derive(Clone, Debug, PartialEq)]
pub struct Expr(Node);

/// Why text is not an [`Expr`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExprError {
    Empty,
    /// A character with no place in an expression, with its char offset.
    Unexpected(char, usize),
    /// An operand or an operator is missing at the char offset.
    Incomplete(usize),
    UnclosedBracket,
    UnclosedParenthesis,
    /// A word that is not the name of a [`Function`].
    UnknownFunction(String),
    /// A function with fewer or more values than it takes.
    WrongArguments(Function),
    /// Braces that hold no [`ValueRef`].
    BadValue,
    /// Parentheses or signs nested past any formula anyone writes.
    TooDeep,
}

impl fmt::Display for ExprError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("the expression is empty"),
            Self::Unexpected(ch, at) => write!(f, "unexpected {ch:?} at {at}"),
            Self::Incomplete(at) => write!(f, "something is missing at {at}"),
            Self::UnclosedBracket => f.write_str("a column name is missing its closing ]"),
            Self::UnclosedParenthesis => f.write_str("a parenthesis is never closed"),
            Self::UnknownFunction(name) => write!(f, "there is no function called {name:?}"),
            Self::WrongArguments(function) => {
                write!(f, "{} does not take that many values", function.key())
            }
            Self::BadValue => f.write_str("a value from elsewhere cannot be read"),
            Self::TooDeep => f.write_str("the expression is nested too deep"),
        }
    }
}

impl std::error::Error for ExprError {}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Column(ColumnRef),
    Value(Box<ValueRef>),
    Function(Function),
    Op(Op),
    Open,
    Close,
    /// Between the values of a function.
    Separator,
}

struct Lexer<'a> {
    chars: std::iter::Peekable<std::str::CharIndices<'a>>,
    source: &'a str,
    /// Whether the last token can end an operand, so a comma after it
    /// separates values instead of starting a number.
    after_operand: bool,
}

impl Lexer<'_> {
    fn token(&mut self) -> Result<Option<(Token, usize)>, ExprError> {
        let token = self.next_token()?;
        self.after_operand = matches!(
            token,
            Some((
                Token::Number(_) | Token::Column(_) | Token::Value(_) | Token::Close,
                _
            ))
        );
        Ok(token)
    }

    /// Whether the char at byte `at` is a digit.
    fn is_digit(&self, at: usize) -> bool {
        self.source
            .as_bytes()
            .get(at)
            .is_some_and(u8::is_ascii_digit)
    }

    fn take(&mut self, expected: char) -> bool {
        self.chars.next_if(|(_, ch)| *ch == expected).is_some()
    }

    #[allow(clippy::too_many_lines, reason = "one arm per token kind")]
    fn next_token(&mut self) -> Result<Option<(Token, usize)>, ExprError> {
        while let Some((at, ch)) = self.chars.next() {
            let token = match ch {
                ch if ch.is_whitespace() => continue,
                '+' => Token::Op(Op::Add),
                '-' | '−' => Token::Op(Op::Sub),
                '*' | '×' | '·' => Token::Op(Op::Mul),
                '/' | '÷' => Token::Op(Op::Div),
                '(' => Token::Open,
                ')' => Token::Close,
                ';' => Token::Separator,
                ',' if self.after_operand || !self.is_digit(at + 1) => Token::Separator,
                '<' if self.take('=') => Token::Op(Op::AtMost),
                '<' if self.take('>') => Token::Op(Op::Different),
                '<' => Token::Op(Op::Less),
                '>' if self.take('=') => Token::Op(Op::AtLeast),
                '>' => Token::Op(Op::Greater),
                '≤' => Token::Op(Op::AtMost),
                '≥' => Token::Op(Op::AtLeast),
                '≠' => Token::Op(Op::Different),
                '!' if self.take('=') => Token::Op(Op::Different),
                '=' => {
                    self.take('=');
                    Token::Op(Op::Equal)
                }
                '{' => {
                    let end = self
                        .chars
                        .by_ref()
                        .find_map(|(index, ch)| (ch == '}').then_some(index))
                        .ok_or(ExprError::BadValue)?;
                    let value =
                        ValueRef::parse(&self.source[at + 1..end]).ok_or(ExprError::BadValue)?;
                    Token::Value(Box::new(value))
                }
                ch if ch.is_alphabetic() => {
                    let mut name = String::from(ch);
                    while let Some((_, ch)) = self.chars.next_if(|(_, ch)| ch.is_alphanumeric()) {
                        name.push(ch);
                    }
                    Token::Function(Function::named(&name).ok_or(ExprError::UnknownFunction(name))?)
                }
                '[' => {
                    let start = at + 1;
                    let mut end = None;
                    for (index, ch) in self.chars.by_ref() {
                        if ch == ']' {
                            end = Some(index);
                            break;
                        }
                    }
                    let end = end.ok_or(ExprError::UnclosedBracket)?;
                    let name = self.source[start..end].trim();
                    if name.is_empty() {
                        return Err(ExprError::Incomplete(at));
                    }
                    Token::Column(ColumnRef::Header(name.to_owned()))
                }
                '#' => {
                    let mut digits = String::new();
                    while let Some((_, ch)) = self.chars.peek() {
                        if ch.is_ascii_digit() {
                            digits.push(*ch);
                            self.chars.next();
                        } else {
                            break;
                        }
                    }
                    let index: usize = digits
                        .parse()
                        .ok()
                        .filter(|index| *index > 0)
                        .ok_or(ExprError::Incomplete(at))?;
                    Token::Column(ColumnRef::Index(index))
                }
                ch if ch.is_ascii_digit() || ch == '.' || ch == ',' => {
                    let mut text = String::from(ch);
                    while let Some((index, ch)) = self.chars.peek().copied() {
                        let inside = ch.is_ascii_digit()
                            || ch == '.'
                            || (ch == ',' && self.is_digit(index + 1));
                        if !inside {
                            break;
                        }
                        text.push(ch);
                        self.chars.next();
                    }
                    let number = Number::parse(&text).ok_or(ExprError::Unexpected(ch, at))?;
                    Token::Number(number.value)
                }
                ch => return Err(ExprError::Unexpected(ch, at)),
            };
            return Ok(Some((token, at)));
        }
        Ok(None)
    }
}

struct Parser {
    tokens: Vec<(Token, usize)>,
    at: usize,
    end: usize,
    /// Operands open around the one being read.
    depth: usize,
}

/// Deepest operands are read inside one another.
const MAX_DEPTH: usize = 64;

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at).map(|(token, _)| token)
    }

    fn offset(&self) -> usize {
        self.tokens.get(self.at).map_or(self.end, |(_, at)| *at)
    }

    fn expression(&mut self, min_precedence: u8) -> Result<Node, ExprError> {
        let mut left = self.operand()?;
        while let Some(Token::Op(op)) = self.peek().cloned() {
            if op.precedence() < min_precedence {
                break;
            }
            self.at += 1;
            let right = self.expression(op.precedence() + 1)?;
            left = Node::Binary(Box::new(left), op, Box::new(right));
        }
        Ok(left)
    }

    fn operand(&mut self) -> Result<Node, ExprError> {
        if self.depth >= MAX_DEPTH {
            return Err(ExprError::TooDeep);
        }
        self.depth += 1;
        let node = self.read_operand();
        self.depth -= 1;
        node
    }

    fn read_operand(&mut self) -> Result<Node, ExprError> {
        let offset = self.offset();
        let Some(token) = self.peek().cloned() else {
            return Err(ExprError::Incomplete(offset));
        };
        self.at += 1;
        match token {
            Token::Number(value) => Ok(Node::Number(value)),
            Token::Column(column) => Ok(Node::Column(column)),
            Token::Op(Op::Sub) => Ok(Node::Negate(Box::new(self.operand()?))),
            Token::Op(Op::Add) => self.operand(),
            Token::Value(value) => Ok(Node::Value(value)),
            Token::Function(function) => self.call(function),
            Token::Open => {
                let inner = self.expression(1)?;
                if self.peek() != Some(&Token::Close) {
                    return Err(ExprError::UnclosedParenthesis);
                }
                self.at += 1;
                Ok(inner)
            }
            Token::Op(_) | Token::Close | Token::Separator => Err(ExprError::Incomplete(offset)),
        }
    }

    /// The values of `function`, in parentheses.
    fn call(&mut self, function: Function) -> Result<Node, ExprError> {
        if self.peek() != Some(&Token::Open) {
            return Err(ExprError::Incomplete(self.offset()));
        }
        self.at += 1;
        let mut values = vec![self.expression(1)?];
        while self.peek() == Some(&Token::Separator) {
            self.at += 1;
            values.push(self.expression(1)?);
        }
        if self.peek() != Some(&Token::Close) {
            return Err(ExprError::UnclosedParenthesis);
        }
        self.at += 1;
        if function.takes(values.len()) {
            Ok(Node::Call(function, values))
        } else {
            Err(ExprError::WrongArguments(function))
        }
    }
}

impl Node {
    fn visit<'n>(&'n self, seen: &mut dyn FnMut(&'n Self)) {
        seen(self);
        match self {
            Self::Number(_) | Self::Column(_) | Self::Value(_) => {}
            Self::Call(_, values) => values.iter().for_each(|value| value.visit(seen)),
            Self::Negate(inner) => inner.visit(seen),
            Self::Binary(left, _, right) => {
                left.visit(seen);
                right.visit(seen);
            }
        }
    }

    fn visit_mut(&mut self, seen: &mut dyn FnMut(&mut Self)) {
        seen(self);
        match self {
            Self::Number(_) | Self::Column(_) | Self::Value(_) => {}
            Self::Call(_, values) => values.iter_mut().for_each(|value| value.visit_mut(seen)),
            Self::Negate(inner) => inner.visit_mut(seen),
            Self::Binary(left, _, right) => {
                left.visit_mut(seen);
                right.visit_mut(seen);
            }
        }
    }
}

/// Digits `round` can keep.
fn whole_digits(value: f64) -> Option<usize> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "checked to be between 0 and 9"
    )]
    (0. ..=9.).contains(&value).then(|| value.round() as usize)
}

/// One calculation, remembering how the numbers it read were written.
struct Evaluation<'a> {
    operands: &'a dyn Operands,
    decimals: Cell<usize>,
    comma: Cell<bool>,
}

impl Evaluation<'_> {
    fn read(&self, number: Number) -> f64 {
        self.decimals.set(self.decimals.get().max(number.decimals));
        self.comma.set(self.comma.get() || number.comma);
        number.value
    }

    fn value(&self, node: &Node) -> Option<f64> {
        match node {
            Node::Number(value) => Some(*value),
            Node::Column(reference) => self.operands.cell(reference).map(|cell| self.read(cell)),
            Node::Value(value) => value.last.map(|number| self.read(number)),
            Node::Negate(inner) => self.value(inner).map(|value| -value),
            Node::Binary(left, op, right) => op.apply(self.value(left)?, self.value(right)?),
            Node::Call(function, values) => self.call(*function, values),
        }
    }

    fn call(&self, function: Function, values: &[Node]) -> Option<f64> {
        match (function, values) {
            (Function::If, [condition, then, otherwise]) => {
                let holds = self.value(condition)? != 0.;
                self.value(if holds { then } else { otherwise })
            }
            (Function::Percent, [part, total]) => {
                let share = Op::Div.apply(self.value(part)?, self.value(total)?)?;
                Some(share * 100.)
            }
            (Function::Round, [value, decimals @ ..]) => {
                let digits = match decimals.first() {
                    Some(decimals) => whole_digits(self.value(decimals)?)?,
                    None => 0,
                };
                let scale = 10f64.powi(i32::try_from(digits).ok()?);
                // Halves come slightly under what they are in binary.
                let scaled = self.value(value)? * scale;
                let nudged = (scaled.signum() * scaled.abs().max(1.)).mul_add(1e-12, scaled);
                Some(nudged.round() / scale)
            }
            (_, [Node::Column(reference)]) if function.reads_columns() => {
                let numbers: Vec<f64> = self
                    .operands
                    .column(reference)?
                    .into_iter()
                    .map(|number| self.read(number))
                    .collect();
                function.over(&numbers)
            }
            _ => {
                let numbers: Vec<Option<f64>> =
                    values.iter().map(|value| self.value(value)).collect();
                if function == Function::Count {
                    return function.over(&numbers.into_iter().flatten().collect::<Vec<_>>());
                }
                function.over(&numbers.into_iter().collect::<Option<Vec<_>>>()?)
            }
        }
    }
}

impl Expr {
    /// Parse `source`.
    ///
    /// # Errors
    ///
    /// When `source` is not an expression, saying where it stops being one.
    pub fn parse(source: &str) -> Result<Self, ExprError> {
        let mut lexer = Lexer {
            chars: source.char_indices().peekable(),
            source,
            after_operand: false,
        };
        let mut tokens = Vec::new();
        while let Some(token) = lexer.token()? {
            tokens.push(token);
        }
        if tokens.is_empty() {
            return Err(ExprError::Empty);
        }
        let mut parser = Parser {
            tokens,
            at: 0,
            end: source.chars().count(),
            depth: 0,
        };
        let node = parser.expression(1)?;
        match parser.peek() {
            None => Ok(Self(node)),
            Some(Token::Close) => Err(ExprError::Unexpected(')', parser.offset())),
            Some(_) => Err(ExprError::Incomplete(parser.offset())),
        }
    }

    /// The result with the columns taken from `operands`, written like
    /// them; `None` when a number is missing or a division hits zero.
    #[must_use]
    pub fn evaluate(&self, operands: &dyn Operands) -> Option<Number> {
        let evaluation = Evaluation {
            operands,
            decimals: Cell::new(0),
            comma: Cell::new(false),
        };
        let value = evaluation.value(&self.0)?;
        let comma = evaluation.comma.get();
        if let Node::Call(Function::Round, values) = &self.0 {
            let decimals = match values.get(1) {
                Some(decimals) => whole_digits(evaluation.value(decimals)?)?,
                None => 0,
            };
            return Some(Number {
                value,
                decimals,
                comma,
            });
        }
        Some(Number::result(value, evaluation.decimals.get(), comma))
    }

    /// The value with every column looked up through `column`; `None` when
    /// a column has no number or a division hits zero.
    #[must_use]
    pub fn eval(&self, column: &dyn Fn(&ColumnRef) -> Option<f64>) -> Option<f64> {
        struct Cells<'a>(&'a dyn Fn(&ColumnRef) -> Option<f64>);
        impl Operands for Cells<'_> {
            fn cell(&self, column: &ColumnRef) -> Option<Number> {
                (self.0)(column).map(|value| Number {
                    value,
                    decimals: 0,
                    comma: false,
                })
            }

            fn column(&self, column: &ColumnRef) -> Option<Vec<Number>> {
                self.cell(column).map(|number| vec![number])
            }
        }
        self.evaluate(&Cells(column)).map(|number| number.value)
    }

    /// Every column the expression reads, in order of first use.
    #[must_use]
    pub fn columns(&self) -> Vec<&ColumnRef> {
        let mut out = Vec::new();
        self.0.visit(&mut |node| {
            if let Node::Column(reference) = node
                && !out.contains(&reference)
            {
                out.push(reference);
            }
        });
        out
    }

    /// Every value the expression takes from elsewhere, in order.
    #[must_use]
    pub fn values(&self) -> Vec<&ValueRef> {
        let mut out = Vec::new();
        self.0.visit(&mut |node| {
            if let Node::Value(value) = node {
                out.push(&**value);
            }
        });
        out
    }

    /// Change the values taken from elsewhere in place.
    pub fn change_values(&mut self, change: &mut dyn FnMut(&mut ValueRef)) {
        self.0.visit_mut(&mut |node| {
            if let Node::Value(value) = node {
                change(value);
            }
        });
    }

    /// Point every use of column `from` at `to`.
    pub fn rename_column(&mut self, from: &ColumnRef, to: &ColumnRef) {
        self.change_columns(&|reference| (reference == from).then(|| to.clone()));
    }

    /// Replace every column reference `change` has another one for, all at
    /// once so columns can trade places.
    pub fn change_columns(&mut self, change: &impl Fn(&ColumnRef) -> Option<ColumnRef>) {
        self.0.visit_mut(&mut |node| {
            if let Node::Column(reference) = node
                && let Some(new) = change(reference)
            {
                *reference = new;
            }
        });
    }

    /// Whether the expression combines at least two values.
    #[must_use]
    pub const fn is_compound(&self) -> bool {
        matches!(self.0, Node::Binary(..))
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn write(node: &Node, parent: u8, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match node {
                Node::Number(value) => {
                    let text = value.to_string();
                    // Three decimals alone would read as thousands.
                    let pad = text
                        .split_once('.')
                        .is_some_and(|(_, fraction)| fraction.len() == 3);
                    write!(f, "{text}{}", if pad { "0" } else { "" })
                }
                Node::Column(reference) => write!(f, "{reference}"),
                Node::Value(value) => write!(f, "{{{value}}}"),
                Node::Call(function, values) => {
                    write!(f, "{}(", function.key())?;
                    for (index, value) in values.iter().enumerate() {
                        if index > 0 {
                            f.write_str("; ")?;
                        }
                        write(value, 0, f)?;
                    }
                    f.write_str(")")
                }
                Node::Negate(inner) => {
                    f.write_str("-")?;
                    write(inner, 4, f)
                }
                Node::Binary(left, op, right) => {
                    let wrap = op.precedence() < parent;
                    if wrap {
                        f.write_str("(")?;
                    }
                    write(left, op.precedence(), f)?;
                    write!(f, " {} ", op.symbol())?;
                    write(right, op.precedence() + 1, f)?;
                    if wrap {
                        f.write_str(")")?;
                    }
                    Ok(())
                }
            }
        }
        write(&self.0, 0, f)
    }
}

/// An arithmetic expression someone just finished typing: the text of one
/// line ends in it.
#[derive(Clone, Debug, PartialEq)]
pub struct TrailingCalculation {
    /// Byte offset of the expression in the line.
    pub start: usize,
    /// Byte offset right after the expression, before trailing spaces.
    pub end: usize,
    pub value: f64,
    /// The result written like the operands.
    pub result: String,
}

impl TrailingCalculation {
    /// The longest expression `line` ends with that combines at least two
    /// numbers, starting at a word boundary. `1 + 2` qualifies, `12` or
    /// `x1 + 2` do not.
    #[must_use]
    pub fn at_end_of(line: &str) -> Option<Self> {
        let allowed = |ch: char| {
            ch.is_ascii_digit()
                || ch.is_whitespace()
                || matches!(
                    ch,
                    '.' | ',' | '+' | '-' | '−' | '*' | '×' | '·' | '/' | '÷' | '(' | ')'
                )
        };
        let tail_start = line
            .char_indices()
            .rev()
            .take_while(|(_, ch)| allowed(*ch))
            .last()
            .map(|(at, _)| at)?;
        let candidates = line[tail_start..]
            .char_indices()
            .filter(|(_, ch)| !ch.is_whitespace())
            .map(|(at, _)| tail_start + at);
        for start in candidates {
            let source = &line[start..];
            let boundary = line[..start]
                .chars()
                .next_back()
                .is_none_or(|ch| !ch.is_alphanumeric());
            if !boundary {
                continue;
            }
            let Ok(expr) = Expr::parse(source) else {
                continue;
            };
            if !expr.is_compound() {
                continue;
            }
            let Some(value) = expr.eval(&|_| None) else {
                continue;
            };
            let numbers: Vec<Number> = source
                .split(|ch: char| !(ch.is_ascii_digit() || matches!(ch, '.' | ',')))
                .filter_map(Number::parse)
                .collect();
            let decimals = numbers.iter().map(|n| n.decimals).max().unwrap_or(0);
            let comma = numbers.iter().any(|n| n.comma);
            let result = Number::result(value, decimals, comma);
            return Some(Self {
                start,
                end: start + source.trim_end().len(),
                value,
                result: Number::format(value, result.decimals, comma),
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_separators_and_units() {
        let cases = [
            ("12", 12., 0, false),
            ("12.5", 12.5, 1, false),
            ("12,50", 12.5, 2, true),
            ("1.250", 1250., 0, false),
            ("1,250", 1250., 0, false),
            ("0.125", 0.125, 3, false),
            ("1.234.567", 1_234_567., 0, false),
            ("1.234,56", 1234.56, 2, true),
            ("1,234.56", 1234.56, 2, false),
            ("$ 20", 20., 0, false),
            ("20 €", 20., 0, false),
            ("-3", -3., 0, false),
            ("−3,5", -3.5, 1, true),
            ("15%", 15., 0, false),
        ];
        for (text, value, decimals, comma) in cases {
            let number = Number::parse(text).unwrap_or_else(|| panic!("{text}"));
            assert!((number.value - value).abs() < 1e-9, "{text}: {number:?}");
            assert_eq!((number.decimals, number.comma), (decimals, comma), "{text}");
        }
        for text in ["", "abc", "12 apples", "1-2", ".", "Bs"] {
            assert!(Number::parse(text).is_none(), "{text}");
        }
    }

    #[test]
    fn cells_read_with_their_unit() {
        let cases = [
            ("8Kg", 8.),
            ("9 lb", 9.),
            ("20u", 20.),
            ("2,5 kg", 2.5),
            ("1.250 g", 1250.),
            ("12 m2", 12.),
            ("3 (cajas)", 3.),
            ("Bs 15", 15.),
            ("Bs. 15,50", 15.5),
            ("US$ 20", 20.),
            ("-3 °C", -3.),
            ("20 USD", 20.),
        ];
        for (text, value) in cases {
            let number = Number::read(text).unwrap_or_else(|| panic!("{text}"));
            assert!((number.value - value).abs() < 1e-9, "{text}: {number:?}");
        }
        for text in [
            "",
            "Pepsi",
            "Lomo 1kg",
            "7-10",
            "36\\6.5",
            "1/2",
            "10:30",
            "8h30",
            "1 de 3",
            "2 3",
            "3lb (6 u)",
        ] {
            assert!(Number::read(text).is_none(), "{text}");
        }
    }

    #[test]
    fn results_keep_the_decimals_they_need() {
        let shown = |value, decimals| {
            let number = Number::result(value, decimals, false);
            Number::format(number.value, number.decimals, false)
        };
        assert_eq!(shown(9. / 20., 0), "0.45");
        assert_eq!(shown(728. / 20., 0), "36.4");
        assert_eq!(shown(1. / 3., 0), "0.33");
        assert_eq!(shown(40. / 20., 0), "2");
        assert_eq!(shown(0.1 + 0.2, 1), "0.3");
        assert_eq!(shown(1. / 3., 3), "0.333");
    }

    #[test]
    fn formatting_follows_the_inputs() {
        assert_eq!(Number::format(2.5, 2, true), "2,50");
        assert_eq!(Number::format(-0.0, 0, false), "0");
        assert_eq!(Number::format(1234.5, 1, false), "1234.5");
    }

    #[test]
    fn an_expression_nested_without_end_is_refused() {
        let deep = 100_000;
        let parens = format!("{}1{}", "(".repeat(deep), ")".repeat(deep));
        assert_eq!(Expr::parse(&parens), Err(ExprError::TooDeep));
        assert_eq!(Expr::parse(&"-".repeat(deep)), Err(ExprError::TooDeep));
        let fine = format!("{}1{}", "(".repeat(30), ")".repeat(30));
        assert!(Expr::parse(&fine).is_ok());
    }

    #[test]
    fn expressions_parse_and_print() {
        let expr = Expr::parse("[Costo] - [Presupuesto]").expect("parse");
        assert_eq!(expr.to_string(), "[Costo] - [Presupuesto]");
        let expr = Expr::parse("(#1 + 2) × 3 ÷ -4").expect("parse");
        assert_eq!(expr.to_string(), "(#1 + 2) * 3 / -4");
        let value = expr.eval(&|column| match column {
            ColumnRef::Index(1) => Some(2.),
            _ => None,
        });
        assert_eq!(value, Some(-3.));
        assert_eq!(Expr::parse("1 + ").unwrap_err(), ExprError::Incomplete(4));
        assert_eq!(
            Expr::parse("[Costo").unwrap_err(),
            ExprError::UnclosedBracket
        );
        assert_eq!(
            Expr::parse("1 ) 2").unwrap_err(),
            ExprError::Unexpected(')', 2)
        );
        assert_eq!(Expr::parse("").unwrap_err(), ExprError::Empty);
    }

    #[test]
    fn renaming_columns_rewrites_the_source() {
        let mut expr = Expr::parse("[A] * 2 + [A]").expect("parse");
        expr.rename_column(
            &ColumnRef::Header("A".into()),
            &ColumnRef::Header("B".into()),
        );
        assert_eq!(expr.to_string(), "[B] * 2 + [B]");
        assert_eq!(expr.columns(), vec![&ColumnRef::Header("B".into())]);
    }

    #[test]
    fn a_line_ending_in_arithmetic_is_a_calculation() {
        let calc = TrailingCalculation::at_end_of("Total: 123 + 87 ").expect("calc");
        assert_eq!((calc.start, calc.end, calc.result.as_str()), (7, 15, "210"));
        let calc = TrailingCalculation::at_end_of("10 / 4").expect("calc");
        assert_eq!(calc.result, "2.5");
        let calc = TrailingCalculation::at_end_of("2,5 * 4").expect("calc");
        assert_eq!(calc.result, "10,0");
        let calc = TrailingCalculation::at_end_of("x = (1 + 2) * 3").expect("calc");
        assert_eq!((calc.start, calc.result.as_str()), (4, "9"));
        for line in ["123", "1 +", "x1 + 2", "", "3 / 0", "hello 2024"] {
            assert!(TrailingCalculation::at_end_of(line).is_none(), "{line}");
        }
    }
}
