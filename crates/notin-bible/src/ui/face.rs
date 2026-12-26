//! The reader of a Bible document.
//!
//! Highlights and the last place read live in the document's content,
//! so export and sync carry them; the plugin database only holds the
//! installed text and its search index.

mod highlight;
mod nav;
mod originals;
mod presence;
mod refs;
mod search;
mod shared;
mod translation;

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use freya::components::{ScrollConfig, ScrollController, use_scroll_controller};
use freya::prelude::*;
use notin_i18n::tr;
use notin_sdk::doc::DocId;
use notin_sdk::face::{ContentStore, FaceContext, HeaderAction};
use notin_sdk::services::Host;
use notin_sdk::ui::Ui;
use notin_ui_kit::theme::palette;

use super::bottom_nav;
use super::chapter::plan_chapter;
use super::reader::{
    self, CrossRefView, FootnoteView, ScrollTarget, VerseScrollCtx, VerseTops, cross_refs_by_verse,
    footnotes_by_verse,
};
use crate::anchor::{BibleAnchor, BibleRef};
use crate::db::{ChapterRow, Db};
use crate::kind::{BibleContent, BibleKind, KIND};
use crate::plugin_config;
use crate::state::{BibleBookmark, BibleSnapshot, BibleViewerState};

/// How long a jump target stays washed.
const FLASH: Duration = Duration::from_secs(3);

/// The reader's buttons in the pane header.
pub(crate) fn header_actions() -> Vec<HeaderAction> {
    use freya::icons::lucide;
    vec![
        HeaderAction::new(
            "translation",
            tr!("reader-action-translation"),
            lucide::languages(),
        ),
        HeaderAction::new("search", tr!("reader-action-search"), lucide::search()),
    ]
}

/// The reader of one document; the first-use card until a translation
/// is installed.
pub(crate) struct BiblePage {
    pub(crate) ctx: FaceContext<BibleKind>,
}

impl PartialEq for BiblePage {
    fn eq(&self, other: &Self) -> bool {
        self.ctx.doc == other.ctx.doc && self.ctx.pane == other.ctx.pane
    }
}

impl Component for BiblePage {
    #[cfg_attr(feature = "sismo", sismo::function("bible::page"))]
    fn render(&self) -> impl IntoElement {
        #[cfg(feature = "sismo")]
        use_lifecycle_marks();
        // Re-render when an install finishes, so the first-use card
        // gives way to the reader.
        let _installs = *super::catalog::use_installs().read();
        let db = self.ctx.kind().db().clone();
        let inner = if db.list_bibles().unwrap_or_default().is_empty() {
            FirstUseFace {
                ctx: self.ctx.clone(),
            }
            .into_element()
        } else {
            BibleViewer {
                ctx: self.ctx.clone(),
                db,
            }
            .into_element()
        };
        rect()
            .width(Size::fill())
            .height(Size::fill())
            .background(palette().bg)
            .child(inner)
    }
}

/// The first-use card in a pane: with nothing installed yet, both header
/// buttons lead to the translations to download.
struct FirstUseFace {
    ctx: FaceContext<BibleKind>,
}

impl PartialEq for FirstUseFace {
    fn eq(&self, other: &Self) -> bool {
        self.ctx.doc == other.ctx.doc && self.ctx.pane == other.ctx.pane
    }
}

impl Component for FirstUseFace {
    #[cfg_attr(feature = "sismo", sismo::function("bible::first_use"))]
    fn render(&self) -> impl IntoElement {
        self.ctx.use_header_presses(|_| super::catalog::open());
        super::catalog::FirstUse
    }
}

