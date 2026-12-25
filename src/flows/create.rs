//! Creating: the create menu (four tiles chosen by use plus a short
//! list), and what each entry does until the new document is open.

use std::sync::{Mutex, OnceLock, PoisonError};

use freya::prelude::*;
use notin_i18n::tr;
use notin_plugin::UserMessage;
use notin_plugin::catalog::CatalogEntry;
use notin_plugin::create::{CreationFlow, CreationRequest, ImportedFile};
use notin_ui_kit::TapExt;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Action, ActionEntry, ActionList, Button, Group, Icon, ListRow, ModalController, Popover,
    PopoverAlign, PopoverSide, ProgressBar, Sheet, SheetFooter, Text, TextRole, Toast, ToastTone,
    Toasts, tokens, width_class,
};

use super::forms::{self, FormSpec, FormValues};
use crate::creation::{TILES, UsageLog};
use crate::library::{BackgroundStyle, DocKind, FolderId, ItemId, TabTarget};
use crate::persist::Persisted;
use crate::plugins::content;
use crate::references::kind_color;
use crate::settings::EntryKey;
use crate::space::OpenHint;

/// Where a creation lands and what it may take along.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Context {
    pub folder: FolderId,
    /// Documents selected in Home (a new folder can take them).
    pub selection: Vec<ItemId>,
    /// Folders selected in Home, taken along like the documents.
    pub folders: Vec<FolderId>,
    /// The menu opens from the collections: a new one comes first.
    pub collections: bool,
}

impl Context {
    /// Everything selected, documents and folders.
    #[must_use]
    pub const fn selected(&self) -> usize {
        self.selection.len() + self.folders.len()
    }
}

fn key(entry: &CatalogEntry) -> EntryKey {
    EntryKey::new(entry.plugin.clone(), entry.entry.id.to_string())
}

/// Ranked entries in starting order: starters first by rank, then the
/// rest in catalog order.
#[sismo::function("flows::ranked_entries")]
fn ranked_entries() -> Vec<CatalogEntry> {
    let mut entries: Vec<CatalogEntry> = crate::plugins::catalog()
        .entries()
        .into_iter()
        .filter(|e| e.entry.ranked)
        .collect();
    entries.sort_by_key(|e| e.entry.starter_rank.unwrap_or(u8::MAX));
    entries
}

static SESSION_TILES: OnceLock<Mutex<Vec<EntryKey>>> = OnceLock::new();

/// The four tiles of this session, chosen once when the app opens.
#[sismo::function("flows::session_tiles")]
fn session_tiles() -> Vec<EntryKey> {
    SESSION_TILES
        .get_or_init(|| {
            let available: Vec<EntryKey> = ranked_entries().iter().map(key).collect();
            let mut log = UsageLog::load();
            let tiles = log.choose_tiles(&available, crate::format::now());
            if let Err(err) = log.save() {
                tracing::warn!("usage log: {err}");
            }
            Mutex::new(tiles)
        })
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

#[sismo::function("flows::record_use")]
fn record_use(entry: &CatalogEntry) {
    let mut log = UsageLog::load();
    log.record(key(entry), crate::format::now());
    if let Err(err) = log.save() {
        tracing::warn!("usage log: {err}");
    }
}

/// The tiles and whether the log is still in its starting state.
#[sismo::function("flows::tiles")]
fn tiles() -> (Vec<CatalogEntry>, bool) {
    let entries = ranked_entries();
    let wanted = session_tiles();
    let mut tiles: Vec<CatalogEntry> = wanted
        .iter()
        .filter_map(|k| entries.iter().find(|e| key(e) == *k).cloned())
        .collect();
    for extra in &entries {
        if tiles.len() >= TILES {
            break;
        }
        if !tiles.iter().any(|t| key(t) == key(extra)) {
            tiles.push(extra.clone());
        }
    }
    (tiles, UsageLog::load().is_cold())
}

/// Open the create menu from the keyboard (Ctrl+N): near the top centre.
#[sismo::function("flows::open_menu_from_keyboard")]
pub fn open_menu_from_keyboard(context: Context) {
    let size = *Platform::get().current_window().root_size.read();
    open_menu(
        Area::new((size.width / 2.0, 80.0).into(), (1.0, 1.0).into()),
        context,
    );
}

/// Open the create menu hanging from `anchor` (the + button).
#[sismo::function("flows::open_menu")]
pub fn open_menu(anchor: Area, context: Context) {
    let body = Menu { context };
    if width_class().is_compact() {
        Sheet::titled(tr!("flows-create-title")).child(body).open();
    } else {
        Popover::new(anchor, body)
            .width(440.0)
            .side(PopoverSide::Above)
            .align(PopoverAlign::End)
            .estimated_height(470.0)
            .open();
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Menu {
    context: Context,
}

/// "What you create most" (or "To get started" before there is history).
fn tiles_heading(cold: bool) -> Rect {
    let p = palette();
    rect()
        .width(Size::fill())
        .horizontal()
        .cross_align(Alignment::Center)
        .content(Content::Flex)
        .spacing(6.0)
        .padding((0.0, 4.0))
        .child(
            Icon::new(freya::icons::lucide::sparkles())
                .size(14.0)
                .color(p.t3),
        )
        .child(
            Text::new(if cold {
                tr!("flows-create-starters")
            } else {
                tr!("flows-create-frequent")
            })
            .role(TextRole::Label)
            .fill(),
        )
        .child(Text::new(tr!("flows-create-self-sorting")).role(TextRole::Meta))
}

impl Menu {
    /// The frequent entries as tiles, two per row.
    #[sismo::function("flows::tile_rows")]
    fn tile_rows(&self, tiles: &[CatalogEntry]) -> Vec<Element> {
        tiles
            .chunks(2)
            .map(|pair| {
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::Flex)
                    .spacing(8.0)
                    .children(pair.iter().map(|entry| {
                        Tile {
                            entry: entry.clone(),
                            context: self.context.clone(),
                        }
                        .into_element()
                    }))
                    .into_element()
            })
            .collect()
    }

    /// Folder, every other entry, New desk and Import….
    #[sismo::function("flows::menu_list")]
    fn list(&self, others: Vec<CatalogEntry>, imports: Vec<CatalogEntry>) -> Vec<ActionEntry> {
        use freya::icons::lucide;
        let p = palette();
        let context = &self.context;
        let mut list = vec![ActionEntry::Item(
            Action::new(
                if context.selected() == 0 {
                    tr!("flows-create-folder")
                } else {
                    tr!("flows-create-folder-with", "count" => context.selected())
                },
                {
                    let context = context.clone();
                    EventHandler::new(move |()| {
                        ModalController::get().close();
                        new_folder(context.clone());
                    })
                },
            )
            .icon(lucide::folder())
            .kind_color(p.kinds.folder),
        )];
        list.extend(others.into_iter().map(|entry| {
            let info = entry.entry.clone();
            let context = context.clone();
            ActionEntry::Item(
                Action::new(
                    info.label.clone(),
                    EventHandler::new(move |()| {
                        ModalController::get().close();
                        run(entry.clone(), context.clone());
                    }),
                )
                .subtitle(info.subtitle.clone())
                .icon(info.icon.clone())
                .kind_color(kind_color(&p, info.color)),
            )
        }));
        list.push(ActionEntry::Item(
            Action::new(
                tr!("flows-create-new-desk"),
                EventHandler::new(|()| {
                    ModalController::get().close();
                    new_mesa();
                }),
            )
            .icon(lucide::layout_grid())
            .kind_color(p.highlighters[2]),
        ));
        let import_names: Vec<String> = imports
            .iter()
            .map(|e| e.entry.label.to_string())
            .chain(std::iter::once(tr!("flows-create-bundle")))
            .collect();
        let context = context.clone();
        list.push(ActionEntry::Item(
            Action::new(
                tr!("flows-create-import-menu"),
                EventHandler::new(move |()| import_submenu(&imports, &context)),
            )
            .subtitle(import_names.join(" · "))
            .icon(lucide::file_up())
            .submenu(),
        ));
        list
    }
}

impl Component for Menu {
    #[sismo::function("flows::menu")]
    fn render(&self) -> impl IntoElement {
        let (mut tiles, cold) = tiles();
        let entries = crate::plugins::catalog().entries();
        if self.context.collections
            && let Some(entry) = entries.iter().find(|e| e.kind == crate::collections::KIND)
        {
            tiles.retain(|tile| key(tile) != key(entry));
            tiles.insert(0, entry.clone());
            tiles.truncate(TILES);
        }
        let rest: Vec<CatalogEntry> = entries
            .into_iter()
            .filter(|e| !tiles.iter().any(|t| key(t) == key(e)))
            .collect();
        let (imports, others): (Vec<_>, Vec<_>) = rest
            .into_iter()
            .partition(|e| matches!(e.entry.flow, CreationFlow::Import { .. }));
        rect()
            .width(Size::fill())
            .padding(if width_class().is_compact() {
                0.0
            } else {
                12.0
            })
            .spacing(10.0)
            .child(tiles_heading(cold))
            .children(self.tile_rows(&tiles))
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::px(1.0))
                    .background(palette().line),
            )
            .child(ActionList::new(self.list(others, imports)))
    }
}

