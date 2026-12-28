//! Local library of `.notinplus` docs.
//!
//! Owns the on-device index of folders, items, and tags, and brokers
//! reads / writes of doc bodies against the filesystem root chosen by
//! [`istmo::path::data_dir`]. Home / gallery UI drives every mutation
//! through this facade so persistence, ordering, and validation live
//! in a single place.
//!
//! Split into four submodules:
//!
//! * [`model`] — the persisted types (folders, items, tags, ids).
//! * [`error`] — [`LibraryError`] + `From` conversions.
//! * [`index`] — index blob load / save via `istmo-data-store`.
//! * [`bodies`] — on-disk `.notinplus` + PDF blob helpers.
//!
//! The top-level [`Library`] type wires the three together, keeps the
//! decoded index in memory, and hands every mutation to the store before
//! returning.

// The facade stays async: callers are written against a store that may
// have to wait, even where a write returns before it reaches the disk.
#![allow(clippy::unused_async)]

pub mod bodies;
mod desks;
pub mod error;
pub mod formats;
pub mod graveyard;
mod import;
pub mod index;
pub mod links;
pub mod model;
mod pins;
pub mod places;
pub mod refs;
pub mod shared;
pub mod sync;
mod trash;

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use istmo::Runtime;
use istmo_data_store::{DataStoreClient, DataStoreConfig};
use notin_i18n::tr;

/// How long a deletion marker is kept: ninety days, longer than any
/// device is expected to stay away.
const TOMBSTONE_TTL_MS: u64 = 90 * 24 * 60 * 60 * 1000;

pub use self::desks::{Desks, LocalDesks};
pub use self::error::{LibraryError, NotFoundKind, Result};
pub use self::import::{Conflict, ImportPlan, ImportReceipt, Resolution, Review};
pub use self::links::{Link, LinkIndex, LinkKind};
pub use self::model::{
    AnnotationId, BackgroundStyle, ClosedPane, DocKind, Folder, FolderId, INDEX_VERSION, Item,
    ItemId, LibraryIndex, LinkId, Pane, PaneId, PaneLayout, PaneTab, ROOT_FOLDER, Rgba,
    SHARED_WITH_ME, ScratchId, SplitOrientation, SplitSide, TabTarget, Tag, TagId, Tagging,
    Trashed, ViewSlot, WORKSPACE_INDEX_VERSION, Workspace, WorkspaceId, WorkspaceIndex,
};
pub use self::refs::{RefEntry, RefOrigin};
#[cfg(test)]
pub(crate) use self::shared::scratch;
pub use self::shared::{LibHandle, changes, shared, shared_blocking};
pub use self::trash::{
    NotebookFate, TrashEntry, TrashReceipt, TrashedRecord, days_left, retention_millis,
};

use crate::doc::Doc;

/// Cross-platform library of persisted docs.
///
/// Cheap to hold across UI renders — reads hit an in-memory
/// [`LibraryIndex`], writes issue a single codec round-trip through
/// [`DataStoreClient`] plus (for body ops) one filesystem write.
///
/// Construct with [`Library::open`]; do not clone. If you need the
/// facade in multiple places, wrap it in an `Arc<Mutex<Library>>` at
/// the call site.
#[derive(Debug)]
pub struct Library {
    client: Arc<DataStoreClient>,
    data: LibraryData,
}

/// Everything the library holds in memory: the index, the mesas and
/// the links. Screens read a snapshot of it; [`Library`] derefs to it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LibraryData {
    index: LibraryIndex,
    workspaces: WorkspaceIndex,
    links: LinkIndex,
    desks: LocalDesks,
}

impl std::ops::Deref for Library {
    type Target = LibraryData;

    fn deref(&self) -> &LibraryData {
        &self.data
    }
}

impl Library {}

impl Library {
    /// Acquire a data-store instance scoped to
    /// [`index::NAMESPACE`] and hydrate the index from disk.
    ///
    /// # Errors
    /// [`LibraryError::Incompatible`] when the library on this device
    /// is in a shape this build does not read, which it leaves
    /// untouched; any runtime / backend / codec failure otherwise.
    #[sismo::function]
    pub async fn open(runtime: &Arc<Runtime>) -> Result<Self> {
        let client = store_client(runtime).await?;
        sismo::instant!("library::store_client_ready");
        if let Some(found) = formats::detect(&client).await? {
            return Err(LibraryError::Incompatible(found));
        }
        let mut index = index::load(&client).await?.unwrap_or_default();
        read_covers(&mut index);
        let mut workspaces = index::load_workspaces(&client).await?;
        for workspace in &mut workspaces.workspaces {
            for pane in workspace.layout.leaves_mut() {
                pane.tabs
                    .retain(|tab| !matches!(tab.target, TabTarget::Annotation(_)));
            }
        }
        let links = index::load_links(&client).await?;
        let desks = desks::load(&client).await.unwrap_or_else(|err| {
            tracing::error!("open desk: {err}");
            LocalDesks::default()
        });
        sismo::counter!("library.items", index.items.len());
        sismo::counter!("library.folders", index.folders.len());
        sismo::counter!("library.links", links.links.len());
        let mut lib = Self {
            client: Arc::new(client),
            data: LibraryData {
                index,
                workspaces,
                links,
                desks,
            },
        };
        lib.ensure_open_desk()?;
        lib.forget_closed_drafts();
        lib.compact_tombstones().await?;
        Ok(lib)
    }

    /// Drop deletion markers old enough that no device is expected to
    /// still carry the record they cancel.
    #[sismo::function("library::compact_tombstones")]
    async fn compact_tombstones(&mut self) -> Result<()> {
        let now = now_millis();
        if self.data.links.compact(now, TOMBSTONE_TTL_MS) > 0 {
            self.persist_links()?;
        }
        let mut yard = graveyard::Graveyard::load();
        if yard.compact(now, TOMBSTONE_TTL_MS) > 0
            && let Err(err) = yard.save()
        {
            tracing::error!("graveyard save: {err}");
        }
        Ok(())
    }

    /// Drop the scratch canvases whose tab was closed.
    #[sismo::function("library::forget_closed_drafts")]
    fn forget_closed_drafts(&self) {
        let live = self
            .data
            .workspaces
            .workspaces
            .iter()
            .flat_map(|w| w.layout.leaves())
            .flat_map(|pane| &pane.tabs)
            .filter_map(|tab| match tab.target {
                TabTarget::Scratch(id) => Some(id),
                TabTarget::Item(_) | TabTarget::Annotation(_) => None,
            })
            .collect();
        crate::drafts::keep_only(&live);
    }

    /// The mesa of a share of documents that travel together: the one
    /// this device already has for it, or a new one with every document
    /// as a tab.
    ///
    /// # Errors
    /// Runtime / codec / backend failure.
    #[sismo::function]
    pub async fn shared_workspace(
        &mut self,
        share: notin_sync::ShareId,
        title: &str,
        docs: &[ItemId],
    ) -> Result<WorkspaceId> {
        // Named after the share, so every device of the user makes the
        // same one.
        let id = WorkspaceId(share.0);
        if self.data.workspaces.workspace(id).is_some() {
            return Ok(id);
        }
        let mut workspace = Workspace::fresh(id, desk_name(title), None, now_millis());
        workspace.named = true;
        workspace.device = crate::sync::snapshot().device;
        if let Some(pane) = workspace.layout.leaves_mut().into_iter().next() {
            pane.tabs = docs.iter().copied().map(PaneTab::new).collect();
        }
        self.data.workspaces.workspaces.push(workspace);
        self.persist_workspaces()?;
        Ok(id)
    }

    /// Make sure this device has its open desk: the mesa it had, or a
    /// new one. The mesa to go back to is that one unless another was
    /// left open.
    #[sismo::function("library::ensure_open_desk")]
    fn ensure_open_desk(&mut self) -> Result<()> {
        let me = crate::sync::known_device();
        let picked = self.data.desks.pick(&self.data.workspaces, me);
        if picked.is_none() || picked != self.data.desks.open {
            self.set_open_desk(picked)?;
        }
        let active = self.data.workspaces.active;
        if active.is_none_or(|id| self.data.workspaces.workspace(id).is_none()) {
            self.data.workspaces.active = self.data.desks.open;
            self.persist_view()?;
        }
        Ok(())
    }

    /// Make `id` the open desk, or a new empty mesa when there is none.
    fn set_open_desk(&mut self, id: Option<WorkspaceId>) -> Result<()> {
        let id = id.unwrap_or_else(|| {
            let id = WorkspaceId::new_v4();
            let mut desk = Workspace::fresh(id, String::new(), None, now_millis());
            desk.device = crate::sync::known_device();
            self.data.workspaces.workspaces.push(desk);
            id
        });
        self.data.desks.open = Some(id);
        self.persist_desks()?;
        self.persist_workspaces()
    }

    #[sismo::function("library::persist_desks")]
    fn persist_desks(&self) -> Result<()> {
        index::store(
            &self.client,
            desks::DESKS_KEY,
            index::encode(&self.data.desks)?,
        );
        shared::notify();
        Ok(())
    }

    /// Give the open desk a name: it becomes a mesa, as it is, and this
    /// device starts an empty open desk. Returns the mesa.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`]; persistence errors.
    #[sismo::function]
    pub async fn save_open_desk(&mut self, name: &str, color: Option<Rgba>) -> Result<WorkspaceId> {
        let id = self.open_desk()?;
        self.rename_workspace(id, name).await?;
        self.set_workspace_color(id, color).await?;
        Ok(id)
    }

