//! Faces of the builtin kinds, and the shell's entry point to render
//! any document through the catalog.

use freya::prelude::*;
use notin_i18n::tr;
use notin_plugin::face::{CoverRequest, Face, FaceContext, FaceRequest, PaneKey};

use super::builtin::{canvas::CanvasKind, collection::CollectionKind, pdf::PdfKind};
use super::content::{SnapshotStore, doc_id};
use crate::app::{CanvasMount, CanvasPane};
use crate::library::{DocKind, ItemId, PaneId, ViewSlot, WorkspaceId};

/// Library pane slot → plugin pane key.
#[must_use]
pub fn pane_key(slot: ViewSlot) -> PaneKey {
    let mut bytes = [0u8; 32];
    bytes[..16].copy_from_slice(&slot.workspace.0);
    bytes[16..].copy_from_slice(&slot.pane.0);
    PaneKey(bytes)
}

/// Plugin pane key → library pane slot.
#[must_use]
pub fn view_slot(key: PaneKey) -> ViewSlot {
    let mut workspace = [0u8; 16];
    let mut pane = [0u8; 16];
    workspace.copy_from_slice(&key.0[..16]);
    pane.copy_from_slice(&key.0[16..]);
    ViewSlot {
        workspace: WorkspaceId(workspace),
        pane: PaneId(pane),
    }
}

const fn item_of<K: notin_plugin::kind::DocumentKind>(ctx: &FaceContext<K>) -> ItemId {
    ItemId(ctx.doc.0)
}

/// Pane body for `item`; a notice when its plugin is missing or off.
#[must_use]
#[sismo::function("plugins::face_body")]
pub fn render(item: ItemId, kind: &DocKind, slot: Option<ViewSlot>) -> Element {
    let face = super::catalog().face(&kind.plugin_id);
    face.map_or_else(
        || {
            MissingFace {
                kind: kind.plugin_id.clone(),
            }
            .into_element()
        },
        |face| {
            let (doc, pane) = (doc_id(item), slot.map(pane_key));
            let shown = face.render(FaceRequest {
                doc,
                pane,
                host: super::host::handle(),
                ui: super::ui::handle(),
                store: SnapshotStore::new(item, kind.plugin_id.clone()),
            });
            crate::find::around(doc, pane, slot, shown)
        },
    )
}

/// Placeholder for documents whose plugin is not available.
#[derive(Clone, Debug, PartialEq, Eq)]
struct MissingFace {
    kind: String,
}

impl Component for MissingFace {
    #[sismo::function("plugins::missing_face")]
    fn render(&self) -> impl IntoElement {
        notin_ui_kit::EmptyState::new(freya::icons::lucide::puzzle(), tr!("plugins-missing-title"))
            .body(tr!("plugins-missing-body", "kind" => self.kind.as_str()))
    }
}

/// Canvas.
#[derive(Debug, Default)]
pub struct CanvasFace;

impl Face for CanvasFace {
    type Kind = CanvasKind;

    #[sismo::function("plugins::canvas_face")]
    fn render(&self, ctx: FaceContext<CanvasKind>) -> Element {
        let item = item_of(&ctx);
        CanvasWithJumps {
            mount: CanvasMount::Item {
                id: item,
                slot: ctx.pane.map(view_slot),
            },
            item,
        }
        .into_element()
    }
}

/// PDF.
#[derive(Debug, Default)]
pub struct PdfFace;

impl Face for PdfFace {
    type Kind = PdfKind;

    #[sismo::function("plugins::pdf_face")]
    fn render(&self, ctx: FaceContext<PdfKind>) -> Element {
        crate::builtin::pdf_face::PdfFace {
            item: item_of(&ctx),
            slot: ctx.pane.map(view_slot),
        }
        .into_element()
    }

    #[sismo::function("plugins::faces_cover")]
    fn cover(&self, cover: &CoverRequest) -> Option<Element> {
        Some(pdf_cover(cover))
    }
}

/// Collection.
#[derive(Debug, Default)]
pub struct CollectionFace;

impl Face for CollectionFace {
    type Kind = CollectionKind;

    #[sismo::function("plugins::collection_face")]
    fn render(&self, ctx: FaceContext<CollectionKind>) -> Element {
        crate::screens::collections::page::CollectionPage { ctx }.into_element()
    }
}

/// The paper of a drawn cover: the document's tint, else the theme's.
#[sismo::function("plugins::faces_cover_paper")]
fn cover_paper(cover: &CoverRequest) -> Color {
    cover.tint.map_or_else(
        || notin_ui_kit::palette().paper,
        |c| Color::from_argb(c[3], c[0], c[1], c[2]),
    )
}

/// A page with a heading and a highlighted line.
#[sismo::function("plugins::faces_pdf_cover")]
fn pdf_cover(cover: &CoverRequest) -> Element {
    let p = notin_ui_kit::palette();
    let w = cover.width;
    let lines = rect()
        .position(Position::new_absolute().top(44.0).left(w * 0.12))
        .width(Size::px(w * 0.76))
        .spacing(w * 0.06)
        .children((0..8).map(|row| {
            rect()
                .key(row)
                .width(Size::percent(if row % 3 == 2 { 60.0 } else { 100.0 }))
                .height(Size::px(4.0))
                .corner_radius(2.0)
                .background(Color::from_rgb(216, 211, 200))
                .into_element()
        }));
    rect()
        .width(Size::px(w))
        .height(Size::px(cover.height))
        .background(cover_paper(cover))
        .child(lines)
        .child(
            rect()
                .position(Position::new_absolute().top(22.0).left(w * 0.12))
                .width(Size::px(w * 0.76))
                .height(Size::px(10.0))
                .corner_radius(2.0)
                .background(Color::from_rgb(201, 195, 182)),
        )
        .child(
            rect()
                .position(Position::new_absolute().top(56.0).left(w * 0.12))
                .width(Size::px(w * 0.55))
                .height(Size::px(10.0))
                .corner_radius(3.0)
                .background(p.highlighters[0].with_a(180)),
        )
        .into_element()
}

