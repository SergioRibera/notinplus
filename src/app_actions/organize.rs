//! Folders, names, tags, links and the trash.

use istmo_app_actions::{Access, ActionError};

use super::access::Shelf;
use super::note::named;
use super::window::Edit;
use super::{
    CreateFolder, Created, Folders, FoundFolder, LinkDocuments, MoveDocument, RenameDocument,
    TagDocument, failed,
};
use crate::library::model::{ROOT_FOLDER, SHARED_WITH_ME};
use crate::library::{LinkKind, NotebookFate};

/// Most tags one run touches.
const MOST_TAGS: usize = 32;

pub(super) fn folders(shelf: &Shelf<'_>) -> Folders {
    let folders = shelf
        .data()
        .index()
        .folders
        .iter()
        .filter(|folder| folder.id != ROOT_FOLDER && folder.id != SHARED_WITH_ME)
        .filter(|folder| folder.trashed.is_none())
        .filter(|folder| shelf.allows_folder(folder.id, Access::Read))
        .map(|folder| FoundFolder {
            folder: folder.id.to_string(),
            name: folder.name.clone(),
            parent: (folder.parent != ROOT_FOLDER
                && shelf.allows_folder(folder.parent, Access::Read))
            .then(|| folder.parent.to_string()),
        })
        .collect();
    Folders { folders }
}

pub(super) async fn create_folder(
    shelf: &Shelf<'_>,
    input: &CreateFolder,
) -> Result<Created, ActionError> {
    let name = named(&input.name)?;
    let parent = shelf.destination(input.parent.as_deref()).await?;
    let id = shelf
        .library()
        .lock()
        .await
        .create_folder(parent, name, None, Vec::new())
        .await
        .map_err(|err| failed(&err))?;
    super::window::tell(Edit::Organized);
    Ok(Created { id: id.to_string() })
}

pub(super) async fn rename(shelf: &Shelf<'_>, input: &RenameDocument) -> Result<(), ActionError> {
    let name = named(&input.name)?;
    let item = shelf.document(&input.document, Access::Change).await?.id;
    shelf
        .library()
        .lock()
        .await
        .rename_item(item, name)
        .await
        .map_err(|err| failed(&err))?;
    crate::plugins::content::reindex(item);
    super::window::tell(Edit::Organized);
    Ok(())
}

pub(super) async fn relocate(shelf: &Shelf<'_>, input: &MoveDocument) -> Result<(), ActionError> {
    let item = shelf.document(&input.document, Access::Change).await?;
    let folder = shelf.destination(input.folder.as_deref()).await?;
    if item.folder == folder {
        return Ok(());
    }
    // It would share the document, or take it away from others.
    if [item.folder, folder]
        .iter()
        .any(|folder| crate::sync::sharing_of_folder(*folder).others > 0)
    {
        return Err(ActionError::Denied(
            "one of the folders is shared; the person moves it in the app".to_owned(),
        ));
    }
    shelf
        .library()
        .lock()
        .await
        .move_item(item.id, folder)
        .await
        .map_err(|err| failed(&err))?;
    super::window::tell(Edit::Organized);
    Ok(())
}

pub(super) async fn tag(shelf: &Shelf<'_>, input: &TagDocument) -> Result<(), ActionError> {
    let add = tag_names(input.add.as_deref())?;
    let remove = tag_names(input.remove.as_deref())?;
    let item = shelf.document(&input.document, Access::Change).await?.id;
    let mut library = shelf.library().lock().await;
    let mut tags = library.item_tags(item).to_vec();
    tags.extend(crate::flows::forms::resolve_tags(&mut library, &add).await);
    tags.retain(|id| {
        library.tag(*id).is_some_and(|tag| {
            !remove
                .iter()
                .any(|name| tag.name.to_lowercase() == name.to_lowercase())
        })
    });
    let tagged = library.set_item_tags(item, tags).await;
    drop(library);
    tagged.map_err(|err| failed(&err))?;
    super::window::tell(Edit::Organized);
    Ok(())
}

fn tag_names(names: Option<&[String]>) -> Result<Vec<String>, ActionError> {
    let names = names.unwrap_or_default();
    if names.len() > MOST_TAGS {
        return Err(ActionError::InvalidArguments(format!(
            "more than {MOST_TAGS} tags"
        )));
    }
    names
        .iter()
        .map(|name| named(name).map(str::to_owned))
        .collect()
}

pub(super) async fn link(shelf: &Shelf<'_>, input: &LinkDocuments) -> Result<(), ActionError> {
    let document = shelf.document(&input.document, Access::Change).await?.id;
    let other = shelf.document(&input.other, Access::Read).await?.id;
    shelf
        .library()
        .lock()
        .await
        .create_link(document, other, LinkKind::Related)
        .await
        .map_err(|err| failed(&err))?;
    super::window::tell(Edit::Organized);
    Ok(())
}

pub(super) async fn trash(shelf: &Shelf<'_>, id: &str) -> Result<(), ActionError> {
    let item = shelf.document(id, Access::Change).await?;
    if crate::sync::sharing_of(item.id).others > 0 {
        return Err(ActionError::Denied(
            "the document is shared; the person removes it in the app".to_owned(),
        ));
    }
    let mut library = shelf.library().lock().await;
    let trashed = library.trash_items(&[item.id], NotebookFate::Keep).await;
    if trashed.is_ok()
        && let Err(err) = library.close_item_tabs(&[item.id]).await
    {
        tracing::warn!("close trashed tabs: {err}");
    }
    drop(library);
    let receipt = trashed.map_err(|err| failed(&err))?;
    crate::plugins::content::forget(item);
    super::window::tell(Edit::Trashed {
        name: item.name.clone(),
        client: shelf.context().client().name.clone(),
        batch: receipt.batch,
    });
    Ok(())
}
