//! What each client may see and change.
//!
//! The person gives a document, a folder with everything in it, or the
//! whole library, to read or to change. Everything a client reaches goes
//! through [`Shelf`], which asks for what was not given yet.

use istmo_app_actions::{Access, ActionContext, ActionError, Grants, Offer};
use notin_i18n::tr;

use super::{AccessGiven, Given, RequestAccess, Wanted, failed, search};
use crate::library::model::{ROOT_FOLDER, SHARED_WITH_ME};
use crate::library::{FolderId, Item, ItemId, LibHandle, LibraryData};
use crate::sync::Sharing;

/// Most things one question offers, the library included.
const MOST_OFFERS: usize = 16;

/// Something of the library that is given as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Document(ItemId),
    /// With its subfolders.
    Folder(FolderId),
    Library,
}

impl std::fmt::Display for Part {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Document(id) => write!(f, "document:{id}"),
            Self::Folder(id) => write!(f, "folder:{id}"),
            Self::Library => f.write_str("library"),
        }
    }
}

impl Part {
    fn parse(resource: &str) -> Option<Self> {
        match resource.split_once(':') {
            Some(("document", id)) => id.parse().ok().map(Self::Document),
            Some(("folder", id)) => id.parse().ok().map(Self::Folder),
            None if resource == "library" => Some(Self::Library),
            _ => None,
        }
    }
}

/// The library as one client sees it, for one run.
pub(super) struct Shelf<'a> {
    context: &'a ActionContext,
    library: LibHandle,
    data: LibraryData,
    grants: Grants,
}

impl<'a> Shelf<'a> {
    pub(super) async fn open(context: &'a ActionContext) -> Result<Self, ActionError> {
        let library = crate::library::shared().await.map_err(|err| failed(&err))?;
        let data = library.lock().await.snapshot();
        Ok(Self {
            context,
            library,
            data,
            grants: context.grants().await?,
        })
    }

    pub(super) const fn context(&self) -> &ActionContext {
        self.context
    }

    /// The library itself. Never hold it while the person is asked.
    pub(super) const fn library(&self) -> &LibHandle {
        &self.library
    }

    /// The library as it was when the run started.
    pub(super) const fn data(&self) -> &LibraryData {
        &self.data
    }

    pub(super) fn sees_everything(&self) -> bool {
        self.allows(Part::Library, Access::Read)
    }

    fn allows(&self, part: Part, access: Access) -> bool {
        self.grants.allow(&part.to_string(), access)
    }

