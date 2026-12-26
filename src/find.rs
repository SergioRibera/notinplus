//! Looking for words in the open document: the one bar every kind of
//! document shares. The bar only knows what is typed and what the face
//! answers; what matches, and going there, is the face's
//! ([`notin_plugin::find`]).

pub(crate) mod sheet;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use freya::prelude::*;
use notin_i18n::tr;
use notin_plugin::doc::DocId;
use notin_plugin::face::PaneKey;
use notin_plugin::find::{FindOutcome, FindReply, FindRequest, FindRow, FindStep};
use notin_plugin::services::HostServices;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Button, IconButton, ModalController, SearchField, Segmented, TapExt, Text, TextRole, tokens,
    width_class,
};

use crate::library::{PaneTab, ScratchId, TabTarget, ViewSlot};
use crate::plugins::host;
use crate::ui_mask::use_mask_slot;

const WIDTH: f32 = 420.0;
/// Tallest the list of results gets.
const LIST_HEIGHT: f32 = 320.0;
/// Wait after the last keystroke before searching.
const DEBOUNCE: Duration = Duration::from_millis(120);
/// Long enough for a press to be done with.
const AFTER_PRESS: Duration = Duration::from_millis(30);

/// The id a draft canvas goes by here: it is no document.
#[must_use]
pub(crate) fn scratch_doc(id: ScratchId) -> DocId {
    let mut bytes = *b"\0\0\0\0\0\0\0\0scratch\0";
    bytes[..8].copy_from_slice(&id.0.to_le_bytes());
    DocId(bytes)
}

/// Whether the document can be searched.
#[must_use]
pub(crate) fn offered(doc: DocId, pane: Option<PaneKey>) -> bool {
    host::finder(doc, pane).is_some()
}

/// Open the bar over the document.
pub(crate) fn open(doc: DocId, pane: Option<PaneKey>) {
    host::shell().open_find(doc, pane);
}

/// Open the bar over the document with `text` in it.
pub(crate) fn open_with(doc: DocId, pane: Option<PaneKey>, text: String) {
    *asked_for() = Some(text);
    open(doc, pane);
}

/// What the bar being opened starts with.
fn asked_for() -> MutexGuard<'static, Option<String>> {
    static ASKED_FOR: Mutex<Option<String>> = Mutex::new(None);
    ASKED_FOR.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The document a tab of a mesa shows, when it can be searched.
#[must_use]
pub(crate) fn in_tab(tab: &PaneTab, slot: ViewSlot) -> Option<(DocId, Option<PaneKey>)> {
    let (doc, pane) = match tab.target {
        TabTarget::Item(item) => (
            crate::plugins::content::doc_id(item),
            Some(crate::plugins::faces::pane_key(slot)),
        ),
        TabTarget::Scratch(id) => (scratch_doc(id), None),
        TabTarget::Annotation(_) => return None,
    };
    offered(doc, pane).then_some((doc, pane))
}

/// Opens the search over everything with what was typed; whoever has its
/// own (a mesa and its palette) or none of the library around provides it.
#[derive(Clone, PartialEq)]
pub(crate) enum Everywhere {
    Here(EventHandler<String>),
    /// From an opened file, in the window of the app: not there once that
    /// window is closed.
    InApp(EventHandler<String>),
}

impl Everywhere {
    fn reachable(&self) -> bool {
        match self {
            Self::Here(_) => true,
            Self::InApp(_) => crate::external_files::app_at_hand(),
        }
    }

    fn open(&self, typed: String) {
        let (Self::Here(open) | Self::InApp(open)) = self;
        open.call(typed);
    }
}

/// Let what is on screen as `doc` be searched, outside of a face: `on_find`
/// runs with what the reader does in the bar. A hook.
pub(crate) fn use_finder(doc: DocId, mut on_find: impl FnMut(FindRequest) + 'static) {
    use_hook(move || {
        let requests = host::shell().finds(doc, None);
        spawn(traced!("task::find::requests", async move {
            while let Ok(request) = requests.recv_async().await {
                on_find(request);
            }
        }));
    });
}

