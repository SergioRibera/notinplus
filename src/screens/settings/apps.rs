//! Settings › Other apps: whether they get in, and the notes they changed.

use freya::prelude::*;
use notin_ui_kit::{
    Button, ConfirmButton, Group, ListRow, Section, Text, TextRole, Toast, ToastTone, Toasts,
    Trailing, width_class,
};

use notin_i18n::tr;

use super::find::Setting;
use super::nav::spot;
use crate::app_actions::{self, Switches};
use crate::state::LibraryView;

/// The section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Apps;

/// No command line there.
pub(super) const IS_PHONE: bool = cfg!(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "watchos",
    target_os = "visionos",
));

/// How the person runs this program from a terminal.
fn command() -> String {
    let program = std::env::current_exe()
        .ok()
        .and_then(|path| Some(path.file_stem()?.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "notinplus".to_owned());
    format!("{program} actions")
}

fn switch(
    mut switches: State<Switches>,
    on: bool,
    change: impl Fn(&mut Switches, bool) + 'static,
) -> Trailing {
    Trailing::Switch {
        on,
        on_toggle: EventHandler::new(move |on| {
            let mut now = *switches.peek();
            change(&mut now, on);
            match now.apply() {
                Ok(()) => switches.set(now),
                Err(err) => {
                    tracing::warn!("access of other apps: {err}");
                    Toasts::get()
                        .show(Toast::new(tr!("settings-apps-save-failed")).tone(ToastTone::Error));
                }
            }
        }),
    }
}

/// The notes other apps changed, with the way back.
fn edited(mut version: State<u32>) -> Group {
    let _ = version.read();
    let notes = LibraryView::get()
        .data()
        .map(|library| app_actions::edited_by_apps(&library))
        .unwrap_or_default();
    let now = crate::format::now();
    if notes.is_empty() {
        return Group::default()
            .child(ListRow::new(tr!("settings-apps-edited-empty")).enabled(false));
    }
    Group::default()
        .divided()
        .children(notes.into_iter().map(|(item, name, before)| {
            let meta = tr!(
                "settings-apps-edited-meta",
                "client" => before.client,
                "when" => crate::format::ago(before.at, now).to_lowercase(),
            );
            let keep = Button::new(tr!("settings-apps-keep"))
                .in_row()
                .on_press(move |_| {
                    app_actions::forget(item);
                    *version.write() += 1;
                });
            let go_back = Button::new(tr!("app-actions-go-back"))
                .in_row()
                .on_press(move |_| {
                    app_actions::window::go_back(item);
                    *version.write() += 1;
                });
            let row = ListRow::new(name).subtitle(meta).explained();
            if width_class().is_compact() {
                let half =
                    |button: Button| rect().width(Size::flex(1.0)).child(button.full_width());
                row.below(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::Flex)
                        .spacing(10.0)
                        .child(half(keep))
                        .child(half(go_back)),
                )
            } else {
                row.trailing(Trailing::Element(
                    rect()
                        .horizontal()
                        .spacing(8.0)
                        .child(keep.ghost())
                        .child(go_back)
                        .into_element(),
                ))
            }
            .into_element()
        }))
}

/// Make every app ask again.
fn forget_permissions() {
    let toast = match app_actions::forget_permissions() {
        Ok(()) => Toast::new(tr!("settings-apps-forgotten")),
        Err(err) => {
            tracing::warn!("access of other apps: {err}");
            Toast::new(tr!("settings-apps-save-failed")).tone(ToastTone::Error)
        }
    };
    Toasts::get().show(toast);
}

impl Component for Apps {
    #[sismo::function("settings::apps")]
    fn render(&self) -> impl IntoElement {
        let switches = use_state(Switches::load);
        let version = use_state(|| 0_u32);
        let now = *switches.read();
        let access = Group::default()
            .divided()
            .child(spot(
                Setting::AppsAccess,
                ListRow::new(tr!("settings-apps-enabled"))
                    .subtitle(tr!("settings-apps-enabled-hint"))
                    .trailing(switch(switches, now.enabled, |s, on| s.enabled = on)),
            ))
            .maybe_child((now.enabled && !IS_PHONE).then(|| {
                spot(
                    Setting::CommandLine,
                    ListRow::new(tr!("settings-apps-command-line"))
                        .subtitle(tr!("settings-apps-command-line-hint", "command" => command()))
                        .trailing(switch(switches, now.command_line_is_open, |s, on| {
                            s.command_line_is_open = on;
                        })),
                )
            }));
        rect()
            .width(Size::fill())
            .spacing(24.0)
            .child(Section::new(tr!("settings-apps-access")).child(access))
            .child(
                Section::new(tr!("settings-apps-edited"))
                    .child(edited(version))
                    .child(Text::new(tr!("settings-apps-edited-hint")).role(TextRole::Hint)),
            )
            .child(
                Section::new(tr!("settings-apps-permissions")).child(
                    Group::default().child(spot(
                        Setting::ForgetPermissions,
                        ListRow::new(tr!("settings-apps-forget"))
                            .subtitle(tr!("settings-apps-forget-hint"))
                            .danger(true)
                            .confirm(ConfirmButton::new(
                                tr!("settings-apps-forget-action"),
                                |()| forget_permissions(),
                            )),
                    )),
                ),
            )
    }
}
