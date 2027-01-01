//! The field a formula is written in.

use freya::clipboard::Clipboard;
use freya::prelude::*;

use super::draft::{Draft, Piece};
use super::parts::soft;
use crate::document::ValueState;
use crate::theme::EditorTheme;

/// What the keys do that is not writing.
#[derive(Clone, PartialEq)]
pub(super) struct FieldKeys {
    /// Enter: the first suggestion, or done.
    pub(super) on_enter: EventHandler<()>,
}

/// The formula being written, with its caret. It is not a text field for
/// the platform, so no soft keyboard comes up for it.
#[derive(Clone, PartialEq)]
pub(super) struct FormulaField {
    pub(super) draft: State<Draft>,
    pub(super) theme: EditorTheme,
    pub(super) id: AccessibilityId,
    pub(super) keys: FieldKeys,
    /// For fingers.
    pub(super) big: bool,
}

/// An operator as people write it.
const fn shown(ch: char) -> char {
    match ch {
        '*' => '×',
        '/' => '÷',
        '-' => '−',
        ch => ch,
    }
}

const fn is_operator(ch: char) -> bool {
    matches!(
        ch,
        '+' | '-' | '−' | '*' | '×' | '/' | '÷' | '<' | '>' | '=' | '≤' | '≥' | '≠' | ';'
    )
}

impl FormulaField {
    fn piece(&self, at: usize, piece: &Piece) -> Element {
        let mut draft = self.draft;
        let colors = &self.theme.colors;
        let size = if self.big { 17. } else { 15. };
        let text = |text: String, color: Color| {
            label().font_size(size).max_lines(1).color(color).text(text)
        };
        let chip = |text: String, background: Color, color: Color| {
            rect()
                .padding((2., 8.))
                .margin((0., 1.))
                .corner_radius(6.)
                .background(background)
                .child(
                    label()
                        .font_size(size - 1.5)
                        .max_lines(1)
                        .text_overflow(TextOverflow::Ellipsis)
                        .color(color)
                        .text(text),
                )
        };
        let tall = if self.big { 28. } else { 26. };
        let drawn = match piece {
            Piece::Char(ch) => rect()
                .padding((0., if is_operator(*ch) { 4. } else { 0. }))
                .child(text(shown(*ch).to_string(), colors.popup_text)),
            Piece::Function(function) => rect().child(text(
                self.theme.labels.function(*function).to_owned(),
                colors.accent,
            )),
            Piece::Column(name) => chip(name.clone(), soft(colors), colors.popup_text),
            Piece::Value(value) => {
                let color = match value.state {
                    ValueState::Current | ValueState::Away => colors.accent,
                    ValueState::Gone | ValueState::Circular => colors.warning,
                };
                chip(
                    self.theme.labels.value_name(&value.name),
                    color.with_a(38),
                    color,
                )
            }
        };
        let id = self.id;
        let width = use_width();
        let measured = width.clone();
        drawn
            .key(at)
            .height(Size::px(tall))
            .main_align(Alignment::center())
            .cursor(CursorIcon::Text)
            .on_sized(move |event: Event<SizedEventData>| measured.set(at, event.area.width()))
            .on_press(move |event: Event<PressEventData>| {
                event.stop_propagation();
                let x = match event.data() {
                    PressEventData::Mouse(mouse) => mouse.element_location.x,
                    PressEventData::Touch(touch) => touch.element_location.x,
                    _ => 0.,
                };
                let after = x > f64::from(width.get(at) / 2.);
                draft.write().move_to(at + usize::from(after));
                id.request_focus();
            })
            .into_element()
    }
}

/// Widths of the pieces, known once they are laid out.
#[derive(Clone)]
struct Widths(std::rc::Rc<std::cell::RefCell<Vec<f32>>>);

impl Widths {
    fn set(&self, at: usize, width: f32) {
        let mut widths = self.0.borrow_mut();
        if widths.len() <= at {
            widths.resize(at + 1, 0.);
        }
        widths[at] = width;
    }