/// `face` with the find bar over it when asked for.
pub(crate) fn around(
    doc: DocId,
    pane: Option<PaneKey>,
    slot: Option<ViewSlot>,
    face: impl IntoElement,
) -> Element {
    rect()
        .width(Size::fill())
        .height(Size::fill())
        .content(Content::Flex)
        .child(face)
        .child(Layered { doc, pane, slot })
        .into_element()
}

/// Whether the pane at `slot` is the one in use; outside a mesa there is
/// only one.
#[must_use]
pub(crate) fn focused(slot: Option<ViewSlot>) -> bool {
    slot.is_none_or(|slot| {
        crate::state::LibraryView::get()
            .data()
            .and_then(|d| {
                d.workspace(slot.workspace)
                    .and_then(crate::screens::mesa::Focus::of)
            })
            .is_none_or(|focus| focus.pane == slot.pane)
    })
}

/// Listens for the bar being asked for and shows it.
#[derive(Clone, Copy, PartialEq)]
struct Layered {
    doc: DocId,
    pane: Option<PaneKey>,
    slot: Option<ViewSlot>,
}

impl Layered {
    /// Whether the keys are for this document: its pane is in use, and
    /// neither a sheet nor an opened file is over it.
    fn has_keys(self) -> bool {
        focused(self.slot)
            && ModalController::get().depth() == 0
            && !crate::external_files::covers(self.doc)
    }
}

impl Component for Layered {
    #[sismo::function("find::layer")]
    fn render(&self) -> impl IntoElement {
        let target = *self;
        let (doc, pane) = (self.doc, self.pane);
        let mut shown = use_state(|| false);
        // Counts the times it was asked for, to take the keyboard again.
        let mut asked = use_state(|| 0_u32);
        // What had the keyboard, to give it back.
        let mut before = use_state(|| None::<AccessibilityId>);
        use_hook(move || {
            let openings = host::find_openings(doc, pane);
            spawn(traced!("task::find::openings", async move {
                while openings.recv_async().await.is_ok() {
                    if !offered(doc, pane) {
                        continue;
                    }
                    if !*shown.peek() {
                        let now = *Platform::get()
                            .current_window()
                            .focused_accessibility_id
                            .peek();
                        before.set(Some(now));
                        shown.set(true);
                    }
                    let times = asked.peek().wrapping_add(1);
                    asked.set(times);
                }
            }));
        });
        let close = EventHandler::new(move |()| {
            if !*shown.peek() {
                return;
            }
            shown.set(false);
            let back = before.peek().to_owned();
            if let Some(back) = back {
                back.request_focus();
            }
        });
        rect()
            .position(Position::new_absolute().top(0.0).left(0.0).right(0.0))
            .layer(Layer::Overlay)
            .width(Size::fill())
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                let command = (e.modifiers.ctrl() || e.modifiers.meta())
                    && !e.modifiers.shift()
                    && !e.modifiers.alt();
                let asks =
                    command && matches!(&e.key, Key::Character(c) if c.eq_ignore_ascii_case("f"));
                if asks && target.has_keys() && offered(doc, pane) {
                    e.stop_propagation();
                    e.prevent_default();
                    open(doc, pane);
                }
            })
            .maybe_child(shown.read().then(|| FindBar {
                target: *self,
                asked,
                close,
            }))
    }
}

/// Asks the face, and tells its latest answer from the others.
#[derive(Clone)]
struct Line {
    target: Layered,
    answers: flume::Sender<(u64, FindReply)>,
    latest: Rc<Cell<u64>>,
}

