//! The page of a text note.
//!
//! The note body is a text the shell merges with every device and person
//! the note is shared with, so two people typing merge per character;
//! the stored content keeps a plain markdown copy for the index. Edited
//! with the editor the shell sets up everywhere (chips, `/ref`
//! references, the user's markdown syntax setting) plus block
//! reordering. The page saves the body as it changes and scrolls to a
//! heading when the outline or a chip asks for it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use freya::prelude::*;
use freya_markdown_editor::document::BlockId;
use freya_markdown_editor::prelude::*;
use notin_sdk::doc::DocId;
use notin_sdk::face::{ContentStore, FaceContext, HeaderAction};
use notin_sdk::services::{HistoryStep, Peer, Presence, TextBody};
use notin_sdk::{Ui, tr};

use crate::anchor::NoteAnchor;
use crate::kind::{NoteContent, NotesKind};

/// Width of the reading column.
const COLUMN_WIDTH: f32 = 760.0;
/// How long a jump waits for the note to be laid out.
const JUMP_ATTEMPTS: u32 = 40;
const JUMP_RETRY: Duration = Duration::from_millis(25);
/// Room at the sides of a page with the one line bar over it.
const BAR_PADDING: f32 = 16.0;
/// Narrower pages are read and written with a finger, or beside something
/// else: bigger targets and less indent.
const NARROW: f32 = 600.0;
/// Side of the button that starts writing.
const PENCIL: f32 = 56.0;
/// Room kept between the line being typed and the viewport edges.
const CARET_MARGIN: f32 = 24.0;
/// Wait for the edit to be laid out before following it.
const FOLLOW_DELAY: Duration = Duration::from_millis(30);

thread_local! {
    /// Editors of the notes on screen, so a reference made elsewhere can
    /// fix a heading anchor in the live document instead of under it.
    static OPEN_NOTES: RefCell<HashMap<DocId, EditorController>> = RefCell::new(HashMap::new());
}

/// The note's buttons in the pane header.
pub(crate) fn header_actions() -> Vec<HeaderAction> {
    use freya::icons::lucide;
    vec![
        HeaderAction::new(
            "reading",
            tr!("notes-header-read-or-edit"),
            lucide::book_open(),
        ),
        HeaderAction::new("share", tr!("notes-header-share"), lucide::share_2()),
    ]
}

/// The editor of `doc`, when the note is on screen.
#[cfg_attr(feature = "sismo", sismo::function("notes::open_editor"))]
pub(crate) fn open_editor(doc: DocId) -> Option<EditorController> {
    OPEN_NOTES.with(|open| open.borrow().get(&doc).copied())
}

pub(crate) struct NotePage {
    pub(crate) ctx: FaceContext<NotesKind>,
}

impl PartialEq for NotePage {
    fn eq(&self, other: &Self) -> bool {
        self.ctx.doc == other.ctx.doc && self.ctx.pane == other.ctx.pane
    }
}

