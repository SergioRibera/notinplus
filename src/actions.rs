//! The one list of document actions: long press, right click, the
//! header's `⋯` and the command palette all show it, filtered by where
//! it was asked from.

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{Action, ActionEntry, ActionList, ModalController};

use crate::flows;
use crate::library::{FolderId, ItemId, LibraryData, WorkspaceId};
use crate::references::kind_color;

/// Where the list was asked from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    /// A card in Home.
    Library,
    /// The document's own header inside a mesa.
    Header,
}

/// A press handler that closes the menu, then runs `f`.
#[sismo::function("actions::run")]
pub(crate) fn run(f: impl Fn() + 'static) -> EventHandler<()> {
    EventHandler::new(move |()| {
        ModalController::get().close();
        f();
    })
}

/// An entry that opens `entries` in place of the menu it is in.
#[must_use]
pub(crate) fn submenu(
    label: String,
    icon: Bytes,
    at: CursorPoint,
    entries: Vec<ActionEntry>,
) -> ActionEntry {
    ActionEntry::Item(
        Action::new(label, run(move || show(entries.clone(), at)))
            .icon(icon)
            .submenu(),
    )
}

fn entry(label: String, icon: Bytes, f: impl Fn() + 'static) -> ActionEntry {
    ActionEntry::Item(Action::new(label, run(f)).icon(icon))
}

/// Actions for document `item` in the library, for a menu at `at`.
#[must_use]
#[sismo::function("actions::for_item")]
pub fn for_item(data: &LibraryData, item: ItemId, at: CursorPoint) -> Vec<ActionEntry> {
    use freya::icons::lucide;
    if data.item(item).is_none() {
        return Vec::new();
    }
    vec![
        entry(tr!("actions-open-here"), lucide::file_input(), move || {
            flows::open(item);
        }),
        entry(
            tr!("actions-open-in-desk"),
            lucide::layout_grid(),
            move || {
                flows::open_in_mesa(item);
            },
        ),
        entry(tr!("actions-open-beside"), lucide::columns_2(), move || {
            flows::open_beside(item);
        }),
        ActionEntry::Divider,
        pin(data, item),
        share(item),
        edit(item),
        more(data, item, Origin::Library, at),
        ActionEntry::Divider,
        trash(item),
    ]
}

/// What a document open in a pane offers about itself.
#[must_use]
#[sismo::function("actions::for_open_item")]
pub(crate) fn for_open_item(data: &LibraryData, item: ItemId, at: CursorPoint) -> Vec<ActionEntry> {
    if data.item(item).is_none() {
        return Vec::new();
    }
    let mut entries = Vec::new();
    entries.extend(notebook(data, item));
    entries.push(share(item));
    entries.push(more(data, item, Origin::Header, at));
    entries
}

fn pin(data: &LibraryData, item: ItemId) -> ActionEntry {
    use freya::icons::lucide;
    if data.is_pinned(item) {
        entry(tr!("actions-unpin"), lucide::pin_off(), move || {
            flows::toggle_pin(item, false);
        })
    } else {
        entry(tr!("actions-pin"), lucide::pin(), move || {
            flows::toggle_pin(item, true);
        })
    }
}

fn share(item: ItemId) -> ActionEntry {
    entry(
        tr!("actions-share"),
        freya::icons::lucide::share_2(),
        move || flows::share_item(item),
    )
}

fn edit(item: ItemId) -> ActionEntry {
    entry(
        tr!("actions-edit"),
        freya::icons::lucide::square_pen(),
        move || flows::edit_item(item),
    )
}

/// Move `item` to the trash.
#[must_use]
pub(crate) fn trash(item: ItemId) -> ActionEntry {
    ActionEntry::Item(
        Action::new(
            tr!("common-move-to-trash"),
            run(move || flows::trash_item(item)),
        )
        .icon(freya::icons::lucide::trash_2())
        .danger(),
    )
}

fn notebook(data: &LibraryData, item: ItemId) -> Option<ActionEntry> {
    let kind = &data.item(item)?.kind.plugin_id;
    let is_notebook = crate::plugins::kind_info(kind).is_some_and(|k| k.notebook);
    (!is_notebook).then(|| {
        entry(
            if data.live_notebooks_of(item).is_empty() {
                tr!("actions-new-notebook")
            } else {
                tr!("actions-notebook")
            },
            freya::icons::lucide::notebook_pen(),
            move || flows::notebook(item),
        )
    })
}

