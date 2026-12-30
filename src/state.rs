//! What screens render from: a reactive snapshot of the library, kept
//! fresh by the library's change notifications, and the one way to
//! change it from the UI.

use std::sync::Arc;

use freya::prelude::*;
use notin_i18n::tr;
use notin_plugin::UserMessage;
use notin_ui_kit::{Toast, ToastTone, Toasts};

use crate::library::{self, LibHandle, Library, LibraryData, LibraryError};

/// Loading state of the library. A failure keeps the typed error so the
/// screen words it in the current language.
#[derive(Clone, Debug)]
pub enum LibraryState {
    Loading,
    Ready(Arc<LibraryData>),
    Failed(Arc<LibraryError>),
}

impl PartialEq for LibraryState {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Loading, Self::Loading) => true,
            (Self::Ready(a), Self::Ready(b)) => a == b,
            (Self::Failed(a), Self::Failed(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// Reactive library snapshot, provided at the app root.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LibraryView {
    state: State<LibraryState>,
}

impl std::fmt::Debug for LibraryView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LibraryView").finish_non_exhaustive()
    }
}

impl LibraryView {
    /// The view installed by [`use_library_root`].
    #[must_use]
    pub fn get() -> Self {
        consume_root_context::<Self>()
    }

    /// The view, when a library root is mounted (not in bare previews)
    /// and this is the interface's thread.
    #[must_use]
    pub fn try_get() -> Option<Self> {
        freya_core::current_context::CurrentContext::try_with(|_| ())?;
        try_consume_root_context::<Self>()
    }

    /// The loaded data, if ready, without subscribing the caller.
    #[must_use]
    pub fn peek_data(&self) -> Option<Arc<LibraryData>> {
        match &*self.state.peek() {
            LibraryState::Ready(data) => Some(Arc::clone(data)),
            LibraryState::Loading | LibraryState::Failed(_) => None,
        }
    }

    /// Current state; subscribes the caller.
    #[must_use]
    pub fn state(&self) -> LibraryState {
        self.state.read().clone()
    }

    /// The loaded data, if ready; subscribes the caller.
    #[must_use]
    pub fn data(&self) -> Option<Arc<LibraryData>> {
        match &*self.state.read() {
            LibraryState::Ready(data) => Some(Arc::clone(data)),
            LibraryState::Loading | LibraryState::Failed(_) => None,
        }
    }

    /// Ask [`use_library_root`] to try opening the library again after it
    /// failed.
    pub fn retry(&self) {
        library::shared::notify();
    }

    /// Open the library, showing each failure and waiting for
    /// [`Self::retry`] before trying again. A retry that fails again says
    /// so, since the screen alone would not change.
    #[sismo::function("state::library_open")]
    #[allow(clippy::future_not_send)] // runs on the UI executor, never sent
    async fn open(mut self) -> LibHandle {
        let mut retried = false;
        loop {
            match library::shared().await {
                Ok(handle) => return handle,
                Err(err) => {
                    tracing::error!("library open: {err}");
                    if retried {
                        Toasts::get().show(
                            Toast::new(tr!("state-library-unavailable")).tone(ToastTone::Error),
                        );
                    }
                    let retry = library::changes();
                    self.state.set(LibraryState::Failed(Arc::new(err)));
                    if retry.recv_async().await.is_err() {
                        std::future::pending::<()>().await;
                    }
                    self.state.set(LibraryState::Loading);
                    retried = true;
                }
            }
        }
    }

    #[sismo::function("state::library_refresh")]
    #[allow(clippy::future_not_send)] // runs on the UI executor, never sent
    async fn refresh(mut self, handle: &LibHandle) {
        let data = handle.lock().await.snapshot();
        self.state.set(LibraryState::Ready(Arc::new(data)));
    }
}

#[cfg(all(test, not(feature = "hotreload")))]
impl LibraryView {
    /// The library changed to `data`, as after an edit.
    pub(crate) fn replace(mut self, data: LibraryData) {
        self.state.set(LibraryState::Ready(Arc::new(data)));
    }
}

/// A view over fixed data, for screen previews.
#[cfg(all(test, not(feature = "hotreload")))]
pub(crate) fn use_fixed_library(data: Arc<LibraryData>) -> LibraryView {
    let state = use_state(move || LibraryState::Ready(data));
    use_hook(|| {
        let view = LibraryView { state };
        provide_context_for_scope_id(view, ScopeId::ROOT);
        view
    })
}

/// Open the shared library and keep a snapshot of it for every screen.
#[sismo::function("state::use_library_root")]
pub fn use_library_root() {
    let state = use_state(|| LibraryState::Loading);
    let view = use_hook(|| {
        let view = LibraryView { state };
        provide_context_for_scope_id(view, ScopeId::ROOT);
        view
    });
    use_hook(move || {
        spawn_in_window(traced!("task::state::library_view", async move {
            let handle = view.open().await;
            // Before the first read: sync may already be changing it.
            let changes = library::changes();
            view.refresh(&handle).await;
            while changes.recv_async().await.is_ok() {
                while changes.try_recv().is_ok() {}
                sismo::instant!("state::library_changed");
                view.refresh(&handle).await;
            }
        }));
    });
}