    /// The open desk of this device.
    ///
    /// # Errors
    /// Persistence errors when it had to be made again.
    pub fn open_desk(&mut self) -> Result<WorkspaceId> {
        let kept = self
            .data
            .desks
            .open
            .filter(|id| self.data.workspaces.workspace(*id).is_some());
        if let Some(id) = kept {
            return Ok(id);
        }
        self.set_open_desk(None)?;
        self.data
            .desks
            .open
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(
                WorkspaceId::nil(),
            )))
    }

    /// The line that explains the open desk was closed.
    ///
    /// # Errors
    /// Persistence errors.
    pub fn explain_open_desk(&mut self) -> Result<()> {
        self.data.desks.explained = true;
        self.persist_desks()
    }

    /// Open here, in the open desk, the documents of mesa `from` that
    /// are not open yet. Returns the open desk.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`] when `from` is gone.
    #[sismo::function]
    pub async fn bring_tabs(&mut self, from: WorkspaceId) -> Result<WorkspaceId> {
        let missing = || LibraryError::NotFound(NotFoundKind::Workspace(from));
        #[expect(
            clippy::needless_collect,
            reason = "the library is borrowed again before they are walked"
        )]
        let incoming: Vec<PaneTab> = self
            .data
            .workspace(from)
            .ok_or_else(missing)?
            .tabs()
            .filter(|tab| tab.item().is_some())
            .cloned()
            .collect();
        let open = self.open_desk()?;
        let desk = self
            .data
            .workspaces
            .workspace_mut(open)
            .ok_or_else(missing)?;
        let new: Vec<PaneTab> = incoming
            .into_iter()
            .filter(|tab| desk.find_tab(tab.target).is_none())
            .collect();
        if !new.is_empty()
            && let Some(pane) = desk
                .pane_in_use()
                .and_then(|id| desk.layout.find_leaf_mut(id))
        {
            pane.active_tab = u32::try_from(pane.tabs.len()).unwrap_or(u32::MAX);
            pane.tabs.extend(new);
            desk.updated_at = now_millis();
        }
        self.persist_workspaces()?;
        Ok(open)
    }

    // ---------- Reads ---------------------------------------------------

    // ---------- Folder mutations ---------------------------------------

    /// Create a folder under `parent`. Pass [`ROOT_FOLDER`] for a
    /// top-level entry.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`] when `parent` is neither the root
    /// nor a known folder id.
    #[sismo::function]
    pub async fn create_folder(
        &mut self,
        parent: FolderId,
        name: &str,
        color: Option<Rgba>,
        mut tags: Vec<TagId>,
    ) -> Result<FolderId> {
        self.ensure_folder_target(parent)?;
        for t in &tags {
            if self.data.index.tag(*t).is_none() {
                return Err(LibraryError::NotFound(NotFoundKind::Tag(*t)));
            }
        }
        tags.sort_unstable_by_key(|t| t.0);
        tags.dedup();
        let now = now_millis();
        let id = FolderId::new_v4();
        self.data.index.folders.push(Folder {
            id,
            parent,
            name: name.to_owned(),
            color,
            icon: None,
            created_at: now,
            updated_at: now,
            trashed: None,
        });
        if !tags.is_empty() {
            self.data.index.folder_tags.insert(
                id,
                Tagging {
                    tags,
                    updated_at: now,
                },
            );
        }
        self.persist()?;
        Ok(id)
    }

    /// # Errors
    /// [`LibraryError::NotFound`] / [`LibraryError::RootImmutable`].
    #[sismo::function]
    pub async fn rename_folder(&mut self, id: FolderId, name: &str) -> Result<()> {
        Self::reject_root(id)?;
        let now = now_millis();
        let folder = self
            .data
            .index
            .folder_mut(id)
            .ok_or(LibraryError::NotFound(NotFoundKind::Folder(id)))?;
        name.clone_into(&mut folder.name);
        folder.updated_at = now;
        self.persist()
    }

    /// # Errors
    /// [`LibraryError::NotFound`], [`LibraryError::Cycle`] when the
    /// requested move would place a folder inside its own subtree, or
    /// [`LibraryError::RootImmutable`] when reparenting the root.
    #[sismo::function]
    pub async fn move_folder(&mut self, id: FolderId, new_parent: FolderId) -> Result<()> {
        Self::reject_root(id)?;
        self.ensure_folder_target(new_parent)?;
        if self.data.index.folder_has_ancestor(new_parent, id) {
            return Err(LibraryError::Cycle);
        }
        let now = now_millis();
        let folder = self
            .data
            .index
            .folder_mut(id)
            .ok_or(LibraryError::NotFound(NotFoundKind::Folder(id)))?;
        folder.parent = new_parent;
        folder.updated_at = now;
        self.persist()
    }

    /// # Errors
    /// [`LibraryError::NotFound`] / [`LibraryError::RootImmutable`].
    #[sismo::function]
    pub async fn set_folder_color(&mut self, id: FolderId, color: Option<Rgba>) -> Result<()> {
        Self::reject_root(id)?;
        let now = now_millis();
        let folder = self
            .data
            .index
            .folder_mut(id)
            .ok_or(LibraryError::NotFound(NotFoundKind::Folder(id)))?;
        folder.color = color;
        folder.updated_at = now;
        self.persist()
    }

    /// # Errors
    /// [`LibraryError::NotFound`] / [`LibraryError::RootImmutable`].
    #[sismo::function]
    pub async fn set_folder_icon(&mut self, id: FolderId, icon: Option<String>) -> Result<()> {
        Self::reject_root(id)?;
        let now = now_millis();
        let folder = self
            .data
            .index
            .folder_mut(id)
            .ok_or(LibraryError::NotFound(NotFoundKind::Folder(id)))?;
        folder.icon = icon;
        folder.updated_at = now;
        self.persist()
    }

    /// Replace the folder's tag list. Same semantics as
    /// [`Library::set_item_tags`] — unknown tag ids error out,
    /// duplicates are deduplicated.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`] when any referenced tag / the folder
    /// itself is unknown, or [`LibraryError::RootImmutable`] when `id`
    /// is the root.
    #[sismo::function]
    pub async fn set_folder_tags(&mut self, id: FolderId, mut tags: Vec<TagId>) -> Result<()> {
        Self::reject_root(id)?;
        for t in &tags {
            if self.data.index.tag(*t).is_none() {
                return Err(LibraryError::NotFound(NotFoundKind::Tag(*t)));
            }
        }
        tags.sort_unstable_by_key(|t| t.0);
        tags.dedup();
        let now = now_millis();
        if self.data.index.folder(id).is_none() {
            return Err(LibraryError::NotFound(NotFoundKind::Folder(id)));
        }
        self.data.index.folder_tags.insert(
            id,
            Tagging {
                tags,
                updated_at: now,
            },
        );
        self.persist()
    }

    /// Delete `id` **and every folder / item descending from it**.
    /// Body files are purged alongside their items.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`] / [`LibraryError::RootImmutable`].
    #[sismo::function]
    pub async fn purge_folder(&mut self, id: FolderId) -> Result<()> {
        Self::reject_root(id)?;
        if self.data.index.folder(id).is_none() {
            return Err(LibraryError::NotFound(NotFoundKind::Folder(id)));
        }
        let condemned = self.collect_subtree(id);
        let now = now_millis();
        let mut yard = graveyard::Graveyard::load();
        // Wipe items whose folder falls inside the condemned subtree.
        let mut kept_items = Vec::with_capacity(self.data.index.items.len());
        for item in std::mem::take(&mut self.data.index.items) {
            if condemned.contains(&item.folder) {
                bodies::purge(item.id);
                refs::forget(item.id);
                self.data.links.retire_item(item.id, now);
                yard.bury(graveyard::Buried::Item, item.id.0, now);
            } else {
                kept_items.push(item);
            }
        }
        self.data.index.items = kept_items;
        self.data
            .index
            .folders
            .retain(|f| !condemned.contains(&f.id));
        for folder in &condemned {
            yard.bury(graveyard::Buried::Folder, folder.0, now);
        }
        if let Err(err) = yard.save() {
            tracing::error!("graveyard save: {err}");
        }
        self.persist_links()?;
        self.persist()
    }

    // ---------- Item mutations -----------------------------------------

    /// Register a new item inside `folder`. The doc body is **not**
    /// created here — call [`Library::save_doc`] afterwards to
    /// materialise it (or leave it lazily written on the first user
    /// edit).
    ///
    /// # Errors
    /// [`LibraryError::NotFound`] when `folder` is unknown.
    #[sismo::function]
    pub async fn create_item(
        &mut self,
        folder: FolderId,
        kind: DocKind,
        name: &str,
        color: Option<Rgba>,
        mut tags: Vec<TagId>,
        background: BackgroundStyle,
    ) -> Result<ItemId> {
        self.ensure_folder_target(folder)?;
        for t in &tags {
            if self.data.index.tag(*t).is_none() {
                return Err(LibraryError::NotFound(NotFoundKind::Tag(*t)));
            }
        }
        tags.sort_unstable_by_key(|t| t.0);
        tags.dedup();
        let now = now_millis();
        let id = ItemId::new_v4();
        self.data.index.items.push(Item {
            id,
            folder,
            kind,
            name: name.to_owned(),
            color,
            background,
            created_at: now,
            updated_at: now,
            thumbnail: None,
            trashed: None,
        });
        if !tags.is_empty() {
            self.data.index.item_tags.insert(
                id,
                Tagging {
                    tags,
                    updated_at: now,
                },
            );
        }
        self.persist()?;
        Ok(id)
    }

    /// # Errors
    /// [`LibraryError::NotFound`].
    #[sismo::function]
    pub async fn rename_item(&mut self, id: ItemId, name: &str) -> Result<()> {
        let now = now_millis();
        let item = self
            .data
            .index
            .item_mut(id)
            .ok_or(LibraryError::NotFound(NotFoundKind::Item(id)))?;
        name.clone_into(&mut item.name);
        item.updated_at = now;
        self.persist()
    }

    /// # Errors
    /// [`LibraryError::NotFound`] when either id is unknown.
    #[sismo::function]
    pub async fn move_item(&mut self, id: ItemId, folder: FolderId) -> Result<()> {
        self.ensure_folder_target(folder)?;
        let now = now_millis();
        let item = self
            .data
            .index
            .item_mut(id)
            .ok_or(LibraryError::NotFound(NotFoundKind::Item(id)))?;
        item.folder = folder;
        item.updated_at = now;
        self.persist()
    }

    /// # Errors
    /// [`LibraryError::NotFound`].
    #[sismo::function]
    pub async fn set_item_color(&mut self, id: ItemId, color: Option<Rgba>) -> Result<()> {
        let now = now_millis();
        let item = self
            .data
            .index
            .item_mut(id)
            .ok_or(LibraryError::NotFound(NotFoundKind::Item(id)))?;
        item.color = color;
        item.updated_at = now;
        self.persist()
    }

    /// Replace the item's tag list. Callers pass a set-like `Vec`;
    /// duplicates are dedup'd here so downstream consumers can rely on
    /// unique membership.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`] when any referenced tag / the item
    /// itself is unknown.
    #[sismo::function]
    pub async fn set_item_tags(&mut self, id: ItemId, mut tags: Vec<TagId>) -> Result<()> {
        for t in &tags {
            if self.data.index.tag(*t).is_none() {
                return Err(LibraryError::NotFound(NotFoundKind::Tag(*t)));
            }
        }
        tags.sort_unstable_by_key(|t| t.0);
        tags.dedup();
        let now = now_millis();
        if self.data.index.item(id).is_none() {
            return Err(LibraryError::NotFound(NotFoundKind::Item(id)));
        }
        self.data.index.item_tags.insert(
            id,
            Tagging {
                tags,
                updated_at: now,
            },
        );
        self.persist()
    }

    /// Swap the item's paper pattern.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`].
    #[sismo::function]
    pub async fn set_item_background(
        &mut self,
        id: ItemId,
        background: BackgroundStyle,
    ) -> Result<()> {
        let now = now_millis();
        let item = self
            .data
            .index
            .item_mut(id)
            .ok_or(LibraryError::NotFound(NotFoundKind::Item(id)))?;
        item.background = background;
        item.updated_at = now;
        self.persist()
    }

    /// Stash a fresh thumbnail (or clear it with `None`). The library
    /// never generates one itself — the UI provides encoded bytes.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`].
    #[sismo::function]
    pub async fn set_item_thumbnail(
        &mut self,
        id: ItemId,
        thumbnail: Option<Vec<u8>>,
    ) -> Result<()> {
        let now = now_millis();
        let item = self
            .data
            .index
            .item_mut(id)
            .ok_or(LibraryError::NotFound(NotFoundKind::Item(id)))?;
        bodies::write_cover(id, thumbnail.as_deref())?;
        item.thumbnail = thumbnail.map(Arc::from);
        item.updated_at = now;
        self.persist()
    }

    /// Copy `id` into the same folder as "Name (copy)", in the active language. Returns the
    /// new item.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`]; filesystem or persistence errors.
    #[sismo::function]
    pub async fn duplicate_item(&mut self, id: ItemId) -> Result<ItemId> {
        let source = self
            .data
            .index
            .item(id)
            .cloned()
            .ok_or(LibraryError::NotFound(NotFoundKind::Item(id)))?;
        let now = now_millis();
        let copy = ItemId::new_v4();
        bodies::copy_item(id, copy).map_err(LibraryError::from)?;
        self.data.index.items.push(Item {
            id: copy,
            name: tr!("library-item-copy-name", "name" => source.name.clone()),
            created_at: now,
            updated_at: now,
            trashed: None,
            ..source
        });
        self.persist()?;
        Ok(copy)
    }

    /// Remove the item and its on-disk bodies.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`].
    #[sismo::function]
    pub async fn purge_item(&mut self, id: ItemId) -> Result<()> {
        let before = self.data.index.items.len();
        self.data.index.items.retain(|i| i.id != id);
        if self.data.index.items.len() == before {
            return Err(LibraryError::NotFound(NotFoundKind::Item(id)));
        }
        bodies::purge(id);
        refs::forget(id);
        let now = now_millis();
        graveyard::bury(graveyard::Buried::Item, id.0, now);
        if self.data.links.retire_item(id, now) > 0 {
            self.persist_links()?;
        }
        self.persist()
    }

    /// Drop this library's copy of `id` without recording a deletion:
    /// the document still exists elsewhere, this device just stops
    /// holding it. Used when a shared session ends for a guest.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`].
    #[sismo::function]
    pub async fn forget_item(&mut self, id: ItemId) -> Result<()> {
        let before = self.data.index.items.len();
        self.data.index.items.retain(|i| i.id != id);
        if self.data.index.items.len() == before {
            return Err(LibraryError::NotFound(NotFoundKind::Item(id)));
        }
        bodies::purge(id);
        refs::forget(id);
        self.persist()
    }

    // ---------- Tag mutations ------------------------------------------

    /// # Errors
    /// Runtime / codec / backend failure.
    #[sismo::function]
    pub async fn create_tag(&mut self, name: &str, color: Rgba) -> Result<TagId> {
        let id = TagId::new_v4();
        self.data.index.tags.push(Tag {
            id,
            name: name.to_owned(),
            color,
            updated_at: now_millis(),
        });
        self.persist()?;
        Ok(id)
    }

    /// # Errors
    /// [`LibraryError::NotFound`].
    #[sismo::function]
    pub async fn rename_tag(&mut self, id: TagId, name: &str) -> Result<()> {
        let tag = self
            .data
            .index
            .tag_mut(id)
            .ok_or(LibraryError::NotFound(NotFoundKind::Tag(id)))?;
        name.clone_into(&mut tag.name);
        tag.updated_at = now_millis();
        self.persist()
    }

    /// # Errors
    /// [`LibraryError::NotFound`].
    #[sismo::function]
    pub async fn set_tag_color(&mut self, id: TagId, color: Rgba) -> Result<()> {
        let tag = self
            .data
            .index
            .tag_mut(id)
            .ok_or(LibraryError::NotFound(NotFoundKind::Tag(id)))?;
        tag.color = color;
        tag.updated_at = now_millis();
        self.persist()
    }

    /// Remove `id` and sweep it out of every item's tag list.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`].
    #[sismo::function]
    pub async fn delete_tag(&mut self, id: TagId) -> Result<()> {
        let before = self.data.index.tags.len();
        self.data.index.tags.retain(|t| t.id != id);
        if self.data.index.tags.len() == before {
            return Err(LibraryError::NotFound(NotFoundKind::Tag(id)));
        }
        self.data.index.untag_all(id);
        graveyard::bury(graveyard::Buried::Tag, id.0, now_millis());
        self.persist()
    }

    // ---------- Doc / PDF body I/O -------------------------------------

    /// Decode and return the [`Doc`] body for `id`.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`] when the item is unknown,
    /// [`LibraryError::Io`] when no body has ever been written,
    /// [`LibraryError::Codec`] when the on-disk bytes fail to decode.
    // Async signature mirrors `save_doc` so call sites can `.await`
    // both halves of a load/save cycle without special-casing the read.
    #[allow(clippy::unused_async)]
    #[sismo::function]
    pub async fn load_doc(&self, id: ItemId) -> Result<Doc> {
        if self.data.index.item(id).is_none() {
            return Err(LibraryError::NotFound(NotFoundKind::Item(id)));
        }
        bodies::read_doc(id)
    }

    /// Persist `doc` as `id`'s body. Updates the item's
    /// `updated_at` and reflects the mutation to the index.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`] / body I/O.
    #[sismo::function]
    pub async fn save_doc(&mut self, id: ItemId, doc: &Doc) -> Result<()> {
        if self.data.index.item(id).is_none() {
            return Err(LibraryError::NotFound(NotFoundKind::Item(id)));
        }
        bodies::write_doc(id, doc)?;
        refs::record_doc(id, doc);
        self.touch_item(id).await
    }

    /// Persist snapshot bytes taken earlier with [`Doc::snapshot_bytes`]
    /// together with the references captured at the same moment.
    /// Lets a worker export under the board lock and write without it.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`] / body I/O.
    #[sismo::function]
    pub async fn save_doc_snapshot(
        &mut self,
        id: ItemId,
        bytes: &[u8],
        captured: refs::Captured,
    ) -> Result<()> {
        if self.data.index.item(id).is_none() {
            return Err(LibraryError::NotFound(NotFoundKind::Item(id)));
        }
        bodies::write_doc_bytes(id, bytes)?;
        refs::record_captured(id, captured);
        self.touch_item(id).await
    }

    #[sismo::function("library::touch_item")]
    async fn touch_item(&mut self, id: ItemId) -> Result<()> {
        let now = now_millis();
        if let Some(item) = self.data.index.item_mut(id) {
            item.updated_at = now;
        }
        self.persist()
    }

    // ---------- Links --------------------------------------------------

    /// Relate `from` and `to`. Returns the existing link id when the
    /// same edge is already live.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`] when either item is unknown,
    /// [`LibraryError::SelfLink`] when both ends are the same item.
    #[sismo::function]
    pub async fn create_link(
        &mut self,
        from: ItemId,
        to: ItemId,
        kind: LinkKind,
    ) -> Result<LinkId> {
        for id in [from, to] {
            if self.data.index.item(id).is_none() {
                return Err(LibraryError::NotFound(NotFoundKind::Item(id)));
            }
        }
        let id = self
            .data
            .links
            .insert(from, to, kind, now_millis())
            .ok_or(LibraryError::SelfLink)?;
        self.persist_links()?;
        Ok(id)
    }

    /// Remove a link.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`] when no live link has that id.
    #[sismo::function]
    pub async fn delete_link(&mut self, id: LinkId) -> Result<()> {
        if !self.data.links.remove(id, now_millis()) {
            return Err(LibraryError::NotFound(NotFoundKind::Link(id)));
        }
        self.persist_links()
    }

    #[sismo::function("library::persist_links")]
    fn persist_links(&self) -> Result<()> {
        index::store(
            &self.client,
            index::LINKS_KEY,
            index::encode(&self.data.links)?,
        );
        crate::sync::local_changed();
        shared::notify();
        Ok(())
    }

    /// Attach raw PDF bytes to `id`. Overwrites any prior attachment.
    /// Which plugins read the attachment is their business; the
    /// library only stores it next to the item.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`] when the item is unknown, plus body
    /// I/O failures.
    #[sismo::function]
    pub async fn attach_pdf(&mut self, id: ItemId, bytes: &[u8]) -> Result<()> {
        if self.data.index.item(id).is_none() {
            return Err(LibraryError::NotFound(NotFoundKind::Item(id)));
        }
        bodies::write_pdf(id, bytes)?;
        let now = now_millis();
        crate::sync::attachment_changed(id);
        if let Some(m) = self.data.index.item_mut(id) {
            m.updated_at = now;
        }
        self.persist()
    }

    /// Read the PDF attachment as raw bytes.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`] / body I/O.
    #[allow(clippy::unused_async)]
    #[sismo::function]
    pub async fn read_pdf(&self, id: ItemId) -> Result<Vec<u8>> {
        if self.data.index.item(id).is_none() {
            return Err(LibraryError::NotFound(NotFoundKind::Item(id)));
        }
        bodies::read_pdf(id)
    }

    // ---------- Workspaces ---------------------------------------------

    /// Create an empty mesa. Without a `name` it gets one from today's
    /// date: only the open desk goes without.
    ///
    /// # Errors
    /// Runtime / data-store / codec failures surfacing through
    /// [`LibraryError`].
    #[sismo::function]
    pub async fn create_workspace(
        &mut self,
        name: &str,
        color: Option<Rgba>,
    ) -> Result<WorkspaceId> {
        let now = now_millis();
        let id = WorkspaceId::new_v4();
        let mut workspace = Workspace::fresh(id, desk_name(name), color, now);
        workspace.named = true;
        workspace.device = crate::sync::snapshot().device;
        self.data.workspaces.workspaces.push(workspace);
        self.persist_workspaces()?;
        Ok(id)
    }

    /// Create a mesa with a tab for each of `items`.
    ///
    /// # Errors
    /// Runtime / data-store / codec failures.
    #[sismo::function]
    pub async fn create_workspace_of(
        &mut self,
        name: &str,
        items: &[ItemId],
    ) -> Result<WorkspaceId> {
        let id = self.create_workspace(name, None).await?;
        if let Some(pane) = self
            .data
            .workspaces
            .workspace_mut(id)
            .and_then(|w| w.layout.leaves_mut().into_iter().next())
        {
            pane.tabs = items.iter().copied().map(PaneTab::new).collect();
        }
        self.persist_workspaces()?;
        Ok(id)
    }

    /// Make a mesa named `name` of what is open: a copy of the mesa
    /// `shown`, or the open desk itself, which starts over.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`]; persistence errors.
    #[sismo::function]
    pub async fn keep_what_is_open(
        &mut self,
        shown: Option<WorkspaceId>,
        name: &str,
    ) -> Result<WorkspaceId> {
        let open = self.open_desk()?;
        match shown.filter(|id| *id != open && self.data.workspace(*id).is_some()) {
            Some(mesa) => {
                let copy = self.duplicate_workspace(mesa).await?;
                self.rename_workspace(copy, name).await?;
                Ok(copy)
            }
            None => self.save_open_desk(&desk_name(name), None).await,
        }
    }

    /// Copy a workspace — layout, tabs and colour — under a new id
    /// named "Copia de <name>". The copy is not activated.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`].
    #[sismo::function]
    pub async fn duplicate_workspace(&mut self, id: WorkspaceId) -> Result<WorkspaceId> {
        let now = now_millis();
        let source = self
            .data
            .workspaces
            .workspace(id)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(id)))?;
        let copy = Workspace {
            id: WorkspaceId::new_v4(),
            name: tr!("library-desk-copy-name", "name" => self.data.workspace_title(id)),
            named: true,
            pinned: false,
            color: source.color,
            layout: source.layout.clone(),
            focused_pane: source.focused_pane,
            created_at: now,
            updated_at: now,
            device: crate::sync::snapshot().device,
        };
        let new_id = copy.id;
        self.data.workspaces.workspaces.push(copy);
        self.persist_workspaces()?;
        Ok(new_id)
    }

    /// Name a mesa; an empty `name` leaves it as it is. Naming the open
    /// desk makes a mesa of it, and an empty open desk takes its place.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`].
    #[sismo::function]
    pub async fn rename_workspace(&mut self, id: WorkspaceId, name: &str) -> Result<()> {
        let now = now_millis();
        let w = self
            .data
            .workspaces
            .workspace_mut(id)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(id)))?;
        let name = name.trim();
        if name.is_empty() {
            return Ok(());
        }
        name.clone_into(&mut w.name);
        w.named = true;
        w.updated_at = now;
        if self.data.desks.open == Some(id) {
            return self.set_open_desk(None);
        }
        self.persist_workspaces()
    }

    /// Show (or stop showing) a mesa first in Home.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`]; persistence errors.
    #[sismo::function]
    pub async fn set_workspace_pinned(&mut self, id: WorkspaceId, pinned: bool) -> Result<()> {
        let now = now_millis();
        let w = self
            .data
            .workspaces
            .workspace_mut(id)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(id)))?;
        w.pinned = pinned;
        w.updated_at = now;
        self.persist_workspaces()
    }

    /// # Errors
    /// [`LibraryError::NotFound`].
    #[sismo::function]
    pub async fn set_workspace_color(
        &mut self,
        id: WorkspaceId,
        color: Option<Rgba>,
    ) -> Result<()> {
        let now = now_millis();
        let w = self
            .data
            .workspaces
            .workspace_mut(id)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(id)))?;
        w.color = color;
        w.updated_at = now;
        self.persist_workspaces()
    }

    /// Replace the workspace's pane layout wholesale. The shell calls
    /// this on every tab / split change — the tree is small enough that
    /// serialising the whole thing per edit stays cheap and avoids a
    /// patch protocol until CRDT sync lands.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`].
    #[sismo::function]
    pub async fn set_workspace_layout(
        &mut self,
        id: WorkspaceId,
        layout: PaneLayout,
    ) -> Result<()> {
        let now = now_millis();
        let w = self
            .data
            .workspaces
            .workspace_mut(id)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(id)))?;
        w.layout = layout;
        w.updated_at = now;
        self.persist_workspaces()
    }

    /// Split the pane with id `target` inside workspace `workspace`.
    /// The existing pane keeps whichever side `new_side` does not
    /// address; a brand-new empty pane takes the `new_side` slot and
    /// becomes focused.
    ///
    /// # Errors
    /// * [`LibraryError::NotFound`] when the workspace or target pane
    ///   is unknown.
    #[sismo::function]
    pub async fn split_workspace_pane(
        &mut self,
        workspace: WorkspaceId,
        target: PaneId,
        orientation: SplitOrientation,
        new_side: SplitSide,
    ) -> Result<PaneId> {
        let now = now_millis();
        let w = self
            .data
            .workspaces
            .workspace_mut(workspace)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(workspace)))?;
        if w.layout.find_leaf(target).is_none() {
            return Err(LibraryError::NotFound(NotFoundKind::Workspace(workspace)));
        }
        let new_id = w.alloc_pane_id();
        if !w.layout.split_leaf(target, orientation, new_id, new_side) {
            return Err(LibraryError::NotFound(NotFoundKind::Workspace(workspace)));
        }
        w.focused_pane = Some(new_id);
        w.updated_at = now;
        self.persist_workspaces()?;
        Ok(new_id)
    }

    /// Update the ratio of the split node addressed by `path` inside
    /// `workspace`. Ratio is clamped into `0.05..=0.95` by the layout.
    ///
    /// # Errors
    /// * [`LibraryError::NotFound`] when the workspace is unknown or
    ///   `path` does not land on a split node.
    #[sismo::function]
    pub async fn set_workspace_split_ratio(
        &mut self,
        workspace: WorkspaceId,
        path: &[SplitSide],
        ratio: f32,
    ) -> Result<()> {
        let now = now_millis();
        let w = self
            .data
            .workspaces
            .workspace_mut(workspace)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(workspace)))?;
        if !w.layout.set_ratio_at(path, ratio) {
            return Err(LibraryError::NotFound(NotFoundKind::Workspace(workspace)));
        }
        w.updated_at = now;
        self.persist_workspaces()
    }

    /// Move the tab at `src_index` in pane `src` to the end of pane
    /// `dst`, flipping focus to that pane. A source pane left with no
    /// tabs closes (unless it is the only one). Same-pane and
    /// missing-pane hits are rejected as [`LibraryError::NotFound`].
    ///
    /// # Errors
    /// * [`LibraryError::NotFound`] when the workspace / either pane /
    ///   source index is unknown, or `src == dst`.
    #[sismo::function]
    pub async fn move_workspace_tab(
        &mut self,
        workspace: WorkspaceId,
        src: PaneId,
        src_index: usize,
        dst: PaneId,
    ) -> Result<()> {
        let now = now_millis();
        let w = self
            .data
            .workspaces
            .workspace_mut(workspace)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(workspace)))?;
        if !w.layout.move_tab(src, src_index, dst) {
            return Err(LibraryError::NotFound(NotFoundKind::Workspace(workspace)));
        }
        w.layout.prune_empty_leaf(src);
        w.focused_pane = Some(dst);
        w.updated_at = now;
        self.persist_workspaces()
    }

    /// Split pane `target` along `orientation` and move the tab at
    /// `src_index` of pane `src` into the fresh pane on `new_side`,
    /// which takes focus. A source pane left with no tabs closes. One
    /// persisted step: a tab dropped on a pane edge either lands in its
    /// new pane or nothing changes.
    ///
    /// # Errors
    /// * [`LibraryError::NotFound`] when the workspace, either pane or
    ///   the source index is unknown.
    #[sismo::function]
    pub async fn move_workspace_tab_to_split(
        &mut self,
        workspace: WorkspaceId,
        src: PaneId,
        src_index: usize,
        target: PaneId,
        orientation: SplitOrientation,
        new_side: SplitSide,
    ) -> Result<PaneId> {
        let now = now_millis();
        let w = self
            .data
            .workspaces
            .workspace_mut(workspace)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(workspace)))?;
        let new_id = w.alloc_pane_id();
        if !w
            .layout
            .move_tab_to_split(src, src_index, target, orientation, new_id, new_side)
        {
            return Err(LibraryError::NotFound(NotFoundKind::Workspace(workspace)));
        }
        w.layout.prune_empty_leaf(src);
        w.focused_pane = Some(new_id);
        w.updated_at = now;
        self.persist_workspaces()?;
        Ok(new_id)
    }

    /// Move the tab at `from` inside `pane` to slot `to` (clamped to the
    /// last tab). The pane takes focus.
    ///
    /// # Errors
    /// * [`LibraryError::NotFound`] when the workspace or pane is
    ///   unknown, or `from` is out of range.
    #[sismo::function]
    pub async fn reorder_pane_tab(
        &mut self,
        workspace: WorkspaceId,
        pane: PaneId,
        from: usize,
        to: usize,
    ) -> Result<()> {
        let now = now_millis();
        let w = self
            .data
            .workspaces
            .workspace_mut(workspace)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(workspace)))?;
        let in_range = w
            .layout
            .find_leaf(pane)
            .is_some_and(|leaf| from < leaf.tabs.len());
        if !in_range {
            return Err(LibraryError::NotFound(NotFoundKind::Workspace(workspace)));
        }
        if !w.layout.reorder_tab(pane, from, to) {
            return Ok(());
        }
        w.focused_pane = Some(pane);
        w.updated_at = now;
        self.persist_workspaces()
    }

    /// Close the pane with id `target`. The sibling collapses up to
    /// take its place. The last pane in a workspace cannot be closed
    /// through this call — the user deletes the workspace instead.
    /// [`Self::reopen_workspace_pane`] takes back what it returns.
    ///
    /// # Errors
    /// * [`LibraryError::NotFound`] when the workspace is unknown or
    ///   `target` is not a leaf.
    #[sismo::function]
    pub async fn close_workspace_pane(
        &mut self,
        workspace: WorkspaceId,
        target: PaneId,
    ) -> Result<ClosedPane> {
        let now = now_millis();
        let w = self
            .data
            .workspaces
            .workspace_mut(workspace)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(workspace)))?;
        let before = w.layout.clone();
        let heir = w.layout.neighbour(target);
        if !w.layout.remove_leaf(target) {
            return Err(LibraryError::NotFound(NotFoundKind::Workspace(workspace)));
        }
        if w.focused_pane == Some(target) {
            w.focused_pane = heir;
        }
        w.updated_at = now;
        let closed = ClosedPane {
            workspace,
            pane: target,
            after: w.layout.clone(),
            before,
        };
        self.persist_workspaces()?;
        Ok(closed)
    }

    /// Close tab `index` of `pane` and tell what went, to put it back.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`] when the mesa, the pane or the tab is
    /// unknown.
    pub async fn take_pane_tab(
        &mut self,
        workspace: WorkspaceId,
        pane: PaneId,
        index: usize,
    ) -> Result<ClosedPane> {
        let layout = |data: &LibraryData| {
            data.workspace(workspace)
                .map(|w| w.layout.clone())
                .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(workspace)))
        };
        let before = layout(&self.data)?;
        self.close_pane_tab(workspace, pane, index).await?;
        Ok(ClosedPane {
            workspace,
            pane,
            before,
            after: layout(&self.data)?,
        })
    }

    /// Close every tab of `pane` but the one at `keep`.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`] when the mesa, the pane or the tab is
    /// unknown.
    #[sismo::function]
    pub async fn close_other_tabs(
        &mut self,
        workspace: WorkspaceId,
        pane: PaneId,
        keep: usize,
    ) -> Result<ClosedPane> {
        let missing = || LibraryError::NotFound(NotFoundKind::Workspace(workspace));
        let w = self
            .data
            .workspaces
            .workspace_mut(workspace)
            .ok_or_else(missing)?;
        let before = w.layout.clone();
        let leaf = w.layout.find_leaf_mut(pane).ok_or_else(missing)?;
        let kept = leaf.take_tab(keep).ok_or_else(missing)?;
        leaf.tabs = vec![kept];
        leaf.active_tab = 0;
        w.updated_at = now_millis();
        let closed = ClosedPane {
            workspace,
            pane,
            after: w.layout.clone(),
            before,
        };
        self.persist_workspaces()?;
        Ok(closed)
    }

    /// Move the tab at `index` of `pane` to the pane in use of mesa
    /// `to`. When it is open there already, it is only closed here.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`] when either mesa, the pane or the tab
    /// is unknown.
    #[sismo::function]
    pub async fn move_tab_to_workspace(
        &mut self,
        workspace: WorkspaceId,
        pane: PaneId,
        index: usize,
        to: WorkspaceId,
    ) -> Result<()> {
        let missing = |id| LibraryError::NotFound(NotFoundKind::Workspace(id));
        let tab = self
            .data
            .workspace(workspace)
            .and_then(|w| w.layout.find_leaf(pane))
            .and_then(|pane| pane.tabs.get(index))
            .cloned()
            .ok_or_else(|| missing(workspace))?;
        let there = self.data.workspace(to).ok_or_else(|| missing(to))?;
        if there.find_tab(tab.target).is_none() {
            let into = there.pane_in_use().ok_or_else(|| missing(to))?;
            self.push_tab(to, into, tab).await?;
        }
        self.close_pane_tab(workspace, pane, index).await
    }

    /// Put back a pane that was just closed, where it was. When the mesa
    /// changed since, its tabs go to the pane in use instead.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`] when the mesa is gone.
    #[sismo::function]
    pub async fn reopen_workspace_pane(&mut self, closed: ClosedPane) -> Result<()> {
        let now = now_millis();
        let missing = LibraryError::NotFound(NotFoundKind::Workspace(closed.workspace));
        let Some(w) = self.data.workspaces.workspace_mut(closed.workspace) else {
            return Err(missing);
        };
        if w.layout.same_as(&closed.after) {
            w.layout = closed.before;
            w.focused_pane = Some(closed.pane);
        } else {
            let tabs = closed.tabs();
            let Some(pane) = w.pane_in_use().and_then(|id| w.layout.find_leaf_mut(id)) else {
                return Err(missing);
            };
            pane.tabs.extend(tabs);
        }
        w.updated_at = now;
        self.persist_workspaces()
    }

    /// Append a tab to the given pane and mark it active.
    ///
    /// # Errors
    /// * [`LibraryError::NotFound`] when the workspace or pane is
    ///   unknown.
    #[sismo::function]
    pub async fn add_pane_tab(
        &mut self,
        workspace: WorkspaceId,
        pane: PaneId,
        item: ItemId,
    ) -> Result<()> {
        self.push_tab(workspace, pane, PaneTab::new(item)).await
    }

    /// Open a scratch canvas tab in `pane` and focus it.
    ///
    /// # Errors
    /// * [`LibraryError::NotFound`] when the workspace or pane is
    ///   unknown.
    #[sismo::function]
    pub async fn add_scratch_tab(&mut self, workspace: WorkspaceId, pane: PaneId) -> Result<()> {
        self.push_tab(workspace, pane, PaneTab::scratch()).await
    }

    /// Open a tab showing `target` in `pane` and focus it.
    ///
    /// # Errors
    /// * [`LibraryError::NotFound`] when the workspace or pane is
    ///   unknown.
    #[sismo::function]
    pub async fn add_tab(
        &mut self,
        workspace: WorkspaceId,
        pane: PaneId,
        target: TabTarget,
    ) -> Result<()> {
        self.push_tab(workspace, pane, PaneTab::showing(target))
            .await
    }

    #[sismo::function("library::push_tab")]
    async fn push_tab(&mut self, workspace: WorkspaceId, pane: PaneId, tab: PaneTab) -> Result<()> {
        let now = now_millis();
        let w = self
            .data
            .workspaces
            .workspace_mut(workspace)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(workspace)))?;
        let leaf = w
            .layout
            .find_leaf_mut(pane)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(workspace)))?;
        leaf.tabs.push(tab);
        leaf.active_tab = u32::try_from(leaf.tabs.len().saturating_sub(1)).unwrap_or(u32::MAX);
        w.updated_at = now;
        self.persist_workspaces()
    }

    /// Close the tab at `index` within the given pane. Closing the one
    /// shown brings the next one forward (the one before when it was
    /// last); closing another leaves the shown one alone. A pane left
    /// with no tabs closes too, unless it is the only one; focus then
    /// moves to the pane that takes its room.
    ///
    /// # Errors
    /// * [`LibraryError::NotFound`] when the workspace or pane is
    ///   unknown, or `index` is out of range.
    #[sismo::function]
    pub async fn close_pane_tab(
        &mut self,
        workspace: WorkspaceId,
        pane: PaneId,
        index: usize,
    ) -> Result<()> {
        let now = now_millis();
        let w = self
            .data
            .workspaces
            .workspace_mut(workspace)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(workspace)))?;
        let leaf = w
            .layout
            .find_leaf_mut(pane)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(workspace)))?;
        if leaf.take_tab(index).is_none() {
            return Err(LibraryError::NotFound(NotFoundKind::Workspace(workspace)));
        }
        let heir = w.layout.neighbour(pane);
        if w.layout.prune_empty_leaf(pane) && w.focused_pane == Some(pane) {
            w.focused_pane = heir;
        }
        w.updated_at = now;
        self.persist_workspaces()
    }

    /// Close every tab showing one of `items`, in every workspace. A
    /// pane left without tabs stays alive. Nothing is written when no
    /// tab matched.
    ///
    /// # Errors
    /// Runtime / codec / backend failure.
    #[sismo::function]
    pub async fn close_item_tabs(&mut self, items: &[ItemId]) -> Result<()> {
        let now = now_millis();
        let mut touched = false;
        for workspace in &mut self.data.workspaces.workspaces {
            for pane in workspace.layout.leaves_mut() {
                let gone = |tab: &PaneTab| matches!(tab.target, TabTarget::Item(id) if items.contains(&id));
                let mut closed = false;
                while let Some(index) = pane.tabs.iter().position(gone) {
                    pane.take_tab(index);
                    closed = true;
                }
                if !closed {
                    continue;
                }
                workspace.updated_at = now;
                touched = true;
            }
        }
        if touched {
            self.persist_workspaces()?;
        }
        Ok(())
    }

    /// Flip the active tab inside `pane`, on this device only: looking at
    /// another tab does not change the mesa. Out-of-range `index` is
    /// clamped to the last valid tab.
    ///
    /// # Errors
    /// * [`LibraryError::NotFound`] when the workspace or pane is
    ///   unknown.
    #[sismo::function]
    pub async fn focus_pane_tab(
        &mut self,
        workspace: WorkspaceId,
        pane: PaneId,
        index: usize,
    ) -> Result<()> {
        let w = self
            .data
            .workspaces
            .workspace_mut(workspace)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(workspace)))?;
        let leaf = w
            .layout
            .find_leaf_mut(pane)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(workspace)))?;
        let max = leaf.tabs.len().saturating_sub(1);
        let shown = u32::try_from(index.min(max)).unwrap_or(u32::MAX);
        if leaf.active_tab == shown && w.focused_pane == Some(pane) {
            return Ok(());
        }
        leaf.active_tab = shown;
        w.focused_pane = Some(pane);
        self.persist_view()
    }

    /// Focus the given pane, on this device only. `None` clears focus (the shell routes
    /// input to no pane in particular — rare, mostly a test seam).
    ///
    /// # Errors
    /// * [`LibraryError::NotFound`] when the workspace is unknown or
    ///   `pane` is given but not present in the layout.
    #[sismo::function]
    pub async fn focus_workspace_pane(
        &mut self,
        workspace: WorkspaceId,
        pane: Option<PaneId>,
    ) -> Result<()> {
        let w = self
            .data
            .workspaces
            .workspace_mut(workspace)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(workspace)))?;
        if let Some(id) = pane
            && w.layout.find_leaf(id).is_none()
        {
            return Err(LibraryError::NotFound(NotFoundKind::Workspace(workspace)));
        }
        if w.focused_pane == pane {
            return Ok(());
        }
        w.focused_pane = pane;
        self.persist_view()
    }

    /// Flip the active workspace. `None` clears the selection — the
    /// shell uses that to force the switcher to its empty state after
    /// deleting the last workspace.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`] when `id` is not in the index.
    #[sismo::function]
    pub async fn set_active_workspace(&mut self, id: Option<WorkspaceId>) -> Result<()> {
        if let Some(wid) = id
            && self.data.workspaces.workspace(wid).is_none()
        {
            return Err(LibraryError::NotFound(NotFoundKind::Workspace(wid)));
        }
        self.data.workspaces.active = id;
        self.persist_view()
    }

    /// Remove a mesa, or close everything in the open desk, which is
    /// always there. Returns it as it was, for
    /// [`Self::restore_workspace`]. If it was the active one, the open
    /// desk is now.
    ///
    /// # Errors
    /// [`LibraryError::NotFound`].
    #[sismo::function]
    pub async fn delete_workspace(&mut self, id: WorkspaceId) -> Result<Workspace> {
        if self.data.desks.open == Some(id) {
            let desk = self
                .data
                .workspaces
                .workspace_mut(id)
                .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(id)))?;
            let was = desk.clone();
            let root = desk.alloc_pane_id();
            desk.layout = PaneLayout::leaf(root);
            desk.focused_pane = Some(root);
            desk.updated_at = now_millis();
            self.persist_workspaces()?;
            return Ok(was);
        }
        let pos = self
            .data
            .workspaces
            .workspaces
            .iter()
            .position(|w| w.id == id)
            .ok_or(LibraryError::NotFound(NotFoundKind::Workspace(id)))?;
        let was = self.data.workspaces.workspaces.remove(pos);
        if self.data.workspaces.active == Some(id) {
            self.data.workspaces.active = self.data.desks.open;
        }
        graveyard::bury(graveyard::Buried::Workspace, id.0, now_millis());
        self.persist_workspaces()?;
        Ok(was)
    }

    /// Put back a mesa [`Self::delete_workspace`] took away.
    ///
    /// # Errors
    /// Persistence errors.
    #[sismo::function]
    pub async fn restore_workspace(&mut self, mut was: Workspace) -> Result<()> {
        let mut yard = graveyard::Graveyard::load();
        let buried = yard
            .get(graveyard::Buried::Workspace, was.id.0)
            .map(|s| s.at);
        if let Some(at) = buried {
            yard.revive(graveyard::Buried::Workspace, was.id.0);
            if let Err(err) = yard.save() {
                tracing::error!("graveyard save: {err}");
            }
            // Newer than the deletion other devices may have heard of.
            was.updated_at = was.updated_at.max(at + 1);
        }
        was.updated_at = was.updated_at.max(now_millis());
        match self.data.workspaces.workspace_mut(was.id) {
            Some(held) => *held = was,
            None => self.data.workspaces.workspaces.push(was),
        }
        self.persist_workspaces()
    }

    // ---------- Bundle import ------------------------------------------

    /// Merge a parsed `.notin` bundle into the library. Caller must
    /// have confirmed `preflight.has_collisions() == false` upstream;
    /// this method does not re-check — a UUID clash here would silently
    /// overwrite the live entry.
    ///
    /// Items whose declared `folder` is not in the bundle land under
    /// [`ROOT_FOLDER`] so an orphaned reference stays visible instead
    /// of silently disappearing.
    ///
    /// # Errors
    /// Filesystem / persistence failures.
    #[sismo::function]
    pub async fn import_bundle(&mut self, bundle: &crate::bundle::ParsedBundle) -> Result<()> {
        let known_folders: std::collections::HashSet<FolderId> = bundle
            .manifest
            .folders
            .iter()
            .map(|f| f.id)
            .chain(self.data.index.folders.iter().map(|f| f.id))
            .chain(std::iter::once(ROOT_FOLDER))
            .collect();

        for tag in &bundle.manifest.tags {
            if self.data.index.tag(tag.id).is_none() {
                self.data.index.tags.push(tag.clone());
            }
        }

        for folder in &bundle.manifest.folders {
            let mut f = folder.clone();
            if !known_folders.contains(&f.parent) {
                f.parent = ROOT_FOLDER;
            }
            self.data.index.folders.push(f);
        }

        for item in &bundle.manifest.items {
            let mut i = item.clone();
            if !known_folders.contains(&i.folder) {
                i.folder = ROOT_FOLDER;
            }
            drop_undrawable(&mut i.thumbnail);
            keep_cover(i.id, i.thumbnail.as_deref());
            self.data.index.items.push(i);
        }

        for ws in &bundle.manifest.workspaces {
            self.data.workspaces.workspaces.push(ws.clone());
        }

        for incoming in &bundle.manifest.links {
            match self
                .data
                .links
                .links
                .iter_mut()
                .find(|l| l.id == incoming.id)
            {
                Some(existing) => {
                    if incoming.updated_at > existing.updated_at {
                        *existing = incoming.clone();
                    }
                }
                None => self.data.links.links.push(incoming.clone()),
            }
        }

        let now = now_millis();
        for (id, tags) in &bundle.manifest.item_tags {
            let tags = tags.clone();
            self.data.index.item_tags.insert(
                *id,
                Tagging {
                    tags,
                    updated_at: now,
                },
            );
        }
        for (id, tags) in &bundle.manifest.folder_tags {
            let tags = tags.clone();
            self.data.index.folder_tags.insert(
                *id,
                Tagging {
                    tags,
                    updated_at: now,
                },
            );
        }

        for (id, bytes) in &bundle.docs {
            bodies::write_doc_bytes(*id, &bytes.read()?)?;
            if let Ok(doc) = bodies::read_doc(*id) {
                refs::record_doc(*id, &doc);
            }
        }
        for (id, bytes) in &bundle.pdfs {
            bodies::write_pdf(*id, &bytes.read()?)?;
        }

        self.persist()?;
        self.persist_workspaces()?;
        self.persist_links()?;
        Ok(())
    }

    // ---------- Internal helpers ---------------------------------------

    /// Store the index. Covers stay out of it: each lives in its own file.
    #[sismo::function("library::persist")]
    fn persist(&mut self) -> Result<()> {
        self.data.index.prune_personal();
        let covers: Vec<_> = self
            .data
            .index
            .items
            .iter_mut()
            .map(|item| item.thumbnail.take())
            .collect();
        let bytes = index::encode(&self.data.index);
        for (item, cover) in self.data.index.items.iter_mut().zip(covers) {
            item.thumbnail = cover;
        }
        let bytes = bytes?;
        sismo::counter!("library.index_bytes", bytes.len());
        index::store(&self.client, index::INDEX_KEY, bytes);
        crate::sync::local_changed();
        shared::notify();
        Ok(())
    }

    #[sismo::function("library::persist_workspaces")]
    fn persist_workspaces(&mut self) -> Result<()> {
        // The first open desk is made before this device knows who it is.
        if let Some(desk) = self
            .data
            .desks
            .open
            .and_then(|id| self.data.workspaces.workspace_mut(id))
            && desk.device.is_none()
        {
            desk.device = crate::sync::snapshot().device;
        }
        self.persist_view()?;
        crate::sync::local_changed();
        Ok(())
    }

    /// Store the mesas after a change only this device cares about:
    /// which pane is in use, which tab it shows, which mesa is open.
    #[sismo::function("library::persist_view")]
    fn persist_view(&self) -> Result<()> {
        index::store(
            &self.client,
            index::WORKSPACES_KEY,
            index::encode(&self.data.workspaces)?,
        );
        shared::notify();
        Ok(())
    }

    #[inline]
    fn reject_root(id: FolderId) -> Result<()> {
        if id == ROOT_FOLDER {
            Err(LibraryError::RootImmutable)
        } else {
            Ok(())
        }
    }
}

