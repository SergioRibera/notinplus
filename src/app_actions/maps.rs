//! Collections and the map: what they hold, and the lines between them.

use std::collections::HashMap;
use std::sync::Arc;

use freya_markdown_editor::markdown::Dialect;
use istmo_app_actions::{Access, ActionError};
use notin_notes::anchor::NoteAnchor;
use notin_plugin::Payload as _;
use notin_plugin::bookmark::SourceRef;
use notin_plugin::kind::Mark;

use super::access::{Part, Shelf};
use super::note::{self, named};
use super::window::Edit;
use super::{
    AddMarks, AddToCollection, AddTopics, ChangeRelation, CreateCollection, Created, LinkDocuments,
    MapCollection, MapLink, MapPiece, MapPlace, MapRelation, MarkOfDocument, Marks, ReadMap,
    Relate, RelationMap, RemoveFromCollection, before, failed,
};
use crate::collections::relations::{self, Line};
use crate::collections::{
    self, Collection, End, KIND, Phrase, Piece, PieceId, RelationId, TopicId, live,
};
use crate::library::{BackgroundStyle, DocKind, Item, ItemId, LinkKind, refs};
use crate::plugins::builtin::pdf::{self, PdfAnchor};
use crate::plugins::content;
use crate::screens::collections::pick;

/// Longest text of a piece that a map returns, in characters. The rest is
/// in the document it is from.
const EXCERPT: usize = 600;
/// Longest phrase or note, in characters: what the app lets a person type.
const LONGEST: usize = 400;
/// Most topics one run makes.
const MOST_TOPICS: usize = 64;
/// Most marks one run keeps.
const MOST_MARKS: usize = 200;

type Held = (ItemId, Arc<Collection>);

impl Phrase {
    /// How a client writes it.
    fn words(&self) -> Option<&str> {
        match self {
            Self::Plain => None,
            Self::UsedIn => Some("used-in"),
            Self::BasisOf => Some("basis-of"),
            Self::PartOf => Some("part-of"),
            Self::Custom(words) => Some(words),
        }
    }

    fn of_words(words: Option<&str>) -> Result<Self, ActionError> {
        Ok(match words.map_or("", str::trim) {
            "" => Self::Plain,
            "used-in" => Self::UsedIn,
            "basis-of" => Self::BasisOf,
            "part-of" => Self::PartOf,
            words => Self::Custom(short("phrase", words)?.to_owned()),
        })
    }
}

fn short<'t>(what: &str, text: &'t str) -> Result<&'t str, ActionError> {
    let text = text.trim();
    if text.chars().count() > LONGEST || text.contains(char::is_control) {
        Err(ActionError::InvalidArguments(format!(
            "the {what} has more than {LONGEST} characters, or control characters"
        )))
    } else {
        Ok(text)
    }
}

/// The collection `id`, read, once the client may use it.
async fn collection<'s>(
    shelf: &'s Shelf<'_>,
    id: &str,
    access: Access,
) -> Result<&'s Item, ActionError> {
    let item = shelf.document(id, access).await?;
    if !item.kind.is(KIND) {
        return Err(ActionError::InvalidArguments(format!(
            "“{id}” is not a collection; link joins documents of any kind"
        )));
    }
    if collections::ensure(item.id) {
        Ok(item)
    } else {
        Err(ActionError::Failed(format!(
            "“{}” could not be read",
            item.name
        )))
    }
}

/// The topic of `item` called `name`.
fn topic_of(item: &Item, name: &str) -> Result<TopicId, ActionError> {
    let wanted = notin_plugin::fold(name.trim());
    collections::get(item.id)
        .topics
        .iter()
        .find(|topic| notin_plugin::fold(&topic.name) == wanted)
        .map(|topic| topic.id)
        .ok_or_else(|| {
            ActionError::NotFound(format!(
                "“{}” has no topic “{name}”; add-topics makes it",
                item.name
            ))
        })
}