/// Handles the parts of the reader share.
#[derive(Clone)]
pub(super) struct Reader {
    doc: DocId,
    host: Host,
    ui: Ui,
    kind: Arc<BibleKind>,
    db: Db,
    state: State<BibleViewerState>,
    flash: State<Option<u16>>,
    scroll_to: State<Option<ScrollTarget>>,
    scroll: ScrollController,
    verse_tops: VerseTops,
    /// The verse showing in the panel beside the text, with its
    /// cross-references.
    refs: State<Option<refs::VerseRefs>>,
    /// Which tab of that panel is showing.
    panel_tab: State<originals::PanelTab>,
    /// Title of the verse sheet, which follows its tab.
    sheet_title: State<String>,
    /// The lemma whose occurrences replace the panel's content.
    occurrences: State<Option<crate::originals::LemmaRef>>,
    /// Word of the original text to open when the «Original» tab shows,
    /// by position (a cited word was followed).
    open_word: State<Option<u16>>,
    /// Whether the reader is wide enough for the panel beside the text
    /// (else the verse opens in a sheet).
    wide: State<bool>,
    /// What the current chapter shows besides its text, read once.
    annotations: Rc<std::cell::RefCell<Option<(AnnotationKey, Annotations)>>>,
    /// Bumped when footnotes of a chapter arrive.
    footnotes_landed: State<u32>,
}

impl PartialEq for Reader {
    fn eq(&self, other: &Self) -> bool {
        self.doc == other.doc
    }
}

impl std::fmt::Debug for Reader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reader")
            .field("doc", &self.doc)
            .finish_non_exhaustive()
    }
}

impl Reader {
    fn bible_id(&self) -> String {
        self.state.peek().bible_id.clone()
    }

    /// Go to `book` `chapter`, bring `verse` into view and wash it.
    #[cfg_attr(feature = "sismo", sismo::function("bible::go"))]
    pub(super) fn go(&self, book: &str, chapter: u16, verse: u16) {
        let mut state = self.state;
        let here = {
            let st = state.peek();
            st.current_book == book && st.current_chapter == chapter
        };
        if let Err(e) = state.write().jump_to(&self.db, book, chapter) {
            tracing::warn!("bible: go to {book} {chapter}: {e}");
            return;
        }
        if !here {
            self.verse_tops.clear();
        }
        self.show(verse);
    }

    /// Scroll to `verse` (the top for 0) and wash it for a moment.
    #[cfg_attr(feature = "sismo", sismo::function("bible::scroll_to_verse"))]
    fn show(&self, verse: u16) {
        let mut scroll = self.scroll;
        if verse == 0 {
            scroll.scroll_to_y(0);
        } else if let Some(offset) = self.verse_tops.offset_of(verse) {
            scroll.scroll_to_y(offset);
        } else {
            let mut scroll_to = self.scroll_to;
            scroll_to.set(Some(ScrollTarget::new(verse)));
        }
        let mut flash = self.flash;
        flash.set(Some(verse));
        spawn_in_window(async move {
            async_io::Timer::after(FLASH).await;
            // The reader may be gone by now (opened from a chip, left at once).
            if flash.try_peek().is_some_and(|shown| *shown == Some(verse)) {
                flash.set(None);
            }
        });
    }

    /// Follow `anchor`, switching translation when it names another one.
    #[cfg_attr(feature = "sismo", sismo::function("bible::follow"))]
    fn follow(&self, anchor: &BibleAnchor) {
        if self.bible_id() != anchor.bible_id {
            self.switch_bible(&anchor.bible_id);
        }
        let book = canonical_book_id(&self.db, &anchor.bible_id, &anchor.book_id);
        self.go(&book, anchor.start_chapter, anchor.start_verse);
    }

    #[cfg_attr(feature = "sismo", sismo::function("bible::switch_bible"))]
    fn switch_bible(&self, bible_id: &str) {
        let mut state = self.state;
        if let Err(e) = state.write().switch_bible(&self.db, bible_id) {
            tracing::warn!("bible: switch to {bible_id}: {e}");
        }
        self.verse_tops.clear();
    }

    /// Open the chapter the state moved to at its top.
    fn to_top(&self) {
        self.verse_tops.clear();
        let mut scroll_to = self.scroll_to;
        scroll_to.set(None);
        let mut scroll = self.scroll;
        scroll.scroll_to_y(0);
    }

    /// The chapter after (or before) the current one, across books.
    #[cfg_attr(feature = "sismo", sismo::function("bible::chapter_step"))]
    fn step(&self, forward: bool) {
        let books = self.db.list_books(&self.bible_id()).unwrap_or_default();
        let mut state = self.state;
        let moved = if forward {
            state.write().go_next_chapter(&self.db, &books)
        } else {
            state.write().go_prev_chapter(&self.db, &books)
        };
        match moved {
            Ok(true) => self.to_top(),
            Ok(false) => {}
            Err(e) => tracing::warn!("bible: chapter step: {e}"),
        }
    }

