//! "Exportar como…": one document, or a map, as a file with the options
//! it has.
//!
//! [`ExportSheet`] asks for a name and the options, and saves what they
//! make. For a document, its kind describes the options as settings
//! fields ([`DocumentKind::export_fields`]) and the sheet renders them with the
//! same form the plugin settings use, so a plugin gets the full choice of
//! options without drawing anything. The chosen values go back to the
//! kind ([`DocumentKind::export_with`]); one file is saved as is, several
//! are zipped. The bulk exports (bundle, readable zip) are untouched.
//!
//! [`DocumentKind::export_fields`]: notin_plugin::DocumentKind::export_fields
//! [`DocumentKind::export_with`]: notin_plugin::DocumentKind::export_with

use std::io::{Cursor, Write};
use std::sync::{Arc, Mutex};

use freya::prelude::*;
use notin_i18n::tr;
use notin_plugin::config::{ConfigError, ConfigField, ConfigSchema, ConfigValue};
use notin_plugin::kind::{ExportFile, ExportValues};
use notin_plugin::plugin::PluginSettings;
use notin_plugin::{ErasedKind, UserMessage};
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Button, ModalController, Sheet, SheetFooter, TextField, Toast, ToastTone, Toasts,
};

use crate::library::{Item, ItemId, bodies};
use crate::plugins::content;
use crate::references::kind_color;

/// The options a sheet shows for the values it holds.
type Fields = Box<dyn Fn(&ExportValues) -> Vec<ConfigField> + Send + Sync>;
/// Makes the files, away from the UI thread.
pub(crate) type Render = Box<dyn FnOnce() -> Result<Vec<ExportFile>, String> + Send>;

/// The values of the export sheet, held the way the settings form reads
/// and writes them.
struct SheetValues {
    fields: Fields,
    values: Mutex<ExportValues>,
    /// Tells the sheet that a value changed.
    changed: flume::Sender<()>,
    changes: flume::Receiver<()>,
}

impl SheetValues {
    fn new(fields: Fields, values: Option<ExportValues>) -> Self {
        let values =
            values.unwrap_or_else(|| ExportValues::defaults(&fields(&ExportValues::default())));
        let (tell, changes) = flume::bounded(1);
        Self {
            values: Mutex::new(values),
            fields,
            changed: tell,
            changes,
        }
    }

    fn snapshot(&self) -> ExportValues {
        self.values
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn fields(&self) -> Vec<ConfigField> {
        (self.fields)(&self.snapshot())
    }
}

impl PluginSettings for SheetValues {
    fn schema(&self) -> ConfigSchema {
        ConfigSchema {
            version: 0,
            fields: self.fields(),
        }
    }

    fn get(&self, key: &str) -> Option<ConfigValue> {
        self.snapshot().get(key).cloned()
    }

    fn set(&self, key: &str, value: ConfigValue) -> Result<(), ConfigError> {
        if !self.fields().iter().any(|field| field.key == key) {
            return Err(ConfigError::UnknownKey(key.to_owned()));
        }
        {
            let mut values = self
                .values
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match values.0.iter_mut().find(|(k, _)| k == key) {
                Some((_, slot)) => *slot = value,
                None => values.0.push((key.to_owned(), value)),
            }
        }
        // Full means that nobody has looked since the last change.
        let _ = self.changed.try_send(());
        Ok(())
    }
}

/// What an open sheet has now: the name of the file and its options.
#[derive(Clone)]
pub(crate) struct Chosen {
    values: Arc<SheetValues>,
    name: State<String>,
}

impl PartialEq for Chosen {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.values, &other.values)
    }
}

impl std::fmt::Debug for Chosen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Chosen")
            .field("values", &self.values.snapshot())
            .finish_non_exhaustive()
    }
}

impl Chosen {
    /// To open a sheet later as this one is.
    pub(crate) fn keep(&self) -> Kept {
        Kept {
            values: self.values.snapshot(),
            name: self.name.peek().clone(),
        }
    }