/// Makes `change` to `item`, keeping how it was before the first change of
/// another app. `false` when nothing changed.
fn changing(
    shelf: &Shelf<'_>,
    item: &Item,
    change: impl FnOnce() -> bool,
) -> Result<bool, ActionError> {
    shelf.context().check()?;
    let client = &shelf.context().client().name;
    let was = before::Was::Collection(collections::get(item.id).to_bytes());
    let first = before::keep(item.id, client, was).map_err(|err| failed(&err))?;
    if !change() {
        if first {
            before::forget(item.id);
        }
        return Ok(false);
    }
    super::window::tell(Edit::Changed {
        item: item.id,
        name: item.name.clone(),
        client: client.clone(),
        first,
    });
    Ok(true)
}

/// What a client sees of the map.
struct View<'s> {
    shelf: &'s Shelf<'s>,
    /// The document that was asked for: it may be readable only this time.
    asked: Option<ItemId>,
}

impl View<'_> {
    fn sees(&self, item: &Item) -> bool {
        self.asked == Some(item.id) || self.shelf.allows_document(item, Access::Read)
    }

    /// The document `id`, when the client may read it.
    fn item(&self, id: ItemId) -> Option<&Item> {
        self.shelf
            .data()
            .item(id)
            .filter(|item| item.trashed.is_none() && self.sees(item))
    }

    fn collections(&self) -> Vec<Held> {
        let items = self.shelf.data().live_items();
        let mut items: Vec<&Item> = items
            .filter(|item| item.kind.is(KIND) && self.sees(item))
            .collect();
        items.sort_by_cached_key(|item| (item.name.to_lowercase(), item.id));
        items
            .into_iter()
            .map(|item| {
                collections::ensure(item.id);
                (item.id, collections::get(item.id))
            })
            .collect()
    }

    fn collection(&self, (id, held): &Held) -> Option<MapCollection> {
        let whole = self.asked == Some(*id);
        let holds_asked = |piece: &&Piece| {
            whole || (self.asked.is_some() && live::document_of(&piece.source) == self.asked)
        };
        let pieces: Vec<MapPiece> = held
            .pieces
            .iter()
            .filter(holds_asked)
            .map(|piece| self.piece(held, piece))
            .collect();
        if self.asked.is_some() && !whole && pieces.is_empty() {
            return None;
        }
        Some(MapCollection {
            document: id.to_string(),
            name: self.item(*id)?.name.clone(),
            topics: held.topics.iter().map(|topic| topic.name.clone()).collect(),
            piece_count: u32::try_from(held.pieces.len()).unwrap_or(u32::MAX),
            pieces,
        })
    }

    fn piece(&self, held: &Collection, piece: &Piece) -> MapPiece {
        let topic = held.topic_of(piece).and_then(|id| held.topic(id));
        let mut text: String = piece.saved.text.chars().take(EXCERPT).collect();
        if text.len() < piece.saved.text.len() {
            text.push('…');
        }
        let from = live::document_of(&piece.source);
        let document = from.and_then(|id| self.item(id));
        // The collection may be read, but not what another document is called.
        let named =
            document.is_some() || from.is_none_or(|id| self.shelf.data().item(id).is_none());
        let whole = matches!(&piece.source, SourceRef::Plugin { anchor, .. } if anchor.is_empty());
        MapPiece {
            piece: uuid::Uuid::from_bytes(piece.id.0).to_string(),
            topic: topic.map(|topic| topic.name.clone()),
            text: (named || !whole).then_some(text),
            source: named.then(|| piece.saved.source.clone()),
            document: document.map(|item| item.id.to_string()),
            note: (!piece.note.is_empty()).then(|| piece.note.clone()),
        }
    }

    fn place(&self, end: End) -> Option<MapPlace> {
        let item = self.item(end.item())?;
        Some(MapPlace {
            document: item.id.to_string(),
            name: item.name.clone(),
            topic: end.topic.and_then(|id| {
                collections::get(item.id)
                    .topic(id)
                    .map(|topic| topic.name.clone())
            }),
        })
    }

    fn relation(&self, line: &Line) -> Option<MapRelation> {
        let relation = &line.relation;
        if self.asked.is_some()
            && ![relation.from, relation.to]
                .iter()
                .any(|end| self.asked == Some(end.item()))
        {
            return None;
        }
        Some(MapRelation {
            relation: uuid::Uuid::from_bytes(relation.id.0).to_string(),
            from: self.place(relation.from)?,
            to: self.place(relation.to)?,
            phrase: relation.phrase.words().map(str::to_owned),
            arrow: relation.arrow,
        })
    }

    fn links(&self) -> Vec<MapLink> {
        let drawn = self.shelf.data().links().links.iter();
        let drawn = drawn.filter(|link| !link.deleted).map(|link| {
            let kind = match link.kind {
                LinkKind::Related => "related",
                LinkKind::Companion => "notebook",
            };
            (link.from, link.to, kind)
        });
        let mentions = refs::all()
            .into_iter()
            .map(|entry| (entry.from, entry.to, "mention"));
        let mut seen = std::collections::HashSet::new();
        drawn
            .chain(mentions)
            .filter(|(from, to, _)| {
                from != to
                    && self
                        .asked
                        .is_none_or(|asked| *from == asked || *to == asked)
            })
            .filter(|link| seen.insert(*link))
            .filter_map(|(from, to, kind)| {
                Some(MapLink {
                    from: self.place(End::whole(from))?,
                    to: self.place(End::whole(to))?,
                    kind: kind.to_owned(),
                })
            })
            .collect()
    }
}