    /// Back (or forward) through the passages visited.
    #[cfg_attr(feature = "sismo", sismo::function("bible::history"))]
    fn history(&self, back: bool) {
        let mut state = self.state;
        let entry = if back {
            state.write().pop_nav()
        } else {
            state.write().pop_nav_forward()
        };
        let Some(entry) = entry else {
            return;
        };
        match state.write().jump_to_entry(&self.db, &entry) {
            Ok(()) => self.to_top(),
            Err(e) => tracing::warn!("bible: history: {e}"),
        }
    }
}

/// The installed `book_id` of `bible_id` matching `candidate` in any
/// case, else `candidate`. Stored anchors may carry the upper-case OSIS
/// id while an install keys its books in lower case.
#[cfg_attr(feature = "sismo", sismo::function("bible::canonical_book"))]
fn canonical_book_id(db: &Db, bible_id: &str, candidate: &str) -> String {
    db.list_books(bible_id)
        .ok()
        .and_then(|books| {
            books
                .into_iter()
                .find(|b| b.book_id.eq_ignore_ascii_case(candidate))
                .map(|b| b.book_id)
        })
        .unwrap_or_else(|| candidate.to_owned())
}

/// Point `state` at a place that exists. A Bible opened before any
/// translation was installed saved an empty translation and book; one
/// whose translation was removed names one that is gone. Either way the
/// reader starts at the first chapter of `fallback_bible`.
#[cfg_attr(feature = "sismo", sismo::function("bible::settle_place"))]
fn settle_place(db: &Db, state: &mut BibleViewerState, fallback_bible: &str) {
    let installed = db.list_bibles().unwrap_or_default();
    if !installed.iter().any(|b| b.id == state.bible_id) {
        fallback_bible.clone_into(&mut state.bible_id);
        state.current_book.clear();
        state.current_chapter = 1;
    }
    let books = db.list_books(&state.bible_id).unwrap_or_default();
    if let Some(book) = books
        .iter()
        .find(|b| b.book_id.eq_ignore_ascii_case(&state.current_book))
    {
        book.book_id.clone_into(&mut state.current_book);
    } else {
        if let Some(first) = books.first() {
            first.book_id.clone_into(&mut state.current_book);
        }
        state.current_chapter = 1;
    }
    let chapters = db
        .chapter_count(&state.bible_id, &state.current_book)
        .unwrap_or(1);
    if state.current_chapter == 0 || state.current_chapter > chapters {
        state.current_chapter = 1;
    }
}

/// The reader state at mount: the saved place, overridden by a jump
/// queued while the document was closed. Returns that jump, to show once
/// the reader is up.
#[cfg_attr(feature = "sismo", sismo::function("bible::initial_state"))]
fn initial_state(ctx: &FaceContext<BibleKind>, db: &Db) -> (BibleViewerState, Option<BibleRef>) {
    let saved: BibleContent = ctx.store.load();
    let target = ctx
        .host
        .take_jump(KIND, ctx.doc)
        .and_then(|bytes| notin_sdk::Payload::from_bytes(&bytes).ok());
    let jump: Option<&BibleAnchor> = target.as_ref().map(|t: &BibleRef| &t.passage);
    let first_bible = db
        .list_bibles()
        .ok()
        .and_then(|bibles| bibles.into_iter().next())
        .map(|b| b.id)
        .unwrap_or_default();
    let mut state = BibleViewerState::new(first_bible.as_str(), "GEN", 1);
    saved.apply_to(&mut state);
    if let Some(jump) = jump {
        state.bible_id.clone_from(&jump.bible_id);
        state.current_book = canonical_book_id(db, &jump.bible_id, &jump.book_id);
        state.current_chapter = jump.start_chapter;
    }
    settle_place(db, &mut state, &first_bible);
    if let Ok(chapter) =
        db.load_chapter(&state.bible_id, &state.current_book, state.current_chapter)
    {
        state.push_chapter(chapter);
    }
    (state, target)
}

