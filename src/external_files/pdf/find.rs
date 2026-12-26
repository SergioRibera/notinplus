//! Looking for words in an opened PDF, for the find bar.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use freya::prelude::*;
use freya_pdf::{PdfSearchIndex, SearchHit};
use notin_plugin::doc::DocId;
use notin_plugin::find::{FindReply, FindRequest, FindStep, Matches, off_thread};
use notin_ui_kit::theme::palette;

use crate::find::sheet::{has_text, hits};

/// Room kept above what is shown: the find bar covers the top.
const ROOM_ABOVE: f32 = 120.0;
const ROOM_BELOW: f32 = 48.0;
/// Space between a word and the edge of its wash.
const WORD_ROOM: f32 = 2.0;

/// A box on a page, in the points of the page.
type Line = freya_canvas_bg::Rect;

/// The words being shown: a page and a box for each line they are on.
#[derive(Clone, Default, PartialEq)]
pub(super) struct Marked {
    page: usize,
    lines: Rc<Vec<Line>>,
}

impl Marked {
    /// The boxes on `page`.
    pub(super) fn on(&self, page: usize) -> Rc<Vec<Line>> {
        if self.page == page {
            Rc::clone(&self.lines)
        } else {
            Rc::default()
        }
    }
}

/// The wash behind the words in `line`, on a page drawn at `scale`.
pub(super) fn wash(line: &Line, scale: f32) -> Rect {
    let room = 2.0 * WORD_ROOM;
    rect()
        .position(
            Position::new_absolute()
                .left(line.min_x.mul_add(scale, -WORD_ROOM))
                .top(line.min_y.mul_add(scale, -WORD_ROOM)),
        )
        .width(Size::px((line.max_x - line.min_x).mul_add(scale, room)))
        .height(Size::px((line.max_y - line.min_y).mul_add(scale, room)))
        // Over the bitmap of the page.
        .layer(Layer::Relative(1))
        .corner_radius(WORD_ROOM)
        .background(palette().accent.with_a(90))
}

/// The column of pages as it is laid out now.
#[derive(Clone, Default)]
pub(super) struct Column(Rc<Laid>);

#[derive(Default)]
struct Laid {
    /// Top and height of each page.
    placed: RefCell<Rc<Vec<(f32, f32)>>>,
    width: Cell<f32>,
    /// Height of the view over it.
    height: Cell<f32>,
}

impl Column {
    pub(super) fn lay(&self, placed: &Rc<Vec<(f32, f32)>>, width: f32) {
        self.0.placed.replace(Rc::clone(placed));
        self.0.width.set(width);
    }

    pub(super) fn set_height(&self, height: f32) {
        self.0.height.set(height);
    }

    /// The first page with something below `y`.
    fn page_at(&self, y: f32) -> usize {
        self.0
            .placed
            .borrow()
            .partition_point(|(top, height)| top + height <= y)
    }

    /// Where `line` of `page`, `page_width` points wide, is.
    fn line(&self, page: usize, line: &Line, page_width: f32) -> Option<(f32, f32)> {
        let (top, _) = self.0.placed.borrow().get(page).copied()?;
        let scale = self.0.width.get() / page_width.max(1.0);
        Some((
            line.min_y.mul_add(scale, top),
            line.max_y.mul_add(scale, top),
        ))
    }
}

/// What the finder keeps while the bar is open.
#[derive(Default)]
struct Seen {
    matches: Matches<SearchHit>,
    /// The page the reader was at when they started.
    from: usize,
}

#[derive(Clone)]
struct Finder {
    index: PdfSearchIndex,
    scroll: ScrollController,
    column: Column,
    marked: State<Marked>,
    seen: Rc<RefCell<Seen>>,
    /// Number of the latest request, for older searches to give up.
    latest: Arc<AtomicU64>,
}

/// Let the file on screen as `doc` be searched. Returns the words to wash.
pub(super) fn use_find(
    doc: DocId,
    index: &PdfSearchIndex,
    scroll: ScrollController,
    column: &Column,
) -> State<Marked> {
    let marked = use_state(Marked::default);
    let finder = use_hook(|| Finder {
        index: index.clone(),
        scroll,
        column: column.clone(),
        marked,
        seen: Rc::default(),
        latest: Arc::default(),
    });
    crate::find::use_finder(doc, move |request| finder.take(request));
    marked
}

