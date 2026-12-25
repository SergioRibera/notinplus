//! Points and zones: the bar over the picked one, its card and its note,
//! and whether a canvas hides them.

use std::sync::{Arc, Mutex};

use freya::prelude::*;
use notin_i18n::tr;
use notin_plugin::bookmark::SourceRef;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Button, Floating, ModalController, PaneArea, Popover, PopoverAlign, PopoverSide, TapExt, Text,
    TextField, TextRole, tokens, width_class,
};

use super::{InkState, color, divider, floating, round_swatch};
use crate::canvas::{Ask, Board, Picked, PlaceFace, lock};
use crate::ids::BookmarkId;
use crate::library::ItemId;
use crate::persist::Persisted;
use crate::place::PLACE_COLORS;
use crate::plugins::builtin::canvas::KIND;
use crate::ui_mask::use_mask_slot;

/// Between the picked place and its bar.
const GAP: f32 = 10.0;
const CARD_WIDTH: f32 = 340.0;

/// Canvases whose points and zones are hidden on this device.
#[istmo::message]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct HiddenPlaces {
    items: Vec<[u8; 16]>,
}

impl Persisted for HiddenPlaces {
    const FILE: &'static str = "canvas_hidden_places.bin";
}

/// Whether `item` hides its places on this device.
#[must_use]
#[sismo::function("ink::places_hidden_in")]
pub fn hidden_in(item: ItemId) -> bool {
    HiddenPlaces::load().items.contains(&item.0)
}

/// Remember whether `item` hides its places.
#[sismo::function("ink::remember_places_hidden")]
pub fn remember_hidden(item: ItemId, hidden: bool) {
    let mut record = HiddenPlaces::load();
    if record.items.contains(&item.0) == hidden {
        return;
    }
    if hidden {
        record.items.push(item.0);
    } else {
        record.items.retain(|other| *other != item.0);
    }
    if let Err(err) = record.save() {
        tracing::warn!("hidden places not saved: {err}");
    }
}

/// The link to place `id` of canvas `item`.
#[must_use]
pub fn link(item: ItemId, id: BookmarkId) -> SourceRef {
    crate::references::canvas_place(item, id.0)
}

/// "Punto" or "Zona".
fn what(face: &PlaceFace) -> String {
    if face.zone {
        tr!("plugins-canvas-zone")
    } else {
        tr!("plugins-canvas-bookmark")
    }
}

/// Copy the citation of place `id` as it is on the board: the index hears
/// of it only once the canvas is saved.
#[sismo::function("ink::cite_place")]
fn cite(board: &Arc<Mutex<Board>>, item: ItemId, id: BookmarkId) -> bool {
    let Some(face) = lock(board).place_face(id) else {
        return false;
    };
    let title = [face.name.as_str(), face.note.as_str()]
        .into_iter()
        .find_map(crate::plugins::builtin::canvas::first_line)
        .unwrap_or_else(|| what(&face));
    let target = link(item, id);
    crate::cite::copy_markdown(&target, crate::references::chip_markdown(&title, &target))
}

/// What can be done with the picked place.
#[derive(Clone)]
pub(super) struct PlaceBar {
    pub(super) board: Arc<Mutex<Board>>,
    pub(super) item: Option<ItemId>,
    pub(super) state: InkState,
}

impl PartialEq for PlaceBar {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.board, &other.board)
            && self.item == other.item
            && self.state == other.state
    }
}

impl Component for PlaceBar {
    #[sismo::function("ink::place_bar_render")]
    fn render(&self) -> impl IntoElement {
        let read_only = *self.state.read_only.read();
        let picked = *self.state.picked.read();
        // Without a document there is nothing to cite, and reading leaves
        // nothing else to do.
        let useful = self.item.is_some() || !read_only;
        rect().maybe_child(picked.filter(|_| useful).map(|picked| PickedBar {
            board: Arc::clone(&self.board),
            item: self.item,
            picked,
            read_only,
        }))
    }
}

/// The bar of one picked place, gone with it.
#[derive(Clone)]
struct PickedBar {
    board: Arc<Mutex<Board>>,
    item: Option<ItemId>,
    picked: Picked,
    read_only: bool,
}

impl PartialEq for PickedBar {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.board, &other.board)
            && self.item == other.item
            && self.picked == other.picked
            && self.read_only == other.read_only
    }
}

impl PickedBar {
    fn button(name: String, tint: Color, run: impl Fn() + 'static) -> Element {
        rect()
            .height(Size::px(40.0))
            .padding((0.0, 12.0))
            .corner_radius(tokens::radius::MD)
            .center()
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(name.clone())
            .on_tap(move |_| run())
            .child(Text::new(name).role(TextRole::Strong).color(tint))
            .into_element()
    }

