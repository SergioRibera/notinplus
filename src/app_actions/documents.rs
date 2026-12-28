//! Showing documents, and files in and out.

use std::process::Command;

use istmo_app_actions::{Access, ActionError, ActionFile, Reply};
use notin_plugin::UserMessage as _;
use notin_plugin::catalog::CatalogEntry;
use notin_plugin::config::{ConfigFieldKind, ConfigValue};
use notin_plugin::kind::{ExportFile, ExportValues};

use super::access::{Part, Shelf};
use super::window::Edit;
use super::{Created, ExportDocument, Exported, Format, ImportFile, failed};
use crate::deep_link::AppLink;
use crate::flows::create::{import_entry, import_quietly};
use crate::library::{Item, bodies};
use crate::plugins::content;

/// Largest file to import.
const LARGEST: u64 = 512 << 20;

/// Opens the document in the app. A client that may not read it learns
/// nothing from it, so nobody is asked.
pub(super) fn open(shelf: &Shelf<'_>, id: &str) -> Result<(), ActionError> {
    let item = shelf.exists(id)?;
    let app = std::env::current_exe().map_err(|err| failed(&err))?;
    // A second launch hands the link to the window that is open, and brings
    // it forward; without one, it becomes the window.
    let mut launch = Command::new(app);
    launch.arg(AppLink::Open(item).to_url());
    if let Some(token) = shelf.context().activation_token() {
        launch.env("XDG_ACTIVATION_TOKEN", token);
    }
    let mut app = launch.spawn().map_err(|err| failed(&err))?;
    let waiting = std::thread::Builder::new()
        .name("notein-opened".to_owned())
        .spawn(move || app.wait());
    if let Err(err) = waiting {
        tracing::warn!("waiting for the window: {err}");
    }
    Ok(())
}

/// What `item` exports to in `format`, with the other options of its kind as
/// `options` or as they are at first.
pub(super) fn export_as(
    item: &Item,
    format: Option<&str>,
    options: &[(&str, String)],
) -> Result<Vec<ExportFile>, ActionError> {
    let kind = crate::plugins::kind(&item.kind.plugin_id)
        .filter(|kind| kind.exports())
        .ok_or_else(|| {
            ActionError::InvalidArguments("documents of this kind are not exported".to_owned())
        })?;
    let bytes = content::read(item.id, &item.kind.plugin_id).unwrap_or_default();
    let attachment = kind
        .info()
        .attachment
        .and_then(|_| bodies::read_pdf(item.id).ok());
    let meta = content::meta(item);
    let fields = kind.export_fields(meta, &bytes, attachment.as_deref());
    let mut values = ExportValues::defaults(&fields);
    if let Some(format) = format {
        let known = fields.iter().any(|field| {
            field.key == "format"
                && matches!(&field.kind, ConfigFieldKind::Enum { options }
                    if options.iter().any(|option| option.value == format))
        });
        if !known {
            return Err(ActionError::InvalidArguments(
                "documents of this kind are not exported to that format".to_owned(),
            ));
        }
    }
    let chosen = format
        .map(|format| ("format", format.to_owned()))
        .into_iter()
        .chain(options.iter().cloned());
    for (key, value) in chosen {
        if let Some((_, slot)) = values.0.iter_mut().find(|(known, _)| known == key) {
            *slot = ConfigValue::String(value);
        }
    }
    kind.export_with(meta, &bytes, attachment.as_deref(), &values)
        .map_err(|err| ActionError::Failed(err.user_message()))
}

/// `files` as they are handed over, named after `item`.
pub(super) fn named_files(
    item: &Item,
    files: Vec<ExportFile>,
) -> Result<Vec<ActionFile>, ActionError> {
    let name = crate::readable::file_name(&item.name);
    files
        .into_iter()
        .map(|file| {
            let name = if file.tag.is_empty() {
                format!("{name}.{}", file.extension)
            } else {
                format!("{name} {}.{}", file.tag, file.extension)
            };
            ActionFile::from_bytes(name, file.mime, &file.bytes).map_err(|err| failed(&err))
        })
        .collect()
}

pub(super) async fn export(
    shelf: &Shelf<'_>,
    input: &ExportDocument,
) -> Result<Reply<Exported>, ActionError> {
    let item = shelf.document(&input.document, Access::Read).await?;
    let format = input.format.as_ref().map(|format| match format {
        Format::Pdf => "pdf",
        Format::Png => "png",
        Format::Markdown => "md",
    });
    let files = named_files(item, export_as(item, format, &[])?)?;
    let exported = Exported {
        files: files.iter().map(|file| file.name().to_owned()).collect(),
    };
    Ok(files
        .into_iter()
        .fold(Reply::from(exported), Reply::with_file))
}

/// The name of `file` with an extension, and what imports it. Clients may
/// name a file as they like, and then its type tells.
fn importer(file: &ActionFile) -> Result<(String, CatalogEntry), ActionError> {
    let extension = match file.media_type() {
        "application/pdf" => Some("pdf"),
        "text/markdown" | "text/x-markdown" => Some("md"),
        "text/plain" => Some("txt"),
        _ => None,
    };
    let named = file.name().to_owned();
    let typed = extension.map(|extension| format!("{named}.{extension}"));
    [Some(named), typed]
        .into_iter()
        .flatten()
        .find_map(|name| Some((import_entry(&name)?, name)))
        .map(|(entry, name)| (name, entry))
        .ok_or_else(|| {
            ActionError::InvalidArguments(format!(
                "files like “{}” are not imported; its name should say what it is, as in report.pdf",
                file.name()
            ))
        })
}

pub(super) async fn import(
    shelf: &Shelf<'_>,
    mut input: ImportFile,
) -> Result<Created, ActionError> {
    let (name, entry) = importer(&input.file)?;
    let folder = shelf.destination(input.folder.as_deref()).await?;
    let bytes = input.file.read(LARGEST).map_err(|err| failed(&err))?;
    shelf.context().check()?;
    let picked = crate::files::Picked { name, bytes };
    let item = import_quietly(&entry, folder, &picked)
        .await
        .map_err(ActionError::Failed)?;
    shelf.give(Part::Document(item)).await?;
    super::window::tell(Edit::Created {
        item,
        name: picked.name,
        client: shelf.context().client().name.clone(),
    });
    Ok(Created {
        id: item.to_string(),
    })
}