    /// `folder` and the ones it is in, from the inside out, without the root.
    fn folders_around(&self, folder: FolderId) -> impl Iterator<Item = FolderId> + '_ {
        /// More than the app lets anyone nest, in case a folder holds itself.
        const DEEPEST: usize = 64;
        std::iter::successors(Some(folder), |id| self.data.folder(*id).map(|f| f.parent))
            .take_while(|id| *id != ROOT_FOLDER)
            .take(DEEPEST)
    }

    pub(super) fn allows_folder(&self, folder: FolderId, access: Access) -> bool {
        self.allows(Part::Library, access)
            || self
                .folders_around(folder)
                .any(|id| self.allows(Part::Folder(id), access))
    }

    /// The names of `folder` and the ones it is in that the client may
    /// read, from the outside in.
    pub(super) fn folder_names(&self, folder: FolderId) -> Option<String> {
        let mut names: Vec<&str> = self
            .folders_around(folder)
            .take_while(|id| self.allows_folder(*id, Access::Read))
            .filter_map(|id| self.data.folder(id))
            .map(|folder| folder.name.as_str())
            .collect();
        names.reverse();
        (!names.is_empty()).then(|| names.join("/"))
    }

    pub(super) fn allows_document(&self, item: &Item, access: Access) -> bool {
        self.allows(Part::Document(item.id), access) || self.allows_folder(item.folder, access)
    }

    fn find_document(&self, id: &str) -> Result<&Item, ActionError> {
        id.parse()
            .ok()
            .and_then(|id: ItemId| self.data.item(id))
            .filter(|item| item.trashed.is_none())
            .ok_or_else(|| ActionError::NotFound(format!("there is no document “{id}”")))
    }

    /// The document `id`, whatever the client may do with it.
    pub(super) fn exists(&self, id: &str) -> Result<ItemId, ActionError> {
        self.find_document(id).map(|item| item.id)
    }

    /// The document `id`, once the client may use it: the person is asked
    /// when nothing says so yet.
    pub(super) async fn document(&self, id: &str, access: Access) -> Result<&Item, ActionError> {
        let item = self.find_document(id)?;
        let sharing = crate::sync::sharing_of(item.id);
        if access == Access::Change && !sharing.can_edit {
            return Err(ActionError::Denied(
                "the person who shares this document does not let this device change it".to_owned(),
            ));
        }
        if !self.allows_document(item, access) {
            let mut offers = vec![Self::offer_document(item, &sharing, access)];
            if let Some(folder) = self.offer_folder(item.folder, access) {
                offers.push(folder);
            }
            offers.push(Self::offer_library(access));
            self.context.request_access(&offers).await?;
        }
        Ok(item)
    }

    /// The folder `id`, once the client may put things in it. `None` is the
    /// library itself, which takes new documents from anyone.
    pub(super) async fn destination(&self, id: Option<&str>) -> Result<FolderId, ActionError> {
        let Some(id) = id else {
            return Ok(ROOT_FOLDER);
        };
        let folder = id
            .parse()
            .ok()
            .filter(|id| *id != ROOT_FOLDER && *id != SHARED_WITH_ME)
            .and_then(|id: FolderId| self.data.folder(id))
            .filter(|folder| folder.trashed.is_none())
            .ok_or_else(|| ActionError::NotFound(format!("there is no folder “{id}”")))?
            .id;
        if !crate::sync::sharing_of_folder(folder).can_edit {
            return Err(ActionError::Denied(
                "the person who shares this folder does not let this device add to it".to_owned(),
            ));
        }
        if !self.allows_folder(folder, Access::Change) {
            let offers: Vec<Offer> = self
                .offer_folder(folder, Access::Change)
                .into_iter()
                .chain([Self::offer_library(Access::Change)])
                .collect();
            self.context.request_access(&offers).await?;
        }
        Ok(folder)
    }

    /// Lets the client use what it just made.
    pub(super) async fn give(&self, part: Part) -> Result<(), ActionError> {
        self.context
            .grant_created(part.to_string(), Access::Change)
            .await
    }

    /// Lets the person choose among what `input` looks for.
    pub(super) async fn request(&self, input: &RequestAccess) -> Result<AccessGiven, ActionError> {
        let access = match input.access {
            Some(Wanted::Change) => Access::Change,
            Some(Wanted::Read) | None => Access::Read,
        };
        let query = input.query.as_deref().map_or("", str::trim);
        let folders = self.data.index().folders.iter().filter(|folder| {
            folder.id != ROOT_FOLDER
                && folder.id != SHARED_WITH_ME
                && folder.trashed.is_none()
                && !query.is_empty()
                && folder.name.to_lowercase().contains(&query.to_lowercase())
        });
        let folders: Vec<Offer> = folders
            .take(MOST_OFFERS / 4)
            .filter_map(|folder| self.offer_folder(folder.id, access))
            .collect();
        let documents = search::documents(&self.data, query);
        let documents = documents
            .iter()
            .filter_map(|found| {
                let sharing = crate::sync::sharing_of(found.item.id);
                (access == Access::Read || sharing.can_edit)
                    .then(|| Self::offer_document(found.item, &sharing, access))
            })
            .take(MOST_OFFERS - 1 - folders.len());
        let offers: Vec<Offer> = documents
            .chain(folders)
            .chain([Self::offer_library(access)])
            .collect();
        let given = self.context.request_several(&offers).await?;
        if given.is_empty() {
            return Err(ActionError::Denied("the person gave nothing".to_owned()));
        }
        Ok(AccessGiven {
            given: given
                .iter()
                .filter_map(|resource| Part::parse(resource))
                .map(|part| self.describe(part))
                .collect(),
        })
    }

    fn describe(&self, part: Part) -> Given {
        let (kind, id, name) = match part {
            Part::Document(id) => (
                "document",
                Some(id.to_string()),
                self.data.item(id).map(|item| item.name.clone()),
            ),
            Part::Folder(id) => (
                "folder",
                Some(id.to_string()),
                self.data.folder(id).map(|folder| folder.name.clone()),
            ),
            Part::Library => ("library", None, None),
        };
        Given {
            kind: kind.to_owned(),
            id,
            name,
        }
    }

    fn offer_document(item: &Item, sharing: &Sharing, access: Access) -> Offer {
        let name = if item.name.trim().is_empty() {
            tr!("common-untitled")
        } else {
            item.name.clone()
        };
        Offer {
            resource: Part::Document(item.id).to_string(),
            access,
            title: if sharing.others == 0 || access == Access::Read {
                name
            } else {
                tr!("app-actions-offer-shared", "name" => name, "count" => sharing.others)
            },
        }
    }

    fn offer_folder(&self, folder: FolderId, access: Access) -> Option<Offer> {
        let name = &self.data.folder(folder)?.name;
        (folder != ROOT_FOLDER).then(|| Offer {
            resource: Part::Folder(folder).to_string(),
            access,
            title: tr!("app-actions-offer-folder", "name" => name.as_str()),
        })
    }

    fn offer_library(access: Access) -> Offer {
        Offer {
            resource: Part::Library.to_string(),
            access,
            title: tr!("app-actions-offer-library"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Part;
    use crate::library::{FolderId, ItemId};

    #[test]
    fn what_is_given_reads_back_the_same() {
        for part in [
            Part::Document(ItemId::new_v4()),
            Part::Folder(FolderId::new_v4()),
            Part::Library,
        ] {
            assert_eq!(Part::parse(&part.to_string()), Some(part));
        }
        assert_eq!(Part::parse("folder"), None);
    }
}