pub(super) async fn read(shelf: &Shelf<'_>, input: &ReadMap) -> Result<RelationMap, ActionError> {
    let asked = match &input.document {
        Some(id) => Some(shelf.document(id, Access::Read).await?.id),
        None => None,
    };
    let view = View { shelf, asked };
    let held = view.collections();
    Ok(RelationMap {
        collections: held.iter().filter_map(|one| view.collection(one)).collect(),
        relations: relations::lines(&held)
            .iter()
            .filter_map(|line| view.relation(line))
            .collect(),
        links: view.links(),
    })
}

fn topic_names(names: &[String]) -> Result<Vec<&str>, ActionError> {
    if names.len() > MOST_TOPICS {
        return Err(ActionError::InvalidArguments(format!(
            "more than {MOST_TOPICS} topics"
        )));
    }
    names.iter().map(|name| named(name)).collect()
}

pub(super) async fn create(
    shelf: &Shelf<'_>,
    input: &CreateCollection,
) -> Result<Created, ActionError> {
    let name = named(&input.name)?;
    let topics = topic_names(input.topics.as_deref().unwrap_or_default())?;
    let folder = shelf.destination(input.folder.as_deref()).await?;
    let id = shelf
        .library()
        .lock()
        .await
        .create_item(
            folder,
            DocKind::plugin(KIND),
            name,
            None,
            Vec::new(),
            BackgroundStyle::default(),
        )
        .await
        .map_err(|err| failed(&err))?;
    content::write(id, KIND, &Collection::default().to_bytes());
    make_topics(id, &topics);
    content::reindex(id);
    shelf.give(Part::Document(id)).await?;
    super::window::tell(Edit::Created {
        item: id,
        name: name.to_owned(),
        client: shelf.context().client().name.clone(),
    });
    Ok(Created { id: id.to_string() })
}

fn make_topics(item: ItemId, names: &[&str]) -> bool {
    // Each keeps the place it was given.
    let now = crate::format::now();
    collections::edit(item, |held| {
        for (at, name) in (now..).zip(names) {
            held.topic_named(name, at);
        }
    })
}

pub(super) async fn add_topics(shelf: &Shelf<'_>, input: &AddTopics) -> Result<(), ActionError> {
    let names = topic_names(&input.topics)?;
    let item = collection(shelf, &input.collection, Access::Change).await?;
    changing(shelf, item, || make_topics(item.id, &names))?;
    Ok(())
}

/// A place to keep in a collection.
struct Place {
    source: SourceRef,
    /// Its text, for kinds that do not tell it by themselves.
    text: Option<String>,
}

impl Place {
    fn at(item: &Item, anchor: Vec<u8>) -> Self {
        Self {
            source: SourceRef::Plugin {
                plugin_id: item.kind.plugin_id.clone(),
                item: item.id.0,
                anchor,
                selection: None,
            },
            text: None,
        }
    }

