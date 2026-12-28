//! The services the shell gives plugins.
//!
//! Plugins may call the host from any thread. Everything that touches
//! the UI is queued and applied on the UI thread by [`use_host_pump`].

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use freya::prelude::*;
use notin_i18n::tr;
use notin_plugin::actions::PluginActions;
use notin_plugin::bookmark::SourceRef;
use notin_plugin::doc::DocId;
use notin_plugin::face::{PaneKey, RawStore};
use notin_plugin::find::FindRequest;
use notin_plugin::services::{
    AnnotationDone, AnnotationPreview, AnnotationRequest, Dropped, HeaderPress, HistoryRequest,
    Host, HostServices, HostToast, Jump, Placement, Progress, Share, TextBody,
    ToastTone as HostTone,
};
use notin_ui_kit::{Toast, ToastId, ToastTone, Toasts};

/// Something the UI thread must do for a plugin.
enum HostEvent {
    Toast(HostToast),
    Progress {
        key: (String, String),
        progress: Progress,
    },
    Font(String, Vec<u8>),
    Navigate(SourceRef, Placement),
    Annotate {
        request: AnnotationRequest,
        preview: Option<AnnotationPreview>,
        done: AnnotationDone,
    },
    InsertInNotebook(DocId, SourceRef),
    Share(Share),
}

/// A face taking drops: its document, its pane and where drops go.
type DropTarget = (DocId, Option<PaneKey>, flume::Sender<Dropped>);
/// A face whose document can be searched, and where the find bar asks it.
type FindTarget = (DocId, Option<PaneKey>, flume::Sender<FindRequest>);
/// A document on screen that may show the find bar, and what opens it.
type FindBarHost = (DocId, Option<PaneKey>, flume::Sender<()>);

/// The id of a plugin and its actions for other programs.
pub(crate) type OfferedBy = (String, Arc<dyn PluginActions>);

/// The shell's [`HostServices`].
pub struct ShellHost {
    events: flume::Sender<HostEvent>,
    pump: flume::Receiver<HostEvent>,
    pending_jumps: Mutex<HashMap<(String, DocId), Vec<u8>>>,
    jump_listeners: Mutex<Vec<(String, flume::Sender<Jump>)>>,
    header_listeners: Mutex<Vec<(String, flume::Sender<HeaderPress>)>>,
    history_listeners: Mutex<Vec<(String, flume::Sender<HistoryRequest>)>>,
    /// Faces that take drops ([`HostServices::drops`]).
    drop_targets: Mutex<Vec<DropTarget>>,
    /// Faces that can be searched ([`HostServices::finds`]).
    find_targets: Mutex<Vec<FindTarget>>,
    find_bars: Mutex<Vec<FindBarHost>>,
    /// What plugins let other programs do, by plugin id.
    actions: Mutex<Vec<OfferedBy>>,
}

impl std::fmt::Debug for ShellHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShellHost").finish_non_exhaustive()
    }
}

static HOST: OnceLock<Arc<ShellHost>> = OnceLock::new();

fn shell_host() -> &'static Arc<ShellHost> {
    HOST.get_or_init(|| {
        let (events, pump) = flume::unbounded();
        Arc::new(ShellHost {
            events,
            pump,
            pending_jumps: Mutex::default(),
            jump_listeners: Mutex::default(),
            header_listeners: Mutex::default(),
            history_listeners: Mutex::default(),
            drop_targets: Mutex::default(),
            find_targets: Mutex::default(),
            find_bars: Mutex::default(),
            actions: Mutex::default(),
        })
    })
}

/// The host handle handed to plugins.
#[must_use]
#[sismo::function("plugins::host_handle")]
pub fn handle() -> Host {
    Arc::clone(shell_host()) as Host
}

impl ShellHost {
    #[sismo::function("plugins::host_send")]
    fn send(&self, event: HostEvent) {
        if self.events.send(event).is_err() {
            tracing::warn!("host event dropped: pump gone");
        }
    }