/// Read every cover from its file.
#[sismo::function("library::read_covers")]
fn read_covers(index: &mut LibraryIndex) {
    for item in &mut index.items {
        item.thumbnail = bodies::read_cover(item.id).map(Arc::from);
        drop_undrawable(&mut item.thumbnail);
    }
}

/// Covers come from elsewhere and are drawn on every card: never one too
/// big to decode.
pub(crate) fn drop_undrawable(cover: &mut Option<Arc<[u8]>>) {
    if cover
        .as_deref()
        .is_some_and(|bytes| !crate::editor::images::decodable(bytes))
    {
        *cover = None;
    }
}

/// Store the cover a record arrived with; failures are logged.
#[sismo::function("library::keep_cover")]
fn keep_cover(id: ItemId, cover: Option<&[u8]>) {
    let cover = cover.filter(|bytes| crate::editor::images::decodable(bytes));
    if let Err(err) = bodies::write_cover(id, cover) {
        tracing::error!("cover {id}: {err}");
    }
}

/// The data-store the library lives in.
async fn store_client(runtime: &Arc<Runtime>) -> Result<DataStoreClient> {
    Ok(DataStoreClient::from_runtime_with(
        runtime,
        DataStoreConfig::new(index::NAMESPACE.to_owned()),
    )
    .await?)
}