/// The reader's state and the hooks that keep it: jumps sent while it is
/// open, saving, and the lazy footnote fetch.
#[cfg_attr(feature = "sismo", sismo::function("bible::use_reader"))]
fn use_reader(ctx: &FaceContext<BibleKind>, db: &Db) -> Reader {
    // The place a queued jump asked for, read once the state exists.
    let start = use_hook(|| Rc::new(std::cell::RefCell::new(None::<BibleRef>)));
    let state = use_state({
        let (ctx, db, start) = (ctx.clone(), db.clone(), Rc::clone(&start));
        move || {
            let (state, target) = initial_state(&ctx, &db);
            start.replace(target);
            state
        }
    });
    let records = use_hook({
        let (host, doc) = (Arc::clone(&ctx.host), ctx.doc);
        move || host.records(doc)
    });
    shared::use_shared_highlights(&records, state);
    let reader = Reader {
        doc: ctx.doc,
        host: Arc::clone(&ctx.host),
        ui: Rc::clone(&ctx.ui),
        kind: ctx.kind_handle(),
        db: db.clone(),
        state,
        flash: use_state(|| None),
        scroll_to: use_state(|| None),
        scroll: use_scroll_controller(ScrollConfig::default),
        verse_tops: use_hook(VerseTops::default),
        refs: use_state(|| None),
        panel_tab: use_state(originals::PanelTab::default),
        sheet_title: use_state(String::new),
        occurrences: use_state(|| None),
        open_word: use_state(|| None),
        wide: use_state(|| false),
        annotations: use_hook(Rc::default),
        footnotes_landed: use_state(|| 0),
    };
    use_hook({
        let reader = reader.clone();
        move || {
            if let Some(target) = start.take() {
                reader.show(target.passage.start_verse);
                if let Some(original) = target.original {
                    originals::follow(&reader, &target.passage, original);
                }
            }
        }
    });
    ctx.use_jumps({
        let reader = reader.clone();
        move |anchor: BibleRef| {
            reader.follow(&anchor.passage);
            if let Some(original) = anchor.original {
                originals::follow(&reader, &anchor.passage, original);
            }
        }
    });
    use_side_effect({
        let store: ContentStore<BibleContent> = ctx.store.clone();
        move || save_place(&store, &state.read())
    });
    use_follow_content(ctx, db, state);
    // A background refresh rewrote the translation: read the chapter again.
    use_hook({
        let (mut count, mut state, db) = (reader.footnotes_landed, state, db.clone());
        move || {
            let changes = crate::install_background::content_changes();
            spawn(async move {
                while changes.recv_async().await.is_ok() {
                    state.write().reload_chapters(|held| {
                        db.load_chapter(&held.bible_id, &held.book_id, held.chapter)
                            .ok()
                    });
                    *count.write() += 1;
                }
            });
        }
    });
    // Footnotes arrive lazily per chapter; headings came with the
    // install. The fetch returns at once when the rows exist.
    use_side_effect({
        let db = db.clone();
        let landed = use_hook(|| {
            let (tx, rx) = flume::unbounded::<()>();
            let mut count = reader.footnotes_landed;
            spawn(async move {
                while rx.recv_async().await.is_ok() {
                    *count.write() += 1;
                }
            });
            tx
        });
        move || {
            #[cfg(feature = "sismo")]
            sismo::scope!("bible::footnotes_effect");
            let st = state.read();
            let landed = landed.clone();
            crate::install_background::spawn_fetch_footnotes(
                db.clone(),
                st.bible_id.clone(),
                st.current_book.clone(),
                st.current_chapter,
                move || {
                    let _ = landed.send(());
                },
            );
        }
    });
    reader
}

