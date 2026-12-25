//! Where the user put things on the maps.
//!
//! A map lays itself out; what the user drags stays where it was
//! dropped, on every device of theirs. This is that list: one place per
//! dragged card, the newest drop wins, and clearing a place is recorded
//! like any other change so it reaches the other devices too.
//!
//! State is process-wide, like [`super::refs`]. The file lives at
//! `<library root>/map.bin`.

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use super::bodies;
use super::model::ItemId;
use crate::pulse::Pulse;

const FILE: &str = "map.bin";

/// Name and id the places travel under. They go as the state of a
/// document nobody has, so a device that does not know about places
/// reads the record and drops it.
pub(super) const RECORD_NAME: &str = "notinplus.map-places";
pub(super) const RECORD_ID: ItemId = ItemId(*b"notin/map-places");

/// Farthest a card can be from the origin; anything beyond is damage.
const LIMIT: f32 = 1_000_000.0;

/// Which map a place belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum MapId {
    Documents,
    Collections,
}

impl MapId {
    const fn code(self) -> u8 {
        match self {
            Self::Documents => 0,
            Self::Collections => 1,
        }
    }
}

/// Where one card was dropped.
#[istmo::message]
#[derive(Clone, Copy, PartialEq, Debug)]
struct Place {
    map: u8,
    node: [u8; 16],
    /// `None` once the map was put in order again.
    at: Option<(f32, f32)>,
    updated_at: u64,
}

#[istmo::message]
#[derive(Clone, PartialEq, Default, Debug)]
struct PlacesFile {
    places: Vec<Place>,
    /// Freshness of the list as a whole, what devices compare.
    updated_at: u64,
}

#[derive(Clone, PartialEq, Default, Debug)]
struct Places {
    places: BTreeMap<(u8, [u8; 16]), Place>,
    updated_at: u64,
}

impl From<PlacesFile> for Places {
    fn from(file: PlacesFile) -> Self {
        Self {
            places: file
                .places
                .into_iter()
                .filter(|p| {
                    p.at.is_none_or(|(x, y)| x.abs() <= LIMIT && y.abs() <= LIMIT)
                })
                .map(|p| ((p.map, p.node), p))
                .collect(),
            updated_at: file.updated_at,
        }
    }
}

impl Places {
    fn load() -> Self {
        std::fs::read(path())
            .ok()
            .and_then(|bytes| notin_plugin::decode::<PlacesFile>(&bytes).ok())
            .unwrap_or_default()
            .into()
    }

    fn encode(&self) -> io::Result<Vec<u8>> {
        notin_plugin::encode(&PlacesFile {
            places: self.places.values().copied().collect(),
            updated_at: self.updated_at,
        })
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }

    fn save(&self) -> io::Result<()> {
        crate::persist::write_atomic(&path(), &self.encode()?)
    }

    fn set(&mut self, map: MapId, node: [u8; 16], at: Option<(f32, f32)>, now: u64) {
        let map = map.code();
        self.places.insert(
            (map, node),
            Place {
                map,
                node,
                at,
                updated_at: now,
            },
        );
        self.updated_at = self.updated_at.max(now);
    }

    /// Take what `incoming` knows better, place by place. When this side
    /// knew something better too, the result is stamped `now`, so it goes
    /// back to the other device.
    fn merge(&mut self, incoming: &Self, now: u64) -> bool {
        let before = self.places.clone();
        for (key, theirs) in &incoming.places {
            match self.places.get(key) {
                Some(ours) if ours.updated_at >= theirs.updated_at => {}
                _ => {
                    self.places.insert(*key, *theirs);
                }
            }
        }
        self.updated_at = self.updated_at.max(incoming.updated_at);
        if self.places != incoming.places {
            self.updated_at = now.max(self.updated_at + 1);
        }
        self.places != before
    }
}

fn path() -> PathBuf {
    bodies::root_dir().join(FILE)
}

