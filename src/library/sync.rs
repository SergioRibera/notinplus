//! What the library exposes to other devices: every record as a
//! newest-wins blob, plus the tombstones that make deletions win.

use notin_sync::{BlobHead, BlobKey, BlobKind};

use super::error::Result;
use super::graveyard::{Buried, Graveyard, Tombstone};
use super::links::Link;
use super::model::{Folder, Item, Pins, Tag, Tagging, Workspace};
use super::{Library, LibraryData, bodies, now_millis, places, refs};

/// One record as it travels between devices.
#[istmo::message]
#[derive(Clone, PartialEq, Debug)]
pub enum SyncRecord {
    Item(Item),
    Folder(Folder),
    Tag(Tag),
    Link(Link),
    Workspace(Workspace),
    Gone(Tombstone),
    /// A plugin's state for an item: last writer wins.
    Snapshot {
        item: super::ItemId,
        plugin_id: String,
        updated_at: u64,
        bytes: Vec<u8>,
    },
    /// A file an item links to. Named after its content, so it is only
    /// ever added.
    Asset {
        item: super::ItemId,
        name: String,
        bytes: Vec<u8>,
    },
    /// The file an item shows (a PDF): last writer wins.
    Attachment {
        item: super::ItemId,
        updated_at: u64,
        bytes: Vec<u8>,
    },
    /// The tags this person put on an item: last writer wins. Only
    /// between their own devices; a share never carries it.
    ItemTags {
        item: super::ItemId,
        tagging: Tagging,
    },
    /// The tags this person put on a folder, like [`Self::ItemTags`].
    FolderTags {
        folder: super::FolderId,
        tagging: Tagging,
    },
    /// What this person pinned, like [`Self::ItemTags`].
    Pins(Pins),
    /// A part of this person's settings, like [`Self::ItemTags`]; last
    /// writer wins per part ([`crate::settings::stored`]).
    Settings(crate::settings::stored::StoredPart),
}

/// The settings part `id` names, with its stamp.
fn settings_record(id: [u8; 16]) -> Option<(u64, SyncRecord)> {
    let part = crate::settings::stored::Part::from_id(id)?;
    crate::settings::stored::part(part)
        .map(|stored| (stored.updated_at, SyncRecord::Settings(stored)))
}

/// Key of the one [`SyncRecord::Pins`] a library holds.
const PINS_ID: [u8; 16] = [0; 16];

/// What one record from another device may take once decoded.
const RECORD_CAP: usize = 64 << 20;

/// Freshness of every asset: they never change, so having one is enough.
const ASSET_STAMP: u64 = 1;

impl SyncRecord {
    #[must_use]
    #[sismo::function("library::sync::record_encode")]
    pub fn encode(&self) -> Vec<u8> {
        notin_plugin::encode(self).unwrap_or_default()
    }

    #[must_use]
    #[sismo::function("library::sync::record_decode")]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        notin_plugin::decode_bounded(bytes, RECORD_CAP).ok()
    }
}

const fn kind_of(buried: Buried) -> BlobKind {
    match buried {
        Buried::Item => BlobKind::Item,
        Buried::Folder => BlobKind::Folder,
        Buried::Tag => BlobKind::Tag,
        Buried::Workspace => BlobKind::Workspace,
    }
}

const fn buried_of(kind: BlobKind) -> Option<Buried> {
    match kind {
        BlobKind::Item => Some(Buried::Item),
        BlobKind::Folder => Some(Buried::Folder),
        BlobKind::Tag => Some(Buried::Tag),
        BlobKind::Workspace => Some(Buried::Workspace),
        BlobKind::Link
        | BlobKind::Snapshot
        | BlobKind::Asset
        | BlobKind::Attachment
        | BlobKind::ItemTags
        | BlobKind::FolderTags
        | BlobKind::Pins
        | BlobKind::Settings => None,
    }
}

const fn head(kind: BlobKind, id: [u8; 16], updated_at: u64) -> BlobHead {
    BlobHead {
        kind,
        id,
        updated_at,
        gone: false,
    }
}

const fn gone(kind: BlobKind, id: [u8; 16], at: u64) -> BlobHead {
    BlobHead {
        kind,
        id,
        updated_at: at,
        gone: true,
    }
}