impl Component for NotePage {
    #[allow(clippy::too_many_lines, reason = "declarative layout of the page")]
    #[cfg_attr(feature = "sismo", sismo::function("notes::page"))]
    fn render(&self) -> impl IntoElement {
        let ctx = &self.ctx;
        let doc = ctx.doc;
        let body = use_hook({
            let ctx = ctx.clone();
            move || open_body(&ctx)
        });
        let markdown = use_state({
            let body = Arc::clone(&body);
            move || {
                #[cfg(feature = "sismo")]
                sismo::scope!("notes::body_text");
                body.text()
            }
        });
        let locked = use_state({
            let store = ctx.store.clone();
            move || store.read_only()
        });
        let controller = use_editor_controller();
        let scroll = use_scroll_controller(ScrollConfig::default);
        let viewport_area = try_consume_context::<notin_ui_kit::ViewportArea>();
        let (mut viewport, content_top) = use_follow_typing(controller, scroll);
        let found = crate::find::use_find(
            ctx,
            &crate::find::Page {
                controller,
                scroll,
                viewport,
                content_top: Rc::clone(&content_top),
            },
            markdown,
        );
        let scroll_anchor = notin_ui_kit::use_scroll_anchor(scroll);
        use_side_effect({
            let (body, store) = (Arc::clone(&body), ctx.store.clone());
            move || {
                #[cfg(feature = "sismo")]
                sismo::scope!("notes::write_body");
                let text = markdown.read();
                #[cfg(feature = "sismo")]
                sismo::counter!("notes.markdown_len", text.len());
                body.set(&text);
                #[cfg(feature = "sismo")]
                sismo::scope!("notes::store_save");
                store.save(&NoteContent {
                    markdown: text.clone(),
                });
            }
        });
        use_hook({
            let body = Arc::clone(&body);
            move || follow_remote(body, markdown, controller)
        });
        use_hook({
            let body = Arc::clone(&body);
            move || {
                if body.keeps_history() {
                    controller.set_outer_history(Some(Rc::new(BodyHistory {
                        body,
                        markdown,
                        controller,
                    })));
                }
            }
        });
        let presence = use_hook({
            let host = Arc::clone(&ctx.host);
            move || {
                #[cfg(feature = "sismo")]
                sismo::scope!("notes::presence_open");
                host.presence(doc)
            }
        });
        let peers = use_state({
            let presence = Arc::clone(&presence);
            move || presence.peers()
        });
        use_hook({
            let presence = Arc::clone(&presence);
            move || follow_peers(presence, peers, controller, scroll)
        });
        use_side_effect({
            let presence = Arc::clone(&presence);
            move || {
                #[cfg(feature = "sismo")]
                sismo::scope!("notes::publish_caret");
                presence.publish(encode_caret(controller.text_position()));
            }
        });
        ctx.use_jumps(move |anchor: NoteAnchor| jump(controller, scroll, anchor));
        use_hook({
            let store = ctx.store.clone();
            move || follow_access(store, locked)
        });
        use_side_effect(move || controller.set_read_only(*locked.read()));
        use_hook(move || {
            OPEN_NOTES.with(|open| open.borrow_mut().insert(doc, controller));
        });
        use_drop(move || {
            #[cfg(feature = "sismo")]
            sismo::scope!("notes::page_drop");
            OPEN_NOTES.with(|open| {
                let mut open = open.borrow_mut();
                if open.get(&doc) == Some(&controller) {
                    open.remove(&doc);
                }
            });
        });

        // A focused editor already undid it from its own key handler.
        ctx.use_history(move |step| {
            #[cfg(feature = "sismo")]
            sismo::scope!("notes::history_step");
            if controller.has_focus() {
                return;
            }
            match step {
                HistoryStep::Undo => controller.undo(),
                HistoryStep::Redo => controller.redo(),
            }
        });
        use_hook(move || {
            let changes = crate::values::changes();
            spawn(async move {
                while changes.recv_async().await.is_ok() {
                    controller.refresh_values();
                }
            });
        });
        let panels = use_compact_panels();
        let mut width = use_state(|| 0.0_f32);
        let mut opened = use_state(|| false);
        let compact = use_memo(move || {
            let width = *width.read();
            width > 0.0 && width < 2.0f32.mul_add(BAR_PADDING, MarkdownToolbar::ONE_LINE)
        });
        let keyboard = ctx.ui.soft_keyboard();
        // Where a finger scrolls and a keyboard covers half the page, a
        // note opens to be read; an empty one, to be written.
        use_side_effect({
            let keyboard = keyboard.clone();
            move || {
                if !*compact.read() || *opened.peek() {
                    return;
                }
                opened.set(true);
                let Some(keyboard) = keyboard.as_ref().filter(|_| !*locked.peek()) else {
                    return;
                };
                if markdown.peek().trim().is_empty() {
                    controller.focus_end();
                    keyboard.show();
                } else {
                    controller.set_reading(true);
                }
            }
        });
        // Write where the text ends, or go back to reading.
        let switch = {
            let keyboard = keyboard.clone();
            move || match &keyboard {
                Some(keyboard) if *compact.peek() => {
                    if controller.is_reading() {
                        controller.set_reading(false);
                        controller.focus_end();
                        keyboard.show();
                    } else {
                        panels.close();
                        controller.set_reading(true);
                        keyboard.hide();
                    }
                }
                _ => controller.toggle_read_only(),
            }
        };
        let quiet = use_memo(move || *locked.read() || *compact.read());
        crate::highlight::use_bar(controller, doc, &ctx.ui, quiet);
        let host = Arc::clone(&ctx.host);
        let pressed_switch = switch.clone();
        ctx.use_header_presses(move |press| {
            #[cfg(feature = "sismo")]
            sismo::scope!("notes::header_press");
            match press.action.as_str() {
                "reading" if !*locked.peek() => pressed_switch(),
                "share" => {
                    let window = viewport_area.map(|area| *area.0.peek());
                    let title = host.doc_name(doc).unwrap_or_default();
                    crate::share::open_menu(&host, controller, title, Some(press.at), window);
                }
                _ => {}
            }
        });
        let locked_now = *locked.read();
        let read_only = controller.active_format().read_only || locked_now;

        #[cfg(feature = "sismo")]
        sismo::scope!("notes::page_tree");
        let compact = *compact.read();
        let narrow = compact && (keyboard.is_some() || *width.read() < NARROW);
        let docked = controller.docked_suggestions();
        let reading = controller.is_reading();
        let editor = ctx
            .ui
            .editor_for(
                MarkdownEditor::new(markdown).controller(controller),
                ctx.doc,
            )
            .remote_carets(peers.read().iter().filter_map(remote_caret).collect())
            .found(found.read().clone())
            .reorderable(true)
            .placeholder(if compact {
                tr!("notes-editor-placeholder-touch")
            } else {
                tr!("notes-editor-placeholder")
            })
            .maybe(narrow, |editor| {
                editor.theme(ctx.ui.editor_theme().for_touch())
            })
            .dock_suggestions(viewport.read().filter(|_| compact))
            .width(Size::fill())
            .max_width(Size::px(COLUMN_WIDTH))
            .padding((24., 20., 160. + docked, 20.));

        let leaves_writing = compact && keyboard.is_some() && !read_only;
        rect()
            .expanded()
            .background(notin_ui_kit::theme::palette().bg)
            .content(Content::flex())
            .maybe_child(locked_now.then(|| banner(tr!("notes-read-only-banner"))))
            .on_sized(move |event: Event<SizedEventData>| {
                width.set_if_modified(event.area.width());
            })
            .on_global_key_down(move |event: Event<KeyboardEventData>| {
                if event.key != Key::Named(NamedKey::BrowserBack)
                    || notin_ui_kit::ModalController::get().is_open()
                {
                    return;
                }
                if controller.dismiss_values() {
                    event.stop_propagation();
                    return;
                }
                if !leaves_writing {
                    return;
                }
                event.stop_propagation();
                if !panels.back() {
                    controller.set_reading(true);
                }
            })
            .maybe_child((!read_only && !compact).then(|| toolbar(&ctx.ui, controller)))
            .child(
                ScrollView::new_controlled(scroll)
                    .width(Size::fill())
                    .height(Size::flex(1.))
                    .on_sized(move |event: Event<SizedEventData>| {
                        scroll_anchor.view(event.area);
                        viewport.set_if_modified(Some(event.area));
                    })
                    .child(notin_ui_kit::ScrollContent::new(
                        rect()
                            .width(Size::fill())
                            .cross_align(Alignment::Center)
                            .on_sized(move |event: Event<SizedEventData>| {
                                content_top.set(event.area.min_y());
                            })
                            .child(editor),
                    )),
            )
            .maybe_child(
                (!read_only && compact)
                    .then(|| compact_toolbar(&ctx.ui, controller, panels, doc, keyboard)),
            )
            .maybe_child((reading && !locked_now).then(|| pencil(switch)))
    }
}

