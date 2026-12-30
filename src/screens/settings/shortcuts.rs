//! Settings › Library: what the two bubbles over the + create.

use freya::prelude::*;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Action, ActionEntry, ActionList, Button, Group, Icon, KindBadge, Leading, ListRow,
    ModalController, Section, Sheet, Text, TextRole, Trailing,
};

use notin_i18n::tr;

use super::find::Setting;
use super::nav::spot;
use crate::references::kind_color;
use crate::settings::{EntryKey, SettingsStore};

/// Pick what shortcut `slot` creates, in a sheet over Settings.
#[sismo::function("settings::pen_pick_shortcut")]
fn pick_shortcut(slot: usize, current: Option<&EntryKey>) {
    let p = palette();
    let choose = move |key: Option<EntryKey>| {
        move |()| {
            ModalController::get().close();
            let key = key.clone();
            SettingsStore::get().update(|s| s.pen.fab_shortcuts[slot] = key);
        }
    };
    let mut entries = vec![ActionEntry::Item(
        Action::new(tr!("settings-pen-shortcut-none"), choose(None))
            .icon(freya::icons::lucide::circle_off())
            .checked(current.is_none()),
    )];
    entries.extend(
        crate::plugins::catalog()
            .entries()
            .into_iter()
            .map(|entry| {
                let key = EntryKey::new(entry.plugin.clone(), entry.entry.id.to_string());
                let chosen = current == Some(&key);
                ActionEntry::Item(
                    Action::new(entry.entry.label.clone(), choose(Some(key)))
                        .subtitle(entry.entry.subtitle.clone())
                        .icon(entry.entry.icon.clone())
                        .kind_color(kind_color(&p, entry.entry.color))
                        .checked(chosen),
                )
            }),
    );
    Sheet::titled(slot_title(slot))
        .subtitle(tr!("settings-pen-shortcut-pick-hint"))
        .on_back(|()| ModalController::get().close())
        .without_close()
        .width(420.0)
        .child(ActionList::new(entries))
        .push();
}

#[sismo::function("settings::pen_slot_title")]
fn slot_title(slot: usize) -> String {
    tr!("settings-pen-shortcut-slot", "slot" => slot + 1)
}

/// What shortcut bubble `slot` creates.
#[sismo::function("settings::pen_shortcut_row")]
fn shortcut_row(slot: usize, current: Option<EntryKey>) -> Element {
    let p = palette();
    let entry = current.as_ref().and_then(crate::flows::create::entry_for);
    let value = entry.as_ref().map_or_else(
        || tr!("settings-pen-shortcut-none"),
        |e| e.entry.label.to_string(),
    );
    let badge = entry.as_ref().map_or_else(
        || {
            Icon::new(freya::icons::lucide::circle_plus())
                .size(18.0)
                .color(p.t3)
                .into_element()
        },
        |e| KindBadge::new(e.entry.icon.clone(), kind_color(&p, e.entry.color)).into_element(),
    );
    ListRow::new(slot_title(slot))
        .subtitle(value)
        .leading(Leading::Element(badge))
        .trailing(Trailing::Element(
            Button::new(tr!("settings-pen-shortcut-change"))
                .in_row()
                .on_press(move |_| pick_shortcut(slot, current.as_ref()))
                .into_element(),
        ))
        .into_element()
}

/// The two shortcuts.
#[sismo::function("settings::shortcuts")]
pub(super) fn section() -> Section {
    let shortcuts = SettingsStore::get().read().pen.fab_shortcuts;
    Section::new(tr!("settings-pen-shortcuts"))
        .child(spot(
            Setting::Shortcuts,
            Group::default().divided_after_icons().children(
                shortcuts
                    .into_iter()
                    .enumerate()
                    .map(|(slot, current)| shortcut_row(slot, current)),
            ),
        ))
        .child(Text::new(tr!("settings-pen-shortcuts-hint")).role(TextRole::Hint))
}