    /// The place `input` names, once the client may use its document.
    async fn find(shelf: &Shelf<'_>, input: &AddToCollection) -> Result<Self, ActionError> {
        let item = shelf.document(&input.document, Access::Read).await?;
        let is_note = item.kind.is(notin_notes::KIND_ID);
        let is_pdf = item.kind.is(pdf::KIND);
        match (&input.heading, input.page, &input.passage) {
            (None, None, None) => Ok(Self::at(item, Vec::new())),
            (Some(heading), None, None) if is_note => Self::heading(item, heading),
            (None, None, Some(passage)) if is_note => Self::highlight(shelf, item, passage).await,
            (None, Some(page), passage) if is_pdf => Self::page(item, page, passage.as_deref()),
            _ => Err(ActionError::InvalidArguments(
                "a note takes a heading or a passage, a PDF a page with or without a passage, and other documents go whole; their marks go with add-marks-to-collection"
                    .to_owned(),
            )),
        }
    }

    fn heading(item: &Item, heading: &str) -> Result<Self, ActionError> {
        let wanted = notin_plugin::fold(heading.trim_start_matches('#').trim());
        let note = freya_markdown_editor::document::Document::parse(
            &crate::note_text::NoteText::of(item.id).text(),
        );
        note.outline()
            .into_iter()
            .find(|found| notin_plugin::fold(found.text.trim()) == wanted)
            .map(|found| Self::at(item, NoteAnchor::heading(found.slug).encode()))
            .ok_or_else(|| ActionError::NotFound(format!("the note has no heading “{heading}”")))
    }

    /// A highlight around `passage`, made in the note unless it is there.
    async fn highlight(shelf: &Shelf<'_>, item: &Item, passage: &str) -> Result<Self, ActionError> {
        let name = if let Some(name) =
            highlight_of(&crate::note_text::NoteText::of(item.id).text(), passage)
        {
            name
        } else {
            let item = shelf.document(&item.id.to_string(), Access::Change).await?;
            let name = uuid::Uuid::new_v4().to_string();
            note::change(shelf, item, |text| highlighted(text, passage, &name))?;
            name
        };
        Ok(Self::at(item, NoteAnchor::highlight(&name).encode()))
    }

    fn page(item: &Item, page: u32, passage: Option<&str>) -> Result<Self, ActionError> {
        let (page_count, pages) = super::pages::pdf_text(item, page.max(1), 1)?;
        let Some(found) = pages.first().filter(|_| page > 0) else {
            return Err(ActionError::InvalidArguments(format!(
                "it has {page_count} pages"
            )));
        };
        let mut anchor = PdfAnchor::page(page - 1);
        if let Some(passage) = passage {
            let (range, text) = fragment(&found.text, passage).ok_or_else(|| {
                ActionError::NotFound(format!("page {page} does not have that passage"))
            })?;
            anchor.range = Some(range);
            anchor.text = Some(text);
        }
        let text = anchor.text.clone();
        Ok(Self {
            text,
            ..Self::at(item, anchor.to_bytes())
        })
    }
}

/// What `markdown` says, without its marks.
fn plain(markdown: &str) -> String {
    live::said(markdown).join(" ")
}

/// The name of the highlight of `note` around exactly `passage`.
fn highlight_of(note: &str, passage: &str) -> Option<String> {
    let wanted = plain(passage);
    let note = freya_markdown_editor::document::Document::parse(note);
    note.highlight_names().into_iter().find(|name| {
        note.highlighted(name)
            .is_some_and(|found| plain(&found.to_markdown(Dialect::Rich)) == wanted)
    })
}

/// `note` with a highlight called `name` around `passage`.
fn highlighted(note: &str, passage: &str, name: &str) -> Result<String, ActionError> {
    let passage = passage.trim();
    let marked = note::replace_once(
        note,
        passage,
        &format!("<mark id=\"{name}\">{passage}</mark>"),
    )?;
    // Not in the middle of code, a link or the marks of a format.
    let is_there = highlight_of(&marked, passage).as_deref() == Some(name);
    if is_there && plain(&marked) == plain(note) {
        Ok(marked)
    } else {
        Err(ActionError::InvalidArguments(
            "that passage cannot be highlighted: take whole words of one paragraph, not of code or of a link"
                .to_owned(),
        ))
    }
}