#[sismo::function("flows::import_submenu")]
fn import_submenu(imports: &[CatalogEntry], context: &Context) {
    use freya::icons::lucide;
    let p = palette();
    let mut entries: Vec<ActionEntry> = imports
        .iter()
        .map(|entry| {
            let (entry, info) = (entry.clone(), entry.entry.clone());
            let context = context.clone();
            ActionEntry::Item(
                Action::new(
                    info.label.clone(),
                    EventHandler::new(move |()| {
                        ModalController::get().close();
                        run(entry.clone(), context.clone());
                    }),
                )
                .subtitle(info.subtitle.clone())
                .icon(info.icon.clone())
                .kind_color(kind_color(&p, info.color)),
            )
        })
        .collect();
    entries.push(ActionEntry::Item(
        Action::new(
            tr!("flows-create-bundle"),
            EventHandler::new(|()| {
                ModalController::get().close();
                super::transfer::import();
            }),
        )
        .subtitle(tr!("flows-create-bundle-hint"))
        .icon(lucide::package()),
    ));
    Sheet::titled(tr!("flows-create-import"))
        .on_back(|()| ModalController::get().close())
        .child(ActionList::new(entries))
        .push();
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Tile {
    entry: CatalogEntry,
    context: Context,
}

impl Component for Tile {
    #[sismo::function("flows::tile")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let mut hover = use_state(|| false);
        let info = &self.entry.entry;
        let color = kind_color(&p, info.color);
        let entry = self.entry.clone();
        let context = self.context.clone();
        rect()
            .width(Size::flex(1.0))
            .height(Size::px(if width_class().is_compact() {
                92.0
            } else {
                96.0
            }))
            .padding((12.0, 14.0))
            .corner_radius(tokens::radius::LG)
            .background(color.with_a(if hover() { 60 } else { 41 }))
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(info.label.to_string())
            .on_pointer_enter(move |e: Event<PointerEventData>| {
                hover.set(notin_ui_kit::is_mouse(&e));
            })
            .on_pointer_leave(move |_| hover.set(false))
            .on_tap(move |_| {
                ModalController::get().close();
                run(entry.clone(), context.clone());
            })
            .spacing(4.0)
            .main_align(Alignment::End)
            .child(Icon::new(info.icon.clone()).size(22.0).color(color))
            .child(
                label()
                    .text(info.label.clone())
                    .font_size(tokens::text::BODY_LG)
                    .font_weight(FontWeight::BOLD)
                    .color(p.t1),
            )
            .child(
                label()
                    .text(info.subtitle.clone())
                    .font_size(tokens::text::LABEL)
                    .color(p.t2)
                    .max_lines(1),
            )
    }
}