    /// The options now; the caller renders again when they change.
    pub(crate) fn use_values(&self) -> ExportValues {
        let mut now = use_state(|| self.values.snapshot());
        let values = Arc::clone(&self.values);
        use_hook(move || {
            spawn(traced!("task::flows::export_options", async move {
                while values.changes.recv_async().await.is_ok() {
                    now.set_if_modified(values.snapshot());
                }
            }));
        });
        now.read().clone()
    }
}

/// How a sheet was left.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Kept {
    pub(crate) values: ExportValues,
    pub(crate) name: String,
}

/// A sheet that turns something into files.
pub(crate) struct ExportSheet {
    chosen: Chosen,
    icon: Bytes,
    color: Color,
    above: Option<Element>,
    below: Option<Element>,
    over: bool,
}

impl std::fmt::Debug for ExportSheet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExportSheet")
            .field("chosen", &self.chosen)
            .finish_non_exhaustive()
    }
}

impl ExportSheet {
    /// A sheet that starts as `kept`, or with `name` and every option as
    /// `fields` has it.
    pub(crate) fn new(
        name: String,
        (icon, color): (Bytes, Color),
        fields: impl Fn(&ExportValues) -> Vec<ConfigField> + Send + Sync + 'static,
        kept: Option<Kept>,
    ) -> Self {
        let (name, values) = kept.map_or((name, None), |kept| (kept.name, Some(kept.values)));
        Self {
            chosen: Chosen {
                values: Arc::new(SheetValues::new(Box::new(fields), values)),
                name: State::create_in_scope(name, ScopeId::ROOT),
            },
            icon,
            color,
            above: None,
            below: None,
            over: false,
        }
    }

    pub(crate) fn chosen(&self) -> Chosen {
        self.chosen.clone()
    }

    /// Something between the name and the options.
    pub(crate) fn above(mut self, element: impl IntoElement) -> Self {
        self.above = Some(element.into_element());
        self
    }

    /// Something after the options.
    pub(crate) fn below(mut self, element: impl IntoElement) -> Self {
        self.below = Some(element.into_element());
        self
    }

    /// Show it over the screen it was asked for from, which is in a
    /// modal itself, instead of taking its place.
    pub(crate) const fn over(mut self) -> Self {
        self.over = true;
        self
    }

    /// Show it. `render` is asked for what makes the files once the
    /// user saves.
    #[sismo::function("flows::export_sheet")]
    pub(crate) fn open(self, render: impl Fn(ExportValues) -> Render + 'static) {
        let chosen = self.chosen.clone();
        let over = self.over;
        let footer = SheetFooter::new([
            Button::new(tr!("common-cancel"))
                .ghost()
                .on_press(|_| ModalController::get().close())
                .into_element(),
            Button::new(tr!("export-save"))
                .primary()
                .on_press(move |_| {
                    let Kept { values, name } = chosen.keep();
                    ModalController::get().close();
                    run(render(values), name.trim().to_owned(), over);
                })
                .into_element(),
        ]);
        let mut sheet = Sheet::titled(tr!("export-title"))
            .kind(self.icon, self.color)
            .child(TextField::new(self.chosen.name).label(tr!("export-name")));
        if let Some(above) = self.above {
            sheet = sheet.child(above);
        }
        sheet = sheet.child(crate::screens::settings::schema::SchemaForm {
            plugin: None,
            settings: self.chosen.values as Arc<dyn PluginSettings>,
        });
        if let Some(below) = self.below {
            sheet = sheet.child(below);
        }
        let sheet = sheet.footer(footer);
        if over {
            sheet.push();
        } else {
            sheet.open();
        }
    }
}

