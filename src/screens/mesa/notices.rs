//! Strips under a pane's header that tell what is going on with its
//! document, never blocking it: offline, paused, read only. And what
//! shows in place of a document that is no longer there.

use std::sync::Arc;

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{Button, EmptyState, Icon, Text, TextRole, tokens};

use super::Ops;
use crate::library::{LibraryData, PaneId, PaneTab, TabTarget, days_left};
use crate::settings::SettingsStore;

/// What a notice says and the actions it offers.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Notice {
    Offline,
    ReadOnly {
        owner: String,
        share: notin_sync::ShareId,
    },
    /// A one-off session whose organizer closed the app without ending
    /// it: nothing moves until they are back.
    Paused {
        owner: String,
        share: notin_sync::ShareId,
    },
}

impl Notice {
    #[sismo::function("mesa::notices_for_tab")]
    fn for_tab(tab: &PaneTab, data: &LibraryData) -> Option<Self> {
        let TabTarget::Item(id) = tab.target else {
            return None;
        };
        data.item(id).filter(|item| item.trashed.is_none())?;
        let share = crate::sync::share_of(id)?;
        if share.paused() {
            return Some(Self::Paused {
                owner: share.owner.name,
                share: share.id,
            });
        }
        if !share.can_edit {
            return Some(Self::ReadOnly {
                owner: share.owner.name,
                share: share.id,
            });
        }
        // A shared document travels with the session: it is offline when
        // nobody else in it is reachable, whatever this user's own devices do.
        let snapshot = crate::sync::snapshot();
        let offline = !share.anyone_here(snapshot.device) && !share.relay_online;
        offline.then_some(Self::Offline)
    }
}

/// What the tab at `index` of `pane` shows instead of its document when
/// it is in the trash or gone: how to get it back, or take it away.
#[sismo::function("mesa::missing")]
pub(super) fn missing(
    tab: &PaneTab,
    data: &LibraryData,
    ops: Ops,
    pane: PaneId,
    index: usize,
) -> Option<Element> {
    use freya::icons::lucide;
    let TabTarget::Item(id) = tab.target else {
        return None;
    };
    let closing = tab.clone();
    let take_away = Button::new(tr!("mesa-missing-remove"))
        .on_press(move |_| ops.close_tab(pane, index, &closing));
    let Some(item) = data.item(id) else {
        return Some(
            EmptyState::new(lucide::file_x(), tr!("mesa-tab-gone"))
                .body(tr!("mesa-notice-gone", "name" => tr!("mesa-notice-this-document")))
                .action(take_away.tonal())
                .into_element(),
        );
    };
    let trashed = item.trashed.as_ref()?;
    let batch = trashed.batch;
    let retention = SettingsStore::get().read().library.trash_retention.millis();
    let text = days_left(trashed.at, crate::format::now(), retention).map_or_else(
        || tr!("mesa-notice-trashed", "name" => item.name.clone()),
        |days| tr!("mesa-notice-trashed-days", "name" => item.name.clone(), "days" => days),
    );
    Some(
        EmptyState::new(lucide::trash_2(), item.name.clone())
            .body(text)
            .action(
                rect()
                    .horizontal()
                    .spacing(8.0)
                    .child(
                        Button::new(tr!("mesa-notice-restore"))
                            .primary()
                            .on_press(move |_| {
                                crate::state::edit(
                                    crate::state::LibraryEdit::Restore,
                                    async move |lib| lib.restore_batch(batch).await.map(drop),
                                );
                            }),
                    )
                    .child(take_away.tonal()),
            )
            .into_element(),
    )
}

/// The notice of a tab, if any.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct TabNotice {
    pub(super) data: Arc<LibraryData>,
    pub(super) tab: PaneTab,
}

impl Component for TabNotice {
    #[sismo::function("mesa::tab_notice")]
    fn render(&self) -> impl IntoElement {
        use freya::icons::lucide;
        let p = palette();
        let _sync = crate::sync::use_sync().read().online.len();
        let Some(notice) = Notice::for_tab(&self.tab, &self.data) else {
            return rect().into_element();
        };
        let (icon, tone, text, actions): (Bytes, Color, String, Vec<Element>) = match notice {
            Notice::Offline => (
                lucide::wifi_off(),
                p.warn,
                tr!("mesa-notice-offline"),
                Vec::new(),
            ),
            Notice::ReadOnly { owner, share } => (
                lucide::eye(),
                p.accent,
                tr!("mesa-notice-read-only", "owner" => owner),
                vec![
                    Button::new(tr!("mesa-notice-see-session"))
                        .ghost()
                        .small()
                        .on_press(move |_| crate::screens::collab::session(share))
                        .into_element(),
                ],
            ),
            Notice::Paused { owner, share } => (
                lucide::pause(),
                p.warn,
                tr!("mesa-notice-paused", "owner" => owner),
                vec![
                    Button::new(tr!("common-see"))
                        .ghost()
                        .small()
                        .on_press(move |_| crate::screens::collab::session(share))
                        .into_element(),
                ],
            ),
        };
        rect()
            .width(Size::fill())
            .padding((8.0, 12.0))
            .background(tone.with_a(28))
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::Flex)
            .spacing(10.0)
            .a11y_role(AccessibilityRole::Status)
            .child(Icon::new(icon).size(tokens::size::ICON_SM).color(tone))
            .child(Text::new(text).role(TextRole::Meta).color(p.t1).fill())
            .children(actions)
            .into_element()
    }
}