/// Where `page` has `passage`, in characters, and how it is written there.
/// Lines break anywhere in a PDF, so any space is like any other.
fn fragment(page: &str, passage: &str) -> Option<((u32, u32), String)> {
    let page: Vec<char> = page.chars().collect();
    let words: Vec<Vec<char>> = passage
        .split_whitespace()
        .map(|word| word.chars().collect())
        .collect();
    if words.is_empty() {
        return None;
    }
    let ends_at = |start: usize| {
        let mut at = start;
        for (nth, word) in words.iter().enumerate() {
            if nth > 0 {
                let spaces = page[at..].iter().take_while(|c| c.is_whitespace()).count();
                if spaces == 0 {
                    return None;
                }
                at += spaces;
            }
            if !page[at..].starts_with(word) {
                return None;
            }
            at += word.len();
        }
        Some(at)
    };
    let (start, end) = (0..page.len()).find_map(|start| Some((start, ends_at(start)?)))?;
    Some((
        (u32::try_from(start).ok()?, u32::try_from(end).ok()?),
        page[start..end].iter().collect(),
    ))
}

pub(super) async fn add(
    shelf: &Shelf<'_>,
    input: &AddToCollection,
) -> Result<Created, ActionError> {
    let topic = input.topic.as_deref().map(named).transpose()?;
    let note = short("note", input.note.as_deref().unwrap_or_default())?;
    let item = collection(shelf, &input.collection, Access::Change).await?;
    if shelf.exists(&input.document)? == item.id {
        return Err(ActionError::InvalidArguments(
            "a collection does not hold itself".to_owned(),
        ));
    }
    let place = Place::find(shelf, input).await?;
    // The kind of the document tells its text from what it indexed.
    content::index_blocking(shelf.exists(&input.document)?);
    let mut piece = Piece {
        id: PieceId::fresh(),
        saved: live::capture(&place.source, place.text.as_deref(), Some(shelf.data())),
        source: place.source,
        topic: None,
        color: None,
        note: note.to_owned(),
        added_at: crate::format::now(),
    };
    let mut kept = piece.id;
    changing(shelf, item, || {
        collections::edit(item.id, |held| {
            piece.topic = topic.map(|name| held.topic_named(name, piece.added_at));
            kept = held.keep(piece);
        })
    })?;
    Ok(Created {
        id: uuid::Uuid::from_bytes(kept.0).to_string(),
    })
}

/// The marks of `item`, each with the place it is at.
fn marks_of(item: &Item) -> Vec<(pick::Place, Mark<Vec<u8>>)> {
    let kind_id = &item.kind.plugin_id;
    let Some(kind) = crate::plugins::kind(kind_id) else {
        return Vec::new();
    };
    let content = content::read(item.id, kind_id).unwrap_or_else(|| kind.empty_content());
    let marks = kind.marks(&content).into_iter();
    marks
        .map(|mark| (pick::Place::mark(kind_id, item.id, &mark), mark))
        .collect()
}