/// Run `entry`: show what its flow needs, then create and open.
#[sismo::function("flows::run")]
pub fn run(entry: CatalogEntry, context: Context) {
    let kind_id = entry.kind.clone();
    match entry.entry.flow.clone() {
        CreationFlow::Launch => {
            record_use(&entry);
            if let Some(kind) = crate::plugins::kind(&kind_id) {
                kind.launch(&entry.entry.id);
            }
        }
        CreationFlow::Direct | CreationFlow::Custom => create(entry, context, Request::default()),
        CreationFlow::Form => form(entry, context, None),
        CreationFlow::Choose {
            title,
            options,
            more,
            named,
        } => {
            choose(&entry, &context, title.to_string(), options, more, named);
        }
        CreationFlow::Import {
            title,
            extensions,
            mime_types,
        } => {
            spawn_in_window(traced!("task::flows::create_menu", async move {
                let extensions: Vec<&str> = extensions.iter().map(AsRef::as_ref).collect();
                let mimes: Vec<&str> = mime_types.iter().map(AsRef::as_ref).collect();
                match crate::files::pick(&title, &extensions, &mimes).await {
                    Ok(Some(picked)) => import_sheet(entry, context, picked, Landing::Open, None),
                    Ok(None) => {}
                    Err(err) => {
                        tracing::error!("pick: {err}");
                        Toasts::get().show(
                            Toast::new(tr!("errors-headline-detail", "headline" => tr!("flows-create-picker-failed"), "detail" => err.user_message())).tone(ToastTone::Error),
                        );
                    }
                }
            }));
        }
    }
}

/// Offer to add a file that came from outside (the system, a share) to
/// the library, through the import sheet of the first plugin that
/// imports its extension. `false` when no plugin does.
#[sismo::function("flows::import_file")]
pub fn import_file(picked: crate::files::Picked, context: Context) -> bool {
    import_file_landing(picked, context, Landing::Open)
}

/// [`import_file`], with `landing` deciding what follows the import.
#[sismo::function("flows::import_file_landing")]
pub fn import_file_landing(
    picked: crate::files::Picked,
    context: Context,
    landing: Landing,
) -> bool {
    let Some(ext) = std::path::Path::new(&picked.name)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
    else {
        return false;
    };
    let entry = crate::plugins::catalog().entries().into_iter().find(|e| {
        matches!(
            &e.entry.flow,
            CreationFlow::Import { extensions, .. }
                if extensions.iter().any(|known| known.eq_ignore_ascii_case(&ext))
        )
    });
    let Some(entry) = entry else {
        return false;
    };
    import_sheet(entry, context, picked, landing, None);
    true
}

/// Where a queued import stands in its queue, for its sheet.
#[derive(Clone)]
pub struct QueueSlot {
    /// 1-based.
    pub position: usize,
    pub total: usize,
    /// How it ended.
    pub on_done: std::rc::Rc<dyn Fn(Outcome)>,
    /// Drop the imports waiting after this one.
    pub cancel_rest: std::rc::Rc<dyn Fn()>,
}

impl std::fmt::Debug for QueueSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QueueSlot")
            .field("position", &self.position)
            .field("total", &self.total)
            .finish_non_exhaustive()
    }
}

/// The import entry of the first plugin that imports `name`'s
/// extension.
#[must_use]
pub fn import_entry(name: &str) -> Option<CatalogEntry> {
    let ext = std::path::Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())?
        .to_ascii_lowercase();
    crate::plugins::catalog().entries().into_iter().find(|e| {
        matches!(
            &e.entry.flow,
            CreationFlow::Import { extensions, .. }
                if extensions.iter().any(|known| known.eq_ignore_ascii_case(&ext))
        )
    })
}

/// [`import_file`] as one of several imports in a row: the sheet says
/// which one it is, opens nothing afterwards and reports through
/// `slot` how it ended. `false` when no plugin imports the file.
#[sismo::function("flows::import_queued")]
pub fn import_queued(picked: crate::files::Picked, context: Context, slot: QueueSlot) -> bool {
    let Some(entry) = import_entry(&picked.name) else {
        return false;
    };
    let landing = Landing::Queued(std::rc::Rc::clone(&slot.on_done));
    import_sheet(entry, context, picked, landing, Some(slot));
    true
}

/// What the create flow collected.
#[derive(Clone, Debug, PartialEq, Default)]
struct Request {
    values: FormValues,
    file: Option<crate::files::Picked>,
    landing: Landing,
}

/// What follows once a new document is in the library.
#[derive(Clone, Default)]
pub enum Landing {
    /// Open it.
    #[default]
    Open,
    /// Hand it to whoever asked for the import, which shows it its own
    /// way (a file opened from outside the library stays in its view).
    Report(std::rc::Rc<dyn Fn(ItemId)>),
    /// One of several imports in a row ([`super::import_queue`]): open
    /// nothing, show no sheet of its own after the form, report how it
    /// ended.
    Queued(std::rc::Rc<dyn Fn(Outcome)>),
}

/// How a queued import ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Imported(ItemId),
    /// Closed without importing.
    Skipped,
    /// The file could not be read or stored; a toast said why.
    Failed,
}

impl PartialEq for Landing {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Open, Self::Open) => true,
            (Self::Report(a), Self::Report(b)) => std::rc::Rc::ptr_eq(a, b),
            (Self::Queued(a), Self::Queued(b)) => std::rc::Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl std::fmt::Debug for Landing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Open => f.write_str("Open"),
            Self::Report(_) => f.write_str("Report"),
            Self::Queued(_) => f.write_str("Queued"),
        }
    }
}

/// Last paper and colour picked for a new canvas.
#[istmo::message]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct LastPaper {
    background: BackgroundStyle,
    color: Option<[u8; 4]>,
}

impl Persisted for LastPaper {
    const FILE: &'static str = "last-paper.v2.bin";
}

