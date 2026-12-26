//! Search in the Bible, for the find bar of the shell: words in the
//! verses, or a reference ("Juan 3:16") that goes straight there.
//!
//! The closest verses are listed; the next and the previous one are those
//! of the open translation in reading order. Typing alone leaves the
//! chapter being read where it is.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use freya::prelude::*;
use notin_i18n::tr;
use notin_sdk::face::FaceContext;
use notin_sdk::find::{FindReply, FindRequest, FindRow, FindRun, FindStep, off_thread, walk};

use super::Reader;
use crate::db::{BibleRow, BookRow, Db, SearchHit};
use crate::kind::BibleKind;
use crate::ui::search::{SearchHitView, hit_to_view};

/// Most verse matches listed.
const LIMIT: usize = 50;

/// A verse of a translation; verse 0 is the whole chapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
    bible: String,
    book: String,
    chapter: u16,
    verse: u16,
}

impl Place {
    fn of(hit: &SearchHit) -> Self {
        Self {
            bible: hit.bible_id.clone(),
            book: hit.book_id.clone(),
            chapter: hit.chapter,
            verse: hit.verse,
        }
    }

    /// The verse, when this is in the chapter `reader` shows.
    pub(super) fn in_view(&self, reader: &Reader) -> Option<u16> {
        let state = reader.state.read();
        (self.bible == state.bible_id
            && self.book == state.current_book
            && self.chapter == state.current_chapter)
            .then_some(self.verse)
    }
}

/// What was searched: the words, whether in every translation, and the one
/// open when it is not.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Asked {
    query: String,
    everywhere: bool,
    bible: String,
}

/// What a search found.
#[derive(Default)]
struct Found {
    asked: Asked,
    /// What the list shows.
    rows: Vec<FindRow>,
    /// Where each row goes.
    targets: Vec<Place>,
    /// Whether the first row is the reference typed.
    reference: bool,
    /// Where next and previous go.
    path: Vec<Place>,
    at: Option<usize>,
}

/// Let the Bible be searched. Returns the verse to keep washed.
#[cfg_attr(feature = "sismo", sismo::function("bible::use_find"))]
pub(super) fn use_find(ctx: &FaceContext<BibleKind>, reader: &Reader) -> State<Option<Place>> {
    let mut shown = use_state(|| None::<Place>);
    let found = use_hook(|| Rc::new(RefCell::new(Found::default())));
    let latest = use_hook(|| Rc::new(Cell::new(0_u64)));
    ctx.use_find({
        let reader = reader.clone();
        move |request| {
            let id = latest.get().wrapping_add(1);
            latest.set(id);
            if request.step == FindStep::Closed {
                found.replace(Found::default());
                shown.set_if_modified(None);
                return;
            }
            let (reader, found, latest) = (reader.clone(), Rc::clone(&found), Rc::clone(&latest));
            spawn(run(reader, found, shown, request, move || {
                latest.get() == id
            }));
        }
    });
    shown
}

#[allow(clippy::future_not_send, reason = "runs on the UI executor")]
async fn run(
    reader: Reader,
    found: Rc<RefCell<Found>>,
    mut shown: State<Option<Place>>,
    request: FindRequest,
    wanted: impl Fn() -> bool,
) {
    let several = reader.db.list_bibles().unwrap_or_default().len() > 1;
    let everywhere = several && request.scope == 1;
    let query = request.query.trim().to_owned();
    let asked = Asked {
        query: query.clone(),
        everywhere,
        bible: if everywhere {
            String::new()
        } else {
            reader.bible_id()
        },
    };
    if query.is_empty() {
        found.replace(Found::default());
        shown.set_if_modified(None);
        request.answer(scopes(FindReply::idle().note(tr!("search-help")), several));
        return;
    }
    let known = found.borrow().asked == asked;
    if !known {
        let (db, bible) = (reader.db.clone(), reader.bible_id());
        let Some(now) = off_thread(move || search(&db, &bible, asked))
            .await
            .filter(|_| wanted())
        else {
            return;
        };
        found.replace(now);
    }
    let books = reader.db.list_books(&reader.bible_id()).unwrap_or_default();
    let (target, reply) = {
        let mut found = found.borrow_mut();
        let target = found.step(&request.step, &reader, &books);
        (target, found.reply())
    };
    request.answer(scopes(reply, several));
    if let Some(target) = target {
        if target.bible != reader.bible_id() {
            reader.switch_bible(&target.bible);
        }
        reader.go(&target.book, target.chapter, target.verse);
        shown.set_if_modified(Some(target));
    } else if request.step == FindStep::Typed {
        shown.set_if_modified(None);
    }
}

fn scopes(reply: FindReply, several: bool) -> FindReply {
    if several {
        reply.scopes(vec![tr!("search-scope-this"), tr!("search-scope-all")])
    } else {
        reply
    }
}

impl Found {
    /// Where `step` goes, if anywhere.
    fn step(&mut self, step: &FindStep, reader: &Reader, books: &[BookRow]) -> Option<Place> {
        let target = match step {
            FindStep::Picked(row) => self.targets.get(*row).cloned()?,
            FindStep::Next | FindStep::Previous => {
                // The reference typed comes before the verses that say it.
                if self.at.is_none() && self.reference && *step == FindStep::Next {
                    self.reference = false;
                    self.targets.first().cloned()?
                } else {
                    let next = if self.at.is_some() || self.asked.everywhere {
                        walk(step, self.at, self.path.len())
                    } else {
                        self.beside(step, reader, books)
                    };
                    self.at = next;
                    return self.path.get(next?).cloned();
                }
            }
            _ => {
                self.at = None;
                return None;
            }
        };
        self.at = self.path.iter().position(|place| *place == target);
        Some(target)
    }