impl Line {
    fn ask(&self, step: FindStep, query: String, scope: usize) {
        let id = self.latest.get().wrapping_add(1);
        self.latest.set(id);
        let request = FindRequest::new(step, query, scope, id, self.answers.clone());
        if let Some(face) = host::finder(self.target.doc, self.target.pane) {
            // Gone with the face, whose bar goes next.
            let _ = face.send(request);
        }
    }
}

/// What the bar keeps between presses.
#[derive(Clone)]
struct Search {
    line: Line,
    query: State<String>,
    scope: State<usize>,
    /// What the face was last asked for.
    sent: State<(String, usize)>,
    /// Whether the results are listed: once one is shown they make room.
    listing: State<bool>,
}

impl Search {
    /// Look for what is typed. `false` when that is what already shows.
    fn look(&self) -> bool {
        let now = (self.query.peek().clone(), *self.scope.peek());
        if *self.sent.peek() == now {
            return false;
        }
        let mut sent = self.sent;
        sent.set(now.clone());
        self.line.ask(FindStep::Typed, now.0, now.1);
        true
    }

    /// Look once typing stops.
    fn look_soon(&self, typed: String) {
        let mut listing = self.listing;
        listing.set_if_modified(true);
        let search = self.clone();
        spawn(traced!("task::find::typed", async move {
            async_io::Timer::after(DEBOUNCE).await;
            if *search.query.peek() == typed {
                search.look();
            }
        }));
    }

    fn step(&self, step: FindStep) {
        let mut listing = self.listing;
        // Typed and entered at once: that is the first match.
        if self.look() && step == FindStep::Next {
            return;
        }
        listing.set_if_modified(false);
        self.line
            .ask(step, self.query.peek().clone(), *self.scope.peek());
    }
}

#[derive(Clone)]
struct FindBar {
    target: Layered,
    asked: State<u32>,
    close: EventHandler<()>,
}

impl PartialEq for FindBar {
    fn eq(&self, other: &Self) -> bool {
        self.target == other.target && self.asked == other.asked
    }
}

impl FindBar {
    fn use_search() -> (State<String>, State<FindReply>, impl Fn(Layered) -> Search) {
        let query = use_state(String::new);
        let scope = use_state(|| 0_usize);
        let sent = use_state(|| (String::new(), 0_usize));
        let listing = use_state(|| true);
        let mut said = use_state(FindReply::default);
        let (answers, latest) = use_hook(|| {
            let (tx, rx) = flume::unbounded::<(u64, FindReply)>();
            let latest = Rc::new(Cell::new(0_u64));
            let newest = Rc::clone(&latest);
            spawn(traced!("task::find::answers", async move {
                while let Ok((id, reply)) = rx.recv_async().await {
                    if id == newest.get() {
                        said.set_if_modified(reply);
                    }
                }
            }));
            (tx, latest)
        });
        (query, said, move |target| Search {
            line: Line {
                target,
                answers: answers.clone(),
                latest: Rc::clone(&latest),
            },
            query,
            scope,
            sent,
            listing,
        })
    }
}