/// The create sheet: name, folder, tags and, for a kind with paper, its
/// paper. `choice` is what a [`CreationFlow::Choose`] already picked.
#[sismo::function("flows::create_form")]
fn form(entry: CatalogEntry, context: Context, choice: Option<String>) {
    let p = palette();
    let info = crate::plugins::kind_info(&entry.kind);
    let has_paper = info.as_ref().is_some_and(|k| k.has_paper);
    let last = LastPaper::load();
    let spec = FormSpec {
        title: entry.entry.sheet_title.as_ref().map_or_else(
            || tr!("flows-create-new-kind", "kind" => entry.entry.label.to_lowercase()),
            ToString::to_string,
        ),
        kind_icon: Some(entry.entry.icon.clone()),
        kind_color: Some(kind_color(&p, entry.entry.color)),
        paper: has_paper,
        color: true,
        tags: true,
        location: entry.entry.location,
        placeholder: tr!("common-untitled"),
        hint: entry
            .entry
            .name_hint
            .as_ref()
            .map_or_else(|| tr!("flows-create-name-hint"), ToString::to_string),
        submit: tr!("flows-create-submit"),
        ..FormSpec::default()
    };
    let initial = FormValues {
        paper: if has_paper {
            last.background
        } else {
            BackgroundStyle::Blank
        },
        color: if has_paper { last.color } else { None },
        folder: context.folder,
        choice,
        ..FormValues::default()
    };
    forms::open(spec, initial, move |values| {
        if has_paper {
            let remembered = LastPaper {
                background: values.paper,
                color: values.color,
            };
            if let Err(err) = remembered.save() {
                tracing::warn!("last paper: {err}");
            }
        }
        create(
            entry.clone(),
            context.clone(),
            Request {
                values,
                ..Request::default()
            },
        );
    });
}

#[sismo::function("flows::choose")]
fn choose(
    entry: &CatalogEntry,
    context: &Context,
    title: String,
    options: Vec<notin_plugin::create::CreationChoice>,
    more: Option<notin_plugin::create::CreationChoice>,
    named: bool,
) {
    let mut sheet = Sheet::titled(title).kind(
        entry.entry.icon.clone(),
        kind_color(&palette(), entry.entry.color),
    );
    let rows: Vec<Element> = options
        .into_iter()
        .map(|option| {
            let entry = entry.clone();
            let context = context.clone();
            let id = option.id.to_string();
            ListRow::new(option.label.clone())
                .subtitle(option.subtitle.clone())
                .chevron()
                .on_press(move |_| {
                    ModalController::get().close();
                    if named {
                        form(entry.clone(), context.clone(), Some(id.clone()));
                        return;
                    }
                    create(
                        entry.clone(),
                        context.clone(),
                        Request {
                            values: FormValues {
                                choice: Some(id.clone()),
                                folder: context.folder,
                                ..FormValues::default()
                            },
                            ..Request::default()
                        },
                    );
                })
                .into_element()
        })
        .collect();
    sheet = sheet.child(Group::default().children(rows));
    if let Some(more) = more {
        let kind = entry.kind.clone();
        sheet = sheet.child(
            Button::new(more.label.clone())
                .icon(freya::icons::lucide::plus())
                .ghost()
                .on_press(move |_| {
                    ModalController::get().close();
                    if let Some(kind) = crate::plugins::kind(&kind) {
                        kind.launch(&more.id);
                    }
                }),
        );
    }
    sheet.open();
}

/// Read the file off the UI thread (a large PDF takes a while), then
/// show its import sheet.
#[sismo::function("flows::import_sheet")]
fn import_sheet(
    entry: CatalogEntry,
    context: Context,
    picked: crate::files::Picked,
    landing: Landing,
    slot: Option<QueueSlot>,
) {
    let Some(kind) = crate::plugins::kind(&entry.kind) else {
        return;
    };
    let id = entry.entry.id.to_string();
    spawn_in_window(traced!("task::flows::import_inspect", async move {
        let (tx, rx) = flume::bounded(1);
        let spawned = std::thread::Builder::new()
            .name("import-inspect".into())
            .spawn(move || {
                sismo::scope!("flows::import_inspect");
                let file = notin_plugin::create::ImportedFile {
                    name: &picked.name,
                    bytes: &picked.bytes,
                };
                let found = kind.inspect(&id, file).map_err(|err| err.user_message());
                let _ = tx.send((found, picked));
            });
        if let Err(err) = spawned {
            tracing::warn!("import inspect: {err}");
            return;
        }
        if let Ok((found, picked)) = rx.recv_async().await {
            show_import_sheet(entry, context, picked, landing, slot, found);
        }
    }));
}

#[sismo::function("flows::show_import_sheet")]
fn show_import_sheet(
    entry: CatalogEntry,
    context: Context,
    picked: crate::files::Picked,
    landing: Landing,
    slot: Option<QueueSlot>,
    found: Result<notin_plugin::create::ImportPreview, String>,
) {
    let p = palette();
    let Some(kind) = crate::plugins::kind(&entry.kind) else {
        return;
    };
    let found = match found {
        Ok(found) => found,
        Err(why) => {
            match &slot {
                Some(slot) => {
                    failed_toast(&picked.name, &why);
                    (slot.on_done)(Outcome::Failed);
                }
                None => import_error(&entry, context, &picked.name, &why),
            }
            return;
        }
    };
    // A kept file (the PDF itself) brings its own look and often wants
    // a notebook to write beside it.
    let keeps_file = kind.info().attachment.is_some();
    let mut spec = FormSpec {
        title: tr!("flows-create-import-kind", "kind" => entry.entry.label.to_string()),
        kind_icon: Some(entry.entry.icon.clone()),
        kind_color: Some(kind_color(&p, entry.entry.color)),
        color: !keeps_file,
        tags: true,
        location: true,
        notebook_toggle: keeps_file,
        file_line: found.details,
        preview: found.preview,
        placeholder: tr!("common-untitled"),
        submit: tr!("flows-create-import-submit"),
        ..FormSpec::default()
    };
    if let Some(slot) = &slot {
        spec.title = tr!(
            "flows-create-import-queued",
            "kind" => entry.entry.label.to_string(),
            "position" => slot.position,
            "total" => slot.total
        );
        // Opening each one would leave the queue behind.
        spec.submit = tr!("flows-create-import-submit-queued");
        let on_done = std::rc::Rc::clone(&slot.on_done);
        spec.on_cancel = Some(forms::FormAction(std::rc::Rc::new(move || {
            on_done(Outcome::Skipped);
        })));
        let rest = slot.total - slot.position;
        if rest > 0 {
            let cancel_rest = std::rc::Rc::clone(&slot.cancel_rest);
            spec.leading = Some((
                tr!("flows-create-import-cancel-rest", "count" => rest),
                forms::FormAction(std::rc::Rc::new(move || {
                    cancel_rest();
                    ModalController::get().close();
                })),
            ));
        }
    }
    let initial = FormValues {
        name: found.name,
        folder: context.folder,
        ..FormValues::default()
    };
    forms::open(spec, initial, move |values| {
        create(
            entry.clone(),
            context.clone(),
            Request {
                values,
                file: Some(picked.clone()),
                landing: landing.clone(),
            },
        );
    });
}