/// The body of the note, taking its markdown from the stored content
/// once for a note from before bodies were merged.
#[cfg_attr(feature = "sismo", sismo::function("notes::open_body"))]
fn open_body(ctx: &FaceContext<NotesKind>) -> Arc<dyn TextBody> {
    let body = ctx.host.body(ctx.doc);
    if body.text().is_empty() {
        let legacy = ctx.store.load().markdown;
        if !legacy.is_empty() {
            body.set(&legacy);
        }
    }
    body
}

/// Keep `locked` in step with what this person may do with the note.
#[cfg_attr(feature = "sismo", sismo::function("notes::follow_access"))]
fn follow_access(store: ContentStore<NoteContent>, mut locked: State<bool>) {
    let changes = store.access_changes();
    spawn(async move {
        while changes.recv_async().await.is_ok() {
            #[cfg(feature = "sismo")]
            sismo::scope!("notes::access_changed");
            while changes.try_recv().is_ok() {}
            locked.set_if_modified(store.read_only());
        }
    });
}

/// Put what other devices typed into the editor as it lands.
#[cfg_attr(feature = "sismo", sismo::function("notes::follow_remote"))]
fn follow_remote(
    body: Arc<dyn TextBody>,
    mut markdown: State<String>,
    controller: EditorController,
) {
    let changes = body.changes();
    spawn(async move {
        while changes.recv_async().await.is_ok() {
            #[cfg(feature = "sismo")]
            sismo::scope!("notes::remote_change");
            // Typing not written yet goes in first, merged with what
            // arrived, so taking the merged text does not drop it.
            body.set(&latest(markdown, controller));
            let text = body.text();
            if *markdown.peek() != text {
                markdown.set(text);
            }
        }
    });
}