/// What a mesa made with `name` is called.
fn desk_name(name: &str) -> String {
    let name = name.trim();
    if name.is_empty() {
        tr!("library-desk-dated", "date" => chrono::Local::now().format("%d/%m").to_string())
    } else {
        name.to_owned()
    }
}

pub(crate) fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

impl LibraryData {
    /// Data assembled in memory, for screen previews.
    #[cfg(all(test, not(feature = "hotreload")))]
    pub(crate) fn from_parts(
        index: LibraryIndex,
        workspaces: WorkspaceIndex,
        links: LinkIndex,
    ) -> Self {
        let desks = LocalDesks {
            open: LocalDesks::default().pick(&workspaces, None),
            explained: true,
        };
        Self {
            index,
            workspaces,
            links,
            desks,
        }
    }

    /// A copy of the in-memory state for a screen to render from.
    #[must_use]
    #[sismo::function("library::snapshot")]
    pub fn snapshot(&self) -> Self {
        self.clone()
    }

    /// Borrow the raw index — convenient for UIs that render the full
    /// tree in a single traversal.
    #[must_use]
    pub const fn index(&self) -> &LibraryIndex {
        &self.index
    }

    /// Direct children of `parent`. Order preserved from creation
    /// order; sort at the UI layer when the user picks a different
    /// column.
    #[must_use]
    pub fn folders_of(&self, parent: FolderId) -> Vec<&Folder> {
        self.index
            .folders
            .iter()
            .filter(|f| f.parent == parent && f.trashed.is_none())
            .collect()
    }

