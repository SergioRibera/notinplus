//! Reading and changing the text of notes.

use std::sync::Arc;

use istmo_app_actions::{Access, ActionError};
use notin_notes::kind::NoteContent;
use notin_plugin::face::RawStore as _;
use notin_plugin::services::TextBody as _;

use super::access::{Part, Shelf};
use super::window::Edit;
use super::{AppendToNote, CreateNote, Created, EditNote, NoteText, before, failed};
use crate::library::{BackgroundStyle, DocKind, Item, ItemId};
use crate::plugins::body::SharedBody;
use crate::plugins::content::{self, SnapshotStore};
use crate::sync::open_docs;

/// Largest text of a note, in bytes, that a client may leave.
const LONGEST: usize = 4 << 20;

/// The text of a note, in the copy that an open tab and the other devices
/// share.
pub(super) struct OpenNote {
    item: ItemId,
    body: Arc<SharedBody>,
}

impl OpenNote {
    pub(super) fn of(item: ItemId) -> Self {
        let body = SharedBody::open(item);
        Self { item, body }
    }

    pub(super) fn text(&self) -> String {
        let text = self.body.text();
        if text.is_empty() {
            // A note that was never opened has only its stored content.
            SnapshotStore::new(self.item, notin_notes::KIND_ID)
                .load()
                .map(|bytes| NoteContent::markdown_of(&bytes))
                .unwrap_or_default()
        } else {
            text
        }
    }

    /// Replaces the text; what others type meanwhile stays.
    pub(super) fn write(&self, markdown: &str) {
        if self.body.text().is_empty() {
            let stored = self.text();
            if !stored.is_empty() {
                self.body.set(&stored);
            }
        }
        if self.body.set(markdown) {
            SnapshotStore::new(self.item, notin_notes::KIND_ID).save(NoteContent::encode(markdown));
            open_docs::notify(self.item);
        }
    }
}

/// The note `id`, once the client may use it.
async fn note<'s>(shelf: &'s Shelf<'_>, id: &str, access: Access) -> Result<&'s Item, ActionError> {
    let item = shelf.document(id, access).await?;
    if item.kind.is(notin_notes::KIND_ID) {
        Ok(item)
    } else {
        Err(ActionError::InvalidArguments(
            "that document is not a note; read-map, view-pages and export work with the others"
                .to_owned(),
        ))
    }
}

pub(super) async fn read(shelf: &Shelf<'_>, id: &str) -> Result<NoteText, ActionError> {
    let item = note(shelf, id, Access::Read).await?;
    let data = shelf.data();
    Ok(NoteText {
        document: item.id.to_string(),
        name: item.name.clone(),
        markdown: OpenNote::of(item.id).text(),
        tags: data
            .item_tags(item.id)
            .iter()
            .filter_map(|tag| data.tag(*tag).map(|tag| tag.name.clone()))
            .collect(),
    })
}

pub(super) async fn create(shelf: &Shelf<'_>, input: CreateNote) -> Result<Created, ActionError> {
    let name = named(&input.name)?;
    fits(&input.markdown)?;
    let folder = shelf.destination(input.folder.as_deref()).await?;
    let bytes = NoteContent::encode(&input.markdown);
    let id = shelf
        .library()
        .lock()
        .await
        .create_item(
            folder,
            DocKind::plugin(notin_notes::KIND_ID),
            name,
            None,
            Vec::new(),
            BackgroundStyle::default(),
        )
        .await
        .map_err(|err| failed(&err))?;
    content::write(id, notin_notes::KIND_ID, &bytes);
    content::record_references(id, notin_notes::KIND_ID, &bytes);
    content::reindex(id);
    shelf.give(Part::Document(id)).await?;
    super::window::tell(Edit::Created {
        item: id,
        name: name.to_owned(),
        client: shelf.context().client().name.clone(),
    });
    Ok(Created { id: id.to_string() })
}

pub(super) async fn append(shelf: &Shelf<'_>, input: &AppendToNote) -> Result<(), ActionError> {
    if input.markdown.trim().is_empty() {
        return Err(ActionError::InvalidArguments(
            "there is no text to add".to_owned(),
        ));
    }
    let item = note(shelf, &input.document, Access::Change).await?;
    change(shelf, item, |text| {
        let text = text.trim_end();
        let gap = if text.is_empty() { "" } else { "\n\n" };
        Ok(format!("{text}{gap}{}\n", input.markdown.trim_end()))
    })
}

pub(super) async fn edit(shelf: &Shelf<'_>, input: &EditNote) -> Result<(), ActionError> {
    let item = note(shelf, &input.document, Access::Change).await?;
    change(shelf, item, |text| {
        replace_once(text, &input.find, &input.replace)
    })
}

/// Changes the text of `item`, keeping how it was before the first change
/// of another app.
pub(super) fn change(
    shelf: &Shelf<'_>,
    item: &Item,
    edit: impl FnOnce(&str) -> Result<String, ActionError>,
) -> Result<(), ActionError> {
    let open = OpenNote::of(item.id);
    let was = open.text();
    let now = edit(&was)?;
    fits(&now)?;
    shelf.context().check()?;
    if now == was {
        return Ok(());
    }
    let client = &shelf.context().client().name;
    let first =
        before::keep(item.id, client, before::Was::Note(was)).map_err(|err| failed(&err))?;
    open.write(&now);
    super::window::tell(Edit::Changed {
        item: item.id,
        name: item.name.clone(),
        client: client.clone(),
        first,
    });
    Ok(())
}

pub(super) fn replace_once(text: &str, find: &str, replace: &str) -> Result<String, ActionError> {
    if find.is_empty() {
        return Err(ActionError::InvalidArguments(
            "the text to replace is empty".to_owned(),
        ));
    }
    let mut places = text.match_indices(find).map(|(at, _)| at);
    match (places.next(), places.next()) {
        (Some(at), None) => Ok(format!(
            "{}{replace}{}",
            &text[..at],
            &text[at + find.len()..]
        )),
        (None, _) => Err(ActionError::InvalidArguments(
            "the text to replace is not in the note; read it again".to_owned(),
        )),
        (Some(_), Some(_)) => Err(ActionError::InvalidArguments(
            "the text to replace is in the note more than once; give more of what is around it"
                .to_owned(),
        )),
    }
}

/// `name` as it is kept.
pub(super) fn named(name: &str) -> Result<&str, ActionError> {
    let name = name.trim();
    if name.is_empty() || name.contains(char::is_control) {
        Err(ActionError::InvalidArguments(
            "the name is empty or has control characters".to_owned(),
        ))
    } else {
        Ok(name)
    }
}

fn fits(markdown: &str) -> Result<(), ActionError> {
    if markdown.len() > LONGEST {
        Err(ActionError::InvalidArguments(
            "the note would be too long".to_owned(),
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::replace_once;

    #[test]
    fn a_passage_is_replaced_only_when_it_is_there_once() {
        assert_eq!(
            replace_once("uno dos tres", "dos", "2").unwrap(),
            "uno 2 tres"
        );
        assert!(replace_once("uno uno", "uno", "1").is_err());
        assert!(replace_once("uno", "dos", "2").is_err());
        assert!(replace_once("uno", "", "2").is_err());
    }
}