    /// Queue a move to `anchor` inside `doc` (a document of `kind`) and
    /// wake its open faces.
    #[sismo::function("plugins::host_queue_jump")]
    pub fn queue_jump(&self, kind: &str, doc: DocId, anchor: &[u8]) {
        self.pending_jumps
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((kind.to_owned(), doc), anchor.to_vec());
        self.jump_listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(k, tx)| {
                k != kind
                    || tx
                        .send(Jump {
                            doc,
                            anchor: anchor.to_vec(),
                        })
                        .is_ok()
            });
    }
    /// Hand a header press to the open faces of `kind`.
    #[sismo::function("plugins::host_press_header")]
    pub fn press_header(&self, kind: &str, press: &HeaderPress) {
        self.header_listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(k, tx)| k != kind || tx.send(press.clone()).is_ok());
    }

    /// Ask the open faces of `kind` to undo or redo. `false` when no face
    /// of that kind listens (the keystroke stays unhandled).
    #[sismo::function("plugins::host_step_history")]
    pub fn step_history(&self, kind: &str, request: HistoryRequest) -> bool {
        let mut sent = false;
        self.history_listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(k, tx)| {
                if k != kind {
                    return true;
                }
                let alive = tx.send(request).is_ok();
                sent |= alive;
                alive
            });
        sent
    }
}

/// The shell host, for shell code that queues jumps directly.
#[must_use]
pub fn shell() -> Arc<ShellHost> {
    Arc::clone(shell_host())
}

/// Whether a face of `doc` on screen takes dropped files.
#[must_use]
pub(crate) fn takes_drops(doc: DocId) -> bool {
    let mut targets = shell_host()
        .drop_targets
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    targets.retain(|(_, _, tx)| !tx.is_disconnected());
    targets.iter().any(|(target, _, _)| *target == doc)
}