    /// Items whose parent folder is `folder`.
    #[must_use]
    pub fn items_of(&self, folder: FolderId) -> Vec<&Item> {
        self.index
            .items
            .iter()
            .filter(|i| i.folder == folder && i.trashed.is_none())
            .collect()
    }

    /// The tags on item `id`.
    #[must_use]
    pub fn item_tags(&self, id: ItemId) -> &[TagId] {
        self.index.item_tags(id)
    }

    /// The tags on folder `id`.
    #[must_use]
    pub fn folder_tags(&self, id: FolderId) -> &[TagId] {
        self.index.folder_tags(id)
    }

    /// Items carrying `tag` in their tag list.
    #[must_use]
    pub fn items_with_tag(&self, tag: TagId) -> Vec<&Item> {
        self.index
            .items
            .iter()
            .filter(|i| self.index.item_tags(i.id).contains(&tag) && i.trashed.is_none())
            .collect()
    }

    /// Folders carrying `tag` in their tag list.
    #[must_use]
    pub fn folders_with_tag(&self, tag: TagId) -> Vec<&Folder> {
        self.index
            .folders
            .iter()
            .filter(|f| self.index.folder_tags(f.id).contains(&tag) && f.trashed.is_none())
            .collect()
    }

    /// Leave only the items that `keep` wants, with everything else as is.
    pub(crate) fn keep_items(&mut self, keep: impl FnMut(&Item) -> bool) {
        self.index.items.retain(keep);
    }

