//! Settings › About › Remote diagnostics.

use freya::prelude::*;
use notin_i18n::tr;
use notin_plugin::UserMessage;
use notin_ui_kit::{Button, Group, ListRow, Section, Toast, ToastTone, Toasts, Trailing};

use super::{DiagnosticsSettings, MOBILE};
use crate::persist::Persisted;
use crate::screens::settings::{Setting, spot};

fn remember(remote: bool) {
    let settings = DiagnosticsSettings {
        remote,
        ..DiagnosticsSettings::load()
    };
    if let Err(err) = settings.save() {
        tracing::error!("diagnostics settings save: {err}");
    }
}

fn export() {
    let toast = match super::export() {
        Ok(path) => {
            let folder = super::export_dir().display().to_string();
            let file = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            Toast::new(tr!("settings-diagnostics-exported", "file" => file)).action(
                tr!("settings-diagnostics-show"),
                move |()| {
                    crate::external::open_url(&format!("file://{folder}"));
                },
            )
        }
        Err(err) => {
            Toast::new(tr!("errors-diagnostics-export", "reason" => err.kind().user_message()))
                .tone(ToastTone::Error)
        }
    };
    Toasts::get().show(toast);
}

/// Tells, once per crash, that the app closed on an error last time; the
/// report waits in the data folder for sismo.
pub fn announce_crash() {
    if super::take_unseen_crash().is_none() {
        return;
    }
    let toast = Toast::new(tr!("settings-diagnostics-crashed")).tone(ToastTone::Error);
    let toast = if MOBILE {
        toast
    } else {
        let folder = super::export_dir().display().to_string();
        toast.action(tr!("settings-diagnostics-show"), move |()| {
            crate::external::open_url(&format!("file://{folder}"));
        })
    };
    Toasts::get().show(toast);
}

/// The remote diagnostics switch, the pairing code while it runs and,
/// on desktop, the export.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct DiagnosticsSection {
    pub(crate) title: String,
    /// The row that closes the section.
    pub(crate) after: Element,
}

impl Component for DiagnosticsSection {
    fn render(&self) -> impl IntoElement {
        let mut code = use_state(super::pairing_code);
        let mut crashes = use_state(|| super::crash_reports().len());
        let on = code.read().is_some();
        let toggle = move |enable: bool| {
            if !enable {
                super::stop();
                remember(false);
                code.set(None);
                return;
            }
            match super::start() {
                Ok(()) => {
                    remember(true);
                    code.set(super::pairing_code());
                }
                Err(err) => {
                    Toasts::get().show(
                        Toast::new(tr!("errors-diagnostics-start", "reason" => err.user_message()))
                            .tone(ToastTone::Error),
                    );
                }
            }
        };
        let current = code.read().clone();
        let crash_count = *crashes.read();
        Section::new(self.title.clone()).child(
            Group::default()
                .divided()
                .child(spot(
                    Setting::Diagnostics,
                    ListRow::new(tr!("settings-diagnostics-remote"))
                        .subtitle(tr!("settings-diagnostics-remote-hint"))
                        .trailing(Trailing::Switch {
                            on,
                            on_toggle: EventHandler::new(toggle),
                        }),
                ))
                .maybe_child(current.map(|code| {
                    ListRow::new(tr!("settings-diagnostics-code"))
                        .subtitle(tr!("settings-diagnostics-code-hint"))
                        .explained()
                        .trailing(Trailing::Text(code.into()))
                }))
                .maybe_child((crash_count > 0).then(|| {
                    ListRow::new(tr!("settings-diagnostics-crashes"))
                        .subtitle(tr!(
                            "settings-diagnostics-crashes-hint",
                            "count" => crash_count
                        ))
                        .trailing(Trailing::Element(
                            Button::new(tr!("settings-diagnostics-crashes-delete"))
                                .in_row()
                                .on_press(move |_| {
                                    super::delete_crash_reports();
                                    crashes.set(super::crash_reports().len());
                                })
                                .into_element(),
                        ))
                }))
                .maybe_child((on && !MOBILE).then(|| {
                    ListRow::new(tr!("settings-diagnostics-export"))
                        .subtitle(tr!("settings-diagnostics-export-hint"))
                        .explained()
                        .trailing(Trailing::Element(
                            Button::new(tr!("settings-diagnostics-export-action"))
                                .in_row()
                                .on_press(|_| export())
                                .into_element(),
                        ))
                }))
                .child(self.after.clone()),
        )
    }
}
