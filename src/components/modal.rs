//! Shim — `Modal` + friends moved to `notin-ui-kit`.
//!
//! The host adds a thin wrapper installing the shell's safe-area insets and
//! pen-mask sink into `ModalChrome` context so modals inside the main app
//! behave identically while plugin-opened modals get the bare backdrop + card
//! by default.

use freya::prelude::*;

use notin_ui_kit::Gutters;
pub use notin_ui_kit::{Modal, ModalChrome, ModalController, ModalPlacement, ModalPortal};

use crate::hooks::use_safe_area_insets;
use crate::ui_mask::{UiRegion, publish_mask, set as set_mask};

/// Install the host's `ModalChrome` context so descendant modals pick
/// up the safe-area insets + the shell's pen-mask sink. Call once near
/// the app root (e.g. inside the modal portal mount).
#[sismo::function("ui::provide_host_modal_chrome")]
pub fn provide_host_modal_chrome() {
    let insets = use_safe_area_insets();
    let gutters = use_memo(move || {
        let edges = *insets.read();
        Gutters {
            top: edges.top,
            right: edges.right,
            bottom: edges.bottom,
            left: edges.left,
        }
    });
    use_provide_context(move || ModalChrome {
        gutters: Some(gutters),
        ..masking()
    });
}

/// Keeps presses off the canvas while a modal is up.
pub(crate) fn masking() -> ModalChrome {
    ModalChrome {
        gutters: None,
        on_sized: Some(Callback::new(|area: Area| {
            publish_mask(UiRegion::Modal, area);
        })),
        on_dismiss: Some(Callback::new(|()| {
            // The one under it, or the one that took its place, still
            // covers the window.
            if ModalController::get().depth() == 0 {
                set_mask(UiRegion::Modal, None);
            }
        })),
    }
}