    /// Every item outside the trash.
    pub fn live_items(&self) -> impl Iterator<Item = &Item> {
        self.index.items.iter().filter(|i| i.trashed.is_none())
    }

    /// The `count` items outside the trash changed last, newest first.
    #[must_use]
    pub fn recent_items(&self, count: usize) -> Vec<&Item> {
        let mut items: Vec<&Item> = self.live_items().collect();
        items.sort_by_key(|i| std::cmp::Reverse(i.updated_at));
        items.truncate(count);
        items
    }

    /// Every folder outside the trash.
    pub fn live_folders(&self) -> impl Iterator<Item = &Folder> {
        self.index.folders.iter().filter(|f| f.trashed.is_none())
    }

    /// Every tag the user has defined.
    #[must_use]
    pub fn tags(&self) -> &[Tag] {
        &self.index.tags
    }

    /// Look up a folder by id.
    #[must_use]
    pub fn folder(&self, id: FolderId) -> Option<&Folder> {
        self.index.folder(id)
    }

    /// Look up an item by id.
    #[must_use]
    pub fn item(&self, id: ItemId) -> Option<&Item> {
        self.index.item(id)
    }

    /// Look up a tag by id.
    #[must_use]
    pub fn tag(&self, id: TagId) -> Option<&Tag> {
        self.index.tag(id)
    }

    /// Every live link touching `item`, either direction.
    pub fn links_of(&self, item: ItemId) -> impl Iterator<Item = &Link> {
        self.links.of(item)
    }