fn page_of(hit: SearchHit) -> usize {
    usize::try_from(hit.page.0).unwrap_or(usize::MAX)
}

impl Finder {
    fn take(&self, request: FindRequest) {
        let id = self.latest.fetch_add(1, Ordering::Relaxed) + 1;
        match request.step {
            FindStep::Closed => {
                self.seen.replace(Seen::default());
                self.mark(Marked::default());
                return;
            }
            FindStep::Opened => {
                self.seen.borrow_mut().from = self.column.page_at(self.top());
            }
            _ => {}
        }
        spawn(self.clone().run(request, id));
    }

    fn current(&self, id: u64) -> bool {
        self.latest.load(Ordering::Relaxed) == id
    }

    /// How far down the column the view starts.
    fn top(&self) -> f32 {
        -self.scroll.position().y
    }

    fn mark(&self, now: Marked) {
        let mut marked = self.marked;
        marked.set_if_modified(now);
    }

    #[allow(clippy::future_not_send, reason = "runs on the UI executor")]
    async fn run(self, request: FindRequest, id: u64) {
        let query = request.query.clone();
        let blank = query.trim().is_empty();
        let (index, latest) = (self.index.clone(), Arc::clone(&self.latest));
        let looked = off_thread(move || {
            sismo::scope!("external_files::pdf_find");
            let found = if blank {
                Vec::new()
            } else {
                hits(&index, &query, || latest.load(Ordering::Relaxed) == id)?
            };
            let textless = found.is_empty() && !has_text(&index);
            Some((found, textless))
        })
        .await
        .flatten();
        let Some((found, textless)) = looked.filter(|_| self.current(id)) else {
            return;
        };
        let count = found.len();
        let (at, shown) = {
            let mut seen = self.seen.borrow_mut();
            // From the page in view on.
            let first = found.iter().position(|hit| page_of(*hit) >= seen.from);
            let at = seen
                .matches
                .take(&request.step, found, first.unwrap_or_default());
            (at, seen.matches.current().copied())
        };
        request.answer(if textless {
            FindReply::no_text()
        } else if blank {
            FindReply::idle()
        } else {
            FindReply::found(at, count)
        });
        self.show(shown, id).await;
    }

    /// Wash `hit` and bring it into view; `None` takes the wash off.
    #[allow(clippy::future_not_send, reason = "runs on the UI executor")]
    async fn show(&self, hit: Option<SearchHit>, id: u64) {
        let Some(hit) = hit else {
            self.mark(Marked::default());
            return;
        };
        let index = self.index.clone();
        let lines = off_thread(move || {
            index
                .hit_rects(hit)
                .inspect_err(|err| tracing::warn!("where a match is: {err}"))
                .unwrap_or_default()
        })
        .await
        .unwrap_or_default();
        if !self.current(id) {
            return;
        }
        let page = page_of(hit);
        if let Some(line) = lines.first() {
            self.bring(page, line);
        }
        self.mark(Marked {
            page,
            lines: Rc::new(lines),
        });
    }

    /// Scroll so that `line` of `page` shows clear of the bar.
    fn bring(&self, page: usize, line: &Line) {
        let sizes = self.index.document().page_sizes();
        let Some((top, bottom)) = sizes
            .get(page)
            .and_then(|(width, _)| self.column.line(page, line, *width))
        else {
            return;
        };
        let (seen, height) = (self.top(), self.column.0.height.get());
        if top >= seen + ROOM_ABOVE && bottom <= seen + height - ROOM_BELOW {
            return;
        }
        // A third of the way down leaves what leads to it in sight.
        let room = (height / 3.0).max(ROOM_ABOVE);
        let mut scroll = self.scroll;
        #[allow(clippy::cast_possible_truncation, reason = "pixel offsets")]
        scroll.scroll_to_y(-((top - room).max(0.0) as i32));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_where_its_page_is_drawn() {
        let column = Column::default();
        column.lay(&Rc::new(vec![(16.0, 800.0), (832.0, 800.0)]), 400.0);
        let line = Line {
            min_x: 10.0,
            min_y: 100.0,
            max_x: 60.0,
            max_y: 110.0,
        };
        assert_eq!(column.line(1, &line, 200.0), Some((1032.0, 1052.0)));
        assert_eq!(column.line(2, &line, 200.0), None);
        assert_eq!(column.page_at(0.0), 0);
        assert_eq!(column.page_at(816.0), 1);
    }
}