/// What the note says now, with a colour still being picked.
fn latest(markdown: State<String>, controller: EditorController) -> String {
    controller
        .adjusted_markdown(Dialect::default())
        .unwrap_or_else(|| markdown.peek().clone())
}

/// Undo and redo of the note through its body, which takes back only
/// what was typed on this device and leaves what others typed.
struct BodyHistory {
    body: Arc<dyn TextBody>,
    markdown: State<String>,
    controller: EditorController,
}

impl BodyHistory {
    /// Typing not written to the body yet goes in first, so the step
    /// taken back is the latest one.
    fn flush(&self) {
        self.body.set(&latest(self.markdown, self.controller));
    }
}

impl OuterHistory for BodyHistory {
    #[cfg_attr(feature = "sismo", sismo::function("notes::undo"))]
    fn undo(&self) -> Option<String> {
        self.flush();
        self.body.undo().then(|| self.body.text())
    }

    #[cfg_attr(feature = "sismo", sismo::function("notes::redo"))]
    fn redo(&self) -> Option<String> {
        self.flush();
        self.body.redo().then(|| self.body.text())
    }

    fn can_undo(&self) -> bool {
        self.body.can_undo()
    }

    fn can_redo(&self) -> bool {
        self.body.can_redo()
    }
}

/// Keep `peers` up to date with whoever else has the note open, and
/// while following one of them keep their caret in view.
#[cfg_attr(feature = "sismo", sismo::function("notes::follow_peers"))]
fn follow_peers(
    presence: Arc<dyn Presence>,
    mut peers: State<Vec<Peer>>,
    controller: EditorController,
    mut scroll: ScrollController,
) {
    let changes = presence.changes();
    spawn(async move {
        while changes.recv_async().await.is_ok() {
            #[cfg(feature = "sismo")]
            sismo::scope!("notes::peers_changed");
            peers.set(presence.peers());
            let Some(caret) = presence.followed().as_ref().and_then(remote_caret) else {
                continue;
            };
            let offset = controller
                .document()
                .targets()
                .get(caret.position.target)
                .and_then(|target| controller.block_offset(target.block));
            if let Some(offset) = offset {
                // A little room above, so the line is not at the very edge.
                #[allow(clippy::cast_possible_truncation, reason = "pixel offsets")]
                scroll.scroll_to_y(-((offset - FOLLOW_MARGIN).max(0.0) as i32));
            }
        }
    });
}

/// Space kept above a followed caret.
const FOLLOW_MARGIN: f32 = 120.0;