pub(super) async fn marks(shelf: &Shelf<'_>, id: &str) -> Result<Marks, ActionError> {
    let item = shelf.document(id, Access::Read).await?;
    content::index_blocking(item.id);
    let some = |text: String| (!text.trim().is_empty()).then_some(text);
    let marks = marks_of(item)
        .into_iter()
        .map(|(place, mark)| MarkOfDocument {
            text: some(live::capture(&place.source, None, Some(shelf.data())).text),
            mark: place.source.to_url(),
            title: mark.title,
            note: some(mark.snippet),
            color: mark
                .color
                .map(|[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}")),
        });
    Ok(Marks {
        marks: marks.collect(),
    })
}

pub(super) async fn add_marks(shelf: &Shelf<'_>, input: &AddMarks) -> Result<(), ActionError> {
    let topic = input.topic.as_deref().map(named).transpose()?;
    let note = short("note", input.note.as_deref().unwrap_or_default())?;
    if input.marks.len() > MOST_MARKS {
        return Err(ActionError::InvalidArguments(format!(
            "more than {MOST_MARKS} marks"
        )));
    }
    let item = collection(shelf, &input.collection, Access::Change).await?;
    let document = shelf.document(&input.document, Access::Read).await?;
    content::index_blocking(document.id);
    let there: HashMap<String, (pick::Place, Mark<Vec<u8>>)> = marks_of(document)
        .into_iter()
        .map(|(place, mark)| (place.source.to_url(), (place, mark)))
        .collect();
    // A collection shows its newest pieces first, so the first mark is the
    // newest of them.
    let now = crate::format::now();
    let pieces = (now..)
        .zip(input.marks.iter().rev())
        .map(|(added_at, id)| {
            let (place, mark) = there
                .get(id)
                .ok_or_else(|| ActionError::NotFound(format!("the document has no mark “{id}”")))?;
            let saved = live::capture(&place.source, place.text.as_deref(), Some(shelf.data()));
            let note = if note.is_empty() {
                let told = live::capture(&place.source, None, Some(shelf.data()));
                own_note(mark, &told.text)
            } else {
                note
            };
            Ok(Piece {
                id: PieceId::fresh(),
                saved,
                source: place.source.clone(),
                topic: None,
                color: place.color,
                note: note.to_owned(),
                added_at,
            })
        })
        .collect::<Result<Vec<_>, ActionError>>()?;
    changing(shelf, item, || {
        collections::edit(item.id, |held| {
            let topic = topic.map(|name| held.topic_named(name, now));
            for piece in pieces {
                keep_noted(held, Piece { topic, ..piece });
            }
        })
    })?;
    Ok(())
}

/// What the person wrote about `mark`, which is on `text`: some documents
/// have nothing to say about a mark but the text it is on.
fn own_note<'m>(mark: &'m Mark<Vec<u8>>, text: &str) -> &'m str {
    let note = mark.snippet.trim();
    let words = |text: &str| live::plain(text).split_whitespace().collect::<String>();
    if words(note) == words(text) { "" } else { note }
}

/// Keep `piece`; one that was there without a note gets its note.
fn keep_noted(held: &mut Collection, piece: Piece) {
    let note = piece.note.clone();
    let id = held.keep(piece);
    if let Some(piece) = held.piece_mut(id).filter(|piece| piece.note.is_empty()) {
        piece.note = note;
    }
}

fn parse(what: &str, id: &str) -> Result<[u8; 16], ActionError> {
    uuid::Uuid::parse_str(id)
        .map(|id| *id.as_bytes())
        .map_err(|_| ActionError::NotFound(format!("there is no {what} “{id}”")))
}

pub(super) async fn remove(
    shelf: &Shelf<'_>,
    input: &RemoveFromCollection,
) -> Result<(), ActionError> {
    let piece = PieceId(parse("piece", &input.piece)?);
    let item = collection(shelf, &input.collection, Access::Change).await?;
    let removed = changing(shelf, item, || {
        collections::edit(item.id, |held| held.pieces.retain(|held| held.id != piece))
    })?;
    if removed {
        Ok(())
    } else {
        Err(ActionError::NotFound(format!(
            "the collection has no piece “{}”",
            input.piece
        )))
    }
}

