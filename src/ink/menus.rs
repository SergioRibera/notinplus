//! The menu of a place on the sheet, and the zoom with its own.

use std::sync::{Arc, Mutex};

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::{Action, ActionEntry, ActionList, TapExt, Text, TextRole, tokens};

use super::keys::{ctrl, shift};
use super::{InkState, beside, clipboard, floating};
use crate::canvas::{Board, glide, lock};
use crate::library::ItemId;
use crate::ui_mask::use_mask_slot;

/// "1:1", in the strokes of the other icons.
const ONE_TO_ONE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 8l3-2v12M17 8l3-2v12M12 10v.01M12 15v.01"/></svg>"#;

/// What can be done at the world point, shown at the window one.
#[sismo::function("ink::sheet_menu")]
pub fn sheet_menu(
    board: &Arc<Mutex<Board>>,
    item: Option<ItemId>,
    world: (f32, f32),
    window: (f32, f32),
) {
    use freya::icons::lucide;
    let (read_only, empty) = {
        let board = lock(board);
        (board.is_read_only(), board.is_blank())
    };
    let (paste, point, all) = (Arc::clone(board), Arc::clone(board), Arc::clone(board));
    ActionList::new([
        ActionEntry::Item(
            Action::closing(tr!("ink-paste"), move || {
                clipboard::paste(&paste, item, Some(world));
            })
            .icon(lucide::clipboard_paste())
            .shortcut(ctrl("V"))
            .enabled(!read_only),
        ),
        ActionEntry::Item(
            Action::closing(tr!("ink-drop-point"), move || {
                lock(&point).drop_point(world);
            })
            .icon(lucide::map_pin())
            .shortcut("M")
            .enabled(!read_only),
        ),
        ActionEntry::Item(
            Action::closing(tr!("ink-select-all"), move || lock(&all).select_all())
                .icon(lucide::square_dashed_mouse_pointer())
                .shortcut(ctrl("A"))
                .enabled(!empty),
        ),
    ])
    .show_at(Area::new(window.into(), (1.0, 1.0).into()));
}

/// What hiding or showing the points and zones is called.
pub(super) fn hide_label(hidden: bool) -> String {
    if hidden {
        tr!("ink-places-show")
    } else {
        tr!("ink-places-hide")
    }
}

pub(super) fn hide_icon(hidden: bool) -> Bytes {
    if hidden {
        freya::icons::lucide::eye()
    } else {
        freya::icons::lucide::eye_off()
    }
}

/// How far the sheet goes for a zoom command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fit {
    All,
    Selection,
    /// Real size, around what shows.
    Real,
}

impl Fit {
    #[sismo::function("ink::fit")]
    pub(super) fn run(self, board: &Arc<Mutex<Board>>) {
        let target = {
            let board = lock(board);
            match self {
                Self::All => Some(board.view_of_all().unwrap_or_default()),
                Self::Selection => board.view_of_selection(),
                Self::Real => board
                    .world_center()
                    .and_then(|(x, y)| board.view_at(x, y, 1.0)),
            }
        };
        if let Some(target) = target {
            glide(board, target);
        }
    }
}

/// A document and the pane it is in.
type Searched = (
    notin_plugin::doc::DocId,
    Option<notin_plugin::face::PaneKey>,
);

/// Zoom percentage; tapping it opens what there is to see.
#[derive(Clone)]
pub(super) struct Zoom {
    pub(super) board: Arc<Mutex<Board>>,
    pub(super) state: InkState,
    /// The document and the pane to search.
    pub(super) find: Searched,
}

impl PartialEq for Zoom {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.board, &other.board)
            && self.state == other.state
            && self.find == other.find
    }
}

impl Zoom {
    fn open(board: &Arc<Mutex<Board>>, (doc, pane): Searched, at: Area) {
        use freya::icons::lucide;
        let words = crate::find::offered(doc, pane);
        let (selected, places, hidden) = {
            let board = lock(board);
            (
                board.selection().is_some(),
                board.has_places(),
                board.places_hidden(),
            )
        };
        let fit = |fit: Fit| {
            let board = Arc::clone(board);
            move || fit.run(&board)
        };
        let mut entries = vec![
            ActionEntry::Item(
                Action::closing(tr!("ink-zoom-all"), fit(Fit::All))
                    .icon(lucide::maximize())
                    .shortcut(shift("1")),
            ),
            ActionEntry::Item(
                Action::closing(tr!("ink-zoom-selection"), fit(Fit::Selection))
                    .icon(lucide::scan())
                    .shortcut(shift("2"))
                    .enabled(selected),
            ),
            ActionEntry::Item(
                Action::closing(tr!("ink-zoom-real"), fit(Fit::Real))
                    .icon(Bytes::from_static(ONE_TO_ONE))
                    .shortcut(ctrl("0")),
            ),
        ];
        if places || words {
            entries.push(ActionEntry::Divider);
        }
        if words {
            entries.push(ActionEntry::Item(
                Action::closing(tr!("find-bar-open"), move || {
                    crate::find::open(doc, pane);
                })
                .icon(lucide::text_search())
                .shortcut(ctrl("F")),
            ));
        }
        if places {
            let board = Arc::clone(board);
            entries.push(ActionEntry::Item(
                Action::closing(hide_label(hidden), move || {
                    lock(&board).set_places_hidden(!hidden);
                })
                .icon(hide_icon(hidden)),
            ));
        }
        ActionList::new(entries).show_at(at);
    }
}

impl Component for Zoom {
    #[sismo::function("ink::zoom_render")]
    fn render(&self) -> impl IntoElement {
        #[expect(clippy::cast_possible_truncation, reason = "a percentage")]
        let percent = (*self.state.zoom.read() * 100.0).round() as i32;
        let board = Arc::clone(&self.board);
        let mask = use_mask_slot();
        let find = self.find;
        // Only read when the menu opens under it.
        let mut pill = use_state(Area::default);
        floating()
            .position(Position::new_absolute().right(12.0).top(12.0))
            .padding((6.0, 12.0))
            .corner_radius(tokens::radius::FULL)
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(tr!("ink-zoom"))
            .on_sized(move |e: Event<SizedEventData>| {
                mask.publish(e.area);
                pill.set_if_modified(e.area);
            })
            .on_tap(move |e: Event<PressEventData>| {
                Self::open(&board, find, beside(*pill.peek(), &e));
            })
            .child(Text::new(tr!("ink-zoom-percent", "percent" => percent)).role(TextRole::Meta))
    }
}
