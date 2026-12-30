//! Brings the library back from the cache folder on Android.
//!
//! Up to 0.1.0-alpha.7 the app never learned its own folders there and
//! kept everything where temporary files go, which is its cache: the
//! system may empty it. The library moves to the persistent folder the
//! first time it is needed.
//!
//! Everything is a rename and nothing is deleted, so a start cut short
//! goes on in the next one. 0.1.0-alpha.8 already looked in the persistent
//! folder and began an empty library there: what it wrote in the place of
//! something older is set aside in [`ASIDE`].

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Folder of the library, both in the cache and in the persistent data.
const LIBRARY: &str = "notinplus";
/// One folder per document, which join one by one.
const ITEMS: &str = "items";
/// Where what the older library replaces is kept.
const ASIDE: &str = "notinplus-replaced";

/// Move the library found in any of `caches` into `data`.
pub(super) fn adopt(caches: &[&Path], data: &Path) {
    for cache in caches {
        let old = cache.join(LIBRARY);
        if !old.is_dir() || cache == &data {
            continue;
        }
        match join(&old, data) {
            Ok(()) => tracing::info!("library moved out of the cache"),
            Err(err) => tracing::error!("library left in the cache: {err}"),
        }
    }
}

fn join(old: &Path, data: &Path) -> io::Result<()> {
    let new = data.join(LIBRARY);
    if !exists(&new)? {
        fs::create_dir_all(data)?;
        return fs::rename(old, &new);
    }
    let aside = data.join(ASIDE);
    let mut failed = None;
    for name in names(old)? {
        let done = if name == ITEMS && new.join(ITEMS).is_dir() {
            join_items(&old.join(ITEMS), &new.join(ITEMS), &aside.join(ITEMS))
        } else {
            replace(&old.join(&name), &new.join(&name), &aside)
        };
        // One entry that cannot move does not keep the others in the cache.
        if let Err(err) = done {
            failed.get_or_insert(err);
        }
    }
    failed.map_or_else(|| fs::remove_dir(old), Err)
}

fn join_items(old: &Path, new: &Path, aside: &Path) -> io::Result<()> {
    let mut failed = None;
    for name in names(old)? {
        if let Err(err) = replace(&old.join(&name), &new.join(&name), aside) {
            failed.get_or_insert(err);
        }
    }
    failed.map_or_else(|| fs::remove_dir(old), Err)
}

/// Put `old` at `new`; what was there goes to `aside`. Whole folders at a
/// time: a database and its journal must never come from two libraries.
fn replace(old: &Path, new: &Path, aside: &Path) -> io::Result<()> {
    if exists(new)? {
        fs::create_dir_all(aside)?;
        fs::rename(new, free_place(aside, new)?)?;
    }
    fs::rename(old, new)
}

/// A path in `aside` for `entry` that nothing takes yet.
fn free_place(aside: &Path, entry: &Path) -> io::Result<PathBuf> {
    let name = entry.file_name().unwrap_or_default();
    let mut place = aside.join(name);
    let mut n = 1_u32;
    while exists(&place)? {
        n += 1;
        let mut numbered = name.to_owned();
        numbered.push(format!("-{n}"));
        place = aside.join(numbered);
    }
    Ok(place)
}

/// Unlike [`Path::exists`], a folder that cannot be looked at is an error
/// and not an absence: something could be there.
fn exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err),
    }
}

fn names(dir: &Path) -> io::Result<Vec<std::ffi::OsString>> {
    fs::read_dir(dir)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folders {
        root: PathBuf,
        cache: PathBuf,
        data: PathBuf,
    }

    impl Folders {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("notein-adopt-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            Self {
                cache: root.join("cache"),
                data: root.join("files"),
                root,
            }
        }

        fn adopt(&self) {
            adopt(&[&self.cache], &self.data);
        }

        fn read(&self, path: &str) -> Option<String> {
            fs::read_to_string(self.data.join(path)).ok()
        }
    }

    impl Drop for Folders {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn write(root: &Path, path: &str, text: &str) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn a_library_in_the_cache_moves_whole() {
        let folders = Folders::new("whole");
        write(&folders.cache, "notinplus/items/1/doc.loro", "one");
        write(&folders.cache, "notinplus/device.bin", "me");
        write(&folders.cache, "updates/app.apk", "disposable");
        folders.adopt();
        assert_eq!(folders.read("notinplus/items/1/doc.loro").unwrap(), "one");
        assert_eq!(folders.read("notinplus/device.bin").unwrap(), "me");
        assert!(!folders.cache.join("notinplus").exists());
        assert!(folders.cache.join("updates/app.apk").exists());
    }

    #[test]
    fn the_older_library_wins_and_nothing_is_lost() {
        let folders = Folders::new("both");
        let (cache, data) = (&folders.cache, &folders.data);
        write(cache, "notinplus/items/1/doc.loro", "one");
        write(cache, "notinplus/device.bin", "me");
        write(cache, "notinplus/bible/rv.db", "verses");
        write(data, "notinplus/items/1/doc.loro", "empty");
        write(data, "notinplus/items/2/doc.loro", "made since");
        write(data, "notinplus/device.bin", "stranger");
        write(data, "notinplus/bible/rv.db-wal", "journal");
        folders.adopt();
        let read = |path| folders.read(path);
        assert_eq!(read("notinplus/items/1/doc.loro").unwrap(), "one");
        assert_eq!(read("notinplus/items/2/doc.loro").unwrap(), "made since");
        assert_eq!(read("notinplus/device.bin").unwrap(), "me");
        assert_eq!(read("notinplus/bible/rv.db").unwrap(), "verses");
        assert_eq!(read("notinplus/bible/rv.db-wal"), None);
        assert_eq!(
            read("notinplus-replaced/items/1/doc.loro").unwrap(),
            "empty"
        );
        assert_eq!(read("notinplus-replaced/device.bin").unwrap(), "stranger");
        assert_eq!(
            read("notinplus-replaced/bible/rv.db-wal").unwrap(),
            "journal"
        );
        assert!(!cache.join("notinplus").exists());
    }

    #[test]
    fn a_move_cut_short_goes_on() {
        let folders = Folders::new("again");
        let (cache, data) = (&folders.cache, &folders.data);
        // `device.bin` was set aside and the older one had not moved yet.
        write(cache, "notinplus/device.bin", "me");
        write(cache, "notinplus/items/3/doc.loro", "three");
        write(data, "notinplus/items/1/doc.loro", "one");
        write(data, "notinplus-replaced/device.bin", "stranger");
        folders.adopt();
        folders.adopt();
        assert_eq!(folders.read("notinplus/device.bin").unwrap(), "me");
        assert_eq!(folders.read("notinplus/items/1/doc.loro").unwrap(), "one");
        assert_eq!(folders.read("notinplus/items/3/doc.loro").unwrap(), "three");
        assert_eq!(
            folders.read("notinplus-replaced/device.bin").unwrap(),
            "stranger"
        );
    }
}