impl Library {
    /// Keep `record` if it is newer than what is held. Returns whether
    /// anything changed. Persists what it touched.
    ///
    /// # Errors
    /// Store failure while persisting.
    #[sismo::function]
    pub async fn apply_sync_record(
        &mut self,
        incoming: BlobHead,
        record: SyncRecord,
        yard: &mut Graveyard,
    ) -> Result<bool> {
        let key = incoming.key();
        if self
            .local_freshness(key, yard)
            .is_some_and(|held| held >= incoming.updated_at)
        {
            return Ok(false);
        }
        match record {
            SyncRecord::Item(mut item) => {
                yard.revive(Buried::Item, item.id.0);
                item.folder = self.data.landing_folder(&item);
                super::drop_undrawable(&mut item.thumbnail);
                super::keep_cover(item.id, item.thumbnail.as_deref());
                upsert(&mut self.data.index.items, item, |i| i.id);
                self.persist()?;
            }
            SyncRecord::Folder(mut folder) => {
                yard.revive(Buried::Folder, folder.id.0);
                folder.parent = self.data.landing_parent(&folder);
                upsert(&mut self.data.index.folders, folder, |f| f.id);
                self.persist()?;
            }
            SyncRecord::Tag(tag) => {
                yard.revive(Buried::Tag, tag.id.0);
                upsert(&mut self.data.index.tags, tag, |t| t.id);
                self.persist()?;
            }
            SyncRecord::Link(link) => {
                upsert(&mut self.data.links.links, link, |l| l.id);
                self.persist_links()?;
            }
            // What is open here is this device's to say: the copy the
            // others hold is replaced with it.
            SyncRecord::Workspace(workspace) if self.data.desks.open == Some(workspace.id) => {
                self.reassert_open_desk(workspace.updated_at, yard)?;
            }
            SyncRecord::Workspace(mut workspace) => {
                yard.revive(Buried::Workspace, workspace.id.0);
                if let Some(held) = self.data.workspaces.workspace(workspace.id) {
                    workspace.keep_view_of(held);
                }
                upsert(&mut self.data.workspaces.workspaces, workspace, |w| w.id);
                self.persist_workspaces()?;
            }
            SyncRecord::Snapshot {
                item,
                plugin_id,
                updated_at,
                bytes,
            } => {
                if item == places::RECORD_ID {
                    return Ok(places::apply_remote(&bytes)?);
                }
                if self.data.index.item(item).is_none() {
                    return Ok(false);
                }
                bodies::write_plugin_snapshot_at(item, &plugin_id, &bytes, updated_at)?;
                crate::plugins::content::record_references(item, &plugin_id, &bytes);
                crate::plugins::content::reindex(item);
                crate::plugins::content::notify_remote(item);
            }
            SyncRecord::Asset { item, name, bytes } => {
                if self.data.index.item(item).is_none() {
                    return Ok(false);
                }
                bodies::write_asset(item, &name, &bytes)?;
                crate::plugins::content::assets_arrived(item);
            }
            SyncRecord::Attachment {
                item,
                updated_at,
                bytes,
            } => {
                let Some(entry) = self.data.index.item(item) else {
                    return Ok(false);
                };
                let kind_id = entry.kind.plugin_id.clone();
                bodies::write_pdf_at(item, &bytes, updated_at)?;
                if let Some(kind) = crate::plugins::kind(&kind_id) {
                    kind.forget(crate::plugins::content::doc_id(item));
                }
                crate::plugins::content::attachment_replaced(item);
                crate::plugins::content::notify_remote(item);
            }
            SyncRecord::ItemTags { item, tagging } => {
                if self.data.index.item(item).is_none() {
                    return Ok(false);
                }
                self.data.index.item_tags.insert(item, tagging);
                self.persist()?;
            }
            SyncRecord::FolderTags { folder, tagging } => {
                if self.data.index.folder(folder).is_none() {
                    return Ok(false);
                }
                self.data.index.folder_tags.insert(folder, tagging);
                self.persist()?;
            }
            SyncRecord::Pins(pins) => {
                self.data.index.pins = pins;
                self.persist()?;
            }
            SyncRecord::Settings(part) => {
                if let Err(err) = crate::settings::stored::apply_remote(part) {
                    tracing::warn!("settings from another device: {err}");
                }
            }
            SyncRecord::Gone(stone) => self.apply_gone(&stone, yard).await?,
        }
        Ok(true)
    }

    /// Make this device's open desk newer than what another device says
    /// of it as of `than`.
    fn reassert_open_desk(&mut self, than: u64, yard: &mut Graveyard) -> Result<()> {
        if let Some(desk) = self
            .data
            .desks
            .open
            .and_then(|id| self.data.workspaces.workspace_mut(id))
        {
            yard.revive(Buried::Workspace, desk.id.0);
            desk.updated_at = desk.updated_at.max(than + 1);
        }
        self.persist_workspaces()
    }