/// Follow content written elsewhere: another device, or the translation
/// picked in the edit sheet.
fn use_follow_content(ctx: &FaceContext<BibleKind>, db: &Db, state: State<BibleViewerState>) {
    use_hook({
        let (store, db) = (ctx.store.clone(), db.clone());
        move || {
            let changes = store.changes();
            let mut state = state;
            spawn(async move {
                while changes.recv_async().await.is_ok() {
                    #[cfg(feature = "sismo")]
                    sismo::scope!("bible::content_changed");
                    let saved = store.load();
                    // Highlights merge as records; where someone else reads is
                    // theirs. Only another translation (the edit sheet) moves
                    // this reader.
                    if saved.bible_id == state.peek().bible_id {
                        continue;
                    }
                    let mut st = state.write();
                    let highlights = std::mem::take(&mut st.highlights);
                    saved.apply_to(&mut st);
                    st.highlights = highlights;
                    let fallback = st.bible_id.clone();
                    settle_place(&db, &mut st, &fallback);
                    if let Err(e) = st.ensure_current_loaded(&db) {
                        tracing::warn!("bible: reload after a change: {e}");
                    }
                }
            });
        }
    });
}

/// Save where the reader is into the document.
#[cfg_attr(feature = "sismo", sismo::function("bible::save_place"))]
fn save_place(store: &ContentStore<BibleContent>, state: &BibleViewerState) {
    store.save(&BibleSnapshot::from_state(state));
}

/// Marks in the profile for when a Bible face mounts and goes away.
#[cfg(feature = "sismo")]
fn use_lifecycle_marks() {
    use_hook(|| sismo::instant!("bible::face_mount"));
    use_drop(|| sismo::instant!("bible::face_drop"));
}

struct BibleViewer {
    ctx: FaceContext<BibleKind>,
    db: Db,
}

impl PartialEq for BibleViewer {
    fn eq(&self, other: &Self) -> bool {
        self.ctx.doc == other.ctx.doc && self.ctx.pane == other.ctx.pane
    }
}

/// Text dropped on the Bible goes into the note of a verse.
fn use_drops(ctx: &FaceContext<BibleKind>, reader: &Reader, gesture: highlight::Gesture) {
    let reader = reader.clone();
    ctx.use_drops(move |dropped| gesture.take_drop(&reader, dropped));
}

impl Component for BibleViewer {
    #[cfg_attr(feature = "sismo", sismo::function("bible::viewer"))]
    fn render(&self) -> impl IntoElement {
        let reader = use_reader(&self.ctx, &self.db);
        let gesture = highlight::Gesture::use_gesture();
        gesture.use_end_with_reader(&reader);
        let others = presence::use_others(&reader, gesture);
        let viewport_top = use_state(|| 0.0_f32);
        let mut width = use_state(|| 0.0_f32);
        let wide = track_wide(&reader, *width.read());
        use_drops(&self.ctx, &reader, gesture);
        let found = search::use_find(&self.ctx, &reader);
        self.ctx.use_header_presses({
            let (reader, find) = (reader.clone(), self.ctx.clone());
            move |press| match press.action.as_str() {
                "translation" => translation::open(&reader, press.at),
                "search" => find.open_find(),
                _ => {}
            }
        });

        // What was looked for stays washed while the bar is open.
        let washed = reader
            .flash
            .read()
            .or_else(|| found.read().as_ref()?.in_view(&reader));
        let st = reader.state.read();
        let chapter = st.current_chapter_data().cloned();
        let highlights: Vec<BibleBookmark> = st
            .highlights_on(&st.current_book, st.current_chapter)
            .into_iter()
            .cloned()
            .collect();
        let book_name = chapter
            .as_ref()
            .map_or_else(|| st.current_book.clone(), |c| c.book_name.clone());
        let current_chapter = st.current_chapter;
        let (has_back, has_forward) = (st.has_back(), st.has_forward());
        drop(st);

        let scroll_ctx = VerseScrollCtx {
            controller: reader.scroll,
            flash_verse: reader.flash,
            scroll_to: reader.scroll_to,
            viewport_top,
            verse_tops: reader.verse_tops.clone(),
        };
        let body = chapter.as_ref().map_or_else(
            || {
                rect()
                    .expanded()
                    .center()
                    .child(
                        label()
                            .color(palette().t2)
                            .text(tr!("reader-loading-chapter")),
                    )
                    .into_element()
            },
            |data| {
                chapter_body(
                    &reader,
                    data,
                    &highlights,
                    gesture,
                    others,
                    (washed, scroll_ctx),
                    wide,
                )
            },
        );
        let (on_back, on_forward) = history_handlers(&reader, has_back, has_forward);
        let column = rect()
            .width(Size::flex(1.))
            .height(Size::fill())
            .content(Content::Flex)
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::flex(1.))
                    .child(body),
            )
            .child(bottom_nav::bottom_nav(
                &book_name,
                current_chapter,
                bottom_nav::BottomNavCallbacks {
                    on_prev: {
                        let reader = reader.clone();
                        move || reader.step(false)
                    },
                    on_next: {
                        let reader = reader.clone();
                        move || reader.step(true)
                    },
                    on_open_picker: {
                        let reader = reader.clone();
                        move || nav::open_books(&reader)
                    },
                    on_back,
                    on_forward,
                },
            ));
        rect()
            .width(Size::fill())
            .height(Size::fill())
            .horizontal()
            .content(Content::Flex)
            .on_sized(move |e: Event<SizedEventData>| width.set_if_modified(e.area.width()))
            .child(column)
            .child(refs::Panel { reader })
    }
}