/// "More of the document": what is wanted less often.
#[sismo::function("actions::more")]
fn more(data: &LibraryData, item: ItemId, origin: Origin, at: CursorPoint) -> ActionEntry {
    use freya::icons::lucide;
    let kind = data
        .item(item)
        .and_then(|found| crate::plugins::kind(&found.kind.plugin_id));
    let mut entries = Vec::new();
    match origin {
        Origin::Header => entries.extend([edit(item), pin(data, item)]),
        Origin::Library => entries.extend(notebook(data, item)),
    }
    entries.push(entry(
        tr!("actions-link-with"),
        lucide::link_2(),
        move || flows::link_with(item),
    ));
    if let Some(place) = crate::screens::collections::pick::Place::document(data, item) {
        entries.push(entry(
            tr!("collections-add-to"),
            lucide::layers(),
            move || crate::screens::collections::pick::open(place.clone(), None),
        ));
    }
    entries.push(entry(
        tr!("actions-export"),
        lucide::download(),
        move || flows::export_items(vec![item]),
    ));
    if kind.as_ref().is_some_and(|kind| kind.exports()) {
        entries.push(entry(
            tr!("actions-export-as"),
            lucide::file_down(),
            move || flows::export_as(item),
        ));
    }
    entries.push(entry(tr!("actions-duplicate"), lucide::copy(), move || {
        flows::duplicate(item);
    }));
    entries.push(entry(
        tr!("actions-move-to"),
        lucide::folder_input(),
        move || flows::move_items(vec![item], Vec::new()),
    ));
    if let Some(kind) = kind {
        let info = kind.info();
        let actions = kind.actions();
        if !actions.is_empty() {
            entries.push(ActionEntry::Divider);
            entries.push(ActionEntry::Header(info.label.clone()));
            let color = kind_color(&palette(), info.color);
            for action in actions {
                let id = action.id.to_string();
                entries.push(ActionEntry::Item(
                    Action::new(action.label, run(move || flows::run_kind_action(item, &id)))
                        .icon(action.icon)
                        .kind_color(color),
                ));
            }
        }
    }
    submenu(tr!("actions-more"), lucide::ellipsis(), at, entries)
}

/// Actions for folder `folder`.
#[must_use]
#[sismo::function("actions::for_folder")]
pub fn for_folder(folder: FolderId) -> Vec<ActionEntry> {
    use freya::icons::lucide;
    let mut entries = Vec::new();
    if let Some(receipt) = flows::transfer::undoable_import(folder) {
        entries.push(ActionEntry::Item(
            Action::new(
                tr!("actions-undo-import"),
                run(move || flows::transfer::undo_import(receipt.clone())),
            )
            .icon(lucide::undo_2()),
        ));
        entries.push(ActionEntry::Divider);
    }
    entries.extend([
        ActionEntry::Item(
            Action::new(tr!("actions-edit"), run(move || flows::edit_folder(folder)))
                .icon(lucide::square_pen()),
        ),
        ActionEntry::Item(
            Action::new(
                tr!("actions-move-to"),
                run(move || flows::move_items(Vec::new(), vec![folder])),
            )
            .icon(lucide::folder_input()),
        ),
        ActionEntry::Item(
            Action::new(
                if crate::sync::share_of_folder(folder).is_some() {
                    tr!("actions-shared-folder")
                } else {
                    tr!("actions-share-folder")
                },
                run(move || flows::share_folder(folder)),
            )
            .icon(lucide::users()),
        ),
        ActionEntry::Item(
            Action::new(
                tr!("actions-export"),
                run(move || flows::export_folder(folder)),
            )
            .icon(lucide::download()),
        ),
        ActionEntry::Divider,
        ActionEntry::Item(
            Action::new(
                tr!("common-move-to-trash"),
                run(move || flows::trash_folder(folder)),
            )
            .icon(lucide::trash_2())
            .danger(),
        ),
    ]);
    entries
}