/// What plugins let other programs do, those turned off too.
#[must_use]
pub(crate) fn offered_actions() -> Vec<OfferedBy> {
    shell_host()
        .actions
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Hand `dropped` to the first face of `doc` that takes drops. `false`
/// when none does any more.
pub(crate) fn deliver_drop(doc: DocId, dropped: &Dropped) -> bool {
    let targets = shell_host()
        .drop_targets
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    targets
        .iter()
        .filter(|(target, _, _)| *target == doc)
        .any(|(_, _, tx)| tx.send(dropped.clone()).is_ok())
}

/// Where to ask the face of `doc` in `pane` what the find bar needs;
/// `None` when it cannot be searched.
#[must_use]
pub(crate) fn finder(doc: DocId, pane: Option<PaneKey>) -> Option<flume::Sender<FindRequest>> {
    let mut targets = shell_host()
        .find_targets
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    targets.retain(|(_, _, tx)| !tx.is_disconnected());
    // The newest: a face that remounts registers before the old one goes.
    targets
        .iter()
        .rev()
        .find(|(target, at, _)| *target == doc && *at == pane)
        .map(|(_, _, tx)| tx.clone())
}

/// What asks for the find bar over `doc` in `pane`, for whoever shows it.
pub(crate) fn find_openings(doc: DocId, pane: Option<PaneKey>) -> flume::Receiver<()> {
    let (tx, rx) = flume::unbounded();
    let mut bars = shell_host()
        .find_bars
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    bars.retain(|(_, _, tx)| !tx.is_disconnected());
    bars.push((doc, pane, tx));
    drop(bars);
    rx
}

impl HostServices for ShellHost {
    #[sismo::function("plugins::host_offer_actions")]
    fn offer_actions(&self, plugin: &str, actions: Arc<dyn PluginActions>) {
        let mut offered = self.actions.lock().unwrap_or_else(PoisonError::into_inner);
        offered.retain(|(id, _)| id != plugin);
        offered.push((plugin.to_owned(), actions));
    }

    #[sismo::function("plugins::host_toast")]
    fn toast(&self, toast: HostToast) {
        self.send(HostEvent::Toast(toast));
    }

    #[sismo::function("plugins::host_progress")]
    fn progress(&self, plugin: &str, token: &str, progress: Progress) {
        self.send(HostEvent::Progress {
            key: (plugin.to_owned(), token.to_owned()),
            progress,
        });
    }

    #[sismo::function("plugins::host_open_url")]
    fn open_url(&self, url: &str) {
        crate::external::open_url(url);
    }

    #[sismo::function("plugins::host_load_font")]
    fn load_font(&self, family: &str, data: Vec<u8>) {
        self.send(HostEvent::Font(family.to_owned(), data));
    }

    #[sismo::function("plugins::host_navigate")]
    fn navigate(&self, target: SourceRef, placement: Placement) {
        self.send(HostEvent::Navigate(target, placement));
    }

    #[sismo::function("plugins::host_annotate")]
    fn annotate(
        &self,
        request: AnnotationRequest,
        preview: Option<AnnotationPreview>,
        done: AnnotationDone,
    ) {
        self.send(HostEvent::Annotate {
            request,
            preview,
            done,
        });
    }

    #[sismo::function("plugins::host_insert_in_notebook")]
    fn insert_in_notebook(&self, from: DocId, reference: SourceRef) {
        self.send(HostEvent::InsertInNotebook(from, reference));
    }

    fn jumps(&self, kind: &str) -> flume::Receiver<Jump> {
        let (tx, rx) = flume::unbounded();
        self.jump_listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((kind.to_owned(), tx));
        rx
    }

    fn take_jump(&self, kind: &str, doc: DocId) -> Option<Vec<u8>> {
        self.pending_jumps
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&(kind.to_owned(), doc))
    }

    fn header_presses(&self, kind: &str) -> flume::Receiver<HeaderPress> {
        let (tx, rx) = flume::unbounded();
        self.header_listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((kind.to_owned(), tx));
        rx
    }

    fn history_steps(&self, kind: &str) -> flume::Receiver<HistoryRequest> {
        let (tx, rx) = flume::unbounded();
        self.history_listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((kind.to_owned(), tx));
        rx
    }

    fn drops(&self, doc: DocId, pane: Option<PaneKey>) -> flume::Receiver<Dropped> {
        let (tx, rx) = flume::unbounded();
        self.drop_targets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((doc, pane, tx));
        rx
    }

    fn finds(&self, doc: DocId, pane: Option<PaneKey>) -> flume::Receiver<FindRequest> {
        let (tx, rx) = flume::unbounded();
        self.find_targets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((doc, pane, tx));
        rx
    }

    fn open_find(&self, doc: DocId, pane: Option<PaneKey>) {
        self.find_bars
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(target, at, tx)| *target != doc || *at != pane || tx.send(()).is_ok());
    }

    fn can_share(&self) -> bool {
        CAN_SHARE.load(Ordering::Relaxed)
    }

    #[sismo::function("plugins::host_share")]
    fn share(&self, what: Share) {
        self.send(HostEvent::Share(what));
    }

    fn store(&self, doc: DocId, kind: &str) -> Arc<dyn RawStore> {
        super::content::SnapshotStore::new(crate::library::ItemId(doc.0), kind)
    }

    fn body(&self, doc: DocId) -> Arc<dyn TextBody> {
        super::body::SharedBody::open(crate::library::ItemId(doc.0))
    }

    fn records(&self, doc: DocId) -> Arc<dyn notin_plugin::Records> {
        super::body::SharedBody::open(crate::library::ItemId(doc.0))
    }

    #[sismo::function("plugins::host_doc_name")]
    fn doc_name(&self, doc: DocId) -> Option<String> {
        let data = crate::state::LibraryView::try_get()?.peek_data()?;
        data.item(crate::library::ItemId(doc.0))
            .map(|item| item.name.clone())
    }

    #[sismo::function("plugins::host_presence")]
    fn presence(&self, doc: DocId) -> Arc<dyn notin_plugin::Presence> {
        crate::sync::presence::open(crate::library::ItemId(doc.0))
    }

    #[sismo::function("plugins::host_asset")]
    fn asset(&self, doc: DocId, path: &str) -> Option<Vec<u8>> {
        // Inside the item only: a shared note must not reach other files
        // of this device.
        let relative = std::path::Path::new(path);
        if !relative
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
        {
            return None;
        }
        std::fs::read(
            crate::library::bodies::item_root(crate::library::ItemId(doc.0)).join(relative),
        )
        .ok()
    }
}