    /// Something was deleted on another device: delete it here too.
    #[sismo::function("library::sync::apply_gone")]
    async fn apply_gone(&mut self, stone: &Tombstone, yard: &mut Graveyard) -> Result<()> {
        if stone.kind == Buried::Workspace
            && self.data.desks.open == Some(super::WorkspaceId(stone.id))
        {
            return self.reassert_open_desk(stone.at, yard);
        }
        yard.bury(stone.kind, stone.id, stone.at);
        match stone.kind {
            Buried::Item => {
                let id = super::ItemId(stone.id);
                self.data.index.items.retain(|i| i.id != id);
                bodies::purge(id);
                refs::forget(id);
                if self.data.links.retire_item(id, now_millis()) > 0 {
                    self.persist_links()?;
                }
                self.persist()?;
            }
            Buried::Folder => {
                let id = super::FolderId(stone.id);
                self.data.index.folders.retain(|f| f.id != id);
                for item in &mut self.data.index.items {
                    if item.folder == id {
                        item.folder = super::ROOT_FOLDER;
                    }
                }
                self.persist()?;
            }
            Buried::Tag => {
                let id = super::TagId(stone.id);
                self.data.index.tags.retain(|t| t.id != id);
                self.data.index.untag_all(id);
                self.persist()?;
            }
            Buried::Workspace => {
                let id = super::WorkspaceId(stone.id);
                self.data.workspaces.workspaces.retain(|w| w.id != id);
                if self.data.workspaces.active == Some(id) {
                    self.data.workspaces.active = self.data.desks.open;
                }
                self.persist_workspaces()?;
            }
        }
        Ok(())
    }
}

fn upsert<T, K: PartialEq>(list: &mut Vec<T>, record: T, id: impl Fn(&T) -> K) -> bool {
    let key = id(&record);
    if let Some(slot) = list.iter_mut().find(|r| id(r) == key) {
        *slot = record;
        false
    } else {
        list.push(record);
        true
    }
}

impl LibraryData {
    /// Freshness of every record, live or buried. When a tombstone and
    /// a live record share an id the newer one speaks.
    #[must_use]
    #[sismo::function("library::sync::sync_heads")]
    pub fn sync_heads(&self, yard: &Graveyard) -> Vec<BlobHead> {
        let mut heads: Vec<BlobHead> = Vec::new();
        // Folders first: an item that lands before its folder exists
        // would have nowhere to go.
        heads.extend(
            self.index
                .folders
                .iter()
                .map(|f| head(BlobKind::Folder, f.id.0, f.updated_at)),
        );
        heads.extend(
            self.index
                .items
                .iter()
                .map(|i| head(BlobKind::Item, i.id.0, i.updated_at)),
        );
        heads.extend(
            self.index
                .tags
                .iter()
                .map(|t| head(BlobKind::Tag, t.id.0, t.updated_at)),
        );
        heads.extend(
            self.links
                .links
                .iter()
                .map(|l| head(BlobKind::Link, l.id.0, l.updated_at)),
        );
        heads.extend(
            self.workspaces
                .workspaces
                .iter()
                .map(|w| head(BlobKind::Workspace, w.id.0, w.updated_at)),
        );
        heads.extend(self.index.items.iter().filter_map(|i| {
            let at = bodies::plugin_snapshot_stamp(i.id, &i.kind.plugin_id)?;
            Some(head(BlobKind::Snapshot, i.id.0, at))
        }));
        heads.extend(
            self.index
                .items
                .iter()
                .filter_map(|i| Some(head(BlobKind::Attachment, i.id.0, bodies::pdf_stamp(i.id)?))),
        );
        heads.extend(self.index.items.iter().flat_map(|i| {
            bodies::asset_names(i.id)
                .into_iter()
                .map(|name| head(BlobKind::Asset, bodies::asset_key(i.id, &name), ASSET_STAMP))
        }));
        heads.extend(
            self.index
                .item_tags
                .iter()
                .map(|(id, t)| head(BlobKind::ItemTags, id.0, t.updated_at)),
        );
        heads.extend(
            self.index
                .folder_tags
                .iter()
                .map(|(id, t)| head(BlobKind::FolderTags, id.0, t.updated_at)),
        );
        if self.index.pins.updated_at > 0 {
            heads.push(head(BlobKind::Pins, PINS_ID, self.index.pins.updated_at));
        }
        if let Some(at) = places::stamp() {
            heads.push(head(BlobKind::Snapshot, places::RECORD_ID.0, at));
        }
        heads.extend(
            crate::settings::stored::heads()
                .into_iter()
                .map(|(part, at)| head(BlobKind::Settings, part.id(), at)),
        );
        let mut at: std::collections::HashMap<(BlobKind, [u8; 16]), usize> = heads
            .iter()
            .enumerate()
            .map(|(i, h)| ((h.kind, h.id), i))
            .collect();
        for stone in &yard.stones {
            let kind = kind_of(stone.kind);
            match at.get(&(kind, stone.id)) {
                Some(&i) if heads[i].updated_at >= stone.at => {}
                Some(&i) => heads[i] = gone(kind, stone.id, stone.at),
                None => {
                    at.insert((kind, stone.id), heads.len());
                    heads.push(gone(kind, stone.id, stone.at));
                }
            }
        }
        sismo::counter!("library.sync.heads", heads.len());
        heads
    }