/// Open the export sheet of `item`.
#[sismo::function("flows::export_as")]
pub fn export_as(item: ItemId) {
    spawn_in_window(traced!("task::flows::export_as", async move {
        let Ok(handle) = crate::library::shared().await else {
            return;
        };
        let Some(found) = handle.lock().await.item(item).cloned() else {
            return;
        };
        let Some(kind) = crate::plugins::kind(&found.kind.plugin_id) else {
            return;
        };
        if !kind.exports() {
            Toasts::get().show(Toast::new(tr!("export-unsupported")));
            return;
        }
        let content = content::read(item, &found.kind.plugin_id).unwrap_or_default();
        let attachment = kind
            .info()
            .attachment
            .and_then(|_| bodies::read_pdf(item).ok());
        let fields = kind.export_fields(content::meta(&found), &content, attachment.as_deref());
        open_sheet(found, kind, content, attachment, fields);
    }));
}

fn open_sheet(
    item: Item,
    kind: Arc<dyn ErasedKind>,
    content: Vec<u8>,
    attachment: Option<Vec<u8>>,
    fields: Vec<ConfigField>,
) {
    let info = kind.info();
    let look = (info.icon.clone(), kind_color(&palette(), info.color));
    ExportSheet::new(item.name.clone(), look, move |_| fields.clone(), None).open(move |values| {
        let (item, kind) = (item.clone(), Arc::clone(&kind));
        let (content, attachment) = (content.clone(), attachment.clone());
        Box::new(move || {
            kind.export_with(
                content::meta(&item),
                &content,
                attachment.as_deref(),
                &values,
            )
            .map_err(|err| err.user_message())
        })
    });
}

/// The file the sheet produces: one as is, several zipped.
struct Produced {
    extension: String,
    mime: String,
    bytes: Vec<u8>,
}

/// Render off the UI thread, then ask where to save.
#[sismo::function("flows::export_run")]
fn run(render: Render, name: String, over: bool) {
    let name = if name.is_empty() {
        tr!("common-untitled")
    } else {
        name
    };
    spawn_in_window(traced!("task::flows::export_run", async move {
        let (tx, rx) = flume::bounded(1);
        let worker_name = name.clone();
        std::thread::spawn(move || {
            sismo::scope!("flows::export_render");
            let _ = tx.send(render().and_then(|files| {
                bundle(&worker_name, files).ok_or_else(|| tr!("export-nothing"))
            }));
        });
        let produced = match rx.recv_async().await {
            Ok(Ok(produced)) => produced,
            Ok(Err(reason)) => {
                let text = tr!("errors-headline-detail", "headline" => tr!("export-failed"), "detail" => reason);
                Toasts::get().show(Toast::new(text).tone(ToastTone::Error));
                return;
            }
            Err(_) => return,
        };
        let Produced {
            extension,
            mime,
            bytes,
        } = produced;
        let suggested = format!("{name}.{extension}");
        match crate::files::save(&tr!("export-title"), &suggested, &mime, &extension, &bytes).await
        {
            Ok(Some(saved)) => super::transfer::done_sheet(saved, bytes, mime, over),
            Ok(None) => {}
            Err(err) => {
                tracing::error!("export as: {err}");
                let text = tr!("errors-headline-detail", "headline" => tr!("export-failed"), "detail" => err.user_message());
                Toasts::get().show(Toast::new(text).tone(ToastTone::Error));
            }
        }
    }));
}

/// One file as is; several as a zip named after the document, each file
/// `<name>-<tag>.<ext>`.
#[sismo::function("flows::export_bundle")]
fn bundle(name: &str, mut files: Vec<ExportFile>) -> Option<Produced> {
    match files.len() {
        0 => None,
        1 => {
            let file = files.remove(0);
            Some(Produced {
                extension: file.extension.into_owned(),
                mime: file.mime.into_owned(),
                bytes: file.bytes,
            })
        }
        _ => {
            let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            for (index, file) in files.iter().enumerate() {
                let tag = if file.tag.is_empty() {
                    (index + 1).to_string()
                } else {
                    file.tag.clone()
                };
                let path = format!("{name}-{tag}.{}", file.extension);
                zip.start_file(path, options).ok()?;
                zip.write_all(&file.bytes).ok()?;
            }
            Some(Produced {
                extension: "zip".into(),
                mime: "application/zip".into(),
                bytes: zip.finish().ok()?.into_inner(),
            })
        }
    }
}