impl Component for FindBar {
    #[sismo::function("find::bar")]
    fn render(&self) -> impl IntoElement {
        let (query, said, search) = Self::use_search();
        let search = search(self.target);
        let mask = use_mask_slot();
        let field = use_a11y();
        use_hook({
            let line = search.line.clone();
            move || line.ask(FindStep::Opened, String::new(), 0)
        });
        use_drop({
            let line = search.line.clone();
            move || line.ask(FindStep::Closed, String::new(), 0)
        });
        let asked = self.asked;
        use_side_effect({
            let search = search.clone();
            move || {
                if *asked.read() > 1 {
                    field.request_focus();
                }
                let text = asked_for().take();
                if let Some(text) = text {
                    let mut query = query;
                    query.set(text.clone());
                    search.look_soon(text);
                }
            }
        });
        let everywhere = use_hook(try_consume_context::<Everywhere>);

        let reply = said.read().clone();
        let typed = !query.read().trim().is_empty();
        let steps = matches!(reply.outcome, FindOutcome::Found { .. });
        let target = self.target;
        let close = self.close.clone();
        let (typing, entering) = (search.clone(), search.clone());
        let bar = rect()
            .width(Size::fill())
            .height(Size::px(48.0))
            .padding((0.0, 6.0))
            .horizontal()
            .content(Content::Flex)
            .cross_align(Alignment::Center)
            .spacing(2.0)
            .child(
                rect().width(Size::flex(1.0)).child(
                    SearchField::new(query, tr!("find-bar-hint"))
                        .height(36.0)
                        .auto_focus(true)
                        .a11y_id(field)
                        .on_change(move |text| typing.look_soon(text))
                        .on_submit(move |_| entering.step(FindStep::Next)),
                ),
            )
            .maybe_child(status(reply.outcome, typed).map(|text| {
                rect()
                    .padding((0.0, 6.0))
                    .child(Text::new(text).role(TextRole::Meta).color(palette().t2))
            }))
            .child(arrow(&search, field, FindStep::Previous, steps))
            .child(arrow(&search, field, FindStep::Next, steps))
            .child(
                IconButton::new(freya::icons::lucide::x(), tr!("find-bar-close"))
                    .size(tokens::size::BUTTON_SM)
                    .on_press({
                        let close = close.clone();
                        move |_: Event<PressEventData>| close.call(())
                    }),
            );
        let more = below(&search, &reply, typed, everywhere, &close);
        let floating = crate::ink::floating()
            .width(if width_class().is_compact() {
                Size::fill()
            } else {
                Size::px(WIDTH)
            })
            .max_width(Size::percent(100.0))
            .corner_radius(tokens::radius::LG)
            .on_sized(move |e: Event<SizedEventData>| {
                // The pen writes in the window of the app alone.
                if !crate::external_files::in_own_window(target.doc) {
                    mask.publish(e.area);
                }
            })
            .on_pointer_down(|e: Event<PointerEventData>| e.stop_propagation())
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                if e.key == Key::Named(NamedKey::Escape) && target.has_keys() {
                    e.stop_propagation();
                    close.call(());
                }
            })
            .child(bar)
            .maybe_child(more);
        // Clear of the zoom of a canvas on a phone.
        rect()
            .width(Size::fill())
            .cross_align(Alignment::Center)
            .padding(if width_class().is_compact() {
                (56.0, 12.0, 0.0, 12.0)
            } else {
                (12.0, 12.0, 0.0, 12.0)
            })
            .child(floating)
    }
}

/// What the bar says next to the field.
fn status(outcome: FindOutcome, typed: bool) -> Option<String> {
    match outcome {
        FindOutcome::Found { at, count } if typed => Some(at.map_or_else(
            || tr!("find-bar-total", "count" => count),
            |at| tr!("find-bar-count", "at" => at + 1, "count" => count),
        )),
        FindOutcome::Nothing if typed => Some(tr!("find-bar-none")),
        FindOutcome::Searching if typed => Some(tr!("find-bar-searching")),
        _ => None,
    }
}

/// The button to the next match or the one before.
fn arrow(search: &Search, field: AccessibilityId, step: FindStep, enabled: bool) -> IconButton {
    use freya::icons::lucide;
    let (icon, name) = if step == FindStep::Next {
        (lucide::chevron_down(), tr!("find-bar-next"))
    } else {
        (lucide::chevron_up(), tr!("find-bar-previous"))
    };
    let search = search.clone();
    IconButton::new(icon, name)
        .size(tokens::size::BUTTON_SM)
        .enabled(enabled)
        .on_press(move |e: Event<PressEventData>| {
            search.step(step.clone());
            // The field lets go on this very press: take it back after, but
            // for fingers, whose keyboard covers half the document.
            if matches!(e.data(), PressEventData::Mouse(_)) {
                spawn(async move {
                    async_io::Timer::after(AFTER_PRESS).await;
                    field.request_focus();
                });
            }
        })
}

