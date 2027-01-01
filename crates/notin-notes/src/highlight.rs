//! Highlights of a note: the bar over a selection, and the name one takes
//! when something outside the note points at it.
//!
//! A highlight is plain formatting until a collection or another document
//! keeps it. Then it takes a name, written with it in the note, so it is
//! found again however its text or what is around it changes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use freya::prelude::*;
use freya_markdown_editor::document::{Document, Inline, MarkFamily, MarkKind, Rgba, TextTarget};
use freya_markdown_editor::prelude::{EditorController, Highlighter};
use notin_sdk::bookmark::SourceRef;
use notin_sdk::doc::DocId;
use notin_sdk::payload::Payload;
use notin_sdk::{BookmarkId, SelectionExtra, SelectionMenu, Ui, tr};
use notin_ui_kit::theme::palette;

use crate::anchor::NoteAnchor;
use crate::kind::KIND;

/// How long a selection rests before the bar shows, so it stays out of
/// the way while a finger still drags it.
const REST: Duration = Duration::from_millis(350);
/// Opacity of an ink over the page, for the text to read through it.
const INK_ALPHA: u8 = 110;

/// Text of a note about to be pointed at.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pending {
    name: String,
    target: TextTarget,
    range: Range<usize>,
    text: String,
}

thread_local! {
    /// What the bar of each note offers to keep; it gets its name when
    /// something keeps it.
    static PENDING: RefCell<HashMap<DocId, Pending>> = RefCell::new(HashMap::new());
}

/// Give the highlight the bar offered as `name` that name, in the note on
/// screen. Nothing happens when it has it already or its text changed.
#[cfg_attr(feature = "sismo", sismo::function("notes::keep_highlight"))]
pub(crate) fn keep(doc: DocId, name: &str) {
    let pending = PENDING.with(|pending| {
        pending
            .borrow()
            .get(&doc)
            .filter(|pending| pending.name == name)
            .cloned()
    });
    let (Some(pending), Some(controller)) = (pending, crate::face::open_editor(doc)) else {
        return;
    };
    let document = controller.document();
    let same = document
        .inline(pending.target)
        .is_some_and(|inline| plain(inline, &pending.range) == pending.text);
    if same && document.named_highlight(name).is_empty() {
        controller.mark_range(
            pending.target,
            pending.range,
            MarkKind::NamedHighlight(pending.name),
        );
    }
}

fn plain(inline: &Inline, range: &Range<usize>) -> String {
    inline.slice(range.clone()).plain_text()
}

/// `range` without the spaces at its ends.
fn trimmed(inline: &Inline, range: &Range<usize>) -> Range<usize> {
    let chosen = inline.slice(range.clone());
    let text = chosen.text();
    let units = |text: &str| text.chars().map(char::len_utf16).sum::<usize>();
    let lead = units(text) - units(text.trim_start());
    let start = range.start + lead;
    start..start + units(text.trim())
}

/// The highlight around `range`, when one covers all of it.
fn around(inline: &Inline, range: &Range<usize>) -> Option<(Range<usize>, MarkKind)> {
    inline
        .marks()
        .iter()
        .find(|mark| {
            mark.kind.family() == MarkFamily::Highlight
                && mark.range.start <= range.start
                && range.end <= mark.range.end
        })
        .map(|mark| (mark.range.clone(), mark.kind.clone()))
}

/// What the bar works on: the highlight under the selection, else the
/// selection. `None` for a caret outside any highlight.
fn offered(document: &Document, target: TextTarget, range: &Range<usize>) -> Option<Pending> {
    let inline = document.inline(target)?;
    let found = around(inline, range);
    let range = match &found {
        Some((whole, _)) => whole.clone(),
        None if range.is_empty() => return None,
        None => trimmed(inline, range),
    };
    if range.is_empty() {
        return None;
    }
    let text = plain(inline, &range);
    let name = match found {
        Some((_, MarkKind::NamedHighlight(name))) => name,
        _ => BookmarkId::new_v4().to_string(),
    };
    Some(Pending {
        name,
        target,
        range,
        text,
    })
}

fn ink_of(document: &Document, pending: &Pending) -> Option<[u8; 3]> {
    match document
        .inline(pending.target)?
        .find_mark(pending.range.clone(), MarkFamily::Background)?
    {
        MarkKind::Background(Rgba { r, g, b, .. }) => Some([*r, *g, *b]),
        _ => None,
    }
}

/// Paint `pending` with `ink`, keeping its name when it has one; `None`
/// takes the highlight away.
fn paint(controller: EditorController, pending: &Pending, ink: Option<[u8; 3]>) {
    let (target, range) = (pending.target, pending.range.clone());
    let Some([r, g, b]) = ink else {
        controller.unmark_range(
            target,
            range,
            &[MarkFamily::Highlight, MarkFamily::Background],
        );
        return;
    };
    let highlighted = controller
        .document()
        .inline(target)
        .is_some_and(|inline| around(inline, &range).is_some());
    if !highlighted {
        controller.mark_range(target, range.clone(), MarkKind::Highlight);
    }
    controller.mark_range(
        target,
        range,
        MarkKind::Background(Rgba::new(r, g, b, INK_ALPHA)),
    );
}