    fn items(&self) -> Vec<Element> {
        let (id, read_only) = (self.picked.id, self.read_only);
        let p = palette();
        let mut items = Vec::new();
        if let Some(item) = self.item {
            let board = Arc::clone(&self.board);
            items.push(Self::button(tr!("ink-cite"), p.accent_text, move || {
                if read_only {
                    cite(&board, item, id);
                } else {
                    lock(&board).ask(Ask::Card(id));
                }
            }));
        }
        if read_only {
            return items;
        }
        if !items.is_empty() {
            items.push(divider());
        }
        let (note, delete) = (Arc::clone(&self.board), Arc::clone(&self.board));
        items.push(Self::button(tr!("ink-place-note"), p.t1, move || {
            lock(&note).ask(Ask::Note(id));
        }));
        items.push(Self::button(tr!("ink-delete"), p.t1, move || {
            lock(&delete).delete_place(id);
        }));
        items
    }
}

impl Component for PickedBar {
    #[sismo::function("ink::picked_bar_render")]
    fn render(&self) -> impl IntoElement {
        let mask = use_mask_slot();
        let pane = try_consume_context::<PaneArea>()
            .map(PaneArea::get)
            .unwrap_or_default();
        let (x0, y0, x1, y1) = self.picked.bounds;
        let around = Area::new(
            (pane.min_x() + x0, pane.min_y() + y0 - GAP).into(),
            (x1 - x0, 2.0f32.mul_add(GAP, y1 - y0)).into(),
        );
        let bar = Floating::new(
            around,
            floating()
                .horizontal()
                .cross_align(Alignment::Center)
                .padding((2.0, 4.0))
                .corner_radius(tokens::radius::LG)
                .on_sized(move |e: Event<SizedEventData>| mask.publish(e.area))
                .children(self.items()),
        )
        .above()
        .centered()
        .clipped();
        if pane.width() > 0.0 {
            bar.bounds(pane)
        } else {
            bar
        }
    }
}

/// Opens what the board asks for: the card or the note of a place.
#[derive(Clone)]
pub struct AskedPlace {
    pub board: Arc<Mutex<Board>>,
    pub asked: State<Option<Ask>>,
    /// Window position of the canvas, to point at the place.
    pub origin: (f32, f32),
    /// Document the canvas belongs to.
    pub item: Option<ItemId>,
}

impl PartialEq for AskedPlace {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.board, &other.board)
            && self.asked == other.asked
            && self.origin == other.origin
            && self.item == other.item
    }
}

impl std::fmt::Debug for AskedPlace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AskedPlace").finish_non_exhaustive()
    }
}

impl Component for AskedPlace {
    #[sismo::function("ink::asked_place_render")]
    fn render(&self) -> impl IntoElement {
        let places = self.clone();
        use_side_effect_with_deps(&*self.asked.read(), move |ask| {
            let Some(ask) = *ask else {
                return;
            };
            // Heard: asking for the same one again opens it again.
            let mut asked = places.asked;
            asked.set(None);
            match ask {
                Ask::Note(id) => places.open_note(id),
                Ask::Card(id) => places.open_card(id),
            }
        });
        rect()
    }
}

impl AskedPlace {
    /// Where place `id` is in the window.
    fn area(&self, id: BookmarkId) -> Area {
        let bounds = lock(&self.board).place_screen_bounds(id);
        bounds.map_or_else(Area::default, |(x0, y0, x1, y1)| {
            Area::new(
                (self.origin.0 + x0, self.origin.1 + y0).into(),
                (x1 - x0, y1 - y0).into(),
            )
        })
    }

    #[sismo::function("ink::open_place_card")]
    fn open_card(&self, id: BookmarkId) {
        let Some(face) = lock(&self.board).place_face(id) else {
            return;
        };
        let title = if face.zone {
            tr!("ink-cite-zone")
        } else {
            tr!("ink-cite-point")
        };
        let card = Card {
            board: Arc::clone(&self.board),
            item: self.item,
            id,
            title: (!width_class().is_compact()).then(|| title.clone()),
        };
        Popover::new(self.area(id), card)
            .width(CARD_WIDTH)
            .side(PopoverSide::Below)
            .align(PopoverAlign::Center)
            .estimated_height(260.0)
            .sheet_title(title)
            .open();
        let board = Arc::clone(&self.board);
        ModalController::get().set_top_on_close(move || lock(&board).end_describing());
    }