fn places() -> MutexGuard<'static, Places> {
    static PLACES: OnceLock<Mutex<Places>> = OnceLock::new();
    PLACES
        .get_or_init(|| Mutex::new(Places::load()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

static CHANGES: Pulse = Pulse::new();
static REVISION: AtomicU64 = AtomicU64::new(0);

/// Beats when something is put somewhere else, here or on another
/// device.
#[must_use]
pub fn changes() -> &'static Pulse {
    &CHANGES
}

/// Another number after each change.
#[must_use]
pub fn revision() -> u64 {
    REVISION.load(Ordering::Acquire)
}

fn changed() {
    REVISION.fetch_add(1, Ordering::AcqRel);
    CHANGES.beat();
    super::shared::notify();
}

/// Every place the user chose on `map`.
#[must_use]
#[sismo::function("library::places::of")]
pub fn of(map: MapId) -> Vec<([u8; 16], (f32, f32))> {
    places()
        .places
        .values()
        .filter(|p| p.map == map.code())
        .filter_map(|p| Some((p.node, p.at?)))
        .collect()
}

/// Record where cards of `map` are now; `None` hands one back to the
/// map's own order.
///
/// # Errors
/// The file could not be written; the change still holds until the app
/// closes.
#[sismo::function("library::places::put")]
pub fn put(
    map: MapId,
    changes: impl IntoIterator<Item = ([u8; 16], Option<(f32, f32)>)>,
) -> io::Result<()> {
    let now = super::now_millis();
    let mut guard = places();
    for (node, at) in changes {
        guard.set(map, node, at, now);
    }
    let saved = guard.save();
    drop(guard);
    changed();
    saved
}

/// Freshness of the list, `None` while nothing was ever placed.
pub(super) fn stamp() -> Option<u64> {
    let at = places().updated_at;
    (at > 0).then_some(at)
}

/// The list as it travels, with its freshness.
pub(super) fn outgoing() -> Option<(u64, Vec<u8>)> {
    let guard = places();
    if guard.updated_at == 0 {
        return None;
    }
    Some((guard.updated_at, guard.encode().ok()?))
}

/// Merge the list of another device. Returns whether anything moved.
///
/// # Errors
/// The file could not be written.
pub(super) fn apply_remote(bytes: &[u8]) -> io::Result<bool> {
    let Ok(file) = notin_plugin::decode::<PlacesFile>(bytes) else {
        tracing::warn!("map places from another device do not decode");
        return Ok(false);
    };
    let mut guard = places();
    let moved = guard.merge(&file.into(), super::now_millis());
    guard.save()?;
    drop(guard);
    if moved {
        changed();
    }
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use super::{MapId, Place, Places, PlacesFile};

    const A: [u8; 16] = [1; 16];
    const B: [u8; 16] = [2; 16];

    fn at(places: &Places, node: [u8; 16]) -> Option<(f32, f32)> {
        places
            .places
            .get(&(MapId::Documents.code(), node))
            .and_then(|p| p.at)
    }

    #[test]
    fn two_devices_end_up_with_the_newest_of_each_place() {
        let (mut here, mut there) = (Places::default(), Places::default());
        here.set(MapId::Documents, A, Some((1.0, 1.0)), 10);
        there.set(MapId::Documents, A, Some((9.0, 9.0)), 5);
        there.set(MapId::Documents, B, Some((2.0, 2.0)), 12);

        // The other one is newer as a whole, so it travels first.
        assert!(here.merge(&there, 20));
        assert!(here.updated_at > there.updated_at, "goes back with both");
        assert!(there.merge(&here, 30));
        assert_eq!(here, there, "and the exchange ends there");
        assert_eq!(at(&here, A), Some((1.0, 1.0)));
        assert_eq!(at(&here, B), Some((2.0, 2.0)));
    }

    #[test]
    fn putting_the_map_in_order_reaches_the_other_device() {
        let (mut here, mut there) = (Places::default(), Places::default());
        here.set(MapId::Documents, A, Some((1.0, 1.0)), 10);
        there.merge(&here, 11);
        here.set(MapId::Documents, A, None, 20);
        assert!(there.merge(&here, 21));
        assert_eq!(at(&there, A), None);
    }

    #[test]
    fn a_place_off_the_map_is_dropped() {
        let file = PlacesFile {
            places: vec![
                Place {
                    map: 0,
                    node: A,
                    at: Some((f32::NAN, 0.0)),
                    updated_at: 1,
                },
                Place {
                    map: 0,
                    node: B,
                    at: Some((f32::INFINITY, 0.0)),
                    updated_at: 1,
                },
            ],
            updated_at: 1,
        };
        assert!(Places::from(file).places.is_empty());
    }
}
