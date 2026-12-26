//! Looking for words in the note, for the find bar of the shell. Any page
//! that shows markdown with the editor can use it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use freya::prelude::*;
use freya_markdown_editor::document::TextTarget;
use freya_markdown_editor::prelude::*;
use notin_sdk::face::FaceContext;
use notin_sdk::find::{FindReply, FindRequest, FindStep, Matches, off_thread};
use notin_sdk::text::find_all;

use crate::kind::NotesKind;

/// Room kept above what is shown: the find bar covers the top.
const ROOM_ABOVE: f32 = 96.0;
const ROOM_BELOW: f32 = 48.0;
/// How long to wait for a block to be laid out before measuring in it.
const LAYOUT_TRIES: u32 = 24;
const LAYOUT_RETRY: Duration = Duration::from_millis(25);

/// Where the words of a match are: a text field and its UTF-16 range.
type Place = (TextTarget, std::ops::Range<usize>);

/// What the search needs of the page.
#[derive(Clone)]
pub struct Page {
    pub controller: EditorController,
    pub scroll: ScrollController,
    /// Where the scrolled view is laid out.
    pub viewport: State<Option<Area>>,
    /// Top of the content of the view, which moves as it scrolls.
    pub content_top: Rc<Cell<f32>>,
}

impl std::fmt::Debug for Page {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Page")
            .field("content_top", &self.content_top)
            .finish_non_exhaustive()
    }
}

impl Page {
    /// Top and bottom of what is on screen, from the top of the note.
    fn seen(&self) -> Option<(f32, f32)> {
        let viewport = (*self.viewport.peek())?;
        let top = viewport.min_y() - self.content_top.get();
        Some((top, top + viewport.height()))
    }

    /// The first text field on screen, by its place in the note.
    fn first_seen(&self) -> usize {
        let Some((top, _)) = self.seen() else {
            return 0;
        };
        self.controller
            .with_document(Document::targets)
            .iter()
            .position(|target| {
                self.controller
                    .block_bounds(target.block)
                    .is_some_and(|(_, bottom)| bottom > top)
            })
            .unwrap_or(0)
    }

    /// Bring the match being shown into view, once it is laid out.
    #[allow(clippy::future_not_send, reason = "runs on the UI executor")]
    async fn reveal(&self, (target, _): &Place, wanted: impl Fn() -> bool) {
        // Blocks far away are drawn once they are near, and drawing them
        // corrects the height they were given: go again until it stays.
        let mut settled = false;
        for _ in 0..LAYOUT_TRIES {
            async_io::Timer::after(LAYOUT_RETRY).await;
            if !wanted() {
                return;
            }
            if let Some(bounds) = self.controller.found_bounds() {
                let there = self.bring(bounds);
                if there && settled {
                    return;
                }
                settled = there;
            } else if let Some((top, _)) = self.controller.block_bounds(target.block) {
                self.bring((top, top));
                settled = false;
            }
        }
    }

    /// Scroll so that `top` to `bottom` shows clear of the bar. Whether it
    /// already did.
    fn bring(&self, (top, bottom): (f32, f32)) -> bool {
        let Some((seen_top, seen_bottom)) = self.seen() else {
            return false;
        };
        if top >= seen_top + ROOM_ABOVE && bottom <= seen_bottom - ROOM_BELOW {
            return true;
        }
        // A third of the way down leaves what leads to it in sight.
        let room = ((seen_bottom - seen_top) / 3.0).max(ROOM_ABOVE);
        let mut scroll = self.scroll;
        #[allow(clippy::cast_possible_truncation, reason = "pixel offsets")]
        scroll.scroll_to_y(-((top - room).max(0.0) as i32));
        false
    }
}

#[derive(Default)]
struct Kept {
    matches: Matches<Place>,
    /// The text field the reader was at when they started.
    from: usize,
}

/// Every place of `texts` that says `query`, with the index of its text.
fn look(texts: &[(TextTarget, String)], query: &str) -> Vec<(usize, Place)> {
    texts
        .iter()
        .enumerate()
        .flat_map(|(index, (target, text))| {
            // Counted on from the last match: a long text is read once.
            let (mut read, mut units) = (0, 0);
            find_all(text, query).into_iter().map(move |range| {
                units += text[read..range.start].encode_utf16().count();
                let start = units;
                units += text[range.clone()].encode_utf16().count();
                read = range.end;
                (index, (*target, start..units))
            })
        })
        .collect()
}

