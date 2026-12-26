//! Looking for words on a sheet: the texts, points and zones of a canvas,
//! and the pages of the PDF under it.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use freya::prelude::*;
use freya_canvas_bg::PageId;
use freya_pdf::{PdfSearchIndex, SearchHit};
use notin_plugin::find::{FindReply, FindRequest, FindStep, Matches, off_thread};
use notin_plugin::services::HostServices;
use notin_plugin::text::find_all;

use crate::app::CanvasMount;
use crate::canvas::{Board, Found, glide, lock};

/// How often, and for how long, a search waits for the file to open.
const OPEN_POLL: Duration = Duration::from_millis(50);
const OPEN_TRIES: usize = 600;

/// World rectangle `(x, y, w, h)` of a page.
type PageRect = (f32, f32, f32, f32);

/// The text of an open PDF and where its pages lie.
#[derive(Clone)]
pub(crate) struct Pages {
    pub(crate) index: PdfSearchIndex,
    pub(crate) rects: Vec<PageRect>,
}

/// The pages of a PDF once it opens.
pub(crate) type PagesSlot = Arc<Mutex<Option<Pages>>>;

/// Something that matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
    Ink(Found),
    Page(SearchHit),
}

/// Something to look in: a thing on the sheet, how far down it is, and its
/// words as markdown.
type Words = Vec<(Found, f32, String)>;

/// What of `words` says `query`.
fn on_sheet(words: Words, query: &str) -> Vec<(f32, Spot)> {
    words
        .into_iter()
        .filter(|(_, _, markdown)| {
            crate::collections::live::said(markdown)
                .iter()
                .any(|line| !find_all(line, query).is_empty())
        })
        .map(|(found, y, _)| (y, Spot::Ink(found)))
        .collect()
}

fn page_count(index: &PdfSearchIndex) -> u64 {
    u64::try_from(index.document().page_count()).unwrap_or(u64::MAX)
}

/// What the pages of a PDF say of `query`, in order; `None` once `wanted`
/// says that nobody waits for it any more.
pub(crate) fn hits(
    index: &PdfSearchIndex,
    query: &str,
    wanted: impl Fn() -> bool,
) -> Option<Vec<SearchHit>> {
    let mut found = Vec::new();
    for page in (0..page_count(index)).map(PageId) {
        if !wanted() {
            return None;
        }
        let text = match index.page_text(page) {
            Ok(text) => text,
            Err(err) => {
                tracing::warn!("text of page {}: {err}", page.0);
                continue;
            }
        };
        found.extend(find_all(&text, query).into_iter().map(|range| SearchHit {
            page,
            char_offset: range.start,
            match_len: range.len(),
        }));
    }
    Some(found)
}

/// Whether some page of a PDF has words; a scan has none.
pub(crate) fn has_text(index: &PdfSearchIndex) -> bool {
    (0..page_count(index)).any(|page| {
        index
            .page_text(PageId(page))
            .is_ok_and(|text| !text.trim().is_empty())
    })
}

impl Pages {
    /// What the pages say of `query`, see [`hits`].
    fn matches(&self, query: &str, wanted: impl Fn() -> bool) -> Option<Vec<(f32, Spot)>> {
        let hits = hits(&self.index, query, wanted)?;
        Some(
            hits.into_iter()
                .map(|hit| (self.top(hit.page.0), Spot::Page(hit)))
                .collect(),
        )
    }

    fn top(&self, page: u64) -> f32 {
        usize::try_from(page)
            .ok()
            .and_then(|page| self.rects.get(page))
            .map_or(0.0, |rect| rect.1)
    }

    /// How many pages start at or above `y`.
    fn pages_down_to(&self, y: f32) -> usize {
        self.rects.partition_point(|rect| rect.1 <= y.max(0.0))
    }

