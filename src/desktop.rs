//! Desktop bootstrap: install the istmo runtime, register the pen
//! plugin host, and start the platform sample source.
//!
//! istmo-pen's `istmo.toml` sets `auto_register = false`, so the app is
//! responsible for wiring [`PenHost`] into the runtime. Every macro-
//! generated `PenClient::acquire_with` call afterwards resolves against
//! the host installed here.

use std::sync::{Arc, OnceLock};

use istmo::plugins::{DocumentsPublisher, Startup};
use istmo::{Runtime, RuntimeConfig, RuntimeInit};
use istmo_file_picker::{DesktopFilePicker, FilePickerHost};
use istmo_pen::PenHost;
use istmo_pen::backend::PenPublisherFactory;
use istmo_pen::publisher::PenPublisher;

use crate::WINDOW_ID;

/// Set by [`install`]; read by the freya `with_window_handle` hook on
/// desktop to upgrade the symbolic registration into a real
/// `HasWindowHandle` attach so the Wayland `zwp_tablet_v2` / X11
/// `XInput2` backends start delivering samples.
pub(crate) static PEN_PUBLISHER: OnceLock<Arc<PenPublisher>> = OnceLock::new();

/// Desktop side of `istmo.drop`. Kept for the whole run: dropping it
/// closes the Wayland connection that receives drops there.
pub(crate) static DROP_PUBLISHER: OnceLock<Arc<istmo_dnd::DndPublisher>> = OnceLock::new();

/// Install the process-global runtime and the pen backend. Idempotent
/// callers should still invoke this exactly once — a second call fails
/// with `RuntimeAlreadyStarted`.
///
/// `None` when another instance of the app already runs and took the
/// files of this launch: the caller should exit. Otherwise keep the
/// returned publisher alive while the app runs; it hands later launches
/// over to this one.
///
/// # Errors
///
/// Propagates any [`istmo::core::IstmoError`] surfaced during runtime
/// init.
#[sismo::function("desktop::install")]
pub fn install() -> Result<Option<DocumentsPublisher>, Box<dyn std::error::Error>> {
    let RuntimeInit { runtime, outbound } = Runtime::init(RuntimeConfig::inline())?;

    // Before anything heavy: a launch that only opens files in the
    // instance that already runs hands them over and quits.
    let documents = match DocumentsPublisher::start(
        &runtime,
        std::env::args_os().skip(1),
        istmo::single_instance!().as_ref(),
    )? {
        Startup::Primary(publisher) => publisher,
        Startup::Forwarded => return Ok(None),
    };

    let publisher = PenPublisher::install(&runtime);
    // Symbolic fallback — the real `register_window` upgrade happens
    // once freya hands us the live winit `Window` via the
    // `with_window_handle` hook wired in [`crate::app::run`].
    publisher.register_window_id(WINDOW_ID);
    let _ = PEN_PUBLISHER.set(Arc::clone(&publisher));

    runtime.register_host(PenHost::new(PenPublisherFactory::new(Arc::clone(
        &publisher,
    ))));

    runtime.register_host(crate::desktop_data_store::host());

    // winit delivers no drops on Wayland: this takes them from the
    // compositor for the window registered with `istmo-window`. On X11,
    // Windows and macOS it stays idle and Freya's `on_file_drop` does it.
    let drops = istmo_dnd::register_desktop(&runtime);
    if let Err(err) = drops.follow_registry(istmo_window::WindowRegistry::global()) {
        tracing::warn!("drop backend unavailable: {err}");
    }
    let _ = DROP_PUBLISHER.set(drops);

    let picker = DesktopFilePicker::new();
    picker.install_release_hook(&runtime);
    runtime.register_host(FilePickerHost::new(picker));

    runtime.register_host(istmo_camera::CameraHost::new(
        istmo_camera::DesktopCameraFactory,
    ));
    runtime.register_host(istmo_opener::OpenerHost::new(
        // Folders open as `file://` URLs; the rest keeps the default list.
        istmo_opener::DesktopOpener::with_policy(
            istmo_opener::SchemePolicy::default().allow("file"),
        ),
    ));
    runtime.register_host(istmo_installer::InstallerHost::new(
        istmo_installer::DesktopInstaller,
    ));

    match istmo_share::DesktopShare::with_global_registry() {
        Ok(share) => runtime.register_host(istmo_share::ShareHost::new(share)),
        Err(err) => tracing::warn!("share backend unavailable: {err}"),
    }

    sample_system_info(&runtime);

    log_storage_paths();

    drain(outbound);

    Ok(Some(documents))
}

/// The runtime of a process that only runs actions, without a window: the
/// library and the language, and nothing that belongs to a screen.
///
/// # Errors
///
/// When the runtime does not start.
#[sismo::function("desktop::install_without_window")]
pub(crate) fn install_without_window() -> Result<(), istmo::IstmoError> {
    let RuntimeInit { runtime, outbound } = Runtime::init(RuntimeConfig::inline())?;
    runtime.register_host(crate::desktop_data_store::host());
    sample_system_info(&runtime);
    drain(outbound);
    Ok(())
}

/// One sample before the settings load, so the interface language can
/// follow the desktop locale from the start.
fn sample_system_info(runtime: &Arc<Runtime>) {
    match istmo_plugins::system_info::SystemInfoPublisher::install(runtime) {
        Ok(mut system_info) => system_info.tick(),
        Err(err) => tracing::warn!("system info unavailable: {err}"),
    }
}

/// Local-hosted plugin calls short-circuit into `dispatch_inbound`, so
/// outbound only carries fire-and-forget frames the app doesn't emit
/// today. Drain defensively so a full channel never stalls dispatch.
fn drain<T: Send + 'static>(outbound: flume::Receiver<T>) {
    std::thread::spawn(move || while outbound.recv().is_ok() {});
}

/// Dump the resolved on-disk locations to stdout + tracing so we can
/// find the persisted state without guessing. Runs once at boot.
///
/// The `istmo::path::data_dir` root is derived from
/// `ISTMO_APP_BUNDLE_ID` (baked by the app-side `istmo-build::emit`)
/// with a `CARGO_PKG_NAME` fallback that resolves to `istmo-core`
/// when the env var is not visible during path-crate compilation —
/// which is why the folder may currently read `istmo-core` instead
/// of `notinplus`. Logging the effective path avoids the mystery.
#[sismo::function("desktop::log_storage_paths")]
fn log_storage_paths() {
    let data_root = crate::paths::data_dir();
    let library_root = crate::library::bodies::root_dir();
    let data_store_file = data_root
        .join("data_store")
        .join(format!("{}.bin", crate::library::index::NAMESPACE));

    tracing::info!("istmo data_dir       : {}", data_root.display());
    tracing::info!("library docs / pdfs  : {}", library_root.display());
    tracing::info!("library index blob   : {}", data_store_file.display());
    println!("[notinplus] data_dir       : {}", data_root.display());
    println!("[notinplus] library bodies : {}", library_root.display());
    println!("[notinplus] index blob     : {}", data_store_file.display());
}