pub(super) async fn relate(shelf: &Shelf<'_>, input: &Relate) -> Result<Created, ActionError> {
    let phrase = Phrase::of_words(input.phrase.as_deref())?;
    let (from, to) = (shelf.exists(&input.from)?, shelf.exists(&input.to)?);
    if from == to {
        return Err(ActionError::InvalidArguments(
            "a relation joins two collections, or topics of two of them".to_owned(),
        ));
    }
    // The line is kept by where it starts, unless that one is only to look at.
    let starts = crate::sync::can_edit(from);
    let access = |keeps| if keeps { Access::Change } else { Access::Read };
    let from = collection(shelf, &input.from, access(starts)).await?;
    let to = collection(shelf, &input.to, access(!starts)).await?;
    let end = |item: &Item, topic: &Option<String>| {
        let topic = topic.as_deref().map(|name| topic_of(item, name));
        topic.transpose().map(|topic| End {
            topic,
            ..End::whole(item.id)
        })
    };
    let ends = (end(from, &input.from_topic)?, end(to, &input.to_topic)?);
    let both = [from.id, to.id].map(|id| (id, collections::get(id)));
    if let Some(line) = relations::between(&relations::lines(&both), ends.0, ends.1) {
        return Err(ActionError::InvalidArguments(format!(
            "they are related already, by “{}”; change-relation changes it",
            uuid::Uuid::from_bytes(line.relation.id.0)
        )));
    }
    let arrow = input.arrow.unwrap_or(phrase != Phrase::Plain);
    let mut drawn = None;
    changing(shelf, if starts { from } else { to }, || {
        drawn = relations::relate(ends.0, ends.1, phrase, arrow);
        drawn.is_some()
    })?;
    drawn
        .map(|line| Created {
            id: uuid::Uuid::from_bytes(line.relation.id.0).to_string(),
        })
        .ok_or_else(|| ActionError::Failed("they could not be related".to_owned()))
}

/// The relation `id` and the collection that keeps it, once the client may
/// change it.
async fn line<'s>(shelf: &'s Shelf<'_>, id: &str) -> Result<(Line, &'s Item), ActionError> {
    let wanted = RelationId(parse("relation", id)?);
    let items = shelf.data().live_items().filter(|item| item.kind.is(KIND));
    let all: Vec<Held> = items
        .map(|item| {
            collections::ensure(item.id);
            (item.id, collections::get(item.id))
        })
        .collect();
    let line = relations::lines(&all)
        .into_iter()
        .find(|line| line.relation.id == wanted)
        .ok_or_else(|| ActionError::NotFound(format!("there is no relation “{id}”")))?;
    for end in [line.relation.from, line.relation.to] {
        if end.item() != line.keeper {
            shelf
                .document(&end.item().to_string(), Access::Read)
                .await?;
        }
    }
    let keeper = shelf
        .document(&line.keeper.to_string(), Access::Change)
        .await?;
    Ok((line, keeper))
}

pub(super) async fn change_relation(
    shelf: &Shelf<'_>,
    input: &ChangeRelation,
) -> Result<(), ActionError> {
    let phrase = input
        .phrase
        .as_deref()
        .map(|words| Phrase::of_words(Some(words)))
        .transpose()?;
    let (line, keeper) = line(shelf, &input.relation).await?;
    changing(shelf, keeper, || {
        relations::change(line.keeper, line.relation.id, |relation| {
            if let Some(phrase) = phrase {
                relation.say(phrase);
            }
            if let Some(arrow) = input.arrow {
                relation.arrow = arrow;
            }
        })
    })?;
    Ok(())
}

pub(super) async fn unrelate(shelf: &Shelf<'_>, id: &str) -> Result<(), ActionError> {
    let (line, keeper) = line(shelf, id).await?;
    changing(shelf, keeper, || {
        relations::erase(line.keeper, line.relation.id)
    })?;
    Ok(())
}