/// What goes under the bar: where to look, results, a word on what can be
/// typed, or what to do when there is nothing.
fn below(
    search: &Search,
    reply: &FindReply,
    typed: bool,
    everywhere: Option<Everywhere>,
    close: &EventHandler<()>,
) -> Option<Rect> {
    let mut parts: Vec<Element> = Vec::new();
    let listing = *search.listing.read();
    if reply.scopes.len() > 1 && (listing || reply.outcome == FindOutcome::Nothing) {
        let search = search.clone();
        let chosen = *search.scope.read();
        parts.push(
            Segmented::new(reply.scopes.clone(), chosen)
                .full_width()
                .height(32.0)
                .on_select(move |chosen: usize| {
                    let (mut scope, mut listing) = (search.scope, search.listing);
                    scope.set_if_modified(chosen);
                    listing.set_if_modified(true);
                    search.look();
                })
                .into_element(),
        );
    }
    let textless = reply.outcome == FindOutcome::NoText;
    if textless {
        parts.push(
            Text::new(tr!("find-bar-no-text"))
                .role(TextRole::Hint)
                .into_element(),
        );
    } else if let Some(note) = reply.note.as_ref().filter(|_| listing) {
        parts.push(Text::new(note.clone()).role(TextRole::Hint).into_element());
    }
    let reachable = everywhere.as_ref().is_none_or(Everywhere::reachable);
    if typed && reachable && (textless || reply.outcome == FindOutcome::Nothing) {
        let (query, close) = (search.query, close.clone());
        parts.push(
            Button::new(tr!("find-bar-everywhere"))
                .tonal()
                .icon(freya::icons::lucide::search())
                .on_press(move |_| {
                    let typed = query.peek().trim().to_owned();
                    close.call(());
                    match &everywhere {
                        Some(everywhere) => everywhere.open(typed),
                        None => crate::screens::search::open(typed),
                    }
                })
                .into_element(),
        );
    }
    if listing && !reply.rows.is_empty() {
        parts.push(
            ScrollView::new()
                .width(Size::fill())
                .height(Size::auto())
                .max_height(Size::px(LIST_HEIGHT))
                .child(notin_ui_kit::ScrollContent::new(
                    rect().width(Size::fill()).spacing(2.0).children(
                        reply
                            .rows
                            .iter()
                            .enumerate()
                            .map(|(index, row)| result(search, index, row)),
                    ),
                ))
                .into_element(),
        );
    }
    (!parts.is_empty()).then(|| {
        rect()
            .width(Size::fill())
            .padding((2.0, 12.0, 12.0, 12.0))
            .spacing(8.0)
            .children(parts)
    })
}

/// One result; pressing it shows it in the document.
fn result(search: &Search, index: usize, row: &FindRow) -> Element {
    let p = palette();
    let search = search.clone();
    let snippet = (!row.snippet.is_empty()).then(|| {
        row.snippet.iter().fold(
            paragraph()
                .width(Size::fill())
                .font_size(tokens::text::BODY)
                .color(p.t2)
                .max_lines(3),
            |snippet, run| {
                snippet.span(if run.matched {
                    Span::new(run.text.clone())
                        .color(p.t1)
                        .font_weight(FontWeight::BOLD)
                } else {
                    Span::new(run.text.clone())
                })
            },
        )
    });
    rect()
        .key(index)
        .width(Size::fill())
        .padding((8.0, 4.0))
        .spacing(4.0)
        .corner_radius(tokens::radius::MD)
        .a11y_role(AccessibilityRole::Button)
        .a11y_alt(row.title.clone())
        .on_tap(move |_: Event<PressEventData>| search.step(FindStep::Picked(index)))
        .child(Text::new(row.title.clone()).role(TextRole::Strong))
        .maybe_child(snippet)
        .into_element()
}