/// Whether `width` leaves room for the panel beside the text, kept on the
/// reader for the selection bar.
fn track_wide(reader: &Reader, width: f32) -> bool {
    let wide = width >= refs::ROOM_FOR_PANEL;
    let mut known = reader.wide;
    known.set_if_modified(wide);
    wide
}

/// The bottom bar's back and forward handlers, where there is history.
fn history_handlers(
    reader: &Reader,
    has_back: bool,
    has_forward: bool,
) -> (
    Option<bottom_nav::NavHandler>,
    Option<bottom_nav::NavHandler>,
) {
    let on_back = has_back.then(|| {
        let reader = reader.clone();
        Box::new(move || reader.history(true)) as bottom_nav::NavHandler
    });
    let on_forward = has_forward.then(|| {
        let reader = reader.clone();
        Box::new(move || reader.history(false)) as bottom_nav::NavHandler
    });
    (on_back, on_forward)
}

/// The chapter: verses with highlights, footnotes and cross-references.
#[cfg_attr(feature = "sismo", sismo::function("bible::chapter_body"))]
fn chapter_body(
    reader: &Reader,
    data: &ChapterRow,
    highlights: &[BibleBookmark],
    gesture: highlight::Gesture,
    others: Rc<Vec<reader::Other>>,
    (washed, scroll_ctx): (Option<u16>, VerseScrollCtx),
    wide: bool,
) -> Element {
    let annotations = reader.annotations(data);
    let reading = reader::Reading {
        cross_refs: annotations.cross_refs,
        footnotes: annotations.footnotes,
        passages: annotations.passages,
        on_jump: EventHandler::new({
            let reader = reader.clone();
            move |(book, chapter, verse): (String, u16, u16)| reader.go(&book, chapter, verse)
        }),
        on_refs: EventHandler::new({
            let reader = reader.clone();
            move |verse: u16| refs::open(&reader, verse, wide)
        }),
        refs_open: reader
            .refs
            .read()
            .as_ref()
            .filter(|refs| refs.here(reader))
            .map(|refs| refs.verse),
        on_highlight: gesture.handler(reader),
        on_tap: gesture.tap_handler(reader),
        preview: gesture.preview(),
        selected: gesture.selected(reader),
        others,
        font_size: 22.0,
        line_height: 1.65,
    };
    let highlights: Vec<&BibleBookmark> = highlights.iter().collect();
    reader::chapter_view(
        &plan_chapter(data),
        &highlights,
        &reading,
        washed,
        Some(scroll_ctx),
    )
    .into_element()
}

/// Publisher footnotes of the chapter; one citing a verse ("Cited in
/// John 3:16") jumps there. The citation is read with the book names of
/// the translation the footnote belongs to.
#[cfg_attr(feature = "sismo", sismo::function("bible::footnotes_load"))]
fn footnotes(db: &Db, data: &ChapterRow) -> Vec<FootnoteView> {
    db.footnotes_for_chapter(&data.bible_id, &data.book_id, data.chapter)
        .unwrap_or_default()
        .into_iter()
        .map(|row| {
            let target = crate::reference::parse(&row.text).and_then(|parsed| {
                let anchor = crate::resolver::resolve_parsed(db, &data.bible_id, &parsed)?;
                Some((anchor.book_id, anchor.start_chapter, anchor.start_verse))
            });
            FootnoteView {
                src_verse: row.verse,
                caller: row.caller,
                text: row.text,
                target,
            }
        })
        .collect()
}

