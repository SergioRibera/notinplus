//! Choosing a place of a canvas from somewhere else, on a copy of it: the
//! canvas itself only gets what is confirmed.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use freya::prelude::*;
use notin_i18n::tr;
use notin_plugin::Payload as _;
use notin_plugin::bookmark::SourceRef;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Button, ModalController, Sheet, SheetFooter, Toast, ToastTone, Toasts, safe_frame, tokens,
    width_class,
};

use crate::canvas::{Board, Chosen, RedrawNotifier, drawing_surface, lock};
use crate::canvas_text::TextEditorSlot;
use crate::doc::Doc;
use crate::library::{ItemId, LibraryError};
use crate::plugins::builtin::canvas::{CanvasContent, KIND};
use crate::state::LibraryView;
use crate::ui_mask::use_mask_slot;

type OnChosen = Rc<RefCell<Option<Box<dyn FnOnce(SourceRef)>>>>;

/// Open the canvas `item` to choose a place on it; `then` gets the link to
/// it. Closing the sheet leaves everything as it was.
#[sismo::function("ink::choose_open")]
pub fn open(item: ItemId, then: impl FnOnce(SourceRef) + 'static) {
    let name = LibraryView::get()
        .peek_data()
        .and_then(|data| data.item(item).map(|item| item.name.clone()))
        .unwrap_or_default();
    let board = Arc::new(Mutex::new(Board::default()));
    let then: OnChosen = Rc::new(RefCell::new(Some(Box::new(then))));
    Sheet::titled(tr!("ink-choose-title"))
        .subtitle(name)
        .width(860.0)
        .child(Stage {
            board: Arc::clone(&board),
            item,
        })
        .footer(Footer { board, item, then })
        .open();
}

/// The canvas as it is now: what is open, or what is saved.
fn copy_of(item: ItemId) -> Result<Doc, LibraryError> {
    if let Some(open) = crate::active_boards::get_item(item) {
        return Ok(lock(&open).doc().clone());
    }
    match crate::library::bodies::read_doc(item) {
        // Nothing was ever drawn on it.
        Err(LibraryError::Io(err)) if err.kind() == std::io::ErrorKind::NotFound => {
            Ok(Doc::default())
        }
        read => read,
    }
}

/// The copy of the canvas.
#[derive(Clone)]
struct Stage {
    board: Arc<Mutex<Board>>,
    item: ItemId,
}

impl PartialEq for Stage {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.board, &other.board) && self.item == other.item
    }
}

impl Component for Stage {
    #[sismo::function("ink::choose_stage")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let editor = TextEditorSlot::use_slot();
        let surface = use_mask_slot();
        let item = self.item;
        let hint = {
            let board = Arc::clone(&self.board);
            use_hook(move || {
                fill(&board, item);
                let (notifier, redraws) = RedrawNotifier::new();
                lock(&board).set_notifier(notifier);
                let window = Platform::get().current_window();
                spawn(async move {
                    while redraws.recv_async().await.is_ok() {
                        window.request_redraw();
                    }
                });
                if crate::sync::can_edit(item) {
                    tr!("ink-choose-hint")
                } else {
                    tr!("ink-choose-hint-read-only")
                }
            })
        };
        let compact = width_class().is_compact();
        let room = safe_frame().height() - if compact { 250.0 } else { 280.0 };
        let mut framed = use_state(|| false);
        let board = Arc::clone(&self.board);
        rect()
            .width(Size::fill())
            .spacing(10.0)
            .child(notin_ui_kit::Text::new(hint).role(notin_ui_kit::TextRole::Meta))
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::px(room.clamp(220.0, 560.0)))
                    .corner_radius(tokens::radius::LG)
                    .overflow(Overflow::Clip)
                    .border(
                        Border::new()
                            .fill(p.line_strong)
                            .width(1.0)
                            .alignment(BorderAlignment::Inner),
                    )
                    // What happens on the paper neither scrolls the sheet
                    // nor drags it closed.
                    .on_pointer_down(|e: Event<PointerEventData>| e.stop_propagation())
                    .on_wheel(|e: Event<WheelEventData>| e.stop_propagation())
                    .on_sized(move |e: Event<SizedEventData>| {
                        surface.open(e.area);
                        let seen = *framed.peek();
                        if !seen && e.area.width() > 0.0 {
                            framed.set(true);
                            let mut board = lock(&board);
                            board.set_surface_size(e.area.width(), e.area.height());
                            if let Some(view) = board.view_of_all() {
                                board.set_viewport(view);
                            }
                        }
                    })
                    .child(drawing_surface(
                        &self.board,
                        editor,
                        Some(self.item),
                        None,
                        None,
                    )),
            )
    }
}