/// Actions for mesa `workspace`: a saved one, what is open here, what
/// is open on another device, or one that never got a name.
#[must_use]
#[sismo::function("actions::for_mesa")]
pub fn for_mesa(data: &LibraryData, workspace: WorkspaceId) -> Vec<ActionEntry> {
    use freya::icons::lucide;
    let Some(mesa) = data.workspace(workspace) else {
        return Vec::new();
    };
    let desks = data.desks(crate::sync::known_device());
    if desks.elsewhere.iter().any(|(_, w)| w.id == workspace) {
        return vec![entry(
            tr!("actions-open-tabs-here"),
            lucide::file_input(),
            move || crate::space::bring(workspace),
        )];
    }
    let open = data.open_desk_id() == Some(workspace);
    let blank = mesa.is_blank();
    let mut entries = vec![entry(
        tr!("common-open"),
        lucide::layout_grid(),
        move || crate::space::open_space(workspace),
    )];
    if mesa.named {
        let pinned = mesa.pinned;
        entries.extend([
            entry(tr!("actions-edit"), lucide::square_pen(), move || {
                flows::edit_mesa(workspace);
            }),
            entry(
                if pinned {
                    tr!("actions-unpin-home")
                } else {
                    tr!("actions-pin-home")
                },
                lucide::pin(),
                move || flows::pin_mesa(workspace, !pinned),
            ),
            entry(tr!("actions-duplicate"), lucide::copy(), move || {
                flows::duplicate_mesa(workspace);
            }),
            entry(tr!("actions-share-desk"), lucide::share_2(), move || {
                flows::share_mesa(workspace);
            }),
        ]);
    } else {
        entries.push(ActionEntry::Item(
            Action::new(
                tr!("actions-save-desk"),
                run(move || flows::save_as_mesa(workspace)),
            )
            .icon(lucide::bookmark_plus())
            .enabled(!blank),
        ));
    }
    entries.push(ActionEntry::Divider);
    entries.push(ActionEntry::Item(
        Action::new(
            if open {
                tr!("actions-empty-desk")
            } else {
                tr!("actions-delete-desk")
            },
            run(move || flows::delete_mesa(workspace)),
        )
        .icon(if open { lucide::x() } else { lucide::trash_2() })
        .enabled(!open || !blank)
        .danger(),
    ));
    entries
}

/// Most mesas the selector lists before the full picker.
const SELECTOR_SHOWN: usize = 8;

/// Go to another mesa, or act on `current`.
#[must_use]
#[sismo::function("actions::mesa_selector")]
pub(crate) fn mesa_selector(
    data: &LibraryData,
    current: WorkspaceId,
    at: CursorPoint,
) -> Vec<ActionEntry> {
    use freya::icons::lucide;
    let desks = data.desks(crate::sync::known_device());
    let go = |id: WorkspaceId, icon: Bytes| {
        ActionEntry::Item(
            Action::new(
                data.workspace_title(id),
                run(move || crate::space::open_space(id)),
            )
            .icon(icon)
            .checked(id == current),
        )
    };
    let mut entries: Vec<ActionEntry> = desks
        .open
        .into_iter()
        .map(|w| go(w.id, lucide::files()))
        .collect();
    if !desks.saved.is_empty() {
        entries.push(ActionEntry::Header(tr!("actions-desks").into()));
        entries.extend(
            desks
                .saved
                .iter()
                .take(SELECTOR_SHOWN)
                .map(|w| go(w.id, lucide::layout_grid())),
        );
    }
    if desks.saved.len() > SELECTOR_SHOWN {
        entries.push(entry(
            tr!("home-desk-show-all", "count" => desks.saved.len()),
            lucide::ellipsis(),
            || flows::pickers::mesa_picker(tr!("actions-desks"), None, crate::space::open_space),
        ));
    }
    entries.push(ActionEntry::Divider);
    // It is open already.
    let own: Vec<ActionEntry> = for_mesa(data, current).into_iter().skip(1).collect();
    entries.push(submenu(
        tr!("actions-this-desk", "title" => data.workspace_title(current)),
        lucide::settings_2(),
        at,
        own,
    ));
    entries.push(entry(
        tr!("home-desk-new"),
        lucide::plus(),
        flows::create::new_mesa,
    ));
    entries
}

/// Show `entries` hanging from the pointer at `at`.
#[sismo::function("actions::show")]
pub fn show(entries: Vec<ActionEntry>, at: CursorPoint) {
    ActionList::new(entries).show(at);
}
