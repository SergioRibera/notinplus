//! The bar that looks for words on the canvas.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{IconButton, SearchField, Text, TextRole, tokens, width_class};

use super::floating;
use crate::canvas::{Board, Found, glide, lock};
use crate::ui_mask::use_mask_slot;

const WIDTH: f32 = 420.0;
/// Long enough for a press to be done with.
const AFTER_PRESS: Duration = Duration::from_millis(30);

/// What on `board` says `query`.
#[sismo::function("ink::find")]
fn search(board: &Arc<Mutex<Board>>, query: &str) -> Vec<Found> {
    let needle = notin_plugin::fold(query.trim());
    if needle.is_empty() {
        return Vec::new();
    }
    // Read the words out of the lock: there may be many.
    let words = lock(board).words();
    words
        .into_iter()
        .filter(|(_, markdown)| {
            crate::collections::live::said(markdown)
                .iter()
                .any(|line| notin_plugin::fold(line).contains(&needle))
        })
        .map(|(found, _)| found)
        .collect()
}

/// Show `found` on `board`.
fn go(board: &Arc<Mutex<Board>>, found: Option<Found>) {
    let view = {
        let mut board = lock(board);
        board.mark_found(found);
        let view = found.and_then(|found| board.view_on_found(found));
        drop(board);
        view
    };
    if let Some(view) = view {
        glide(board, view);
    }
}

#[derive(Clone)]
pub(super) struct FindBar {
    pub(super) board: Arc<Mutex<Board>>,
    pub(super) open: State<bool>,
}

impl PartialEq for FindBar {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.board, &other.board) && self.open == other.open
    }
}

impl Component for FindBar {
    #[sismo::function("ink::find_render")]
    fn render(&self) -> impl IntoElement {
        let query = use_state(String::new);
        // Everything that matches, and which one shows.
        let mut hits = use_state(Vec::<Found>::new);
        let mut at = use_state(|| 0_usize);
        let mask = use_mask_slot();
        let field = use_a11y();
        let gone = Arc::clone(&self.board);
        use_drop(move || lock(&gone).mark_found(None));

        let board = Arc::clone(&self.board);
        let typed = move |text: String| {
            let found = search(&board, &text);
            go(&board, found.first().copied());
            hits.set(found);
            at.set_if_modified(0);
        };
        let board = Arc::clone(&self.board);
        // The canvas may have changed since: look again, and go on from what
        // showed.
        let step = move |forward: bool| {
            let shown = hits.peek().get(*at.peek()).copied();
            let index = *at.peek();
            let text = query.peek().clone();
            let found = search(&board, &text);
            let count = found.len();
            let next = if count == 0 {
                0
            } else {
                match found.iter().position(|hit| Some(*hit) == shown) {
                    Some(now) if forward => (now + 1) % count,
                    Some(now) => (now + count - 1) % count,
                    None => index.min(count - 1),
                }
            };
            go(&board, found.get(next).copied());
            hits.set_if_modified(found);
            at.set_if_modified(next);
        };
        let mut open = self.open;
        let count = hits.read().len();
        let shown = (!query.read().trim().is_empty()).then(|| {
            if count == 0 {
                tr!("ink-find-none")
            } else {
                tr!("ink-find-count", "at" => *at.read() + 1, "count" => count)
            }
        });
        let arrow = |icon: Bytes, name: String, forward: bool| {
            let step = step.clone();
            IconButton::new(icon, name)
                .size(tokens::size::BUTTON_SM)
                .enabled(count > 0)
                .on_press(move |e: Event<PressEventData>| {
                    step.clone()(forward);
                    // The field lets go on this very press: take it back
                    // after, but for fingers, whose keyboard covers half the
                    // canvas.
                    if matches!(e.data(), PressEventData::Mouse(_)) {
                        spawn(async move {
                            async_io::Timer::after(AFTER_PRESS).await;
                            field.request_focus();
                        });
                    }
                })
        };
        let mut enter = step.clone();
        let bar = floating()
            .width(if width_class().is_compact() {
                Size::fill()
            } else {
                Size::px(WIDTH)
            })
            .height(Size::px(48.0))
            .corner_radius(tokens::radius::LG)
            .padding((0.0, 6.0))
            .horizontal()
            .content(Content::Flex)
            .cross_align(Alignment::Center)
            .spacing(2.0)
            .on_sized(move |e: Event<SizedEventData>| mask.publish(e.area))
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                if e.key == Key::Named(NamedKey::Escape) {
                    e.stop_propagation();
                    open.set_if_modified(false);
                }
            })
            .child(
                rect().width(Size::flex(1.0)).child(
                    SearchField::new(query, tr!("ink-find-hint"))
                        .height(36.0)
                        .auto_focus(true)
                        .a11y_id(field)
                        .on_change(typed)
                        .on_submit(move |_| enter(true)),
                ),
            )
            .maybe_child(shown.map(|shown| {
                rect()
                    .padding((0.0, 6.0))
                    .child(Text::new(shown).role(TextRole::Meta).color(palette().t2))
            }))
            .child(arrow(
                freya::icons::lucide::chevron_up(),
                tr!("ink-find-previous"),
                false,
            ))
            .child(arrow(
                freya::icons::lucide::chevron_down(),
                tr!("ink-find-next"),
                true,
            ))
            .child(
                IconButton::new(freya::icons::lucide::x(), tr!("ink-find-close"))
                    .size(tokens::size::BUTTON_SM)
                    .on_press(move |_: Event<PressEventData>| open.set_if_modified(false)),
            );
        // Clear of the zoom on a phone.
        rect()
            .position(Position::new_absolute().top(0.0).left(0.0).right(0.0))
            .width(Size::fill())
            .cross_align(Alignment::Center)
            .padding(if width_class().is_compact() {
                (56.0, 12.0, 0.0, 12.0)
            } else {
                (12.0, 12.0, 0.0, 12.0)
            })
            .child(bar)
    }
}