    /// World boxes of `hit`, one per line it is on.
    fn boxes(&self, hit: SearchHit) -> Vec<crate::canvas::Bounds> {
        let Some((x, y, ..)) = usize::try_from(hit.page.0)
            .ok()
            .and_then(|page| self.rects.get(page).copied())
        else {
            return Vec::new();
        };
        self.index
            .hit_rects(hit)
            .inspect_err(|err| tracing::warn!("where a match is: {err}"))
            .unwrap_or_default()
            .into_iter()
            .map(|r| (r.min_x + x, r.min_y + y, r.max_x + x, r.max_y + y))
            .collect()
    }
}

/// What the finder keeps while the bar is open.
#[derive(Default)]
struct Seen {
    matches: Matches<Spot>,
    /// How far down the reader was when they started.
    from: f32,
}

#[derive(Clone)]
struct Finder {
    mount: CanvasMount,
    pages: Option<PagesSlot>,
    seen: Rc<RefCell<Seen>>,
    /// Number of the latest request, for older searches to give up.
    latest: Arc<AtomicU64>,
}

impl Finder {
    fn board(&self) -> Option<Arc<Mutex<Board>>> {
        crate::active_boards::get(self.mount)
    }

    fn current(&self, id: u64) -> bool {
        self.latest.load(Ordering::Relaxed) == id
    }

    /// The pages, waiting for the file to open. `None` on a canvas, when
    /// the file never opens or when nobody waits any more.
    #[allow(clippy::future_not_send, reason = "runs on the UI executor")]
    async fn pages(&self, request: &FindRequest, id: u64) -> Option<Pages> {
        let slot = self.pages.as_ref()?;
        for tries in 0..OPEN_TRIES {
            let pages = slot.lock().unwrap_or_else(PoisonError::into_inner).clone();
            if pages.is_some() || !self.current(id) {
                return pages;
            }
            if tries == 0 {
                request.answer(FindReply::searching());
            }
            async_io::Timer::after(OPEN_POLL).await;
        }
        None
    }

    #[allow(clippy::future_not_send, reason = "runs on the UI executor")]
    async fn run(self, request: FindRequest, id: u64) {
        let pages = self.pages(&request, id).await;
        let Some(board) = self.board().filter(|_| self.current(id)) else {
            return;
        };
        let words = lock(&board).words_down();
        drop(board);
        let query = request.query.clone();
        if query.trim().is_empty() {
            self.idle(&request, id, pages, words.is_empty()).await;
            return;
        }
        let nothing_written = words.is_empty();
        let is_pdf = self.pages.is_some();
        let looked_in = pages.clone();
        let latest = Arc::clone(&self.latest);
        let found = off_thread(move || {
            sismo::scope!("find::sheet");
            let wanted = || latest.load(Ordering::Relaxed) == id;
            let mut all = match &looked_in {
                Some(pages) => pages.matches(&query, wanted)?,
                None => Vec::new(),
            };
            // Page by page, what is written on it after what it says.
            all.extend(on_sheet(words, &query));
            if let Some(pages) = &looked_in {
                all.sort_by_key(|(y, _)| pages.pages_down_to(*y));
            }
            let blank = all.is_empty()
                && is_pdf
                && nothing_written
                && looked_in
                    .as_ref()
                    .is_none_or(|pages| !has_text(&pages.index));
            Some((all, blank))
        })
        .await
        .flatten();
        let Some((found, blank)) = found.filter(|_| self.current(id)) else {
            return;
        };
        let at = self.settle(&request.step, &found, pages.as_ref());
        request.answer(if blank {
            FindReply::no_text()
        } else {
            FindReply::found(at, found.len())
        });
        let spot = at.and_then(|at| found.get(at)).map(|(_, spot)| *spot);
        self.show(spot.map(|spot| (spot, pages)), id).await;
    }

