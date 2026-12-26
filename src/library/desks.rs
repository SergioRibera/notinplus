//! What this device has open.
//!
//! Every device has one mesa of its own that is always there, has no
//! name and takes whatever is opened outside another mesa: the open
//! desk. The rest are mesas the user saved with a name.
//!
//! The open desk is an ordinary [`Workspace`] without a name, so other
//! devices see what is open here; which one it is stays on this device.

use istmo_data_store::DataStoreClient;

use super::error::{LibraryError, Result};
use super::model::{PaneTab, Workspace, WorkspaceId, WorkspaceIndex};
use notin_sync::DeviceId;

/// data-store key of [`LocalDesks`]; it never leaves the device.
pub(super) const DESKS_KEY: &str = "library.desks.v1";

/// What this device remembers about its open desk.
#[istmo::message]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct LocalDesks {
    pub(super) open: Option<WorkspaceId>,
    /// The line that explains the open desk was read and closed.
    pub(super) explained: bool,
}

impl LocalDesks {
    /// The mesa that becomes the open desk of device `me`: the one kept
    /// here, else the newest without a name made on this device, one
    /// with something open first.
    pub(super) fn pick(self, index: &WorkspaceIndex, me: Option<DeviceId>) -> Option<WorkspaceId> {
        self.open
            .filter(|id| index.workspace(*id).is_some_and(|w| !w.named))
            .or_else(|| {
                index
                    .workspaces
                    .iter()
                    .filter(|w| !w.named && (w.device.is_none() || w.device == me))
                    .max_by_key(|w| (!w.is_blank(), w.updated_at))
                    .map(|w| w.id)
            })
    }
}

/// Fetch what is kept, or the default when nothing is.
///
/// # Errors
/// Runtime / data-store / codec failures.
pub(super) async fn load(client: &DataStoreClient) -> Result<LocalDesks> {
    let Some(bytes) = client.get_bytes(DESKS_KEY.to_owned()).await? else {
        return Ok(LocalDesks::default());
    };
    notin_plugin::decode(&bytes).map_err(|e| LibraryError::Codec(e.to_string()))
}

/// The mesas as the user finds them.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Desks<'a> {
    /// What this device has open.
    pub open: Option<&'a Workspace>,
    /// Saved with a name: pinned first, then newest.
    pub saved: Vec<&'a Workspace>,
    /// What each other device of the user has open, newest first.
    pub elsewhere: Vec<(DeviceId, &'a Workspace)>,
    /// Never given a name and no longer anyone's open desk, newest
    /// first.
    pub earlier: Vec<&'a Workspace>,
}

impl<'a> Desks<'a> {
    /// Sort `index` for device `me`, whose open desk is `open`.
    #[must_use]
    pub fn of(index: &'a WorkspaceIndex, open: Option<WorkspaceId>, me: Option<DeviceId>) -> Self {
        let mut all: Vec<&Workspace> = index.workspaces.iter().collect();
        all.sort_by_key(|w| std::cmp::Reverse(w.updated_at));
        let mut desks = Self::default();
        for w in all {
            if Some(w.id) == open {
                desks.open = Some(w);
            } else if w.named {
                desks.saved.push(w);
            } else if w.is_blank() {
                // The placeholder a device makes for itself.
            } else if let Some(device) = w.device.filter(|d| Some(*d) != me)
                && !desks.elsewhere.iter().any(|(d, _)| *d == device)
            {
                desks.elsewhere.push((device, w));
            } else {
                desks.earlier.push(w);
            }
        }
        desks.saved.sort_by_key(|w| !w.pinned);
        desks
    }
}

impl Workspace {
    /// Every tab, pane by pane.
    pub fn tabs(&self) -> impl Iterator<Item = &PaneTab> {
        self.layout.leaves().into_iter().flat_map(|p| p.tabs.iter())
    }

    /// Nothing is open in it.
    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.tabs().next().is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::ItemId;

    const ME: DeviceId = DeviceId([1; 32]);
    const TABLET: DeviceId = DeviceId([2; 32]);

    fn mesa(n: u8, name: &str, device: Option<DeviceId>, at: u64, tabs: u8) -> Workspace {
        let mut w = Workspace::fresh(WorkspaceId([n; 16]), name.to_owned(), None, at);
        w.named = !name.is_empty();
        w.device = device;
        for pane in w.layout.leaves_mut() {
            pane.tabs = (0..tabs)
                .map(|i| PaneTab::new(ItemId::from_bytes([i; 16])))
                .collect();
        }
        w
    }

    fn index(workspaces: Vec<Workspace>) -> WorkspaceIndex {
        WorkspaceIndex {
            workspaces,
            ..WorkspaceIndex::default()
        }
    }

    #[test]
    fn the_newest_unnamed_mesa_of_this_device_becomes_the_open_desk() {
        let index = index(vec![
            mesa(1, "", None, 10, 1),
            mesa(2, "", Some(ME), 20, 2),
            mesa(3, "", Some(ME), 30, 0),
            mesa(4, "", Some(TABLET), 40, 1),
            mesa(5, "Sermón", Some(ME), 50, 1),
        ]);
        let fresh = LocalDesks::default();
        assert_eq!(fresh.pick(&index, Some(ME)), Some(WorkspaceId([2; 16])));
        let kept = LocalDesks {
            open: Some(WorkspaceId([1; 16])),
            explained: false,
        };
        assert_eq!(kept.pick(&index, Some(ME)), Some(WorkspaceId([1; 16])));
        // It was given a name meanwhile: it is a mesa now.
        let named = LocalDesks {
            open: Some(WorkspaceId([5; 16])),
            explained: false,
        };
        assert_eq!(named.pick(&index, Some(ME)), Some(WorkspaceId([2; 16])));
    }

    #[test]
    fn mesas_without_a_name_are_never_lost_from_sight() {
        let index = index(vec![
            mesa(1, "", Some(ME), 10, 1),
            mesa(2, "", Some(ME), 20, 1),
            mesa(3, "", Some(TABLET), 30, 1),
            mesa(4, "", Some(TABLET), 25, 1),
            mesa(5, "", Some(TABLET), 90, 0),
            mesa(6, "Sermón", None, 50, 0),
        ]);
        let desks = Desks::of(&index, Some(WorkspaceId([2; 16])), Some(ME));
        let ids = |list: &[&Workspace]| list.iter().map(|w| w.id.0[0]).collect::<Vec<_>>();
        assert_eq!(desks.open.map(|w| w.id.0[0]), Some(2));
        assert_eq!(ids(&desks.saved), [6]);
        assert_eq!(desks.elsewhere.len(), 1);
        assert_eq!(desks.elsewhere[0].1.id.0[0], 3);
        assert_eq!(ids(&desks.earlier), [4, 1]);
    }
}