    /// The match after (or before) the chapter being read.
    fn beside(&self, step: &FindStep, reader: &Reader, books: &[BookRow]) -> Option<usize> {
        let order = |book: &str| books.iter().position(|b| b.book_id == book);
        let here = {
            let state = reader.state.peek();
            (order(&state.current_book), state.current_chapter)
        };
        let after = self
            .path
            .partition_point(|place| (order(&place.book), place.chapter) < here);
        let count = self.path.len();
        if *step == FindStep::Previous {
            walk(step, Some(after), count)
        } else {
            walk(
                &FindStep::Typed,
                Some(if after == count { 0 } else { after }),
                count,
            )
        }
    }

    fn reply(&self) -> FindReply {
        if self.path.is_empty() && self.rows.is_empty() {
            return FindReply::found(None, 0);
        }
        // A reference alone is one thing to go to.
        let count = self.path.len().max(1);
        let reply = FindReply::found(self.at, count).rows(self.rows.clone());
        if self.path.len() > LIMIT || (self.asked.everywhere && self.path.len() == LIMIT) {
            reply.note(tr!("search-closest", "count" => LIMIT))
        } else {
            reply
        }
    }
}

/// Look for what is `asked`, `bible` being the translation open.
#[cfg_attr(feature = "sismo", sismo::function("bible::find"))]
fn search(db: &Db, bible: &str, asked: Asked) -> Found {
    let bibles = db.list_bibles().unwrap_or_default();
    let scope = asked.everywhere.then_some(bibles.as_slice());
    let hits = listed(db, bible, &asked.query, scope);
    let reference = hits
        .first()
        .is_some_and(|hit| hit.source.snippet.is_empty());
    let targets: Vec<Place> = hits.iter().map(|hit| Place::of(&hit.source)).collect();
    let path = if asked.everywhere {
        targets
            .iter()
            .skip(usize::from(reference))
            .cloned()
            .collect()
    } else {
        db.search_places(bible, &asked.query)
            .inspect_err(|err| tracing::warn!("bible: search: {err}"))
            .unwrap_or_default()
            .into_iter()
            .map(|(book, chapter, verse)| Place {
                bible: bible.to_owned(),
                book,
                chapter,
                verse,
            })
            .collect()
    };
    Found {
        asked,
        rows: hits.into_iter().map(row).collect(),
        targets,
        reference,
        path,
        at: None,
    }
}

fn row(hit: SearchHitView) -> FindRow {
    FindRow {
        title: hit.reference,
        snippet: hit
            .snippet_runs
            .into_iter()
            .map(|run| FindRun {
                text: run.text,
                matched: run.bold,
            })
            .collect(),
    }
}

/// Matches for `query`: a reference it names first, then verses with
/// its words, in the open translation or in every one of `everywhere`
/// (each hit then says which).
#[cfg_attr(feature = "sismo", sismo::function("bible::search_find"))]
fn listed(
    db: &Db,
    bible_id: &str,
    query: &str,
    everywhere: Option<&[BibleRow]>,
) -> Vec<SearchHitView> {
    let books = db.list_books(bible_id).unwrap_or_default();
    let name_of = |book_id: &str| {
        books
            .iter()
            .find(|b| b.book_id == book_id)
            .map(|b| b.name.clone())
    };
    let scope = everywhere.is_none().then_some(bible_id);
    let mut views: Vec<SearchHitView> = db
        .search(scope, query, LIMIT)
        .unwrap_or_default()
        .into_iter()
        .map(|hit| {
            let name = name_of(&hit.book_id);
            let abbrev = everywhere
                .and_then(|bibles| bibles.iter().find(|b| b.id == hit.bible_id))
                .map(|b| b.abbrev.clone());
            let mut view = hit_to_view(hit, name.as_deref());
            if let Some(abbrev) = abbrev {
                view.reference = format!("{} ({abbrev})", view.reference);
            }
            view
        })
        .collect();
    if let Some(place) = reference(db, bible_id, &books, query) {
        views.insert(0, place);
    }
    #[cfg(feature = "sismo")]
    sismo::counter!("bible.search_results", views.len());
    views
}

/// `query` read as a reference to a verse that exists in the open
/// translation.
#[cfg_attr(feature = "sismo", sismo::function("bible::search_reference"))]
fn reference(db: &Db, bible_id: &str, books: &[BookRow], query: &str) -> Option<SearchHitView> {
    let parsed = crate::reference::parse(query)?;
    let book_id = crate::resolver::resolve_book_token(db, bible_id, &parsed.book_token)?;
    let chapters = db.chapter_count(bible_id, &book_id).unwrap_or(0);
    if !(1..=chapters).contains(&parsed.chapter) {
        return None;
    }
    let verse = parsed.start_verse.unwrap_or(1);
    db.verse_text(bible_id, &book_id, parsed.chapter, verse)
        .ok()
        .flatten()?;
    let name = books
        .iter()
        .find(|b| b.book_id == book_id)
        .map_or_else(|| book_id.clone(), |b| b.name.clone());
    let place = if parsed.start_verse.is_some() {
        format!("{name} {}:{verse}", parsed.chapter)
    } else {
        format!("{name} {}", parsed.chapter)
    };
    Some(SearchHitView {
        reference: tr!("search-go-to", "place" => place),
        snippet_runs: Vec::new(),
        source: SearchHit {
            bible_id: bible_id.to_owned(),
            book_id,
            chapter: parsed.chapter,
            verse: if parsed.start_verse.is_some() {
                verse
            } else {
                0
            },
            snippet: String::new(),
            score: 0.0,
        },
    })
}
