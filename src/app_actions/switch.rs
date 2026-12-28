//! What the person turned on in Settings.
//!
//! In a file of its own, read each time: a window reads it as it opens,
//! while another process may still have the rest of the data.

use std::io;
use std::path::PathBuf;

const FILE: &str = "app-actions.bin";

/// Whether other apps get in, all off until the person says so.
#[istmo::message]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Switches {
    /// Other apps may run actions.
    pub(crate) enabled: bool,
    /// The command line uses everything without a question.
    pub(crate) command_line_is_open: bool,
}

fn path() -> PathBuf {
    crate::library::bodies::root_dir().join(FILE)
}

impl Switches {
    pub(crate) fn load() -> Self {
        std::fs::read(path())
            .ok()
            .and_then(|bytes| notin_plugin::decode(&bytes).ok())
            .unwrap_or_default()
    }

    /// Keeps them and lets whoever lists the actions know.
    pub(crate) fn apply(self) -> io::Result<()> {
        self.save()?;
        super::start::switched();
        Ok(())
    }

    fn save(self) -> io::Result<()> {
        let bytes = notin_plugin::encode(&self)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        crate::persist::write_atomic(&path(), &bytes)
    }
}