/// Say a queued import failed without stopping the queue for it.
fn failed_toast(file: &str, why: &str) {
    Toasts::get().show(
        Toast::new(tr!(
            "errors-headline-detail",
            "headline" => tr!("flows-create-read-failed", "file" => file.to_owned()),
            "detail" => why.to_owned()
        ))
        .tone(ToastTone::Error),
    );
}

#[sismo::function("flows::import_error")]
fn import_error(entry: &CatalogEntry, context: Context, file: &str, why: &str) {
    let entry = entry.clone();
    Sheet::titled(tr!("flows-create-import-kind", "kind" => entry.entry.label.to_string()))
        .child(
            notin_ui_kit::Notice::new(
                notin_ui_kit::NoticeTone::Danger,
                tr!("flows-create-read-failed", "file" => file.to_owned()),
            )
            .detail(why.to_owned()),
        )
        .footer(SheetFooter::new([
            Button::new(tr!("common-cancel"))
                .ghost()
                .on_press(|_| ModalController::get().close())
                .into_element(),
            Button::new(tr!("flows-create-pick-another"))
                .primary()
                .on_press(move |_| {
                    ModalController::get().close();
                    run(entry.clone(), context.clone());
                })
                .into_element(),
        ]))
        .open();
}

/// Sheet shown while a large import prepares its pages.
#[derive(Clone, Copy, PartialEq)]
struct Preparing {
    done: State<u32>,
    total: u32,
    /// The colour of the kind being imported.
    color: Color,
}

impl Component for Preparing {
    #[sismo::function("flows::preparing")]
    fn render(&self) -> impl IntoElement {
        let done = *self.done.read();
        #[allow(clippy::cast_precision_loss)]
        let fraction = if self.total == 0 {
            0.0
        } else {
            done as f32 / self.total as f32
        };
        rect()
            .width(Size::fill())
            .spacing(10.0)
            .child(
                Text::new(tr!("flows-create-preparing", "done" => done, "total" => self.total))
                    .role(TextRole::Meta),
            )
            .child(ProgressBar::new(fraction).color(self.color))
    }
}

/// Units (pages) above which an import shows its progress sheet.
const LARGE_IMPORT: u32 = 40;
/// How often the progress sheet asks how far indexing got.
const PROGRESS_POLL: std::time::Duration = std::time::Duration::from_millis(120);

#[sismo::function("flows::create")]
fn create(entry: CatalogEntry, context: Context, request: Request) {
    spawn_in_window(traced!("task::flows::create", async move {
        let Some(kind) = crate::plugins::kind(&entry.kind) else {
            return;
        };
        let values = request.values;
        let file = request.file;
        let landing = request.landing;
        let created = {
            let req = CreationRequest {
                name: &values.name,
                paper: values.paper.into(),
                paper_color: values.color.map(|[r, g, b, _]| [r, g, b]),
                file: file.as_ref().map(|f| ImportedFile {
                    name: &f.name,
                    bytes: &f.bytes,
                }),
                choice: values.choice.as_deref(),
            };
            kind.create(&entry.entry.id, req)
        };
        let created = match created {
            Ok(created) => created,
            Err(err) => {
                if let (Some(file), Landing::Queued(done)) = (&file, &landing) {
                    failed_toast(&file.name, &err.user_message());
                    done(Outcome::Failed);
                } else if let Some(file) = &file {
                    import_error(&entry, context, &file.name, &err.user_message());
                } else {
                    Toasts::get().show(Toast::new(err.user_message()).tone(ToastTone::Error));
                }
                return;
            }
        };
        let Ok(handle) = crate::library::shared().await else {
            return;
        };
        let item = {
            let mut lib = handle.lock().await;
            let tags = forms::resolve_tags(&mut lib, &values.tags).await;
            let name = if created.name.trim().is_empty() {
                tr!("common-untitled")
            } else {
                created.name.clone()
            };
            let placed = Placement {
                folder: values.folder,
                name: &name,
                color: values.color,
                tags,
                paper: values.paper,
            };
            let item = match put_in_library(&mut lib, &entry, &created, placed).await {
                Ok(item) => item,
                Err(err) => {
                    tracing::error!("create item: {err}");
                    Toasts::get()
                        .show(Toast::new(tr!("errors-headline-detail", "headline" => tr!("flows-create-failed"), "detail" => err.user_message())).tone(ToastTone::Error));
                    if let Landing::Queued(done) = &landing {
                        done(Outcome::Failed);
                    }
                    return;
                }
            };
            drop(lib);
            item
        };
        // A queue shows its next sheet instead of this one's progress.
        let progress = !matches!(landing, Landing::Queued(_));
        settle(item, &entry, created.attachment, progress);
        if values.notebook {
            let notebook = {
                let mut lib = handle.lock().await;
                crate::notebooks::create_notebook(&mut lib, item).await
            };
            match &landing {
                Landing::Report(report) => {
                    report(item);
                    return;
                }
                Landing::Queued(done) => {
                    done(Outcome::Imported(item));
                    return;
                }
                Landing::Open => {}
            }
            super::open(item);
            if let Ok(notebook) = notebook {
                crate::space::open(TabTarget::Item(notebook), OpenHint::Beside);
            }
        } else {
            match &landing {
                Landing::Open => super::open(item),
                Landing::Report(report) => report(item),
                Landing::Queued(done) => done(Outcome::Imported(item)),
            }
        }
    }));
}

/// Where a new document goes and how it looks.
pub(super) struct Placement<'a> {
    pub folder: FolderId,
    pub name: &'a str,
    pub color: Option<crate::library::Rgba>,
    pub tags: Vec<crate::library::TagId>,
    pub paper: BackgroundStyle,
}