/// How long a finished job's toast stays.
const FINISHED_TOAST: Duration = Duration::from_millis(3_500);

const fn tone(tone: HostTone) -> ToastTone {
    match tone {
        HostTone::Info => ToastTone::Info,
        HostTone::Done => ToastTone::Done,
        HostTone::Error => ToastTone::Error,
        HostTone::Download => ToastTone::Download,
    }
}

#[sismo::function("plugins::host_apply")]
fn apply(event: HostEvent, jobs: &mut HashMap<(String, String), ToastId>) {
    let mut toasts = Toasts::get();
    match event {
        HostEvent::Toast(toast) => {
            let mut shown = Toast::new(toast.text).tone(tone(toast.tone));
            if let Some((label, run)) = toast.action {
                shown = shown.action(label, move |()| run());
            }
            toasts.show(shown);
        }
        HostEvent::Progress { key, progress } => match progress {
            Progress::Running { label, done, total } => {
                #[allow(clippy::cast_precision_loss)] // progress fraction for display only
                let (value, caption) = match total {
                    Some(total) if total > 0 => {
                        let fraction = done as f32 / total as f32;
                        let percent = (fraction * 100.0).round();
                        (
                            fraction,
                            tr!("plugins-progress-percent", "percent" => percent),
                        )
                    }
                    _ => (0.0, String::new()),
                };
                let toast = Toast::new(label)
                    .tone(ToastTone::Download)
                    .progress(value, caption);
                if let Some(id) = jobs.get(&key) {
                    toasts.update(*id, toast);
                } else {
                    let id = toasts.show(toast);
                    jobs.insert(key, id);
                }
            }
            Progress::Finished { success, note } => {
                if let Some(id) = jobs.remove(&key) {
                    toasts.dismiss(id);
                }
                if let Some(note) = note {
                    toasts.show(
                        Toast::new(note)
                            .tone(if success {
                                ToastTone::Done
                            } else {
                                ToastTone::Error
                            })
                            .duration(FINISHED_TOAST),
                    );
                }
            }
        },
        HostEvent::Font(family, data) => Platform::get().load_font(family, data),
        HostEvent::Navigate(target, placement) => super::navigate::open(&target, placement),
        HostEvent::Annotate {
            request,
            preview,
            done,
        } => {
            crate::annotation::AnnotationPopover::open(request, preview, done);
        }
        HostEvent::InsertInNotebook(from, reference) => {
            crate::references::insert_in_notebook(crate::library::ItemId(from.0), reference);
        }
        HostEvent::Share(what) => crate::flows::share(what),
    }
}

/// Whether the system share sheet can send things, learnt once at start.
static CAN_SHARE: AtomicBool = AtomicBool::new(false);

/// Apply queued host events on the UI thread. Call once at the root.
#[sismo::function("plugins::host_use_host_pump")]
pub fn use_host_pump() {
    use_hook(|| {
        spawn_in_window(traced!("task::plugins::share_caps", async {
            if let Ok(client) = istmo_share::ShareClient::acquire() {
                let send = client.capabilities().await.is_ok_and(|c| c.send);
                CAN_SHARE.store(send, Ordering::Relaxed);
            }
        }));
        let pump = shell_host().pump.clone();
        spawn_in_window(traced!("task::plugins::host_pump", async move {
            let mut jobs = HashMap::new();
            while let Ok(event) = pump.recv_async().await {
                sismo::counter!("plugins.host_queue", pump.len());
                apply(event, &mut jobs);
            }
        }));
    });
}