    /// Nothing is typed: take the mark off and say whether there is
    /// anything to look in.
    #[allow(clippy::future_not_send, reason = "runs on the UI executor")]
    async fn idle(&self, request: &FindRequest, id: u64, pages: Option<Pages>, unwritten: bool) {
        self.show(None, id).await;
        let blank = self.pages.is_some()
            && unwritten
            && match pages {
                Some(pages) => !off_thread(move || has_text(&pages.index))
                    .await
                    .unwrap_or(true),
                None => true,
            };
        if !self.current(id) {
            return;
        }
        self.seen.borrow_mut().matches = Matches::default();
        request.answer(if blank {
            FindReply::no_text()
        } else {
            FindReply::idle()
        });
    }

    /// Keep what was `found` and choose which one shows after `step`.
    fn settle(
        &self,
        step: &FindStep,
        found: &[(f32, Spot)],
        pages: Option<&Pages>,
    ) -> Option<usize> {
        let mut seen = self.seen.borrow_mut();
        // From the page in view on; a canvas has no reading start.
        let first = pages.and_then(|pages| {
            let page = pages.pages_down_to(seen.from);
            found
                .iter()
                .position(|(y, _)| pages.pages_down_to(*y) >= page)
        });
        let spots = found.iter().map(|(_, spot)| *spot).collect();
        seen.matches.take(step, spots, first.unwrap_or(0))
    }

    /// Mark `spot` and take the view to it; `None` takes the mark off.
    #[allow(clippy::future_not_send, reason = "runs on the UI executor")]
    async fn show(&self, spot: Option<(Spot, Option<Pages>)>, id: u64) {
        let boxes = match &spot {
            Some((Spot::Page(hit), Some(pages))) => {
                let (hit, pages) = (*hit, pages.clone());
                off_thread(move || pages.boxes(hit))
                    .await
                    .unwrap_or_default()
            }
            _ => Vec::new(),
        };
        let Some(board) = self.board().filter(|_| self.current(id)) else {
            return;
        };
        let view = {
            let mut board = lock(&board);
            match spot {
                Some((Spot::Ink(found), _)) => {
                    board.mark_found(Some(found));
                    board.view_on_found(found)
                }
                Some((Spot::Page(_), _)) => {
                    let view = board.view_on_line(&boxes);
                    board.mark_words(boxes);
                    view
                }
                None => {
                    board.mark_found(None);
                    None
                }
            }
        };
        if let Some(view) = view {
            glide(&board, view);
        }
    }
}

/// The document and the pane a sheet is searched as.
pub(crate) fn searched(
    mount: CanvasMount,
) -> (
    notin_plugin::doc::DocId,
    Option<notin_plugin::face::PaneKey>,
) {
    match mount {
        CanvasMount::Item { id, slot } => (
            crate::plugins::content::doc_id(id),
            slot.map(crate::plugins::faces::pane_key),
        ),
        CanvasMount::Ephemeral(id) => (super::scratch_doc(id), None),
    }
}

/// Let the sheet of `mount` be searched, with the `pages` under it when it
/// is a PDF.
#[sismo::function("find::use_sheet")]
pub(crate) fn use_sheet(mount: CanvasMount, pages: Option<PagesSlot>) {
    use_hook(move || {
        let (doc, pane) = searched(mount);
        let requests = crate::plugins::host::shell().finds(doc, pane);
        let finder = Finder {
            mount,
            pages,
            seen: Rc::default(),
            latest: Arc::default(),
        };
        spawn(traced!("task::find::sheet", async move {
            while let Ok(request) = requests.recv_async().await {
                let id = finder.latest.fetch_add(1, Ordering::Relaxed) + 1;
                if request.step == FindStep::Closed {
                    finder.seen.replace(Seen::default());
                    finder.show(None, id).await;
                    continue;
                }
                if request.step == FindStep::Opened {
                    let from = finder.board().and_then(|board| lock(&board).world_top());
                    finder.seen.borrow_mut().from = from.unwrap_or(0.0);
                }
                spawn(finder.clone().run(request, id));
            }
        }));
    });
}