/// Let the note be searched. Returns the words to wash in the editor.
#[cfg_attr(feature = "sismo", sismo::function("notes::use_find"))]
pub(crate) fn use_find(
    ctx: &FaceContext<NotesKind>,
    page: &Page,
    markdown: State<String>,
) -> State<Rc<Vec<FoundText>>> {
    let (found, answer) = use_finder(page, markdown);
    ctx.use_find(answer);
    found
}

/// The search over a page: the words to wash in the editor, and what
/// answers the find bar. A hook: call it from the page's render.
pub fn use_finder(
    page: &Page,
    markdown: State<String>,
) -> (
    State<Rc<Vec<FoundText>>>,
    impl FnMut(FindRequest) + 'static + use<>,
) {
    let mut found = use_state(Rc::<Vec<FoundText>>::default);
    // An edit moves the words from under the wash; the next step finds
    // them again.
    use_side_effect(move || {
        let _ = markdown.read();
        if !found.peek().is_empty() {
            found.set(Rc::default());
        }
    });
    let kept = use_hook(|| Rc::new(RefCell::new(Kept::default())));
    let latest = use_hook(|| Rc::new(Cell::new(0_u64)));
    let answer = {
        let page = page.clone();
        move |request: FindRequest| {
            latest.set(latest.get().wrapping_add(1));
            match request.step {
                FindStep::Opened => kept.borrow_mut().from = page.first_seen(),
                FindStep::Closed => {
                    kept.replace(Kept::default());
                    if !found.peek().is_empty() {
                        found.set(Rc::default());
                    }
                    return;
                }
                _ => {}
            }
            let (page, kept, latest) = (page.clone(), Rc::clone(&kept), Rc::clone(&latest));
            spawn(run(page, kept, latest, found, request));
        }
    };
    (found, answer)
}

#[allow(clippy::future_not_send, reason = "runs on the UI executor")]
async fn run(
    page: Page,
    kept: Rc<RefCell<Kept>>,
    latest: Rc<Cell<u64>>,
    mut found: State<Rc<Vec<FoundText>>>,
    request: FindRequest,
) {
    let id = latest.get();
    let wanted = || latest.get() == id;
    let query = request.query.clone();
    let places = if query.trim().is_empty() {
        Vec::new()
    } else {
        // Comments show only while writing.
        let reading = page.controller.active_format().read_only;
        let hidden = |document: &Document, target: &TextTarget| {
            reading
                && document
                    .block(target.block)
                    .is_some_and(|block| matches!(block.kind, BlockKind::Comment(_)))
        };
        let texts: Vec<(TextTarget, String)> = page.controller.with_document(|document| {
            document
                .targets()
                .into_iter()
                .filter(|target| !hidden(document, target))
                .filter_map(|target| Some((target, document.inline(target)?.text().to_owned())))
                .collect()
        });
        off_thread(move || look(&texts, &query))
            .await
            .unwrap_or_default()
    };
    if !wanted() {
        return;
    }
    let (at, shown, wash) = {
        let mut kept = kept.borrow_mut();
        let from = kept.from;
        let first = places.iter().position(|(index, _)| *index >= from);
        let places = places.into_iter().map(|(_, place)| place).collect();
        let at = kept.matches.take(&request.step, places, first.unwrap_or(0));
        let wash: Vec<FoundText> = kept
            .matches
            .all()
            .iter()
            .enumerate()
            .map(|(index, (target, range))| FoundText {
                target: *target,
                range: range.clone(),
                current: Some(index) == at,
            })
            .collect();
        (at, kept.matches.current().cloned(), wash)
    };
    request.answer(if request.query.trim().is_empty() {
        FindReply::idle()
    } else {
        FindReply::found(at, wash.len())
    });
    let wash = Rc::new(wash);
    if *found.peek() != wash {
        found.set(wash);
    }
    if let Some(place) = shown {
        page.reveal(&place, wanted).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_counted_as_the_editor_does() {
        let document = Document::parse("Fe 😀 y **fé**\n\nnada\n\n- fe");
        let texts: Vec<(TextTarget, String)> = document
            .targets()
            .into_iter()
            .filter_map(|target| Some((target, document.inline(target)?.text().to_owned())))
            .collect();
        let found: Vec<(usize, std::ops::Range<usize>)> = look(&texts, "fe")
            .into_iter()
            .map(|(index, (_, range))| (index, range))
            .collect();
        assert_eq!(found, [(0, 0..2), (0, 8..10), (2, 0..2)]);
    }
}
