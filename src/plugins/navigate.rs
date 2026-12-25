//! Opening references: chips, search results, outline rows and marks
//! all end here.

use notin_i18n::tr;
use notin_plugin::bookmark::SourceRef;
use notin_plugin::payload::Payload;
use notin_plugin::services::Placement;
use notin_ui_kit::{Toast, ToastTone, Toasts};

use super::builtin::canvas::{self, CanvasAnchor};
use super::content::doc_id;
use crate::library::{ItemId, TabTarget};
use crate::space::OpenHint;

fn hint(placement: Placement) -> OpenHint {
    match placement {
        Placement::Here => OpenHint::Focused,
        Placement::Beside => OpenHint::Beside,
        Placement::Preferred => {
            let beside = crate::settings::SettingsStore::try_get()
                .is_none_or(|s| s.read().notes.open_refs_beside);
            if beside {
                OpenHint::Beside
            } else {
                OpenHint::Focused
            }
        }
    }
}

#[sismo::function("plugins::navigate_missing")]
fn missing(text: String) {
    Toasts::get().show(Toast::new(text).tone(ToastTone::Error));
}

/// Say that the point or zone something led to is not in its canvas.
pub(crate) fn place_missing() {
    missing(tr!("plugins-navigate-bookmark-gone"));
}

/// Open `target` with `placement`.
#[sismo::function("plugins::navigate_open")]
pub fn open(target: &SourceRef, placement: Placement) {
    match target {
        SourceRef::External { url } => crate::external::open_url(url),
        SourceRef::Canvas { bookmark } => {
            let Some(doc) = super::builtin::canvas_kind().doc_of_bookmark(bookmark.0) else {
                place_missing();
                return;
            };
            let anchor = CanvasAnchor {
                bookmark: Some(bookmark.0),
                layer: None,
            };
            open_at(
                canvas::KIND,
                ItemId(doc.0),
                &anchor.to_bytes(),
                hint(placement),
            );
        }
        SourceRef::Plugin {
            plugin_id,
            item,
            anchor,
            ..
        } => {
            open_plugin_ref(
                plugin_id.clone(),
                ItemId(*item),
                anchor.clone(),
                hint(placement),
            );
        }
    }
}

#[sismo::function("plugins::navigate_open_plugin_ref")]
fn open_plugin_ref(kind_id: String, item: ItemId, anchor: Vec<u8>, hint: OpenHint) {
    let Some(kind) = super::kind(&kind_id) else {
        missing(tr!("plugins-navigate-needs-plugin"));
        return;
    };
    let shared = kind.info().shared_refs;
    freya::prelude::spawn_in_window(traced!("task::plugins::open_ref", async move {
        let Ok(handle) = crate::library::shared().await else {
            return;
        };
        let target = {
            let lib = handle.lock().await;
            let live = |id: ItemId| lib.item(id).is_some_and(|i| i.trashed.is_none());
            if live(item) {
                Some(item)
            } else if shared {
                lib.live_items()
                    .filter(|i| i.kind.is(&kind_id))
                    .max_by_key(|i| i.updated_at)
                    .map(|i| i.id)
            } else {
                None
            }
        };
        match target {
            Some(doc) => open_at(&kind_id, doc, &anchor, hint),
            None => missing(tr!("plugins-navigate-document-gone")),
        }
    }));
}

#[sismo::function("plugins::navigate_open_at")]
fn open_at(kind: &str, doc: ItemId, anchor: &[u8], hint: OpenHint) {
    super::host::shell().queue_jump(kind, doc_id(doc), anchor);
    crate::space::open(TabTarget::Item(doc), hint);
}
