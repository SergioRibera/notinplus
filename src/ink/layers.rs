//! The layers of the canvas.

use std::sync::{Arc, Mutex};

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{IconButton, Popover, PopoverAlign, PopoverSide, Text, TextRole, tokens};

use crate::canvas::{Board, lock};

/// The layers of the canvas.
#[derive(Clone)]
pub(super) struct Layers {
    board: Arc<Mutex<Board>>,
}

impl PartialEq for Layers {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.board, &other.board)
    }
}

impl Layers {
    pub(super) fn open(board: Arc<Mutex<Board>>, at: Area) {
        Popover::new(at, Self { board })
            .width(320.0)
            .side(PopoverSide::Above)
            .align(PopoverAlign::End)
            .estimated_height(320.0)
            .sheet_title(tr!("ink-layers"))
            .open();
    }
}

impl Layers {
    /// One layer: pick it, show or hide it, lock it.
    fn row(
        &self,
        layer: &crate::canvas::LayerSnapshot,
        active: bool,
        bump: impl Fn() + Copy + 'static,
    ) -> Element {
        use freya::icons::lucide;
        let id = layer.id;
        let (visible, locked) = (layer.visible, layer.locked);
        let (vis, lock_board, pick) = (
            Arc::clone(&self.board),
            Arc::clone(&self.board),
            Arc::clone(&self.board),
        );
        notin_ui_kit::ListRow::new(layer.name.clone())
            .subtitle(tr!("ink-layer-strokes", "count" => layer.stroke_count))
            .selected(active)
            .dense(true)
            .on_press(move |_| {
                lock(&pick).set_active_layer(id);
                bump();
            })
            .trailing(notin_ui_kit::Trailing::Element(
                rect()
                    .horizontal()
                    .spacing(2.0)
                    .child(
                        IconButton::new(
                            if visible {
                                lucide::eye()
                            } else {
                                lucide::eye_off()
                            },
                            tr!("ink-layer-toggle-visible"),
                        )
                        .size(tokens::size::BUTTON_SM)
                        .on_press(move |_| {
                            lock(&vis).set_layer_visible(id, !visible);
                            bump();
                        }),
                    )
                    .child(
                        IconButton::new(
                            if locked {
                                lucide::lock()
                            } else {
                                lucide::lock_open()
                            },
                            tr!("ink-layer-lock"),
                        )
                        .size(tokens::size::BUTTON_SM)
                        .on_press(move |_| {
                            lock(&lock_board).set_layer_locked(id, !locked);
                            bump();
                        }),
                    )
                    .into_element(),
            ))
            .into_element()
    }

    /// Name of the selected layer, editable in place.
    fn name_row(
        &self,
        layer: &crate::canvas::LayerSnapshot,
        bump: impl Fn() + Copy + 'static,
    ) -> Element {
        let board = Arc::clone(&self.board);
        let id = layer.id;
        notin_ui_kit::InlineEdit::row(
            tr!("ink-layer-name"),
            layer.name.clone(),
            move |name: String| {
                lock(&board).rename_layer(id, &name);
                bump();
            },
        )
        .into_element()
    }

    /// New layer, move the selected one up or down, delete it.
    fn actions(&self, active: u32, bump: impl Fn() + Copy + 'static) -> Rect {
        use crate::canvas::Step;
        use freya::icons::lucide;
        let (add, remove) = (Arc::clone(&self.board), Arc::clone(&self.board));
        let guard = lock(&self.board);
        let (can_up, can_down) = (
            guard.layer_beside(active, Step::Up).is_some(),
            guard.layer_beside(active, Step::Down).is_some(),
        );
        drop(guard);
        let step = |step: Step, icon: Bytes, hint: String, enabled: bool| {
            let board = Arc::clone(&self.board);
            IconButton::new(icon, hint)
                .size(tokens::size::BUTTON_SM)
                .enabled(enabled)
                .on_press(move |_| {
                    lock(&board).step_layer(active, step);
                    bump();
                })
        };
        rect()
            .horizontal()
            .spacing(8.0)
            .cross_align(Alignment::center())
            .child(step(
                Step::Up,
                lucide::arrow_up(),
                tr!("ink-layer-up"),
                can_up,
            ))
            .child(step(
                Step::Down,
                lucide::arrow_down(),
                tr!("ink-layer-down"),
                can_down,
            ))
            .child(
                notin_ui_kit::Button::new(tr!("ink-layer-new"))
                    .tonal()
                    .small()
                    .icon(freya::icons::lucide::plus())
                    .on_press(move |_| {
                        lock(&add).add_layer();
                        bump();
                    }),
            )
            .child(
                notin_ui_kit::Button::new(tr!("ink-layer-delete"))
                    .ghost()
                    .small()
                    .on_press(move |_| {
                        lock(&remove).remove_active_layer();
                        bump();
                    }),
            )
    }
}

impl Component for Layers {
    #[sismo::function("ink::layers_render")]
    fn render(&self) -> impl IntoElement {
        let revision = use_state(|| 0u32);
        // Re-render after each change made here; the board is not reactive.
        let _ = revision.read();
        let bump = move || {
            let mut revision = revision;
            let next = revision.peek().wrapping_add(1);
            revision.set(next);
        };
        let guard = lock(&self.board);
        let layers = guard.layers_snapshot();
        let active = guard.active_layer_id();
        drop(guard);
        // Top layer first, as they stack.
        let rows: Vec<Element> = layers
            .iter()
            .rev()
            .map(|layer| self.row(layer, layer.id == active, bump))
            .collect();
        rect()
            .width(Size::fill())
            .padding(8.0)
            .spacing(8.0)
            .child(notin_ui_kit::Group::default().children(rows))
            .maybe_child(layers.iter().find(|layer| layer.id == active).map(|layer| {
                notin_ui_kit::Group::default()
                    .child(self.name_row(layer, bump))
                    .into_element()
            }))
            .child(self.actions(active, bump))
            .child(
                Text::new(tr!("ink-layer-hint"))
                    .role(TextRole::Hint)
                    .color(palette().t3),
            )
    }
}
