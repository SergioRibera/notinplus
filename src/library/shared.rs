//! The one library instance of the process.
//!
//! The UI, the faces, the sync service and the replica all share it,
//! so a change made anywhere is the state everyone reads next, and
//! every persisted change wakes the [`changes`] subscribers.

use std::sync::{Arc, Mutex, PoisonError};

use async_lock::{Mutex as AsyncMutex, OnceCell};

use super::{Library, LibraryError, Result};

/// Shared handle to the library.
pub type LibHandle = Arc<AsyncMutex<Library>>;

static SHARED: OnceCell<LibHandle> = OnceCell::new();
static LISTENERS: Mutex<Vec<flume::Sender<()>>> = Mutex::new(Vec::new());

/// The library, opened on first use.
///
/// # Errors
/// [`LibraryError`] when the runtime is not up or the store cannot be
/// read.
#[sismo::function]
pub async fn shared() -> Result<LibHandle> {
    #[cfg(test)]
    if let Some(library) = scratch::of_this_thread() {
        return Ok(library);
    }
    SHARED
        .get_or_try_init(|| async {
            let runtime = istmo::Runtime::global().map_err(LibraryError::Runtime)?;
            let lib = Library::open(&runtime).await?;
            Ok(Arc::new(AsyncMutex::new(lib)))
        })
        .await
        .cloned()
}

/// A library of its own for the tests that need documents on disk.
#[cfg(test)]
pub(crate) mod scratch {
    use std::cell::Cell;
    use std::sync::OnceLock;

    use istmo::RuntimeInit;

    use super::{Arc, AsyncMutex, LibHandle, Library};

    thread_local! {
        static USED: Cell<bool> = const { Cell::new(false) };
    }

    static SCRATCH: OnceLock<(RuntimeInit, LibHandle)> = OnceLock::new();

    /// From now on this thread, and no other, uses the library in the
    /// sandbox.
    pub(crate) fn enter() -> LibHandle {
        crate::paths::sandbox();
        let (_, library) = SCRATCH.get_or_init(|| {
            let init = istmo::Runtime::mock();
            init.runtime
                .register_host(crate::desktop_data_store::host());
            let library = pollster::block_on(Library::open(&init.runtime))
                .expect("the sandbox has no library yet");
            (init, Arc::new(AsyncMutex::new(library)))
        });
        USED.set(true);
        library.clone()
    }

    pub(super) fn of_this_thread() -> Option<LibHandle> {
        USED.get()
            .then(|| SCRATCH.get().map(|(_, lib)| lib.clone()))?
    }
}

/// [`shared`] for threads without an executor (sync service).
///
/// # Errors
/// Same as [`shared`].
#[sismo::function("library::shared_blocking")]
pub fn shared_blocking() -> Result<LibHandle> {
    pollster::block_on(shared())
}

/// Subscribe to library changes. The receiver gets one message per
/// persisted change (index, mesas or links).
#[must_use]
pub fn changes() -> flume::Receiver<()> {
    let (tx, rx) = flume::unbounded();
    LISTENERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(tx);
    rx
}

/// Wake every [`changes`] subscriber.
#[sismo::function("library::notify_changed")]
pub fn notify() {
    LISTENERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .retain(|tx| tx.send(()).is_ok());
}