    /// Items that are notebooks of `item`.
    pub fn companions_of(&self, item: ItemId) -> impl Iterator<Item = ItemId> + '_ {
        self.links.companions_of(item)
    }

    /// Items that `item` is a notebook of.
    pub fn companion_parents_of(&self, item: ItemId) -> impl Iterator<Item = ItemId> + '_ {
        self.links.companion_parents_of(item)
    }

    /// Live link by id.
    #[must_use]
    pub fn link(&self, id: LinkId) -> Option<&Link> {
        self.links.get(id)
    }

    /// Borrow the raw link index.
    #[must_use]
    pub const fn links(&self) -> &LinkIndex {
        &self.links
    }

    /// Borrow the raw workspace index.
    #[must_use]
    pub const fn workspaces_index(&self) -> &WorkspaceIndex {
        &self.workspaces
    }

    /// Every persisted workspace, creation order.
    #[must_use]
    pub fn workspaces(&self) -> &[Workspace] {
        &self.workspaces.workspaces
    }

    /// Look up a workspace by id.
    #[must_use]
    pub fn workspace(&self, id: WorkspaceId) -> Option<&Workspace> {
        self.workspaces.workspace(id)
    }

    /// The workspace the user last had focus on, or `None` when the
    /// index is empty.
    #[must_use]
    pub const fn active_workspace(&self) -> Option<WorkspaceId> {
        self.workspaces.active
    }

    /// The open desk of this device.
    #[must_use]
    pub const fn open_desk_id(&self) -> Option<WorkspaceId> {
        self.desks.open
    }

    /// Whether the line that explains the open desk is still to be read.
    #[must_use]
    pub const fn open_desk_unexplained(&self) -> bool {
        !self.desks.explained
    }

    /// The mesas sorted as the user finds them, on device `me`.
    #[must_use]
    #[sismo::function("library::desks")]
    pub fn desks(&self, me: Option<notin_sync::DeviceId>) -> Desks<'_> {
        Desks::of(&self.workspaces, self.desks.open, me)
    }

    /// Name a mesa shows: what the user typed, what this device has
    /// open, or one derived from the documents open in it ("Romans
    /// commentary and 2 more").
    #[must_use]
    pub fn workspace_title(&self, id: WorkspaceId) -> String {
        let Some(w) = self.workspaces.workspace(id) else {
            return String::new();
        };
        if w.named {
            return w.name.clone();
        }
        if self.desks.open == Some(id) {
            return tr!("library-open-desk");
        }
        self.workspace_summary(w)
    }

    /// The documents of `w` in a few words: the first one and how many
    /// more there are.
    #[must_use]
    pub fn workspace_summary(&self, w: &Workspace) -> String {
        let mut names = w
            .layout
            .leaves()
            .into_iter()
            .flat_map(|pane| pane.tabs.iter())
            .filter_map(crate::library::PaneTab::item)
            .filter_map(|item| self.item(item).map(|i| i.name.clone()));
        names.next().map_or_else(
            || tr!("library-empty-desk"),
            |first| match names.count() {
                0 => first,
                more => tr!("library-desk-title-more", "first" => first, "count" => more),
            },
        )
    }

    /// Where an item arriving from another library lands: where it
    /// already sits here, else under the share that brought it, else
    /// the root. Folders of this user's own devices are kept as they
    /// are, since they exist here too.
    #[sismo::function("library::landing_folder")]
    pub(crate) fn landing_folder(&mut self, item: &Item) -> FolderId {
        if item.folder == ROOT_FOLDER || self.index.folder(item.folder).is_some() {
            return item.folder;
        }
        if let Some(local) = self.index.item(item.id) {
            return local.folder;
        }
        let shares = crate::sync::shares_of(item.id);
        // A member's document in a subfolder whose record is not here
        // yet stays inside the shared folder, or the next reconcile
        // would take it out of the share.
        if let Some(root) = shares
            .iter()
            .filter(|s| s.is_owner)
            .find_map(|s| s.folder)
            .filter(|root| self.index.folder(*root).is_some())
        {
            return root;
        }
        shares
            .into_iter()
            .find(|s| !s.is_owner)
            .map_or(ROOT_FOLDER, |share| self.share_root(&share))
    }

    /// Where a folder arriving from another library hangs: under its
    /// own parent when that exists here, under "Shared with me" when it
    /// is the root of a shared folder, under that root when it is one
    /// of its subfolders, else the root.
    #[sismo::function("library::landing_parent")]
    pub(crate) fn landing_parent(&mut self, folder: &Folder) -> FolderId {
        let guest_shares: Vec<crate::sync::ShareView> = crate::sync::snapshot()
            .shares
            .into_iter()
            .filter(|s| !s.is_owner)
            .collect();
        if guest_shares.iter().any(|s| s.folder == Some(folder.id)) {
            return self.shared_with_me();
        }
        if folder.parent == ROOT_FOLDER || self.index.folder(folder.parent).is_some() {
            return folder.parent;
        }
        if let Some(local) = self.index.folder(folder.id) {
            return local.parent;
        }
        guest_shares
            .iter()
            .find(|s| s.folders.contains(&folder.id))
            .map_or(ROOT_FOLDER, |share| self.share_root(share))
    }

    /// The folder holding what `share` brings: the shared folder itself
    /// for a shared folder, else one named after the share.
    #[sismo::function("library::share_root")]
    pub(crate) fn share_root(&mut self, share: &crate::sync::ShareView) -> FolderId {
        match share.folder {
            Some(root) => {
                let parent = self.shared_with_me();
                self.folder_or_create(root, parent, &share.title);
                root
            }
            None => self.shared_folder_for(share.id.0, &share.title),
        }
    }

    /// "Shared with me", created on demand.
    fn shared_with_me(&mut self) -> FolderId {
        self.folder_or_create(SHARED_WITH_ME, ROOT_FOLDER, &tr!("library-shared-with-me"));
        SHARED_WITH_ME
    }

    /// The folder holding what share `share` brings, under "Shared with
    /// me"; both are created on demand. The caller persists.
    #[sismo::function("library::shared_folder_for")]
    pub(crate) fn shared_folder_for(&mut self, share: [u8; 16], title: &str) -> FolderId {
        let parent = self.shared_with_me();
        let id = FolderId(share);
        self.folder_or_create(id, parent, title);
        id
    }

    /// Add a folder with `id` under `parent` unless it exists.
    fn folder_or_create(&mut self, id: FolderId, parent: FolderId, name: &str) {
        if self.index.folder(id).is_some() {
            return;
        }
        let now = now_millis();
        self.index.folders.push(Folder {
            id,
            parent,
            name: name.to_owned(),
            color: None,
            icon: None,
            created_at: now,
            updated_at: now,
            trashed: None,
        });
    }

    fn ensure_folder_target(&self, id: FolderId) -> Result<()> {
        if id == ROOT_FOLDER {
            return Ok(());
        }
        if self.index.folder(id).is_none() {
            return Err(LibraryError::NotFound(NotFoundKind::Folder(id)));
        }
        Ok(())
    }

    /// Every folder id that would be caught in a recursive delete
    /// starting from `root` (inclusive).
    #[sismo::function("library::collect_subtree")]
    fn collect_subtree(&self, root: FolderId) -> Vec<FolderId> {
        let mut out = vec![root];
        let mut cursor = 0;
        while cursor < out.len() {
            let parent = out[cursor];
            cursor += 1;
            for f in &self.index.folders {
                if f.parent == parent && !out.contains(&f.id) {
                    out.push(f.id);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use graveyard::Graveyard;
    use notin_sync::{BlobKey, BlobKind};

    // Direct index tests — sidesteps the DataStoreClient dep so the
    // core invariants can be exercised without a live runtime.

    #[test]
    fn folder_cycle_check_handles_root() {
        let mut idx = LibraryIndex::default();
        let a = FolderId::new_v4();
        idx.folders.push(Folder {
            id: a,
            parent: ROOT_FOLDER,
            name: "A".into(),
            color: None,
            icon: None,
            created_at: 0,
            updated_at: 0,
            trashed: None,
        });
        let b = FolderId::new_v4();
        idx.folders.push(Folder {
            id: b,
            parent: a,
            name: "B".into(),
            color: None,
            icon: None,
            created_at: 0,
            updated_at: 0,
            trashed: None,
        });
        assert!(idx.folder_has_ancestor(b, a));
        assert!(idx.folder_has_ancestor(b, ROOT_FOLDER));
        assert!(!idx.folder_has_ancestor(a, b));
    }

    #[test]
    fn round_trips_through_the_codec() {
        let mut idx = LibraryIndex::default();
        let tag = TagId::new_v4();
        idx.tags.push(Tag {
            id: tag,
            name: "urgent".into(),
            color: [255, 0, 0, 255],
            updated_at: 0,
        });
        let folder = FolderId::new_v4();
        idx.folders.push(Folder {
            id: folder,
            parent: ROOT_FOLDER,
            name: "Sketches".into(),
            color: Some([12, 34, 56, 255]),
            icon: None,
            created_at: 1,
            updated_at: 2,
            trashed: None,
        });
        let item = ItemId::new_v4();
        idx.items.push(Item {
            id: item,
            folder,
            kind: DocKind::plugin(crate::plugins::builtin::canvas::KIND),
            name: "Untitled".into(),
            color: None,
            background: BackgroundStyle::default(),
            created_at: 3,
            updated_at: 4,
            thumbnail: None,
            trashed: None,
        });
        let bytes = notin_plugin::encode(&idx).unwrap();
        let decoded = notin_plugin::decode::<LibraryIndex>(&bytes).unwrap();
        assert_eq!(idx, decoded);
    }

    fn mk_item(seed: u8) -> ItemId {
        let mut bytes = [0u8; 16];
        bytes[0] = seed;
        ItemId::from_bytes(bytes)
    }

    fn mk_pane(seed: u8) -> PaneId {
        let mut bytes = [0u8; 16];
        bytes[0] = seed;
        PaneId::from_bytes(bytes)
    }

    fn mk_workspace(seed: u8) -> WorkspaceId {
        let mut bytes = [0u8; 16];
        bytes[0] = seed;
        WorkspaceId::from_bytes(bytes)
    }

    #[test]
    fn id_counters_never_reuse() {
        let a = ItemId::new_v4();
        let b = ItemId::new_v4();
        assert_ne!(a, b);
        assert!(!a.is_nil());
        assert!(!b.is_nil());
    }

    #[test]
    fn workspace_index_round_trip() {
        let mut idx = WorkspaceIndex::default();
        let a = WorkspaceId::new_v4();
        let left = mk_pane(1);
        let right = mk_pane(2);
        let layout = PaneLayout::Split {
            orientation: SplitOrientation::Horizontal,
            ratio: 0.6,
            first: Box::new(PaneLayout::Leaf(Pane {
                id: left,
                tabs: vec![PaneTab::new(mk_item(42)), PaneTab::new(mk_item(7))],
                active_tab: 1,
            })),
            second: Box::new(PaneLayout::Leaf(Pane {
                id: right,
                tabs: vec![PaneTab::new(mk_item(99))],
                active_tab: 0,
            })),
        };
        idx.workspaces.push(Workspace {
            id: a,
            name: "Draft".into(),
            named: true,
            pinned: false,
            color: Some([200, 50, 50, 255]),
            layout,
            focused_pane: Some(right),
            created_at: 10,
            updated_at: 20,
            device: Some(notin_sync::DeviceId([7; 32])),
        });
        idx.active = Some(a);
        let bytes = notin_plugin::encode(&idx).unwrap();
        let decoded = notin_plugin::decode::<WorkspaceIndex>(&bytes).unwrap();
        assert_eq!(idx, decoded);
        assert_eq!(decoded.workspaces[0].layout.leaves().len(), 2);
    }

    #[test]
    fn split_leaf_adds_sibling_and_remove_leaf_collapses() {
        let root = mk_pane(1);
        let mut layout = PaneLayout::leaf(root);
        let new_id = mk_pane(2);
        assert!(layout.split_leaf(
            root,
            SplitOrientation::Horizontal,
            new_id,
            SplitSide::Second
        ));
        assert_eq!(layout.leaves().len(), 2);
        assert!(layout.find_leaf(root).is_some());
        assert!(layout.find_leaf(new_id).is_some());

        // Removing one leaf collapses the Split to the sibling.
        assert!(layout.remove_leaf(new_id));
        assert!(matches!(layout, PaneLayout::Leaf(ref p) if p.id == root));
    }

    #[test]
    fn remove_leaf_refuses_root_single_leaf() {
        let root = mk_pane(1);
        let mut layout = PaneLayout::leaf(root);
        // Nothing to collapse into — refusal keeps the workspace with
        // at least one leaf for the shell to render.
        assert!(!layout.remove_leaf(root));
    }

    #[test]
    fn pane_add_close_focus_tab_direct() {
        // Direct in-memory tab mutation mirrors the Library::*_pane_tab
        // helpers without going through DataStoreClient.
        let mut w = Workspace::fresh(mk_workspace(1), "W".into(), None, 0);
        let root = w.focused_pane.unwrap();

        {
            let leaf = w.layout.find_leaf_mut(root).unwrap();
            leaf.tabs.push(PaneTab::new(mk_item(10)));
            leaf.tabs.push(PaneTab::new(mk_item(11)));
            leaf.active_tab = 1;
        }

        // Focus tab 0.
        {
            let leaf = w.layout.find_leaf_mut(root).unwrap();
            leaf.active_tab = 0;
            assert_eq!(leaf.active_tab, 0);
        }

        // Close tab 0 — the shift leaves one tab with index 0 active.
        {
            let leaf = w.layout.find_leaf_mut(root).unwrap();
            leaf.tabs.remove(0);
            let new_len = leaf.tabs.len();
            if leaf.active_tab as usize >= new_len {
                leaf.active_tab = u32::try_from(new_len.saturating_sub(1)).unwrap_or(0);
            }
            assert_eq!(leaf.tabs.len(), 1);
            assert_eq!(leaf.tabs[0].item(), Some(mk_item(11)));
            assert_eq!(leaf.active_tab, 0);
        }
    }

    #[test]
    fn clamp_ratios_bounds_divider() {
        let mut layout = PaneLayout::Split {
            orientation: SplitOrientation::Vertical,
            ratio: 1.5,
            first: Box::new(PaneLayout::leaf(mk_pane(1))),
            second: Box::new(PaneLayout::leaf(mk_pane(2))),
        };
        layout.clamp_ratios();
        if let PaneLayout::Split { ratio, .. } = layout {
            assert!((ratio - 0.95).abs() < 1e-6);
        } else {
            panic!("expected Split")
        }
    }

    #[test]
    fn workspace_ids_never_reuse() {
        let a = WorkspaceId::new_v4();
        let b = WorkspaceId::new_v4();
        assert_ne!(a, b);
        assert!(!a.is_nil());
        assert!(!b.is_nil());
    }

    #[test]
    fn set_ratio_at_updates_nested_split() {
        let mut layout = PaneLayout::Split {
            orientation: SplitOrientation::Horizontal,
            ratio: 0.5,
            first: Box::new(PaneLayout::leaf(mk_pane(1))),
            second: Box::new(PaneLayout::Split {
                orientation: SplitOrientation::Vertical,
                ratio: 0.5,
                first: Box::new(PaneLayout::leaf(mk_pane(2))),
                second: Box::new(PaneLayout::leaf(mk_pane(3))),
            }),
        };
        // Root ratio.
        assert!(layout.set_ratio_at(&[], 0.3));
        // Nested right-side split.
        assert!(layout.set_ratio_at(&[SplitSide::Second], 0.7));
        // Walking into a leaf fails.
        assert!(!layout.set_ratio_at(&[SplitSide::First], 0.4));
        // Walking off the bottom of a nested tree fails.
        assert!(!layout.set_ratio_at(
            &[SplitSide::Second, SplitSide::First, SplitSide::First],
            0.4,
        ));

        let PaneLayout::Split { ratio, second, .. } = layout else {
            panic!("root collapsed")
        };
        assert!((ratio - 0.3).abs() < 1e-6);
        if let PaneLayout::Split { ratio, .. } = *second {
            assert!((ratio - 0.7).abs() < 1e-6);
        } else {
            panic!("nested collapsed");
        }
    }

    #[test]
    fn set_ratio_at_clamps_out_of_range_input() {
        let mut layout = PaneLayout::Split {
            orientation: SplitOrientation::Horizontal,
            ratio: 0.5,
            first: Box::new(PaneLayout::leaf(mk_pane(1))),
            second: Box::new(PaneLayout::leaf(mk_pane(2))),
        };
        assert!(layout.set_ratio_at(&[], 1.5));
        let PaneLayout::Split { ratio, .. } = layout else {
            panic!("collapsed")
        };
        assert!((ratio - 0.95).abs() < 1e-6);
    }

    #[test]
    fn move_tab_moves_between_leaves_and_clamps_active_index() {
        let left = mk_pane(1);
        let right = mk_pane(2);
        let mut layout = PaneLayout::Split {
            orientation: SplitOrientation::Horizontal,
            ratio: 0.5,
            first: Box::new(PaneLayout::Leaf(Pane {
                id: left,
                tabs: vec![PaneTab::new(mk_item(10)), PaneTab::new(mk_item(11))],
                active_tab: 1,
            })),
            second: Box::new(PaneLayout::Leaf(Pane {
                id: right,
                tabs: vec![PaneTab::new(mk_item(99))],
                active_tab: 0,
            })),
        };
        assert!(layout.move_tab(left, 1, right));
        let src = layout.find_leaf(left).unwrap();
        assert_eq!(src.tabs.len(), 1);
        assert_eq!(src.tabs[0].item(), Some(mk_item(10)));
        // The removed tab was the active one; clamp drops to the only
        // remaining tab.
        assert_eq!(src.active_tab, 0);
        let dst = layout.find_leaf(right).unwrap();
        assert_eq!(dst.tabs.len(), 2);
        assert_eq!(dst.tabs[1].item(), Some(mk_item(11)));
        // Destination focuses the just-arrived tab.
        assert_eq!(dst.active_tab, 1);
    }

    #[test]
    fn taking_a_tab_out_keeps_showing_the_same_one() {
        let pane = |active_tab| Pane {
            id: mk_pane(1),
            tabs: (1..=3).map(|i| PaneTab::new(mk_item(i))).collect(),
            active_tab,
        };
        let shown_after = |active, taken| {
            let mut pane = pane(active);
            pane.take_tab(taken);
            pane.shown().and_then(PaneTab::item)
        };
        assert_eq!(shown_after(2, 0), Some(mk_item(3)));
        assert_eq!(shown_after(0, 2), Some(mk_item(1)));
        assert_eq!(shown_after(1, 1), Some(mk_item(3)));
        assert_eq!(shown_after(2, 2), Some(mk_item(2)));
        assert!(pane(0).take_tab(3).is_none());
    }

    #[test]
    fn a_closing_pane_hands_its_room_to_the_one_beside_it() {
        let mut layout = PaneLayout::leaf(mk_pane(1));
        layout.split_leaf(
            mk_pane(1),
            SplitOrientation::Horizontal,
            mk_pane(2),
            SplitSide::Second,
        );
        layout.split_leaf(
            mk_pane(2),
            SplitOrientation::Vertical,
            mk_pane(3),
            SplitSide::Second,
        );
        assert_eq!(layout.neighbour(mk_pane(3)), Some(mk_pane(2)));
        assert_eq!(layout.neighbour(mk_pane(2)), Some(mk_pane(3)));
        assert_eq!(layout.neighbour(mk_pane(1)), Some(mk_pane(2)));
        assert_eq!(layout.neighbour(mk_pane(9)), None);
        assert_eq!(PaneLayout::leaf(mk_pane(1)).neighbour(mk_pane(1)), None);
    }

    #[test]
    fn a_mesa_changed_elsewhere_keeps_what_is_looked_at_here() {
        let mut held = Workspace::fresh(mk_workspace(1), "W".into(), None, 0);
        let root = held.focused_pane.unwrap();
        held.layout.split_leaf(
            root,
            SplitOrientation::Horizontal,
            mk_pane(2),
            SplitSide::Second,
        );
        held.layout.find_leaf_mut(root).unwrap().tabs =
            vec![PaneTab::new(mk_item(1)), PaneTab::new(mk_item(2))];
        held.focused_pane = Some(root);

        let mut incoming = held.clone();
        incoming.focused_pane = Some(mk_pane(2));
        let leaf = incoming.layout.find_leaf_mut(root).unwrap();
        leaf.tabs.insert(0, PaneTab::new(mk_item(9)));
        leaf.active_tab = 0;

        held.layout.find_leaf_mut(root).unwrap().active_tab = 1;
        incoming.keep_view_of(&held);
        assert_eq!(incoming.focused_pane, Some(root));
        let shown = incoming.layout.find_leaf(root).and_then(Pane::shown);
        assert_eq!(shown.and_then(PaneTab::item), Some(mk_item(2)));
    }

    #[test]
    fn move_tab_rejects_same_pane_and_missing_targets() {
        let only = mk_pane(1);
        let mut layout = PaneLayout::Leaf(Pane {
            id: only,
            tabs: vec![PaneTab::new(mk_item(10))],
            active_tab: 0,
        });
        // Same pane is a no-op reject (ordering is a different op).
        assert!(!layout.move_tab(only, 0, only));
        // Missing destination keeps the source intact.
        assert!(!layout.move_tab(only, 0, mk_pane(99)));
        let src = layout.find_leaf(only).unwrap();
        assert_eq!(src.tabs.len(), 1);
        assert_eq!(src.tabs[0].item(), Some(mk_item(10)));
    }

    #[test]
    fn move_tab_to_split_lands_the_tab_in_the_fresh_pane() {
        let only = mk_pane(1);
        let fresh = mk_pane(2);
        let mut layout = PaneLayout::Leaf(Pane {
            id: only,
            tabs: vec![PaneTab::new(mk_item(10)), PaneTab::new(mk_item(11))],
            active_tab: 1,
        });
        assert!(layout.move_tab_to_split(
            only,
            0,
            only,
            SplitOrientation::Horizontal,
            fresh,
            SplitSide::Second,
        ));
        let PaneLayout::Split { first, second, .. } = &layout else {
            panic!("no split");
        };
        let PaneLayout::Leaf(left) = &**first else {
            panic!("left is not a leaf");
        };
        let PaneLayout::Leaf(right) = &**second else {
            panic!("right is not a leaf");
        };
        assert_eq!(left.id, only);
        assert_eq!(left.tabs.len(), 1);
        assert_eq!(left.tabs[0].item(), Some(mk_item(11)));
        assert_eq!(left.active_tab, 0);
        assert_eq!(right.id, fresh);
        assert_eq!(right.tabs.len(), 1);
        assert_eq!(right.tabs[0].item(), Some(mk_item(10)));
    }

    #[test]
    fn move_tab_to_split_leaves_the_layout_alone_on_a_bad_drop() {
        let only = mk_pane(1);
        let mut layout = PaneLayout::Leaf(Pane {
            id: only,
            tabs: vec![PaneTab::new(mk_item(10))],
            active_tab: 0,
        });
        assert!(!layout.move_tab_to_split(
            only,
            5,
            only,
            SplitOrientation::Horizontal,
            mk_pane(2),
            SplitSide::Second,
        ));
        assert!(!layout.move_tab_to_split(
            only,
            0,
            mk_pane(99),
            SplitOrientation::Horizontal,
            mk_pane(2),
            SplitSide::Second,
        ));
        assert!(matches!(layout, PaneLayout::Leaf(_)));
        assert_eq!(layout.leaves()[0].tabs.len(), 1);
    }

    #[test]
    fn prune_empty_leaf_collapses_a_drained_pane_but_never_the_root() {
        let left = mk_pane(1);
        let right = mk_pane(2);
        let mut layout = PaneLayout::Split {
            orientation: SplitOrientation::Horizontal,
            ratio: 0.5,
            first: Box::new(PaneLayout::Leaf(Pane {
                id: left,
                tabs: vec![PaneTab::new(mk_item(10))],
                active_tab: 0,
            })),
            second: Box::new(PaneLayout::leaf(right)),
        };
        // Still has a tab: nothing happens.
        assert!(!layout.prune_empty_leaf(left));
        assert!(layout.move_tab(left, 0, right));
        assert!(layout.prune_empty_leaf(left));
        let PaneLayout::Leaf(only) = &layout else {
            panic!("did not collapse");
        };
        assert_eq!(only.id, right);
        assert_eq!(only.tabs.len(), 1);
        // Root leaf, even empty, is kept.
        let mut root = PaneLayout::leaf(left);
        assert!(!root.prune_empty_leaf(left));
        assert!(matches!(root, PaneLayout::Leaf(_)));
    }

    #[test]
    fn reorder_tab_moves_within_the_pane_and_keeps_the_active_tab() {
        let pane = mk_pane(1);
        let mut layout = PaneLayout::Leaf(Pane {
            id: pane,
            tabs: vec![
                PaneTab::new(mk_item(10)),
                PaneTab::new(mk_item(11)),
                PaneTab::new(mk_item(12)),
            ],
            active_tab: 1,
        });
        let items = |layout: &PaneLayout| -> Vec<Option<ItemId>> {
            layout.leaves()[0].tabs.iter().map(PaneTab::item).collect()
        };
        // Drag the first tab onto the last: it lands after it, and the
        // active tab (11) slides left to keep its identity.
        assert!(layout.reorder_tab(pane, 0, 2));
        assert_eq!(
            items(&layout),
            vec![Some(mk_item(11)), Some(mk_item(12)), Some(mk_item(10))]
        );
        assert_eq!(layout.leaves()[0].active_tab, 0);
        // Drag the active tab itself to the end.
        assert!(layout.reorder_tab(pane, 0, 2));
        assert_eq!(
            items(&layout),
            vec![Some(mk_item(12)), Some(mk_item(10)), Some(mk_item(11))]
        );
        assert_eq!(layout.leaves()[0].active_tab, 2);
        // Dragging back to the left pushes the others right.
        assert!(layout.reorder_tab(pane, 2, 0));
        assert_eq!(
            items(&layout),
            vec![Some(mk_item(11)), Some(mk_item(12)), Some(mk_item(10))]
        );
        assert_eq!(layout.leaves()[0].active_tab, 0);
        // Same slot or out-of-range source: nothing changes.
        assert!(!layout.reorder_tab(pane, 1, 1));
        assert!(!layout.reorder_tab(pane, 7, 0));
        // Out-of-range destination clamps to the last slot.
        assert!(layout.reorder_tab(pane, 0, 99));
        assert_eq!(items(&layout)[2], Some(mk_item(11)));
    }

    /// A library holding one item with `tag` on it, set at 5.
    fn tagged() -> (LibraryData, ItemId, TagId) {
        let tag = TagId::new_v4();
        let item = ItemId::new_v4();
        let mut data = LibraryData::default();
        data.index.items.push(Item {
            id: item,
            folder: ROOT_FOLDER,
            kind: DocKind::plugin(crate::plugins::builtin::canvas::KIND),
            name: "Mine".into(),
            color: None,
            background: BackgroundStyle::default(),
            created_at: 1,
            updated_at: 2,
            thumbnail: None,
            trashed: None,
        });
        data.index.item_tags.insert(
            item,
            Tagging {
                tags: vec![tag],
                updated_at: 5,
            },
        );
        (data, item, tag)
    }

    #[test]
    fn the_tags_on_an_item_travel_on_their_own_record() {
        let (data, item, tag) = tagged();
        let yard = Graveyard::default();
        let key = BlobKey {
            kind: BlobKind::ItemTags,
            id: item.0,
        };
        let head = data.sync_heads(&yard).into_iter().find(|h| h.key() == key);
        assert_eq!(head.map(|h| h.updated_at), Some(5));
        assert_eq!(
            data.sync_record(key, &yard),
            Some(sync::SyncRecord::ItemTags {
                item,
                tagging: Tagging {
                    tags: vec![tag],
                    updated_at: 5,
                },
            })
        );
    }

    #[test]
    fn places_on_the_map_travel_as_the_state_of_no_document() {
        let (data, ..) = tagged();
        let yard = Graveyard::default();
        let node = ItemId::new_v4().0;
        places::put(places::MapId::Collections, [(node, Some((3.0, 4.0)))]).unwrap();
        let key = BlobKey {
            kind: BlobKind::Snapshot,
            id: places::RECORD_ID.0,
        };
        assert!(data.sync_heads(&yard).iter().any(|h| h.key() == key));
        let Some(sync::SyncRecord::Snapshot { item, bytes, .. }) = data.sync_record(key, &yard)
        else {
            panic!("the places are one record");
        };
        // A device that knows nothing about places finds no such document
        // and leaves the record alone.
        assert!(data.index.item(item).is_none());
        assert!(!places::apply_remote(&bytes).unwrap(), "nothing new here");
        assert!(places::of(places::MapId::Collections).contains(&(node, (3.0, 4.0))));
    }

    #[test]
    fn pins_travel_once_pinned_and_never_before() {
        let (mut data, item, _) = tagged();
        let yard = Graveyard::default();
        let pins = |data: &LibraryData| {
            data.sync_heads(&yard)
                .into_iter()
                .any(|h| h.kind == BlobKind::Pins)
        };
        assert!(!pins(&data));
        data.index.pins = model::Pins {
            order: vec![item],
            updated_at: 7,
        };
        assert!(pins(&data));
    }

    #[test]
    fn unpinning_what_is_not_pinned_changes_nothing() {
        let (_, item, _) = tagged();
        let mut pins = model::Pins::default();
        pins.unpin(&[item], 9);
        assert_eq!(pins, model::Pins::default());
    }

    #[test]
    fn a_deleted_tag_leaves_every_item_and_folder() {
        let (mut data, item, tag) = tagged();
        let folder = FolderId::new_v4();
        data.index.folder_tags.insert(
            folder,
            Tagging {
                tags: vec![tag],
                updated_at: 5,
            },
        );
        data.index.untag_all(tag);
        assert!(data.item_tags(item).is_empty());
        assert!(data.folder_tags(folder).is_empty());
    }

    #[test]
    fn the_tags_of_a_removed_item_are_forgotten() {
        let (mut data, item, _) = tagged();
        data.index.items.clear();
        data.index.prune_personal();
        assert!(!data.index.item_tags.contains_key(&item));
    }
}
