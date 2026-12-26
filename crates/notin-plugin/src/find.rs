//! Looking for words inside the open document.
//!
//! The shell shows one find bar over whatever document has it open
//! (Ctrl+F, the document's menu) and asks the face for everything else:
//! what matches, which match shows, and the way to the next one. A face
//! takes part with [`FaceContext::use_find`](crate::face::FaceContext::use_find);
//! without it the document has no find bar.
//!
//! Requests can be answered later and from any thread, so a long document
//! is searched off the UI thread. An answer to anything but the latest
//! request is ignored.

/// What the reader did in the find bar.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FindStep {
    /// The bar opened; nothing is typed yet. Answer to say what can be
    /// searched ([`FindReply::scopes`], [`FindReply::note`]), or that
    /// nothing can ([`FindReply::no_text`]).
    Opened,
    /// The words or the scope changed: look for them and show the first
    /// match from where the reader is.
    Typed,
    /// Show the match after the one showing, and the first after the last.
    Next,
    /// Show the match before the one showing.
    Previous,
    /// Show the row of [`FindReply::rows`] at this index.
    Picked(usize),
    /// The bar closed: take the marks off. No answer is read.
    Closed,
}

/// One thing the find bar asks a face.
#[derive(Clone, Debug)]
pub struct FindRequest {
    pub step: FindStep,
    /// What is typed, as typed.
    pub query: String,
    /// Which of [`FindReply::scopes`] is chosen; 0 without any.
    pub scope: usize,
    id: u64,
    answers: flume::Sender<(u64, FindReply)>,
}

impl FindRequest {
    /// A request answered through `answers` as number `id`. For the shell.
    #[must_use]
    pub const fn new(
        step: FindStep,
        query: String,
        scope: usize,
        id: u64,
        answers: flume::Sender<(u64, FindReply)>,
    ) -> Self {
        Self {
            step,
            query,
            scope,
            id,
            answers,
        }
    }

    /// Say what was found. May be called more than once, to say
    /// [`FindReply::searching`] first.
    pub fn answer(&self, reply: FindReply) {
        // A bar that closed meanwhile reads no answers.
        let _ = self.answers.send((self.id, reply));
    }
}

/// What the bar says about the search.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum FindOutcome {
    /// Nothing to say (nothing typed).
    #[default]
    Idle,
    /// Still looking.
    Searching,
    /// Nothing matches.
    Nothing,
    /// The document has no text to look in (a scanned PDF).
    NoText,
    Found {
        /// The match showing, from 0; `None` when none does yet.
        at: Option<usize>,
        count: usize,
    },
}

/// A piece of a [`FindRow`]'s snippet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindRun {
    pub text: String,
    /// Part of what was looked for.
    pub matched: bool,
}

/// A result listed under the bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindRow {
    pub title: String,
    /// The text around the match; empty for a title alone.
    pub snippet: Vec<FindRun>,
}

/// A face's answer to a [`FindRequest`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct FindReply {
    pub outcome: FindOutcome,
    /// Results to list under the bar, for documents where walking from
    /// one match to the next is not enough. Picking one arrives as
    /// [`FindStep::Picked`].
    pub rows: Vec<FindRow>,
    /// Where the search can look, for the reader to choose; none or
    /// several.
    pub scopes: Vec<String>,
    /// A line under the bar: what can be typed, how rows were chosen.
    pub note: Option<String>,
}

impl From<FindOutcome> for FindReply {
    fn from(outcome: FindOutcome) -> Self {
        Self {
            outcome,
            ..Self::default()
        }
    }
}

impl FindReply {
    /// Nothing to say.
    #[must_use]
    pub fn idle() -> Self {
        Self::default()
    }

    /// Still looking; another answer follows.
    #[must_use]
    pub fn searching() -> Self {
        FindOutcome::Searching.into()
    }

    /// The document has no text to look in.
    #[must_use]
    pub fn no_text() -> Self {
        FindOutcome::NoText.into()
    }

    /// `count` matches, the one at `at` showing. None is
    /// [`FindOutcome::Nothing`].
    #[must_use]
    pub fn found(at: Option<usize>, count: usize) -> Self {
        if count == 0 {
            FindOutcome::Nothing.into()
        } else {
            FindOutcome::Found { at, count }.into()
        }
    }

    #[must_use]
    pub fn rows(mut self, rows: Vec<FindRow>) -> Self {
        self.rows = rows;
        self
    }

    #[must_use]
    pub fn scopes(mut self, scopes: Vec<String>) -> Self {
        self.scopes = scopes;
        self
    }