    #[sismo::function("ink::open_place_note")]
    fn open_note(&self, id: BookmarkId) {
        use notin_plugin::services::{AnnotationOutcome, AnnotationRequest};
        let (face, refs) = {
            let board = lock(&self.board);
            let refs = board.doc().bookmark(id).map(|point| point.refs.clone());
            (board.place_face(id), refs)
        };
        let Some(face) = face else {
            return;
        };
        let quote = refs.into_iter().flatten().find_map(|r| match r {
            SourceRef::Plugin { selection, .. } => selection,
            SourceRef::Canvas { .. } | SourceRef::External { .. } => None,
        });
        let at = self.area(id);
        let request = AnnotationRequest {
            doc: self.item.map_or(
                notin_plugin::doc::DocId([0; 16]),
                crate::plugins::content::doc_id,
            ),
            kind: KIND.to_owned(),
            title: if face.name.is_empty() {
                what(&face)
            } else {
                face.name
            },
            quote,
            color: face.color.map(|[r, g, b, _]| [r, g, b]),
            body: face.note,
            target: Some((at.min_x(), at.min_y(), at.width(), at.height())),
            existing: true,
        };
        // The note outlives the pane when it moves to the sidebar.
        let board = Arc::downgrade(&self.board);
        let done = Arc::new(move |outcome| {
            let Some(board) = board.upgrade() else {
                return;
            };
            let mut board = lock(&board);
            match outcome {
                AnnotationOutcome::Saved { color, body } => {
                    if let Some(face) = board.place_face(id) {
                        let color = color.map(|[r, g, b]| [r, g, b, 0xFF]);
                        board.describe_place(
                            id,
                            PlaceFace {
                                note: body,
                                color,
                                ..face
                            },
                        );
                        board.end_describing();
                    }
                }
                AnnotationOutcome::Deleted => {
                    board.delete_place(id);
                }
                AnnotationOutcome::Cancelled => {}
            }
        });
        crate::annotation::AnnotationPopover::open(request, None, done);
    }
}

/// Name and colour of a place, and its citation.
#[derive(Clone)]
struct Card {
    board: Arc<Mutex<Board>>,
    item: Option<ItemId>,
    id: BookmarkId,
    /// Shown inside where the frame around it has none.
    title: Option<String>,
}

impl PartialEq for Card {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.board, &other.board) && self.id == other.id && self.item == other.item
    }
}

impl Card {
    /// Change the place; what is written shows on the canvas at once.
    fn change(&self, change: impl FnOnce(&mut PlaceFace)) {
        let mut board = lock(&self.board);
        if let Some(mut face) = board.place_face(self.id) {
            change(&mut face);
            board.describe_place(self.id, face);
        }
    }
}

impl Component for Card {
    #[sismo::function("ink::place_card_render")]
    fn render(&self) -> impl IntoElement {
        let face = use_hook(|| lock(&self.board).place_face(self.id).unwrap_or_default());
        let name = use_state({
            let name = face.name.clone();
            move || name
        });
        let mut chosen = use_state(|| face.color.unwrap_or(PLACE_COLORS[0]));
        let current = *chosen.read();
        let swatches = PLACE_COLORS.into_iter().map(|c| {
            let card = self.clone();
            rect()
                .width(Size::px(40.0))
                .height(Size::px(40.0))
                .center()
                .a11y_role(AccessibilityRole::RadioButton)
                .on_tap(move |_| {
                    chosen.set_if_modified(c);
                    card.change(|face| face.color = Some(c));
                })
                .child(round_swatch(color(c), current == c, 28.0))
                .into_element()
        });
        let (typing, submitting) = (self.clone(), self.clone());
        let copy = self.item.map(|item| {
            let (board, id) = (Arc::clone(&self.board), self.id);
            Button::new(tr!("ink-cite-copy"))
                .primary()
                .full_width()
                .icon(freya::icons::lucide::copy())
                .on_press(move |_| {
                    if cite(&board, item, id) {
                        ModalController::get().close();
                    }
                })
        });
        rect()
            .width(Size::fill())
            .padding(if self.title.is_some() { 16.0 } else { 0.0 })
            .spacing(14.0)
            .maybe_child(
                self.title
                    .clone()
                    .map(|title| Text::new(title).role(TextRole::Strong)),
            )
            .child(
                TextField::new(name)
                    .label(tr!("ink-place-name"))
                    .placeholder(tr!("ink-place-name-hint"))
                    .auto_focus(self.title.is_some())
                    .on_change(move |text: String| {
                        typing.change(|face| text.trim().clone_into(&mut face.name));
                    })
                    .on_submit(move |text: String| {
                        submitting.change(|face| text.trim().clone_into(&mut face.name));
                        ModalController::get().close();
                    }),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(4.0)
                    .child(Text::new(tr!("ink-color")).role(TextRole::Meta))
                    .child(rect().horizontal().spacing(4.0).children(swatches)),
            )
            .maybe_child(
                (self.title.is_none() && self.item.is_some())
                    .then(|| Text::new(tr!("ink-cite-paste")).role(TextRole::Meta)),
            )
            .maybe_child(copy)
    }
}