pub(super) async fn unlink(shelf: &Shelf<'_>, input: &LinkDocuments) -> Result<(), ActionError> {
    let document = shelf.document(&input.document, Access::Change).await?.id;
    let other = shelf.document(&input.other, Access::Read).await?.id;
    let mut library = shelf.library().lock().await;
    let link = library
        .snapshot()
        .links_of(document)
        .find(|link| link.kind == LinkKind::Related && link.touches(other))
        .map(|link| link.id)
        .ok_or_else(|| ActionError::NotFound("they are not linked by hand".to_owned()))?;
    let deleted = library.delete_link(link).await;
    drop(library);
    deleted.map_err(|err| failed(&err))?;
    super::window::tell(Edit::Organized);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_passage_is_highlighted_without_touching_the_rest() {
        let note = "# Uno\n\nLa **energía** no se crea.\n\n`let x = 1;`\n";
        let marked = highlighted(note, "La **energía** no", "a1").unwrap();
        assert_eq!(
            marked,
            "# Uno\n\n<mark id=\"a1\">La **energía** no</mark> se crea.\n\n`let x = 1;`\n"
        );
        assert_eq!(
            highlight_of(&marked, "La **energía** no").as_deref(),
            Some("a1"),
            "asking again finds the same one"
        );
        for wrong in ["let x", "energía** no", "no está"] {
            assert!(highlighted(note, wrong, "a1").is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_passage_of_a_page_is_found_across_its_lines() {
        let (range, text) = fragment("Ley: la energía\nno se crea.", "energía no  se").unwrap();
        assert_eq!((range, text.as_str()), ((8, 21), "energía\nno se"));
        assert_eq!(fragment("la energía", "energía no"), None);
        assert_eq!(fragment("la energía", " "), None);
    }

    #[test]
    fn the_marks_of_a_bible_are_named_by_their_passage() {
        crate::paths::sandbox();
        let highlight = |start_verse, end_verse, note: &str| notin_bible::state::BibleBookmark {
            id: notin_plugin::BookmarkId::new_v4(),
            book_id: "JHN".into(),
            chapter: 3,
            start_verse,
            end_verse,
            color: Some(0x1122_33ff),
            note: note.to_owned(),
        };
        let bible = Item {
            id: ItemId::new_v4(),
            folder: crate::library::ROOT_FOLDER,
            kind: DocKind::plugin(notin_bible::kind::KIND),
            name: "Estudio".into(),
            color: None,
            background: BackgroundStyle::default(),
            created_at: 1,
            updated_at: 1,
            thumbnail: None,
            trashed: None,
        };
        let content = notin_bible::BibleContent {
            highlights: vec![highlight(3, 3, "nacer"), highlight(16, 17, "")],
            ..notin_bible::BibleContent::default()
        };
        content::write(bible.id, notin_bible::kind::KIND, &content.to_bytes());
        let marks = marks_of(&bible);
        let notes: Vec<&str> = marks.iter().map(|(_, mark)| &*mark.snippet).collect();
        assert_eq!(notes, ["nacer", ""]);
        let urls: Vec<String> = marks
            .iter()
            .map(|(place, _)| place.source.to_url())
            .collect();
        assert_ne!(urls[0], urls[1]);
        for ((place, mark), url) in marks.iter().zip(&urls) {
            assert_eq!(SourceRef::from_link(url), place.source);
            assert_eq!(live::document_of(&place.source), Some(bible.id));
            assert_eq!(mark.color, Some([0x11, 0x22, 0x33]));
        }
    }

    #[test]
    fn a_piece_gets_the_note_of_its_mark_unless_it_has_one() {
        let mark = Mark {
            anchor: vec![1],
            title: "Juan 3:3".into(),
            snippet: " nacer *de nuevo* ".into(),
            color: None,
            updated_at: 1,
        };
        assert_eq!(own_note(&mark, "De cierto te digo"), "nacer *de nuevo*");
        assert_eq!(own_note(&mark, "nacer de\nnuevo"), "");

        let piece = |note: &str| Piece {
            id: PieceId::fresh(),
            source: SourceRef::Plugin {
                plugin_id: notin_bible::kind::KIND.into(),
                item: [7; 16],
                anchor: vec![1],
                selection: None,
            },
            topic: None,
            saved: crate::collections::Saved::default(),
            color: None,
            note: note.into(),
            added_at: 1,
        };
        let mut held = Collection::default();
        for (note, kept) in [("", ""), ("suya", "suya"), ("otra", "suya")] {
            keep_noted(&mut held, piece(note));
            assert_eq!(held.pieces.len(), 1);
            assert_eq!(held.pieces[0].note, kept);
        }
    }

    #[test]
    fn a_phrase_reads_back_as_it_was_written() {
        for words in [None, Some("used-in"), Some("part-of"), Some("contradice a")] {
            assert_eq!(Phrase::of_words(words).unwrap().words(), words);
        }
        assert_eq!(Phrase::of_words(Some(" ")).unwrap(), Phrase::Plain);
        assert!(Phrase::of_words(Some(&"a".repeat(LONGEST + 1))).is_err());
    }
}