/// Put the canvas `item` on `board`, on its paper.
#[sismo::function("ink::choose_fill")]
fn fill(board: &Arc<Mutex<Board>>, item: ItemId) {
    let paper = LibraryView::get()
        .peek_data()
        .and_then(|data| data.item(item).map(|item| (item.color, item.background)));
    if let Some((color, style)) = paper {
        crate::route::apply_canvas_background(board, style, crate::route::paper(color));
    }
    let doc = copy_of(item)
        .inspect_err(|err| {
            tracing::warn!("canvas {item} to choose on: {err}");
            Toasts::get().show(Toast::new(tr!("ink-choose-failed")).tone(ToastTone::Error));
        })
        .unwrap_or_default();
    let [r, g, b] = {
        let accent = palette().accent;
        [accent.r(), accent.g(), accent.b()]
    };
    let mut board = lock(board);
    board.replace_doc(doc);
    board.start_choosing();
    board.set_lasso_accent([r, g, b]);
    board.set_read_only(!crate::sync::can_edit(item));
}

/// Cancel, or cite what is chosen.
#[derive(Clone)]
struct Footer {
    board: Arc<Mutex<Board>>,
    item: ItemId,
    then: OnChosen,
}

impl PartialEq for Footer {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.board, &other.board) && self.item == other.item
    }
}

impl Component for Footer {
    #[sismo::function("ink::choose_footer")]
    fn render(&self) -> impl IntoElement {
        // Whether something is chosen, and whether it is a zone.
        let mut chosen = use_state(|| None::<bool>);
        let watched = Arc::clone(&self.board);
        use_hook(move || {
            let changes = lock(&watched).watch();
            let board = Arc::downgrade(&watched);
            spawn(async move {
                while changes.recv_async().await.is_ok() {
                    let Some(board) = board.upgrade() else {
                        return;
                    };
                    let now = lock(&board).chosen().map(|chosen| chosen.is_zone());
                    chosen.set_if_modified(now);
                }
            });
        });
        let now = *chosen.read();
        let label = if now == Some(false) {
            tr!("ink-choose-point")
        } else {
            tr!("ink-choose-zone")
        };
        let this = self.clone();
        SheetFooter::new([
            Button::new(tr!("common-cancel"))
                .ghost()
                .on_press(|_| ModalController::get().close())
                .into_element(),
            Button::new(label)
                .primary()
                .enabled(now.is_some())
                .on_press(move |_| this.confirm())
                .into_element(),
        ])
    }
}

impl Footer {
    /// Give the canvas the place if it is new, and hand the link over.
    #[sismo::function("ink::choose_confirm")]
    fn confirm(&self) {
        let chosen = lock(&self.board).chosen();
        let Some(chosen) = chosen else {
            return;
        };
        let Some(then) = self.then.borrow_mut().take() else {
            return;
        };
        let target = super::link(self.item, chosen.id());
        let item = self.item;
        ModalController::get().close();
        spawn_in_window(async move {
            match keep(item, chosen).await {
                Ok(()) => then(target),
                Err(err) => {
                    tracing::error!("place chosen on {item}: {err}");
                    Toasts::get().show(Toast::new(tr!("ink-choose-failed")).tone(ToastTone::Error));
                }
            }
        });
    }
}

/// Write `chosen` in the canvas `item`, open or not, and in the index, so
/// that its link has a name right away.
#[expect(clippy::future_not_send, reason = "runs on the UI executor")]
#[sismo::function("ink::choose_keep")]
async fn keep(item: ItemId, chosen: Chosen) -> Result<(), LibraryError> {
    let Some(op) = chosen.into_op() else {
        return Ok(());
    };
    let handle = crate::library::shared().await?;
    let mut lib = handle.lock().await;
    let open = crate::active_boards::get_item(item);
    let closed = open.is_none();
    let doc = if let Some(board) = open {
        let mut board = lock(&board);
        board.add_place(op);
        board.doc().clone()
    } else {
        let mut doc = copy_of(item)?;
        doc.emit(op);
        lib.save_doc(item, &doc).await?;
        doc
    };
    let found = lib.item(item).cloned();
    drop(lib);
    let content = CanvasContent::of(&doc);
    if let Some(found) = found {
        crate::plugins::builtin::canvas_kind().index_places(
            crate::plugins::content::meta(&found),
            &content,
            doc.places(),
        );
    }
    if closed {
        // What the autosave of an open canvas does.
        crate::plugins::content::write(item, KIND, &content.to_bytes());
    }
    crate::plugins::content::changes().beat();
    Ok(())
}