/// Add what `entry`'s kind created to the library: the item, its
/// content and the file it keeps.
///
/// # Errors
/// The library refused the item.
pub(super) async fn put_in_library(
    lib: &mut crate::library::Library,
    entry: &CatalogEntry,
    created: &notin_plugin::create::Created<Vec<u8>>,
    placed: Placement<'_>,
) -> crate::library::Result<ItemId> {
    let item = lib
        .create_item(
            placed.folder,
            DocKind::plugin(entry.kind.clone()),
            placed.name,
            placed.color,
            placed.tags,
            placed.paper,
        )
        .await?;
    content::write(item, &entry.kind, &created.content);
    if let Some(attachment) = &created.attachment
        && let Err(err) = lib.attach_pdf(item, attachment).await
    {
        tracing::error!("attach: {err}");
    }
    Ok(item)
}

/// Import `picked` into `folder` with its kind's defaults (its own name,
/// no colour or tags), without a sheet: one document of a folder tree.
///
/// # Errors
/// What the person should read: the file is not one the kind takes, or
/// the library refused it.
pub(super) async fn import_quietly(
    entry: &CatalogEntry,
    folder: FolderId,
    picked: &crate::files::Picked,
) -> Result<ItemId, String> {
    let kind = crate::plugins::kind(&entry.kind).ok_or_else(|| tr!("flows-create-failed"))?;
    let file = || ImportedFile {
        name: &picked.name,
        bytes: &picked.bytes,
    };
    let found = kind
        .inspect(&entry.entry.id, file())
        .map_err(|err| err.user_message())?;
    let paper = BackgroundStyle::default();
    let created = kind
        .create(
            &entry.entry.id,
            CreationRequest {
                name: &found.name,
                paper: paper.into(),
                paper_color: None,
                file: Some(file()),
                choice: None,
            },
        )
        .map_err(|err| err.user_message())?;
    let handle = crate::library::shared()
        .await
        .map_err(|err| err.user_message())?;
    let name = if created.name.trim().is_empty() {
        tr!("common-untitled")
    } else {
        created.name.clone()
    };
    let item = {
        let mut lib = handle.lock().await;
        let placed = Placement {
            folder,
            name: &name,
            color: None,
            tags: Vec::new(),
            paper,
        };
        put_in_library(&mut lib, entry, &created, placed)
            .await
            .map_err(|err| err.user_message())?
    };
    settle(item, entry, created.attachment, false);
    Ok(item)
}

/// After [`put_in_library`]: count the use and prepare the document in
/// the background (cover and index of a kept file, or the index).
pub(super) fn settle(
    item: ItemId,
    entry: &CatalogEntry,
    attachment: Option<Vec<u8>>,
    progress: bool,
) {
    record_use(entry);
    if let Some(attachment) = attachment {
        prepare_attachment(item, &entry.kind, attachment, progress);
    } else {
        crate::plugins::content::reindex(item);
    }
}

/// Draw the cover of an attachment and index it in the background,
/// showing progress while a large one prepares.
#[sismo::function("flows::prepare_attachment")]
fn prepare_attachment(item: ItemId, kind_id: &str, bytes: Vec<u8>, progress: bool) {
    let Some(kind) = crate::plugins::kind(kind_id) else {
        return;
    };
    let content = content::read(item, kind_id).unwrap_or_else(|| kind.empty_content());
    let doc = content::doc_id(item);
    let total = kind.index_size(&content);
    // Opened before the job starts: a fast machine may finish it before
    // the first look at its progress.
    let done = (progress && total >= LARGE_IMPORT).then(|| {
        let done = State::create_in_scope(0u32, ScopeId::ROOT);
        Sheet::titled(tr!("flows-create-importing"))
            .child(Preparing {
                done,
                total,
                color: crate::references::kind_color(&palette(), kind.info().color),
            })
            .footer(SheetFooter::new([Button::new(tr!(
                "flows-create-background"
            ))
            .on_press(|_| ModalController::get().close())
            .into_element()]))
            .open();
        done
    });
    let (finished, done_rx) = flume::bounded::<()>(1);
    {
        let kind = std::sync::Arc::clone(&kind);
        std::thread::spawn(move || {
            sismo::scope!("flows::attachment_cover");
            if let Some(cover) = kind.thumbnail(&content, &bytes) {
                match crate::library::shared_blocking() {
                    Ok(handle) => {
                        let mut lib = pollster::block_on(handle.lock());
                        if let Err(err) =
                            pollster::block_on(lib.set_item_thumbnail(item, Some(cover)))
                        {
                            tracing::error!("cover of {item}: {err}");
                        }
                    }
                    Err(err) => tracing::error!("cover of {item}: {err}"),
                }
            } else {
                tracing::warn!("cover of {item}: the kind drew none");
            }
            content::index_blocking(item);
            let _ = finished.send(());
        });
    }
    let Some(mut done) = done else {
        return;
    };
    spawn_in_window(traced!("task::flows::prepare_attachment", async move {
        while done_rx.try_recv().is_err() && !done_rx.is_disconnected() {
            async_io::Timer::after(PROGRESS_POLL).await;
            let report = kind
                .index_status()
                .into_iter()
                .find_map(|(id, report)| (id == doc).then_some(report));
            if let Some(report) = report {
                done.set(report.done);
            }
        }
        if ModalController::get().is_open() {
            ModalController::get().close();
        }
    }));
}