    /// The record behind a head, as it should travel.
    #[must_use]
    #[sismo::function("library::sync::sync_record")]
    pub fn sync_record(&self, key: BlobKey, yard: &Graveyard) -> Option<SyncRecord> {
        let stone = buried_of(key.kind).and_then(|b| yard.get(b, key.id).copied());
        let live = match key.kind {
            BlobKind::Item => self
                .index
                .items
                .iter()
                .find(|i| i.id.0 == key.id)
                .map(|i| (i.updated_at, SyncRecord::Item(i.clone()))),
            BlobKind::Folder => self
                .index
                .folders
                .iter()
                .find(|f| f.id.0 == key.id)
                .map(|f| (f.updated_at, SyncRecord::Folder(f.clone()))),
            BlobKind::Tag => self
                .index
                .tags
                .iter()
                .find(|t| t.id.0 == key.id)
                .map(|t| (t.updated_at, SyncRecord::Tag(t.clone()))),
            BlobKind::Link => self
                .links
                .links
                .iter()
                .find(|l| l.id.0 == key.id)
                .map(|l| (l.updated_at, SyncRecord::Link(l.clone()))),
            BlobKind::Workspace => self
                .workspaces
                .workspaces
                .iter()
                .find(|w| w.id.0 == key.id)
                .map(|w| (w.updated_at, SyncRecord::Workspace(w.clone()))),
            BlobKind::Snapshot => self.snapshot_record(super::ItemId(key.id)),
            BlobKind::Asset => self.asset_record(key.id),
            BlobKind::Attachment => self.attachment_record(super::ItemId(key.id)),
            BlobKind::ItemTags => self.item_tags_record(super::ItemId(key.id)),
            BlobKind::FolderTags => self.folder_tags_record(super::FolderId(key.id)),
            BlobKind::Pins => self.pins_record(key.id),
            BlobKind::Settings => settings_record(key.id),
        };
        match (live, stone) {
            (Some((at, record)), Some(stone)) if at >= stone.at => Some(record),
            (Some(_) | None, Some(stone)) => Some(SyncRecord::Gone(stone)),
            (Some((_, record)), None) => Some(record),
            (None, None) => None,
        }
    }

    #[sismo::function("library::sync::snapshot_record")]
    fn snapshot_record(&self, item: super::ItemId) -> Option<(u64, SyncRecord)> {
        if item == places::RECORD_ID {
            let (updated_at, bytes) = places::outgoing()?;
            return Some((
                updated_at,
                SyncRecord::Snapshot {
                    item,
                    plugin_id: places::RECORD_NAME.to_owned(),
                    updated_at,
                    bytes,
                },
            ));
        }
        let entry = self.index.item(item)?;
        let plugin_id = entry.kind.plugin_id.clone();
        let updated_at = bodies::plugin_snapshot_stamp(item, &plugin_id)?;
        let bytes = bodies::read_plugin_snapshot(item, &plugin_id).ok()??;
        Some((
            updated_at,
            SyncRecord::Snapshot {
                item,
                plugin_id,
                updated_at,
                bytes,
            },
        ))
    }

    /// Item and file name of the asset whose sync key is `key`.
    fn asset_of(&self, key: [u8; 16]) -> Option<(super::ItemId, String)> {
        self.index
            .items
            .iter()
            .filter(|i| i.id.0[..8] == key[..8])
            .find_map(|i| {
                bodies::asset_names(i.id)
                    .into_iter()
                    .find(|name| bodies::asset_key(i.id, name) == key)
                    .map(|name| (i.id, name))
            })
    }

    #[sismo::function("library::sync::attachment_record")]
    fn attachment_record(&self, item: super::ItemId) -> Option<(u64, SyncRecord)> {
        self.index.item(item)?;
        let updated_at = bodies::pdf_stamp(item)?;
        let bytes = bodies::read_pdf(item).ok()?;
        Some((
            updated_at,
            SyncRecord::Attachment {
                item,
                updated_at,
                bytes,
            },
        ))
    }