/// This person's caret as the others receive it: field, anchor and head
/// as little endian `u32`s; empty without a caret.
#[cfg_attr(feature = "sismo", sismo::function("notes::encode_caret"))]
fn encode_caret(position: Option<TextPosition>) -> Vec<u8> {
    let Some(position) = position else {
        return Vec::new();
    };
    [position.target, position.anchor, position.head]
        .into_iter()
        .flat_map(|value| u32::try_from(value).unwrap_or(u32::MAX).to_le_bytes())
        .collect()
}

/// Someone else's caret, from what [`encode_caret`] made of it.
#[cfg_attr(feature = "sismo", sismo::function("notes::remote_caret"))]
fn remote_caret(peer: &Peer) -> Option<RemoteCaret> {
    let mut values = peer
        .state
        .chunks_exact(4)
        .map(|bytes| bytes.try_into().map(u32::from_le_bytes));
    let mut next = || -> Option<usize> { usize::try_from(values.next()?.ok()?).ok() };
    let position = TextPosition {
        target: next()?,
        anchor: next()?,
        head: next()?,
    };
    let [r, g, b] = peer.color;
    Some(RemoteCaret {
        position,
        name: peer.name.clone(),
        color: Color::from_rgb(r, g, b),
    })
}

/// One muted line under the top bar.
fn banner(text: impl Into<String>) -> Rect {
    rect()
        .width(Size::fill())
        .padding((2., 20., 6., 20.))
        .child(
            label()
                .font_size(12.)
                .color(notin_ui_kit::theme::palette().t2)
                .text(text.into()),
        )
}

/// Follow the block being typed in, see [`follow`]. Returns where the
/// viewport and the note content are laid out, for the page to fill.
#[cfg_attr(feature = "sismo", sismo::function("notes::use_follow_typing"))]
fn use_follow_typing(
    controller: EditorController,
    scroll: ScrollController,
) -> (State<Option<Area>>, Rc<Cell<f32>>) {
    let viewport = use_state(|| None::<Area>);
    let content_top = use_hook(|| Rc::new(Cell::new(0.0_f32)));
    {
        let content_top = content_top.clone();
        // Revision of what was typed here, viewport height and focus at the
        // last run: following only on their changes leaves the scroll to the
        // user in between, also while text from others lands.
        let seen = use_hook(|| Rc::new(Cell::new((0_u64, 0.0_f32, false))));
        use_side_effect(move || {
            let revision = controller.local_revision();
            let focused = controller.has_focus();
            let docked = controller.docked_suggestions();
            let viewport = *viewport.read();
            // Suggestions stuck under the text leave less of it to see.
            let viewport = viewport
                .map(|area| Area::new(area.origin, (area.width(), area.height() - docked).into()));
            let height = viewport.map_or(0.0, |area| area.height());
            let (last_revision, last_height, was_focused) =
                seen.replace((revision, height, focused));
            let typed = revision != last_revision;
            let keyboard_opened = height < last_height - 1.0;
            if !focused || !(typed || keyboard_opened || !was_focused) {
                return;
            }
            #[cfg(feature = "sismo")]
            sismo::scope!("notes::follow_typing");
            let block = controller
                .selection()
                .map(|selection| selection.target.block);
            if let (Some(block), Some(viewport)) = (block, viewport) {
                follow(controller, scroll, block, viewport, content_top.clone());
            }
        });
    }
    (viewport, content_top)
}

/// Keep the line being typed on screen, above the soft keyboard once it
/// shrinks the viewport.
#[cfg_attr(feature = "sismo", sismo::function("notes::follow"))]
fn follow(
    controller: EditorController,
    mut scroll: ScrollController,
    block: BlockId,
    viewport: Area,
    content_top: Rc<Cell<f32>>,
) {
    spawn(async move {
        async_io::Timer::after(FOLLOW_DELAY).await;
        #[cfg(feature = "sismo")]
        sismo::scope!("notes::follow_scroll");
        let Some((top, bottom)) = controller
            .caret_bounds()
            .or_else(|| controller.block_bounds(block))
        else {
            return;
        };
        let shown = viewport.min_y() - content_top.get();
        let height = viewport.height();
        let target = if bottom + CARET_MARGIN > shown + height {
            bottom + CARET_MARGIN - height
        } else if top - CARET_MARGIN < shown {
            top - CARET_MARGIN
        } else {
            return;
        };
        #[allow(clippy::cast_possible_truncation, reason = "pixel offsets")]
        scroll.scroll_to_y(-(target.max(0.) as i32));
    });
}

