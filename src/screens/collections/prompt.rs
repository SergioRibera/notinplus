//! A sheet asking for one line of text: the name of a topic, why a piece
//! was kept, the phrase of a relation.

use std::rc::Rc;

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::{Button, ModalController, Sheet, SheetFooter, TextField};

/// What to ask for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub title: String,
    pub placeholder: String,
    pub initial: String,
    pub submit: String,
    /// Accept nothing as an answer (it takes a note away).
    pub allow_empty: bool,
}

#[derive(Clone)]
struct Line {
    text: State<String>,
    placeholder: String,
    run: Rc<dyn Fn()>,
}

impl PartialEq for Line {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text && self.placeholder == other.placeholder
    }
}

impl Component for Line {
    fn render(&self) -> impl IntoElement {
        let submit = Rc::clone(&self.run);
        TextField::new(self.text)
            .placeholder(self.placeholder.clone())
            .auto_focus(true)
            .max_len(400)
            .on_submit(move |_| submit())
    }
}

#[derive(Clone)]
struct Submit {
    text: State<String>,
    label: String,
    allow_empty: bool,
    run: Rc<dyn Fn()>,
}

impl PartialEq for Submit {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text && self.label == other.label
    }
}

impl Component for Submit {
    fn render(&self) -> impl IntoElement {
        let submit = Rc::clone(&self.run);
        let ready = self.allow_empty || !self.text.read().trim().is_empty();
        SheetFooter::new([
            Button::new(tr!("common-cancel"))
                .on_press(|_| ModalController::get().close())
                .into_element(),
            Button::new(self.label.clone())
                .primary()
                .enabled(ready)
                .on_press(move |_| submit())
                .into_element(),
        ])
    }
}

impl Prompt {
    /// Ask, over whatever is open. `answer` gets the trimmed text.
    #[sismo::function("collections::prompt")]
    pub fn open(self, answer: impl Fn(String) + 'static) {
        let text = State::create_in_scope(self.initial, ScopeId::ROOT);
        let allow_empty = self.allow_empty;
        let submit: Rc<dyn Fn()> = Rc::new(move || {
            let typed = text.peek().trim().to_owned();
            if typed.is_empty() && !allow_empty {
                return;
            }
            ModalController::get().close();
            answer(typed);
        });
        Sheet::titled(self.title)
            .width(420.0)
            .child(Line {
                text,
                placeholder: self.placeholder,
                run: Rc::clone(&submit),
            })
            .footer(Submit {
                text,
                label: self.submit,
                allow_empty,
                run: submit,
            })
            .push();
    }
}