/// Swap the file `item` keeps for another one. Ink, bookmarks and
/// notebooks stay: they belong to the document, not to the file.
#[sismo::function("flows::replace_attachment")]
pub fn replace_attachment(item: ItemId, kind_id: String) {
    spawn_in_window(traced!("task::flows::replace_attachment", async move {
        let Some(kind) = crate::plugins::kind(&kind_id) else {
            return;
        };
        let info = kind.info();
        let Some(attachment) = info.attachment else {
            return;
        };
        let extensions: Vec<&str> = attachment.extensions.iter().map(AsRef::as_ref).collect();
        let title = tr!("flows-create-replace-kind", "kind" => info.label.to_string());
        let picked = match crate::files::pick(&title, &extensions, &[]).await {
            Ok(Some(picked)) => picked,
            Ok(None) => return,
            Err(err) => {
                tracing::warn!("pick {kind_id}: {err}");
                return;
            }
        };
        let old = content::read(item, &kind_id).unwrap_or_else(|| kind.empty_content());
        let file = notin_plugin::create::ImportedFile {
            name: &picked.name,
            bytes: &picked.bytes,
        };
        let fresh = match kind.replace_attachment(file, &old) {
            Ok(fresh) => fresh,
            Err(err) => {
                replace_failed(item, kind_id, &picked.name, &err.user_message());
                return;
            }
        };
        let Ok(handle) = crate::library::shared().await else {
            return;
        };
        if let Err(err) = handle.lock().await.attach_pdf(item, &picked.bytes).await {
            tracing::error!("replace attachment: {err}");
            Toasts::get()
                .show(Toast::new(tr!("flows-create-replace-failed")).tone(ToastTone::Error));
            return;
        }
        content::write(item, &kind_id, &fresh);
        kind.forget(content::doc_id(item));
        content::attachment_replaced(item);
        content::notify_remote(item);
        prepare_attachment(item, &kind_id, picked.bytes, true);
        Toasts::get().show(Toast::new(
            tr!("flows-create-replaced", "file" => picked.name.clone()),
        ));
    }));
}

#[sismo::function("flows::replace_failed")]
fn replace_failed(item: ItemId, kind_id: String, file: &str, why: &str) {
    let title = crate::plugins::kind_info(&kind_id).map_or_else(
        || tr!("flows-create-replace-file"),
        |k| tr!("flows-create-replace-kind", "kind" => k.label.to_string()),
    );
    Sheet::titled(title)
        .child(
            notin_ui_kit::Notice::new(
                notin_ui_kit::NoticeTone::Danger,
                tr!("flows-create-read-failed", "file" => file.to_owned()),
            )
            .detail(why.to_owned()),
        )
        .footer(SheetFooter::new([
            Button::new(tr!("common-cancel"))
                .ghost()
                .on_press(|_| ModalController::get().close())
                .into_element(),
            Button::new(tr!("flows-create-pick-another"))
                .primary()
                .on_press(move |_| {
                    ModalController::get().close();
                    replace_attachment(item, kind_id.clone());
                })
                .into_element(),
        ]))
        .open();
}

/// A new folder, optionally taking the selected documents along.
#[sismo::function("flows::new_folder")]
pub fn new_folder(context: Context) {
    let p = palette();
    let selected = context.selected();
    let spec = FormSpec {
        title: tr!("flows-create-new-folder"),
        kind_icon: Some(freya::icons::lucide::folder()),
        kind_color: Some(p.kinds.folder),
        color: true,
        tags: true,
        location: true,
        move_selected: (selected > 0).then_some(selected),
        placeholder: tr!("flows-create-unnamed"),
        submit: tr!("flows-create-submit-folder"),
        ..FormSpec::default()
    };
    let initial = FormValues {
        folder: context.folder,
        move_selected: selected > 0,
        ..FormValues::default()
    };
    forms::open(spec, initial, move |values| {
        let selection = context.selection.clone();
        let folders = context.folders.clone();
        crate::state::edit(crate::state::LibraryEdit::CreateFolder, async move |lib| {
            let tags = forms::resolve_tags(lib, &values.tags).await;
            let name = if values.name.trim().is_empty() {
                tr!("flows-create-default-folder")
            } else {
                values.name.trim().to_owned()
            };
            let folder = lib
                .create_folder(values.folder, &name, values.color, tags)
                .await?;
            if values.move_selected {
                for item in selection {
                    lib.move_item(item, folder).await?;
                }
                for moved in folders {
                    lib.move_folder(moved, folder).await?;
                }
            }
            Ok(())
        });
    });
}

/// How a new mesa starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum StartWith {
    #[default]
    Empty,
    OpenNow,
    Pick,
}

#[derive(Clone, Copy, PartialEq)]
struct MesaForm {
    name: State<String>,
    start: State<StartWith>,
    picked: State<Vec<ItemId>>,
}

impl Component for MesaForm {
    #[sismo::function("flows::mesa_form")]
    fn render(&self) -> impl IntoElement {
        let mut start = self.start;
        let mut picked = self.picked;
        let current = *start.read();
        let data = crate::state::LibraryView::get().data();
        let recent: Vec<(ItemId, String)> = data
            .as_deref()
            .map(|d| {
                let mut items: Vec<_> = d
                    .live_items()
                    .map(|i| (i.updated_at, i.id, i.name.clone()))
                    .collect();
                items.sort_by_key(|(at, _, _)| std::cmp::Reverse(*at));
                items
                    .into_iter()
                    .take(12)
                    .map(|(_, id, name)| (id, name))
                    .collect()
            })
            .unwrap_or_default();
        let chosen = picked.read().clone();
        rect()
            .width(Size::fill())
            .spacing(16.0)
            .child(
                notin_ui_kit::TextField::new(self.name)
                    .label(tr!("common-name"))
                    .placeholder(tr!("flows-create-desk-name-hint"))
                    .auto_focus(true),
            )
            .child(
                notin_ui_kit::Section::new(tr!("flows-create-desk-start")).child(
                    notin_ui_kit::Segmented::new(
                        [
                            tr!("flows-create-desk-start-empty"),
                            tr!("flows-create-desk-start-open"),
                            tr!("flows-create-desk-start-pick"),
                        ],
                        match current {
                            StartWith::Empty => 0,
                            StartWith::OpenNow => 1,
                            StartWith::Pick => 2,
                        },
                    )
                    .full_width()
                    .on_select(move |i: usize| {
                        start.set(match i {
                            1 => StartWith::OpenNow,
                            2 => StartWith::Pick,
                            _ => StartWith::Empty,
                        });
                    }),
                ),
            )
            .maybe_child((current == StartWith::Pick && recent.is_empty()).then(|| {
                notin_ui_kit::EmptyState::new(
                    freya::icons::lucide::files(),
                    tr!("flows-create-desk-empty"),
                )
                .body(tr!("flows-create-desk-empty-hint"))
                .dashed()
            }))
            .maybe_child((current == StartWith::Pick && !recent.is_empty()).then(|| {
                Group::default().children(recent.into_iter().map(|(id, name)| {
                    let on = chosen.contains(&id);
                    ListRow::new(name)
                        .leading(notin_ui_kit::Leading::Check(on))
                        .on_press(move |_| {
                            let mut list = picked.write();
                            if let Some(at) = list.iter().position(|x| *x == id) {
                                list.remove(at);
                            } else {
                                list.push(id);
                            }
                        })
                        .into_element()
                }))
            }))
    }
}