/// Scroll to the heading or highlight the anchor names, or to the top for the whole
/// note. Waits for the layout when the note was just opened.
#[cfg_attr(feature = "sismo", sismo::function("notes::jump"))]
fn jump(controller: EditorController, mut scroll: ScrollController, anchor: NoteAnchor) {
    spawn(async move {
        if anchor.heading.is_none() {
            scroll.scroll_to_y(0);
            return;
        }
        for _ in 0..JUMP_ATTEMPTS {
            #[cfg(feature = "sismo")]
            sismo::instant!("notes::jump_attempt");
            let document = controller.document();
            let place = match (anchor.highlight_name(), anchor.heading.as_deref()) {
                _ if anchor.value_id().is_some() => {
                    anchor.value_id().and_then(|id| document.value_block(id))
                }
                (Some(name), _) => document
                    .named_highlight(name)
                    .first()
                    .map(|(target, _)| target.block),
                (None, slug) => slug.and_then(|slug| document.heading_by_slug(slug)),
            };
            let offset = place.and_then(|block| controller.block_offset(block));
            if let Some(offset) = offset {
                #[allow(clippy::cast_possible_truncation, reason = "pixel offsets")]
                scroll.scroll_to_y(-(offset as i32));
                return;
            }
            async_io::Timer::after(JUMP_RETRY).await;
        }
        tracing::info!("notes: {anchor:?} not found");
    });
}

/// The formatting bar over the note, its menus kept inside what the
/// system bars and the keyboard leave visible.
#[cfg_attr(feature = "sismo", sismo::function("notes::toolbar"))]
fn toolbar(ui: &Ui, controller: EditorController) -> Rect {
    rect()
        .width(Size::fill())
        .padding((0., 16., 8., 16.))
        .child(
            MarkdownToolbar::new(controller)
                .theme(ui.editor_theme())
                .map(ui.color_chooser(), MarkdownToolbar::colors)
                .mode_toggle(false)
                .popup_area(notin_ui_kit::safe_frame()),
        )
}

/// The bar at the foot of a narrow page, in the place of the keyboard
/// when one of its panels is open.
#[cfg_attr(feature = "sismo", sismo::function("notes::compact_toolbar"))]
fn compact_toolbar(
    ui: &Ui,
    controller: EditorController,
    panels: CompactPanels,
    doc: DocId,
    keyboard: Option<SoftKeyboard>,
) -> CompactToolbar {
    let window = *Platform::get().current_window().root_size.read();
    let covered = window.height - notin_ui_kit::safe_frame().max_y();
    CompactToolbar::new(controller, panels)
        .theme(ui.editor_theme())
        .map(ui.color_chooser(), CompactToolbar::colors)
        .map(
            crate::highlight::highlighter(controller, doc, ui),
            CompactToolbar::highlighter,
        )
        .map(keyboard, |bar, keyboard| {
            bar.keyboard(keyboard.covered(covered))
        })
        .on_finish(move |()| controller.set_reading(true))
}

/// The button that starts writing where the text ends.
fn pencil(write: impl Fn() + 'static) -> Rect {
    let p = notin_ui_kit::theme::palette();
    rect()
        .position(Position::new_absolute().right(20.).bottom(20.))
        .layer(Layer::Overlay)
        .width(Size::px(PENCIL))
        .height(Size::px(PENCIL))
        .center()
        .corner_radius(16.)
        .background(p.accent)
        .shadow(
            Shadow::new()
                .y(4.)
                .blur(14.)
                .color(Color::from_argb(70, 0, 0, 0)),
        )
        .cursor(CursorIcon::Pointer)
        .a11y_role(AccessibilityRole::Button)
        .a11y_alt(tr!("notes-write"))
        .on_press(move |event: Event<PressEventData>| {
            event.stop_propagation();
            write();
        })
        .child(
            notin_ui_kit::Icon::new(freya::icons::lucide::pencil())
                .size(24.)
                .color(p.on_accent),
        )
}