    fn item_tags_record(&self, item: super::ItemId) -> Option<(u64, SyncRecord)> {
        let tagging = self.index.item_tags.get(&item)?.clone();
        Some((tagging.updated_at, SyncRecord::ItemTags { item, tagging }))
    }

    fn folder_tags_record(&self, folder: super::FolderId) -> Option<(u64, SyncRecord)> {
        let tagging = self.index.folder_tags.get(&folder)?.clone();
        Some((
            tagging.updated_at,
            SyncRecord::FolderTags { folder, tagging },
        ))
    }

    fn pins_record(&self, id: [u8; 16]) -> Option<(u64, SyncRecord)> {
        let pins = &self.index.pins;
        (id == PINS_ID && pins.updated_at > 0)
            .then(|| (pins.updated_at, SyncRecord::Pins(pins.clone())))
    }

    #[sismo::function("library::sync::asset_record")]
    fn asset_record(&self, key: [u8; 16]) -> Option<(u64, SyncRecord)> {
        let (item, name) = self.asset_of(key)?;
        let bytes = bodies::read_asset(item, &name).ok()?;
        Some((ASSET_STAMP, SyncRecord::Asset { item, name, bytes }))
    }

    /// Freshness of what is held locally under `key`, if anything.
    #[sismo::function("library::sync::local_freshness")]
    fn local_freshness(&self, key: BlobKey, yard: &Graveyard) -> Option<u64> {
        let stone = buried_of(key.kind).and_then(|b| yard.get(b, key.id).map(|s| s.at));
        let live = match key.kind {
            BlobKind::Item => self
                .index
                .items
                .iter()
                .find(|i| i.id.0 == key.id)
                .map(|i| i.updated_at),
            BlobKind::Folder => self
                .index
                .folders
                .iter()
                .find(|f| f.id.0 == key.id)
                .map(|f| f.updated_at),
            BlobKind::Tag => self
                .index
                .tags
                .iter()
                .find(|t| t.id.0 == key.id)
                .map(|t| t.updated_at),
            BlobKind::Link => self
                .links
                .links
                .iter()
                .find(|l| l.id.0 == key.id)
                .map(|l| l.updated_at),
            BlobKind::Workspace => self
                .workspaces
                .workspaces
                .iter()
                .find(|w| w.id.0 == key.id)
                .map(|w| w.updated_at),
            BlobKind::Snapshot if key.id == places::RECORD_ID.0 => places::stamp(),
            BlobKind::Snapshot => self
                .index
                .item(super::ItemId(key.id))
                .and_then(|i| bodies::plugin_snapshot_stamp(i.id, &i.kind.plugin_id)),
            BlobKind::Asset => self.asset_of(key.id).map(|_| ASSET_STAMP),
            BlobKind::Attachment => self
                .index
                .item(super::ItemId(key.id))
                .and_then(|i| bodies::pdf_stamp(i.id)),
            BlobKind::ItemTags => self
                .index
                .item_tags
                .get(&super::ItemId(key.id))
                .map(|t| t.updated_at),
            BlobKind::FolderTags => self
                .index
                .folder_tags
                .get(&super::FolderId(key.id))
                .map(|t| t.updated_at),
            BlobKind::Pins => self.pins_record(key.id).map(|(at, _)| at),
            BlobKind::Settings => settings_record(key.id).map(|(at, _)| at),
        };
        match (live, stone) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) | (None, Some(a)) => Some(a),
            (None, None) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SyncRecord;

    #[test]
    fn a_cover_too_big_to_decode_is_dropped() {
        // A PNG header claiming 60000 x 60000 pixels.
        let mut bomb = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bomb.extend_from_slice(&60_000u32.to_be_bytes());
        bomb.extend_from_slice(&60_000u32.to_be_bytes());
        bomb.extend_from_slice(&[8, 6, 0, 0, 0]);
        let crc = crc32(&bomb[12..29]);
        bomb.extend_from_slice(&crc.to_be_bytes());
        let mut cover = Some(bomb.into());
        crate::library::drop_undrawable(&mut cover);
        assert!(cover.is_none());
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    #[test]
    fn a_forged_length_from_another_device_is_dropped() {
        // A plugin snapshot whose plugin id claims 2^64 - 1 bytes.
        let mut forged = vec![6];
        forged.extend_from_slice(&[0; 16]);
        forged.extend_from_slice(&[253, 255, 255, 255, 255, 255, 255, 255, 255]);
        assert!(SyncRecord::decode(&forged).is_none());
    }
}