/// What the bar under a narrow page does with the selected text: the same
/// inks, and the rest of what [`menu`] offers behind its last button.
pub(crate) fn highlighter(
    controller: EditorController,
    doc: DocId,
    ui: &Ui,
) -> Option<Highlighter> {
    let selection = controller.selection()?;
    let document = controller.document();
    let pending = offered(&document, selection.target, &selection.range())?;
    let current = ink_of(&document, &pending).map(|[r, g, b]| Rgba::rgb(r, g, b));
    let inks = palette()
        .highlighters
        .iter()
        .map(|c| Rgba::rgb(c.r(), c.g(), c.b()))
        .collect();
    let (painted, shell) = (pending.clone(), Rc::clone(ui));
    let highlighter = Highlighter::new(inks, move |ink| {
        paint(controller, &painted, ink.map(|ink| [ink.r, ink.g, ink.b]));
    })
    .current(current)
    .on_more(move || {
        let at = controller
            .caret_area()
            .map_or((0.0, 0.0), |caret| (caret.min_x(), caret.min_y()));
        let menu = menu(controller, doc, &pending);
        PENDING.with(|all| all.borrow_mut().insert(doc, pending.clone()));
        shell.selection(SelectionMenu {
            at,
            sticky: false,
            ..menu
        });
    });
    Some(highlighter)
}

/// The bar for `pending`.
fn menu(controller: EditorController, doc: DocId, pending: &Pending) -> SelectionMenu {
    let inks = palette().highlighters.map(|c| [c.r(), c.g(), c.b()]);
    let ink = ink_of(&controller.document(), pending);
    let on_color: Rc<dyn Fn(Option<[u8; 3]>)> = {
        let pending = pending.clone();
        Rc::new(move |picked| {
            if controller.is_mounted() {
                paint(controller, &pending, picked.filter(|_| picked != ink));
            }
        })
    };
    SelectionMenu {
        at: (0.0, 0.0),
        active: ink.and_then(|ink| inks.iter().position(|c| *c == ink)),
        on_color,
        on_note: None,
        reference: Some(SourceRef::Plugin {
            plugin_id: KIND.to_owned(),
            item: doc.0,
            anchor: NoteAnchor::highlight(&pending.name).to_bytes(),
            selection: Some(pending.text.clone()),
        }),
        document: Some(doc),
        extra: name_value(controller).into_iter().collect(),
        caption: None,
        sticky: true,
        on_dismiss: Rc::new(|| {}),
    }
}

/// Gives a name to the number the bar works on, for formulas to use it.
fn name_value(controller: EditorController) -> Option<SelectionExtra> {
    controller.can_name_value().then(|| {
        (
            tr!("notes-name-value").into(),
            freya::icons::lucide::tag(),
            Rc::new(move || controller.name_value()) as Rc<dyn Fn()>,
        )
    })
}

/// Show the bar while text of `doc` is selected or the caret rests on a
/// highlight, unless it got there by typing, or never while `quiet`. A
/// hook: call it from the page's render.
pub(crate) fn use_bar(controller: EditorController, doc: DocId, ui: &Ui, quiet: Memo<bool>) {
    let showing = use_state(|| false);
    let mut waiting = use_state(|| None::<TaskHandle>);
    let mut seen = use_state(|| None::<(u64, Option<(TextTarget, Range<usize>)>)>);
    let shell = Rc::clone(ui);
    use_side_effect(move || {
        let selection = controller
            .selection()
            .map(|selection| (selection.target, selection.range()));
        let revision = controller.revision();
        let now = (revision, selection.clone());
        let before = seen.peek().clone();
        if before.as_ref() == Some(&now) {
            return;
        }
        let typed = before.is_some_and(|(earlier, _)| earlier != revision);
        seen.set(Some(now));
        if let Some(task) = waiting.write().take() {
            task.cancel();
        }
        let offer = selection
            .filter(|_| !typed && !*quiet.read())
            .and_then(|(target, range)| offered(&controller.document(), target, &range));
        let Some(pending) = offer else {
            hide(&shell, showing);
            return;
        };
        let shell = Rc::clone(&shell);
        let task = spawn(async move {
            async_io::Timer::after(REST).await;
            let menu = menu(controller, doc, &pending);
            PENDING.with(|all| all.borrow_mut().insert(doc, pending));
            let mut showing = showing;
            showing.set(true);
            shell.selection(menu);
        });
        waiting.set(Some(task));
    });
    let shell = Rc::clone(ui);
    use_drop(move || {
        if *showing.peek() {
            shell.close_selection();
        }
        PENDING.with(|all| all.borrow_mut().remove(&doc));
    });
}

fn hide(ui: &Ui, mut showing: State<bool>) {
    if *showing.peek() {
        showing.set(false);
        ui.close_selection();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(document: &Document) -> TextTarget {
        document.targets()[0]
    }

    #[test]
    fn the_bar_offers_the_whole_highlight_under_the_caret() {
        let document = Document::parse("uno ==dos tres== cuatro\n");
        let target = first(&document);
        assert_eq!(offered(&document, target, &(1..1)), None);
        let whole = offered(&document, target, &(6..6)).expect("a highlight");
        assert_eq!(whole.text, "dos tres");
        let chosen = offered(&document, target, &(0..4)).expect("a selection");
        assert_eq!(chosen.range, 0..3);
        assert_eq!(offered(&document, target, &(3..4)), None);
        assert_eq!(chosen.text, "uno");
    }

    #[test]
    fn a_named_highlight_keeps_its_name() {
        let document = Document::parse("uno <mark id=\"a1\">dos</mark> tres\n");
        let offer = offered(&document, first(&document), &(5..6)).expect("a highlight");
        assert_eq!((offer.name.as_str(), offer.text.as_str()), ("a1", "dos"));
    }
}
