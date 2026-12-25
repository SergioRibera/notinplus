//! «Citar»: the shell's menu to cite a place from inside a document, the
//! same for every kind. Plugins open it through
//! [`notin_plugin::ui::HostUi::cite`].
//!
//! It picks how the place goes in (a live quote, a reference chip or a
//! fixed copy of its text) and copies that markdown; pasting it in a note
//! or a canvas box is what inserts it, so it works wherever the reader is.

use freya::prelude::*;
use notin_i18n::tr;
use notin_plugin::bookmark::SourceRef;
use notin_ui_kit::{Button, ListRow, ModalController, Popover, Toast, ToastTone, Toasts};

use crate::references;
use crate::state::LibraryView;

/// How a cited place goes into the document it is pasted in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CiteForm {
    /// A quote that keeps showing what the place holds.
    Live,
    /// A chip linking to the place.
    Reference,
    /// The place's text as it is now, to edit freely.
    Copy,
    /// A picture of the place as it is now.
    Picture,
}

impl CiteForm {
    /// The forms `target` offers, the one to start with first.
    #[must_use]
    pub fn offered(target: &SourceRef) -> Vec<Self> {
        let kind = match target {
            SourceRef::Plugin { plugin_id, .. } => crate::plugins::kind(plugin_id),
            SourceRef::Canvas { .. } | SourceRef::External { .. } => None,
        };
        match kind {
            // A picture needs a document to keep it: only pasting offers it.
            Some(_) if references::pictured(target) => vec![Self::Live, Self::Reference],
            Some(kind) if kind.quotes() && kind.quotes_live() => {
                vec![Self::Live, Self::Reference, Self::Copy]
            }
            Some(kind) if kind.quotes() => vec![Self::Copy, Self::Reference],
            _ => vec![Self::Reference],
        }
    }

    /// The markdown that puts `target` in a document this way; `None` when
    /// the place has nothing to quote any more.
    #[must_use]
    #[sismo::function("cite::markdown")]
    pub fn markdown(self, target: &SourceRef) -> Option<String> {
        let data = LibraryView::get().data();
        match self {
            Self::Reference => {
                let shown = references::display(target, data.as_deref());
                Some(references::chip_markdown(&shown.label, target))
            }
            Self::Live if references::pictured(target) => {
                let shown = references::display(target, data.as_deref());
                let name = notin_plugin::kind::Quote::new(shown.label.clone(), shown.label);
                (!shown.broken).then(|| references::live_quote_markdown(&name, target))
            }
            Self::Picture => None,
            Self::Live => references::quote(target, data.as_deref())
                .map(|quote| references::live_quote_markdown(&quote, target)),
            Self::Copy => references::quote(target, data.as_deref())
                .map(|quote| references::quote_markdown(&quote, target)),
        }
    }

    /// What it is called; `pictured` places show a drawing, not a text.
    pub(crate) fn label(self, pictured: bool) -> String {
        match self {
            Self::Live if pictured => tr!("cite-crop"),
            Self::Live => tr!("cite-live"),
            Self::Picture => tr!("cite-picture"),
            Self::Reference if pictured => tr!("cite-name"),
            Self::Reference => tr!("cite-reference"),
            Self::Copy => tr!("cite-copy"),
        }
    }

    pub(crate) fn hint(self, pictured: bool) -> String {
        match self {
            Self::Live if pictured => tr!("cite-crop-hint"),
            Self::Live => tr!("cite-live-hint"),
            Self::Picture => tr!("cite-picture-hint"),
            Self::Reference if pictured => tr!("cite-name-hint"),
            Self::Reference => tr!("cite-reference-hint"),
            Self::Copy => tr!("cite-copy-hint"),
        }
    }

    pub(crate) fn icon(self, pictured: bool) -> Bytes {
        use freya::icons::lucide;
        match self {
            Self::Live if pictured => lucide::scan(),
            Self::Picture => lucide::image(),
            Self::Reference if pictured => lucide::quote(),
            Self::Live => lucide::quote(),
            Self::Reference => lucide::link(),
            Self::Copy => lucide::icon_type(),
        }
    }
}

/// Open the menu for `target`, pointing at `at` (window coordinates).
#[sismo::function("cite::open")]
pub fn open(target: SourceRef, at: Area) {
    let title = {
        let data = LibraryView::get().data();
        references::display(&target, data.as_deref()).label
    };
    Popover::new(at, CiteMenu { target })
        .width(320.0)
        .sheet_title(tr!("cite-title", "what" => title))
        .open();
}

/// Copy `target` cited as `form`, and say so. `false` when there was
/// nothing to copy.
#[sismo::function("cite::copy")]
pub fn copy(target: &SourceRef, form: CiteForm) -> bool {
    let Some(markdown) = form.markdown(target) else {
        Toasts::get().show(Toast::new(tr!("cite-gone")).tone(ToastTone::Error));
        return false;
    };
    copy_markdown(target, markdown)
}

/// Copy `markdown`, which cites `target`, and say so.
#[sismo::function("cite::copy_markdown")]
pub fn copy_markdown(target: &SourceRef, markdown: String) -> bool {
    crate::references::pin(target);
    let copied = crate::ink::clipboard::system::set_text(markdown);
    let toast = if copied {
        Toast::new(tr!("cite-copied")).tone(ToastTone::Done)
    } else {
        Toast::new(tr!("cite-copy-failed")).tone(ToastTone::Error)
    };
    Toasts::get().show(toast);
    copied
}

#[derive(Clone, PartialEq)]
struct CiteMenu {
    target: SourceRef,
}

impl Component for CiteMenu {
    #[sismo::function("cite::menu")]
    fn render(&self) -> impl IntoElement {
        let forms = CiteForm::offered(&self.target);
        let first = forms.first().copied().unwrap_or(CiteForm::Reference);
        let picked = use_state(|| first);
        let pictured = references::pictured(&self.target);
        let rows: Vec<Element> = forms
            .into_iter()
            .map(|form| {
                let mut picked = picked;
                ListRow::new(form.label(pictured))
                    .subtitle(form.hint(pictured))
                    .icon(form.icon(pictured))
                    .selected(*picked.read() == form)
                    .on_press(move |_| picked.set(form))
                    .into_element()
            })
            .collect();
        let target = self.target.clone();
        rect()
            .width(Size::fill())
            .padding(8.)
            .spacing(10.)
            .child(notin_ui_kit::Group::default().children(rows))
            .child(
                rect().width(Size::fill()).child(
                    Button::new(tr!("cite-copy-button"))
                        .primary()
                        .icon(freya::icons::lucide::copy())
                        .on_press(move |_| {
                            if copy(&target, *picked.peek()) {
                                ModalController::get().close();
                            }
                        }),
                ),
            )
            .child(
                label()
                    .width(Size::fill())
                    .font_size(notin_ui_kit::tokens::text::META)
                    .color(notin_ui_kit::palette().t3)
                    .text(tr!("cite-paste-hint")),
            )
    }
}
