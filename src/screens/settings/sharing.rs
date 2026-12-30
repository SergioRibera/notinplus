//! Settings › Sharing: what a new invitation does, and the lasting
//! shares this device is in.

use freya::prelude::*;
use notin_ui_kit::{Group, ListRow, Section, Segmented, Text, TextRole};

use notin_i18n::tr;
use notin_sync::ShareMode;

use super::find::Setting;
use super::nav::{Nav, spot};
use crate::settings::{ApprovePref, EntryRolePref, SessionSettings, SettingsStore, TrashRetention};
use crate::sync::ShareView;

/// The Sharing section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sharing;

/// One lasting share, as a row that opens its session sheet.
#[sismo::function("settings::sessions_share_row")]
fn share_row(share: &ShareView) -> ListRow {
    let id = share.id;
    let who = if share.is_owner {
        tr!("collab-you-organize")
    } else {
        tr!("collab-organized-by", "name" => share.owner.name.as_str())
    };
    let count = share.docs.len();
    let about = if share.folder.is_some() {
        tr!("settings-sessions-share-folder", "count" => count, "who" => who)
    } else {
        tr!("settings-sessions-share-documents", "count" => count, "who" => who)
    };
    ListRow::new(share.title.clone())
        .subtitle(about)
        .leading(notin_ui_kit::Leading::Element(
            notin_ui_kit::Avatar::new(
                crate::screens::collab::initials(&share.owner.name),
                crate::screens::collab::person_color(share.owner.device),
            )
            .into_element(),
        ))
        .chevron()
        .on_press(move |_| crate::screens::collab::session(id))
}

/// The options of a setting, `now` being the chosen one.
fn options<T: Copy + PartialEq + 'static, const N: usize>(
    all: [T; N],
    label: fn(T) -> String,
    now: T,
    choose: fn(&mut SessionSettings, T),
) -> Segmented {
    let selected = all.iter().position(|one| *one == now).unwrap_or(0);
    Segmented::new(all.map(label), selected).on_select(move |i: usize| {
        SettingsStore::get().update(|s| choose(&mut s.sessions, all[i]));
        crate::screens::collab::prune_recents();
    })
}

/// What a new invitation does until it is changed.
#[sismo::function("settings::sharing_defaults")]
fn defaults(now: &SessionSettings) -> Group {
    Group::default()
        .divided()
        .child(spot(
            Setting::EntryRole,
            ListRow::new(tr!("collab-entry-role"))
                .subtitle(tr!("settings-sessions-entry-role-hint"))
                .choice_under(options(
                    EntryRolePref::ALL,
                    EntryRolePref::label,
                    now.entry_role,
                    |s, role| s.entry_role = role,
                )),
        ))
        .child(spot(
            Setting::Approve,
            ListRow::new(tr!("collab-approve-entry"))
                .subtitle(tr!("settings-sessions-approve-hint"))
                .choice_under(options(
                    ApprovePref::ALL,
                    ApprovePref::label,
                    now.approve,
                    |s, approve| s.approve = approve,
                )),
        ))
        .child(spot(
            Setting::KeepInvites,
            ListRow::new(tr!("settings-sessions-keep-invites"))
                .subtitle(tr!("settings-sessions-keep-invites-hint"))
                .choice_under(options(
                    TrashRetention::ALL,
                    TrashRetention::label,
                    now.recent_retention,
                    |s, time| s.recent_retention = time,
                )),
        ))
}

impl Component for Sharing {
    #[sismo::function("settings::sharing")]
    fn render(&self) -> impl IntoElement {
        let nav = Nav::get();
        let snapshot = crate::sync::use_sync().read().clone();
        let settings = SettingsStore::get().read().sessions;
        let lasting: Vec<Element> = snapshot
            .shares
            .iter()
            .filter(|s| s.mode == ShareMode::Permanent)
            .map(|s| share_row(s).into_element())
            .collect();
        let none_lasting = lasting.is_empty();
        let name = snapshot.user_name.as_ref().unwrap_or(&snapshot.name);
        rect()
            .width(Size::fill())
            .spacing(24.0)
            .child(
                Group::default().child(
                    ListRow::new(tr!("settings-sessions-seen-as", "name" => name.as_str()))
                        .subtitle(tr!("settings-sessions-seen-as-hint"))
                        .explained()
                        .icon(freya::icons::lucide::user_round())
                        .chevron()
                        .on_press(move |_| nav.show(Setting::YourName)),
                ),
            )
            .child(Section::new(tr!("settings-sessions-defaults")).child(defaults(&settings)))
            .child(
                Section::new(tr!("settings-sessions-lasting"))
                    .maybe_child(none_lasting.then(|| {
                        Text::new(tr!("settings-sessions-lasting-empty")).role(TextRole::Hint)
                    }))
                    .maybe_child(
                        (!none_lasting)
                            .then(|| Group::default().divided_after_icons().children(lasting)),
                    ),
            )
            .into_element()
    }
}
