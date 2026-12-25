//! How a cited place goes in: asked where the caret is, once the place was
//! pasted or picked.

use std::cell::Cell;
use std::rc::Rc;

use freya::prelude::*;
use freya_markdown_editor::prelude::EditorController;
use notin_i18n::tr;
use notin_plugin::bookmark::SourceRef;
use notin_ui_kit::{Group, ListRow, ModalController, Popover, Text, TextRole, width_class};

use super::snapshot::{self, SnapshotSink};
use crate::cite::CiteForm;
use crate::references;
use crate::state::LibraryView;

/// Ask how `target` goes in where the caret of `controller` is. Closing
/// without choosing leaves the reference, what pasting a link always did.
#[sismo::function("editor::offer_forms")]
pub(super) fn offer(target: SourceRef, controller: EditorController, sink: SnapshotSink) {
    let forms = possible(&target, &sink);
    let at = controller.caret_area().unwrap_or_else(|| {
        let size = *Platform::get().current_window().root_size.peek();
        Area::new(
            (size.width / 2.0, size.height / 3.0).into(),
            (1.0, 1.0).into(),
        )
    });
    let chosen = Rc::new(Cell::new(CiteForm::Reference));
    Popover::new(
        at,
        Forms {
            forms,
            chosen: Rc::clone(&chosen),
        },
    )
    .width(300.0)
    .estimated_height(230.0)
    .sheet_title(tr!("editor-paste-as"))
    .open();
    ModalController::get().set_top_on_close(move || {
        // The menu may outlive its note.
        if controller.is_mounted() {
            insert(&target, chosen.get(), controller, &sink);
        }
    });
}

/// The ways `target` can go in now, the one to start with first: those of
/// its kind that have something to show, and a picture where the document
/// can keep one.
#[sismo::function("editor::possible_forms")]
pub(super) fn possible(target: &SourceRef, sink: &SnapshotSink) -> Vec<CiteForm> {
    let mut forms = CiteForm::offered(target);
    if !references::pictured(target) {
        let data = LibraryView::get().peek_data();
        // A page without text, an original that is not downloaded.
        if references::quote(target, data.as_deref()).is_none() {
            forms.retain(|form| *form == CiteForm::Reference);
        }
        // Whoever prefers copies finds them first.
        if !super::live_quotes() {
            forms.sort_by_key(|form| *form == CiteForm::Live);
            forms.sort_by_key(|form| *form != CiteForm::Copy);
        }
    }
    if sink.takes_pictures() && references::snapshots(target) {
        forms.push(CiteForm::Picture);
    }
    forms
}

/// Put `target` in as `form`.
#[sismo::function("editor::insert_form")]
pub(super) fn insert(
    target: &SourceRef,
    form: CiteForm,
    controller: EditorController,
    sink: &SnapshotSink,
) {
    references::pin(target);
    match form {
        CiteForm::Picture => snapshot::insert(target.clone(), sink, controller),
        CiteForm::Live | CiteForm::Copy => {
            if let Some(markdown) = form.markdown(target) {
                controller.insert_markdown(&markdown);
            }
        }
        CiteForm::Reference => {
            let data = LibraryView::get().peek_data();
            let shown = references::display(target, data.as_deref());
            match target {
                SourceRef::External { url } => controller.insert_link(&shown.label, url),
                _ => controller.insert_embed(&shown.label, &target.to_url()),
            }
        }
    }
}

/// The choices, with the first one ready for Enter.
#[derive(Clone)]
struct Forms {
    forms: Vec<CiteForm>,
    chosen: Rc<Cell<CiteForm>>,
}

impl PartialEq for Forms {
    fn eq(&self, other: &Self) -> bool {
        self.forms == other.forms && Rc::ptr_eq(&self.chosen, &other.chosen)
    }
}

impl Component for Forms {
    #[sismo::function("editor::forms")]
    fn render(&self) -> impl IntoElement {
        let mut lit = use_state(|| 0_usize);
        let id = use_a11y();
        let forms = self.forms.clone();
        let choose = {
            let chosen = Rc::clone(&self.chosen);
            move |form| {
                chosen.set(form);
                ModalController::get().close();
            }
        };
        let rows = forms.iter().enumerate().map(|(index, &form)| {
            let choose = choose.clone();
            ListRow::new(form.label(true))
                .key(index)
                .subtitle(form.hint(true))
                .icon(form.icon(true))
                .selected(*lit.read() == index)
                .on_press(move |_| choose(form))
                .into_element()
        });
        rect()
            .width(Size::fill())
            .padding(8.0)
            .spacing(8.0)
            // Keys go to the menu, not to the text behind it.
            .a11y_id(id)
            .a11y_auto_focus(true)
            .a11y_focusable(true)
            // On a phone it is the title of the sheet.
            .maybe_child(
                (!width_class().is_compact())
                    .then(|| Text::new(tr!("editor-paste-as")).role(TextRole::Meta)),
            )
            .child(Group::default().children(rows))
            .on_key_down(move |event: Event<KeyboardEventData>| {
                let last = forms.len().saturating_sub(1);
                let at = *lit.peek();
                match &event.key {
                    Key::Named(NamedKey::ArrowDown) => lit.set_if_modified((at + 1).min(last)),
                    Key::Named(NamedKey::ArrowUp) => lit.set_if_modified(at.saturating_sub(1)),
                    Key::Named(NamedKey::Enter) => {
                        if let Some(form) = forms.get(at) {
                            choose(*form);
                        }
                    }
                    _ => return,
                }
                event.stop_propagation();
            })
    }
}