/// A new mesa: empty, with what is open now, or with chosen documents.
#[sismo::function("flows::new_mesa")]
pub fn new_mesa() {
    let name = State::create_in_scope(String::new(), ScopeId::ROOT);
    let start = State::create_in_scope(StartWith::Empty, ScopeId::ROOT);
    let picked = State::create_in_scope(Vec::<ItemId>::new(), ScopeId::ROOT);
    Sheet::titled(tr!("flows-create-new-desk-title"))
        .kind(
            freya::icons::lucide::layout_grid(),
            palette().highlighters[2],
        )
        .subtitle(tr!("flows-create-new-desk-hint"))
        .child(MesaForm {
            name,
            start,
            picked,
        })
        .footer(SheetFooter::new([
            Button::new(tr!("common-cancel"))
                .ghost()
                .on_press(|_| ModalController::get().close())
                .into_element(),
            Button::new(tr!("flows-create-desk-submit"))
                .primary()
                .on_press(move |_| {
                    ModalController::get().close();
                    let title = name.peek().clone();
                    let how = *start.peek();
                    let chosen = picked.peek().clone();
                    spawn_in_window(traced!("task::flows::new_mesa", async move {
                        let Ok(handle) = crate::library::shared().await else {
                            return;
                        };
                        let mut lib = handle.lock().await;
                        let open_now: Vec<TabTarget> = lib
                            .active_workspace()
                            .and_then(|w| lib.workspace(w))
                            .map(|w| {
                                w.layout
                                    .leaves()
                                    .into_iter()
                                    .flat_map(|p| p.tabs.iter().map(|t| t.target))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let workspace = match lib.create_workspace(&title, None).await {
                            Ok(w) => w,
                            Err(err) => {
                                tracing::error!("new mesa: {err}");
                                return;
                            }
                        };
                        let targets: Vec<TabTarget> = match how {
                            StartWith::Empty => Vec::new(),
                            StartWith::OpenNow => open_now,
                            StartWith::Pick => chosen.into_iter().map(TabTarget::Item).collect(),
                        };
                        if let Err(err) = lib.set_active_workspace(Some(workspace)).await {
                            tracing::error!("activate mesa: {err}");
                        }
                        for target in targets {
                            if let Err(err) =
                                crate::space::open_in(&mut lib, target, OpenHint::Focused).await
                            {
                                tracing::error!("mesa tab: {err}");
                            }
                        }
                        drop(lib);
                        crate::space::open_space(workspace);
                    }));
                })
                .into_element(),
        ]))
        .open();
}

/// Apply option `id` of the edit sheet's list to `item`, a document of
/// `kind_id`.
#[sismo::function("flows::apply_choice")]
pub fn apply_choice(item: ItemId, kind_id: &str, id: &str) {
    let Some(kind) = crate::plugins::kind(kind_id) else {
        return;
    };
    let old = content::read(item, kind_id).unwrap_or_else(|| kind.empty_content());
    if let Some(fresh) = kind.choose(&old, id) {
        content::write(item, kind_id, &fresh);
        content::notify_remote(item);
    }
}

/// Miniature of a paper pattern for the paper picker.
#[must_use]
pub fn paper_swatch(style: BackgroundStyle) -> Element {
    let line = Color::from_rgb(200, 195, 184);
    match style {
        BackgroundStyle::Blank => rect().into_element(),
        BackgroundStyle::Line => rect()
            .padding((10.0, 0.0))
            .width(Size::fill())
            .spacing(9.0)
            .children((0..5).map(|i| {
                rect()
                    .key(i)
                    .width(Size::fill())
                    .height(Size::px(1.0))
                    .background(line)
                    .into_element()
            }))
            .into_element(),
        BackgroundStyle::Grid => rect()
            .width(Size::fill())
            .spacing(9.0)
            .padding(4.0)
            .children((0..6).map(|i| {
                rect()
                    .key(i)
                    .width(Size::fill())
                    .height(Size::px(9.0))
                    .border(
                        Border::new()
                            .fill(line)
                            .width(1.0)
                            .alignment(BorderAlignment::Inner),
                    )
                    .into_element()
            }))
            .into_element(),
        BackgroundStyle::DotGrid => rect()
            .width(Size::fill())
            .padding(8.0)
            .spacing(9.0)
            .children((0..5).map(|r| {
                rect()
                    .key(r)
                    .horizontal()
                    .spacing(9.0)
                    .children((0..8).map(|c| {
                        rect()
                            .key(c)
                            .width(Size::px(2.0))
                            .height(Size::px(2.0))
                            .corner_radius(1.0)
                            .background(line)
                            .into_element()
                    }))
                    .into_element()
            }))
            .into_element(),
    }
}

/// The entry this device creates most, for the launcher shortcut.
#[must_use]
#[sismo::function("flows::favorite_entry")]
pub fn favorite_entry() -> Option<CatalogEntry> {
    let entries = ranked_entries();
    let available: Vec<EntryKey> = entries.iter().map(key).collect();
    let favorite = UsageLog::load().favorite(&available, crate::format::now())?;
    entries.into_iter().find(|e| key(e) == favorite)
}

/// Every creation entry by key, for the FAB shortcut bubbles.
#[must_use]
#[sismo::function("flows::entry_for")]
pub fn entry_for(shortcut: &EntryKey) -> Option<CatalogEntry> {
    crate::plugins::catalog()
        .entries()
        .into_iter()
        .find(|e| e.plugin == shortcut.plugin && e.entry.id == shortcut.entry)
}