    #[must_use]
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }
}

/// The match `step` leads to among `count`, from the one showing; `None`
/// when there are none. Goes around at both ends.
#[must_use]
pub fn walk(step: &FindStep, at: Option<usize>, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match (step, at) {
        (FindStep::Next, Some(at)) => (at + 1) % count,
        (FindStep::Previous, Some(at)) => (at.min(count) + count - 1) % count,
        (FindStep::Previous, None) => count - 1,
        (_, Some(at)) => at.min(count - 1),
        (_, None) => 0,
    })
}

/// What was found, and which of it shows.
///
/// A face looks again on every step, for the document may have changed
/// since; this keeps the place meanwhile.
#[derive(Clone, Debug)]
pub struct Matches<T> {
    all: Vec<T>,
    at: Option<usize>,
}

impl<T> Default for Matches<T> {
    fn default() -> Self {
        Self {
            all: Vec::new(),
            at: None,
        }
    }
}

impl<T: PartialEq> Matches<T> {
    /// Take what a search found now and move as `step` asks. `first` is
    /// the match new words start from. Returns which one shows.
    pub fn take(&mut self, step: &FindStep, found: Vec<T>, first: usize) -> Option<usize> {
        let shown = self.current().and_then(|shown| {
            // Gone: whatever took its place shows, without a step.
            found
                .iter()
                .position(|one| one == shown)
                .ok_or(self.at)
                .map_or_else(|at| at.map(|at| (at, false)), |at| Some((at, true)))
        });
        self.at = match (step, shown) {
            (FindStep::Typed, _) => walk(step, Some(first), found.len()),
            (_, Some((at, false))) => walk(&FindStep::Typed, Some(at), found.len()),
            (_, shown) => walk(step, shown.map(|(at, _)| at), found.len()),
        };
        self.all = found;
        self.at
    }

    /// The match showing.
    #[must_use]
    pub fn current(&self) -> Option<&T> {
        self.all.get(self.at?)
    }

    /// Everything found.
    #[must_use]
    pub fn all(&self) -> &[T] {
        &self.all
    }
}

/// Run `work` on its own thread and wait for it without blocking the UI;
/// `None` when the thread could not start or ended early.
pub async fn off_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (done, result) = flume::bounded(1);
    std::thread::Builder::new()
        .name("notein-find".to_owned())
        .spawn(move || {
            #[cfg(feature = "sismo")]
            sismo::scope!("find::worker");
            // Nobody waits any more when the document closed.
            let _ = done.send(work());
        })
        .inspect_err(|err| tracing::warn!("looking for words: {err}"))
        .ok()?;
    result.recv_async().await.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place_is_kept_while_the_document_changes() {
        let mut matches = Matches::default();
        assert_eq!(
            matches.take(&FindStep::Typed, vec!["a", "b", "c"], 1),
            Some(1)
        );
        assert_eq!(
            matches.take(&FindStep::Next, vec!["z", "a", "b", "c"], 0),
            Some(3)
        );
        // The one showing is gone: the next one is where it was.
        assert_eq!(
            matches.take(&FindStep::Next, vec!["z", "a", "b"], 0),
            Some(2)
        );
        assert_eq!(matches.current(), Some(&"b"));
        assert_eq!(matches.take(&FindStep::Previous, vec![], 0), None);
        assert_eq!(matches.take(&FindStep::Next, vec!["a"], 0), Some(0));
    }

    #[test]
    fn walking_goes_around() {
        assert_eq!(walk(&FindStep::Next, Some(2), 3), Some(0));
        assert_eq!(walk(&FindStep::Previous, Some(0), 3), Some(2));
        assert_eq!(walk(&FindStep::Next, None, 3), Some(0));
        assert_eq!(walk(&FindStep::Previous, None, 3), Some(2));
        // There are fewer than before.
        assert_eq!(walk(&FindStep::Typed, Some(7), 3), Some(2));
        assert_eq!(walk(&FindStep::Next, Some(0), 0), None);
    }

    #[test]
    fn an_answer_says_which_request_it_is_for() {
        let (answers, read) = flume::unbounded();
        let request = FindRequest::new(FindStep::Typed, "uno".into(), 0, 7, answers);
        request.answer(FindReply::found(Some(0), 0));
        assert_eq!(read.try_recv(), Ok((7, FindOutcome::Nothing.into())));
        drop(read);
        // Nobody listens any more.
        request.answer(FindReply::idle());
    }
}