/// A background change to the library, named so its failure can be
/// told to the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryEdit {
    OpenDraft,
    DeleteDesk,
    DeleteForever,
    SwitchTab,
    Resize,
    ClosePane,
    CloseTab,
    CreateFolder,
    CreateCollection,
    UndoImport,
    SplitPane,
    DuplicateDesk,
    FocusPane,
    PinDesk,
    Pin,
    SaveDraft,
    SaveFolder,
    SaveDesk,
    SaveChanges,
    MoveTab,
    Move,
    ReorderTabs,
    Unpin,
    ReorderPinned,
    Restore,
    EmptyTrash,
    Link,
}

impl LibraryEdit {
    /// The toast shown when the change fails.
    #[must_use]
    pub fn failure(self) -> String {
        match self {
            Self::OpenDraft => tr!("state-failed-open-draft"),
            Self::DeleteDesk => tr!("state-failed-delete-desk"),
            Self::DeleteForever => tr!("state-failed-delete-forever"),
            Self::SwitchTab => tr!("state-failed-switch-tab"),
            Self::Resize => tr!("state-failed-resize"),
            Self::ClosePane => tr!("state-failed-close-pane"),
            Self::CloseTab => tr!("state-failed-close-tab"),
            Self::CreateFolder => tr!("state-failed-create-folder"),
            Self::CreateCollection => tr!("state-failed-create-collection"),
            Self::UndoImport => tr!("state-failed-undo-import"),
            Self::SplitPane => tr!("state-failed-split-pane"),
            Self::DuplicateDesk => tr!("state-failed-duplicate-desk"),
            Self::FocusPane => tr!("state-failed-focus-pane"),
            Self::PinDesk => tr!("state-failed-pin-desk"),
            Self::Pin => tr!("state-failed-pin"),
            Self::SaveDraft => tr!("state-failed-save-draft"),
            Self::SaveFolder => tr!("state-failed-save-folder"),
            Self::SaveDesk => tr!("state-failed-save-desk"),
            Self::SaveChanges => tr!("state-failed-save-changes"),
            Self::MoveTab => tr!("state-failed-move-tab"),
            Self::Move => tr!("state-failed-move"),
            Self::ReorderTabs => tr!("state-failed-reorder-tabs"),
            Self::Unpin => tr!("state-failed-unpin"),
            Self::ReorderPinned => tr!("state-failed-reorder-pinned"),
            Self::Restore => tr!("state-failed-restore"),
            Self::EmptyTrash => tr!("state-failed-empty-trash"),
            Self::Link => tr!("state-failed-link"),
        }
    }
}

/// Run `change` on the library in the background. A failure becomes a
/// toast saying what could not be done.
pub fn edit<F>(what: LibraryEdit, change: F)
where
    F: AsyncFnOnce(&mut Library) -> Result<(), LibraryError> + 'static,
{
    sismo::counter!("state.edit_kind", what as u8);
    spawn_in_window(traced!("task::state::edit", async move {
        let result = match library::shared().await {
            Ok(handle) => {
                let mut lib = handle.lock().await;
                change(&mut lib).await
            }
            Err(err) => Err(err),
        };
        if let Err(err) = result {
            tracing::error!("{what:?}: {err}");
            let text = tr!("errors-headline-detail", "headline" => what.failure(), "detail" => err.user_message());
            Toasts::get().show(Toast::new(text).tone(ToastTone::Error));
        }
    }));
}

#[cfg(all(test, not(feature = "hotreload")))]
mod tests {
    use std::time::{Duration, Instant};

    use freya::prelude::*;
    use freya_testing::prelude::*;

    use super::{LibraryView, use_library_root};
    use crate::library::graveyard::Graveyard;
    use crate::library::sync::SyncRecord;
    use crate::library::{Folder, FolderId, ROOT_FOLDER, scratch};

    #[derive(PartialEq)]
    struct Names;

    impl Component for Names {
        fn render(&self) -> impl IntoElement {
            let names = LibraryView::get().data().map_or_else(String::new, |data| {
                data.live_folders()
                    .map(|f| f.name.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            });
            label().text(names)
        }
    }

    fn app() -> impl IntoElement {
        use_library_root();
        rect().expanded().child(Names)
    }

    #[test]
    fn what_another_device_sends_shows_without_reopening() {
        let handle = scratch::enter();
        let (mut runner, ()) = TestingRunner::new(app, (300.0, 200.0).into(), |_| (), 1.0);
        runner.poll_n(Duration::from_millis(10), 5);
        let name = "Llegada de otro dispositivo";
        std::thread::spawn(move || {
            let mut lib = pollster::block_on(handle.lock());
            let folder = Folder {
                id: FolderId([77; 16]),
                parent: ROOT_FOLDER,
                name: name.to_owned(),
                color: None,
                icon: None,
                created_at: 9,
                updated_at: 9,
                trashed: None,
            };
            let record = SyncRecord::Folder(folder);
            let head = notin_sync::BlobHead {
                kind: notin_sync::BlobKind::Folder,
                id: [77; 16],
                updated_at: 9,
                gone: false,
            };
            assert!(
                pollster::block_on(lib.apply_sync_record(head, record, &mut Graveyard::default()))
                    .expect("applied")
            );
        })
        .join()
        .expect("sync thread");
        let since = Instant::now();
        loop {
            runner.poll_n(Duration::from_millis(5), 2);
            let shown = runner.find(|_, element| {
                Label::try_downcast(element)
                    .filter(|l| l.text.contains(name))
                    .map(|_| ())
            });
            if shown.is_some() {
                break;
            }
            assert!(since.elapsed() < Duration::from_secs(5), "never shown");
        }
    }
}