/// Parallel passages under the chapter's headings (`(Mt. 5.1-12; Lc. 6.20-23)`),
/// each with where it jumps, read with the book names and abbreviations of
/// the translation.
#[cfg_attr(feature = "sismo", sismo::function("bible::passages_load"))]
fn passages(
    db: &Db,
    data: &ChapterRow,
) -> std::collections::HashMap<String, Vec<reader::PassageView>> {
    data.headers
        .iter()
        .filter(|header| header.level >= 3)
        .filter_map(|header| {
            let passages = crate::reference::passages(&header.text)?
                .into_iter()
                .map(|(label, parsed)| reader::PassageView {
                    label,
                    target: crate::resolver::resolve_parsed(db, &data.bible_id, &parsed)
                        .map(|anchor| (anchor.book_id, anchor.start_chapter, anchor.start_verse)),
                })
                .collect();
            Some((header.text.clone(), passages))
        })
        .collect()
}

/// Cross-references of the chapter; the panel reads their text.
#[cfg_attr(feature = "sismo", sismo::function("bible::cross_refs_load"))]
fn cross_refs(db: &Db, data: &ChapterRow) -> Vec<CrossRefView> {
    db.cross_refs_for_chapter(&data.book_id, data.chapter)
        .unwrap_or_default()
        .into_iter()
        .map(|row| CrossRefView {
            src_verse: row.src_verse,
            label: format!(
                "{} {}:{}",
                crate::canon::short_name(&row.tgt_book),
                row.tgt_chap,
                row.tgt_verse
            ),
            tgt_book: row.tgt_book,
            tgt_chap: row.tgt_chap,
            tgt_verse: row.tgt_verse,
        })
        .collect()
}

/// Which chapter, as shown, a set of [`Annotations`] belongs to.
#[derive(Clone, PartialEq, Eq)]
struct AnnotationKey {
    bible: String,
    book: String,
    chapter: u16,
    cross_refs: bool,
    footnotes_landed: u32,
}

/// What a chapter shows besides its text, by verse.
#[derive(Clone)]
struct Annotations {
    cross_refs: Rc<std::collections::HashMap<u16, Vec<CrossRefView>>>,
    footnotes: Rc<std::collections::HashMap<u16, Vec<FootnoteView>>>,
    /// The passages each parallel heading of the chapter names, by its text.
    passages: Rc<std::collections::HashMap<String, Vec<reader::PassageView>>>,
}

impl Reader {
    /// The annotations of `data`, read from the database only when the
    /// chapter, the settings or its footnotes changed: the reader renders
    /// again on every flash, colour tried and panel toggle.
    #[cfg_attr(feature = "sismo", sismo::function("bible::annotations"))]
    fn annotations(&self, data: &ChapterRow) -> Annotations {
        let show_cross_refs = plugin_config::effective_enable_crossref(self.kind.config());
        let key = AnnotationKey {
            bible: data.bible_id.clone(),
            book: data.book_id.clone(),
            chapter: data.chapter,
            cross_refs: show_cross_refs,
            footnotes_landed: *self.footnotes_landed.read(),
        };
        if let Some((held, annotations)) = self.annotations.borrow().as_ref()
            && *held == key
        {
            #[cfg(feature = "sismo")]
            sismo::instant!("bible::annotations_cached");
            return annotations.clone();
        }
        let cross_refs = if show_cross_refs {
            cross_refs(&self.db, data)
        } else {
            Vec::new()
        };
        let annotations = Annotations {
            cross_refs: Rc::new(cross_refs_by_verse(&cross_refs)),
            footnotes: Rc::new(footnotes_by_verse(&footnotes(&self.db, data))),
            passages: Rc::new(passages(&self.db, data)),
        };
        *self.annotations.borrow_mut() = Some((key, annotations.clone()));
        annotations
    }
}