/// How often, and for how long, a jump waits for a freshly opened face to
/// have its document loaded and laid out. A long document on a slow disk
/// takes a while; closing the face ends the wait.
const MOUNT_POLL: std::time::Duration = std::time::Duration::from_millis(40);
const MOUNT_TRIES: usize = 750;

/// Something a face does with an anchor of its kind.
pub(crate) trait Apply: Clone + 'static {
    /// Apply `anchor`; `false` while the face is not ready yet.
    fn apply(&self, anchor: &[u8]) -> bool;
}

/// Follow the jumps queued for one document of `kind`: the one that
/// opened it, then those sent while it is on screen.
#[sismo::function("plugins::faces_use_jumps")]
pub(crate) fn use_jumps(kind: &'static str, item: ItemId, target: impl Apply) {
    use notin_plugin::services::HostServices;
    use_hook(move || {
        let doc = doc_id(item);
        let host = super::host::shell();
        let first = host.take_jump(kind, doc);
        let rx = host.jumps(kind);
        spawn(traced!("task::plugins::jumps", async move {
            let apply = |anchor: Vec<u8>| {
                let target = target.clone();
                async move {
                    for _ in 0..MOUNT_TRIES {
                        if target.apply(&anchor) {
                            return;
                        }
                        async_io::Timer::after(MOUNT_POLL).await;
                    }
                    tracing::info!("jump: {kind} face never became ready");
                }
            };
            if let Some(anchor) = first {
                apply(anchor).await;
            }
            while let Ok(jump) = rx.recv_async().await {
                if jump.doc == doc {
                    sismo::instant!("plugins::jump");
                    super::host::shell().take_jump(kind, doc);
                    apply(jump.anchor).await;
                }
            }
        }));
    });
}

/// Undo and redo asked of `item` in the pane of `mount`, applied to its
/// board. Skipped while a text box on it is edited: its editor took the
/// keystroke.
#[sismo::function("plugins::faces_use_board_history")]
pub(crate) fn use_board_history(kind: &'static str, item: ItemId, mount: CanvasMount) {
    use notin_plugin::services::{HistoryStep, HostServices};
    let pane = match mount {
        CanvasMount::Item { slot, .. } => slot.map(pane_key),
        CanvasMount::Ephemeral(_) => None,
    };
    use_hook(move || {
        let doc = doc_id(item);
        let rx = super::host::shell().history_steps(kind);
        spawn(traced!("task::plugins::board_history", async move {
            while let Ok(request) = rx.recv_async().await {
                if request.doc != doc || request.pane != pane {
                    continue;
                }
                sismo::scope!("plugins::history_step");
                let Some(board) = crate::active_boards::get(mount) else {
                    continue;
                };
                let mut board = crate::canvas::lock(&board);
                if board.text_session().is_some() {
                    continue;
                }
                match request.step {
                    HistoryStep::Undo => board.undo(),
                    HistoryStep::Redo => board.redo(),
                };
            }
        }));
    });
}

#[derive(Clone, Copy)]
struct CanvasTarget {
    mount: CanvasMount,
}

impl Apply for CanvasTarget {
    fn apply(&self, anchor: &[u8]) -> bool {
        use notin_plugin::payload::Payload;
        let Some(board) = crate::active_boards::get(self.mount) else {
            return false;
        };
        let Ok(anchor) = super::builtin::canvas::CanvasAnchor::from_bytes(anchor) else {
            return true;
        };
        let mut guard = crate::canvas::lock(&board);
        if !guard.can_be_shown_around() {
            // What it leads to is not there yet, and the view the canvas
            // was left at would replace the one chosen now.
            return false;
        }
        if let Some(layer) = anchor.layer {
            guard.set_active_layer(layer);
        }
        let place = anchor.bookmark.map(crate::ids::BookmarkId);
        let Some(place) = place else {
            return true;
        };
        let view = guard.view_on_place(place);
        if view.is_some() {
            guard.arrive_at(place);
        }
        drop(guard);
        match view {
            Some(view) => crate::canvas::glide(&board, view),
            None => super::navigate::place_missing(),
        }
        true
    }
}

/// Canvas face with its jumps.
#[derive(Clone, Copy, PartialEq)]
struct CanvasWithJumps {
    mount: CanvasMount,
    item: ItemId,
}

impl Component for CanvasWithJumps {
    #[sismo::function("plugins::canvas_with_jumps")]
    fn render(&self) -> impl IntoElement {
        use_jumps(
            super::builtin::canvas::KIND,
            self.item,
            CanvasTarget { mount: self.mount },
        );
        use_board_history(super::builtin::canvas::KIND, self.item, self.mount);
        CanvasPane { mount: self.mount }
    }
}