    fn get(&self, at: usize) -> f32 {
        self.0.borrow().get(at).copied().unwrap_or_default()
    }
}

fn use_width() -> Widths {
    try_consume_context::<Widths>().unwrap_or_else(|| Widths(std::rc::Rc::default()))
}

impl Component for FormulaField {
    fn render(&self) -> impl IntoElement {
        use_provide_context(|| Widths(std::rc::Rc::default()));
        let mut draft = self.draft;
        let id = self.id;
        let focus = use_focus(id);
        let focused = self.big || focus.read().is_focused();
        let colors = &self.theme.colors;
        let now = draft.read();
        let caret = || {
            rect()
                .key("caret")
                .height(Size::px(if self.big { 28. } else { 26. }))
                .main_align(Alignment::center())
                .child(
                    rect()
                        .width(Size::px(2.))
                        .height(Size::px(if self.big { 24. } else { 20. }))
                        .corner_radius(1.)
                        .background(if focused {
                            colors.accent
                        } else {
                            Color::TRANSPARENT
                        }),
                )
                .into_element()
        };
        let mut pieces: Vec<Element> = now
            .pieces()
            .iter()
            .enumerate()
            .map(|(at, piece)| self.piece(at, piece))
            .collect();
        pieces.insert(now.caret(), caret());
        let on_enter = self.keys.on_enter.clone();
        rect()
            .a11y_id(id)
            .a11y_focusable(true)
            .a11y_role(AccessibilityRole::Group)
            .a11y_alt(
                self.theme
                    .labels
                    .get(crate::labels::Label::Formula)
                    .to_owned(),
            )
            .width(Size::fill())
            .min_height(Size::px(if self.big { 48. } else { 40. }))
            .padding((if self.big { 10. } else { 7. }, 10.))
            .corner_radius(8.)
            .background(colors.code_background.with_a(120))
            .border(
                Border::new()
                    .width(1.)
                    .alignment(BorderAlignment::Inner)
                    .fill(if focused {
                        colors.accent
                    } else {
                        colors.border
                    }),
            )
            .cursor(CursorIcon::Text)
            .horizontal()
            .cross_align(Alignment::center())
            .content(Content::wrap_spacing(4.))
            .children(pieces)
            .on_press(move |event: Event<PressEventData>| {
                event.stop_propagation();
                let end = draft.peek().pieces().len();
                draft.write().move_to(end);
                id.request_focus();
            })
            .on_key_down(move |event: Event<KeyboardEventData>| {
                let command = event
                    .modifiers
                    .intersects(Modifiers::CONTROL | Modifiers::META);
                match &event.key {
                    Key::Named(NamedKey::Escape | NamedKey::Tab | NamedKey::BrowserBack) => return,
                    Key::Named(NamedKey::Enter) => on_enter.call(()),
                    Key::Named(NamedKey::Backspace) => draft.write().backspace(),
                    Key::Named(NamedKey::Delete) => draft.write().delete(),
                    Key::Named(NamedKey::ArrowLeft) => {
                        let at = draft.peek().caret().saturating_sub(1);
                        draft.write().move_to(at);
                    }
                    Key::Named(NamedKey::ArrowRight) => {
                        let at = draft.peek().caret() + 1;
                        draft.write().move_to(at);
                    }
                    Key::Named(NamedKey::Home) => draft.write().move_to(0),
                    Key::Named(NamedKey::End) => draft.write().move_to(usize::MAX),
                    Key::Character(text) if command => {
                        if text.eq_ignore_ascii_case("v")
                            && let Ok(text) = Clipboard::get()
                        {
                            draft.write().type_text(text.trim());
                        }
                    }
                    Key::Character(text) => draft.write().type_text(text),
                    Key::Named(_) => {}
                }
                event.stop_propagation();
            })
    }
}
