//! Settings › Plugins: what is installed, turning plugins on and off,
//! their settings, and installing a new one.

use std::sync::Arc;

use freya::prelude::*;
use notin_plugin::UserMessage;
use notin_plugin::catalog::{Installed, Origin};
use notin_plugin::manifest::{Declared, PluginManifest};
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Button, Group, Icon, ListRow, ModalController, Notice, NoticeTone, Section, Sheet, SheetFooter,
    Switch, Text, TextRole, Toast, Toasts, Trailing,
};

use notin_i18n::tr;

use super::schema::SchemaForm;
use crate::plugins::dynamic::{self, Staged};
use crate::references::kind_color;
use crate::settings::SettingsStore;

#[sismo::function("settings::plugins_status")]
fn status(plugin: &Installed) -> String {
    match (&plugin.origin, plugin.is_active()) {
        (_, false) => tr!("settings-plugins-status-off"),
        (Origin::Builtin, true) => tr!("settings-plugins-status-builtin"),
        (Origin::ThirdParty { .. }, true) => tr!("settings-plugins-status-third-party"),
    }
}

#[sismo::function("settings::plugins_set_enabled")]
fn set_enabled(id: &str, on: bool) {
    crate::plugins::catalog::catalog_mut().set_enabled(id, on);
    #[cfg(not(any(
        target_os = "android",
        target_os = "ios",
        target_os = "tvos",
        target_os = "watchos",
        target_os = "visionos",
    )))]
    crate::app_actions::refresh();
    let mut store = SettingsStore::get();
    store.update(|s| {
        s.plugins.disabled.retain(|d| *d != id);
        if !on {
            s.plugins.disabled.push(id.to_owned());
        }
    });
    crate::plugins::content::index_library();
}

/// The Plugins section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Plugins;

impl Component for Plugins {
    #[sismo::function("settings::plugins")]
    fn render(&self) -> impl IntoElement {
        use freya::icons::lucide;
        let p = palette();
        // Re-render when a plugin is switched on or off.
        let _disabled = SettingsStore::get().read().plugins;
        // One plugin's page: the settings header carries its name and
        // the way back.
        let mut sub = super::use_subpage();
        let catalog = crate::plugins::catalog();
        if let Some(id) = sub.read().as_ref().map(|page| page.key.clone())
            && let Some(plugin) = catalog.plugin(&id)
        {
            let plugin = plugin.clone();
            drop(catalog);
            return Detail {
                plugin: Arc::new(plugin),
            }
            .into_element();
        }
        let rows: Vec<Element> = catalog
            .plugins()
            .iter()
            .map(|plugin| {
                let id = plugin.info.id.to_string();
                let name = plugin.info.name.to_string();
                let icon = plugin.kinds.first().map(|k| k.info());
                let toggle_id = id.clone();
                ListRow::new(plugin.info.name.clone())
                    .subtitle(tr!("settings-plugins-summary", "status" => status(plugin), "description" => plugin.info.description.to_string()))
                    .kind(
                        icon.as_ref()
                            .map_or_else(lucide::puzzle, |k| k.icon.clone()),
                        icon.map_or(p.t3, |k| kind_color(&p, k.color)),
                    )
                    .trailing(Trailing::Switch {
                        on: plugin.is_active(),
                        on_toggle: EventHandler::new(move |on| set_enabled(&toggle_id, on)),
                    })
                    .on_press(move |_| {
                        sub.set(Some(super::Subpage {
                            key: id.clone(),
                            title: name.clone(),
                        }));
                    })
                    .into_element()
            })
            .collect();
        let failed: Vec<Element> = catalog
            .failed()
            .iter()
            .map(|f| {
                ListRow::new(f.name.clone())
                    .subtitle(tr!("settings-plugins-failed", "reason" => f.reason.user_message()))
                    .icon(lucide::triangle_alert())
                    .danger(true)
                    .into_element()
            })
            .collect();
        drop(catalog);
        rect()
            .width(Size::fill())
            .spacing(20.0)
            .child(
                Group::default().child(
                    ListRow::new(tr!("settings-plugins-install"))
                        .subtitle(tr!("settings-plugins-install-hint"))
                        .icon(lucide::package_plus())
                        .chevron()
                        .on_press(|_| install()),
                ),
            )
            .child(
                Section::new(tr!("settings-plugins-installed"))
                    .child(Group::default().children(rows)),
            )
            .maybe_child((!failed.is_empty()).then(|| {
                Section::new(tr!("settings-plugins-with-problems"))
                    .child(Group::default().children(failed))
            }))
            .into_element()
    }
}

#[derive(Clone, Debug)]
struct Detail {
    plugin: Arc<Installed>,
}

impl PartialEq for Detail {
    fn eq(&self, other: &Self) -> bool {
        self.plugin.info == other.plugin.info && self.plugin.state == other.plugin.state
    }
}

impl Detail {
    /// Name, state, description and the on/off switch.
    #[sismo::function("settings::plugins_header")]
    fn header(&self) -> Rect {
        let plugin = &self.plugin;
        let id = plugin.info.id.to_string();
        rect()
            .width(Size::fill())
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::Flex)
            .spacing(12.0)
            .child(
                rect()
                    .width(Size::flex(1.0))
                    .spacing(4.0)
                    .child(Text::new(plugin.info.name.clone()).role(TextRole::Heading))
                    .child(
                        Text::new(tr!("settings-plugins-summary", "status" => status(plugin), "description" => plugin.info.description.to_string()))
                            .role(TextRole::Meta),
                    ),
            )
            .child(Switch::new(plugin.is_active()).on_toggle(move |on| set_enabled(&id, on)))
    }

    /// The kinds the plugin adds and what each creates.
    #[sismo::function("settings::plugins_adds")]
    fn adds(&self) -> Vec<Element> {
        let p = palette();
        self.plugin
            .kinds
            .iter()
            .map(|kind| {
                let info = kind.info();
                let creates = kind
                    .creation_entries()
                    .iter()
                    .map(|e| e.label.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                ListRow::new(info.label.clone())
                    .subtitle(if creates.is_empty() {
                        info.search_group.to_string()
                    } else {
                        tr!("settings-plugins-creates", "entries" => creates)
                    })
                    .kind(info.icon.clone(), kind_color(&p, info.color))
                    .into_element()
            })
            .collect()
    }

    /// For a builtin whose settings live in their own section of Settings,
    /// a row that goes there; otherwise the plain "no settings" line.
    #[sismo::function("settings::plugins_settings_elsewhere")]
    fn settings_elsewhere(&self) -> Element {
        let section = match &*self.plugin.info.id {
            notin_notes::KIND_ID => Some(super::Section::Notes),
            "io.notein.canvas" => Some(super::Section::Pen),
            _ => None,
        };
        section.map_or_else(
            || {
                Text::new(tr!("settings-plugins-no-settings"))
                    .role(TextRole::Hint)
                    .into_element()
            },
            |section| {
                Group::default()
                    .child(
                        ListRow::new(
                            tr!("settings-plugins-settings-in", "section" => section.label()),
                        )
                        .subtitle(tr!("settings-plugins-settings-in-hint"))
                        .icon(section.icon())
                        .chevron()
                        .on_press(move |_| {
                            ModalController::get().close();
                            super::open_at(section);
                        }),
                    )
                    .into_element()
            },
        )
    }

    /// Id, version, author, file and SDK, folded.
    #[sismo::function("settings::plugins_technical")]
    fn technical(&self, mut open: State<bool>) -> Group {
        use freya::icons::lucide;
        let plugin = &self.plugin;
        let file = match &plugin.origin {
            Origin::Builtin => tr!("settings-plugins-file-builtin"),
            Origin::ThirdParty { library, .. } => library.display().to_string(),
        };
        let details = [
            tr!("settings-plugins-tech-id", "id" => plugin.info.id.to_string()),
            tr!("settings-plugins-tech-version", "version" => plugin.info.version.to_string()),
            tr!("settings-plugins-tech-author", "author" => plugin.info.author.to_string()),
            tr!("settings-plugins-tech-file", "file" => file),
            tr!("settings-plugins-tech-sdk", "sdk" => notin_plugin::loader::SDK_ABI_VERSION.to_string()),
        ];
        Group::default()
            .child(
                ListRow::new(tr!("settings-plugins-tech"))
                    .icon(lucide::code())
                    .trailing(Trailing::Element(
                        Icon::new(if open() {
                            lucide::chevron_up()
                        } else {
                            lucide::chevron_down()
                        })
                        .size(16.0)
                        .color(palette().t3)
                        .into_element(),
                    ))
                    .on_press(move |_| {
                        let next = !open();
                        open.set(next);
                    }),
            )
            .maybe_child(open().then(|| {
                rect()
                    .padding((4.0, 16.0, 14.0, 16.0))
                    .spacing(4.0)
                    .children(details.map(|d| Text::new(d).role(TextRole::Meta).into_element()))
            }))
    }
}

impl Component for Detail {
    #[sismo::function("settings::detail")]
    fn render(&self) -> impl IntoElement {
        let technical = use_state(|| false);
        rect()
            .width(Size::fill())
            .spacing(18.0)
            .child(self.header())
            .child(
                Section::new(tr!("settings-plugins-adds"))
                    .child(Group::default().children(self.adds())),
            )
            .child(Section::new(tr!("common-settings")).child(
                self.plugin.settings.as_ref().map_or_else(
                    || self.settings_elsewhere(),
                    |settings| {
                        SchemaForm {
                            settings: Arc::clone(settings),
                        }
                        .into_element()
                    },
                ),
            ))
            .child(self.technical(technical))
    }
}

/// Pick a `.ntp` package and review it.
#[sismo::function("settings::plugins_install")]
fn install() {
    spawn(traced!("task::settings::plugin_install", async move {
        let picked = match crate::files::pick(
            &tr!("settings-plugins-install-pick"),
            &["ntp"],
            &["application/zip", "application/octet-stream"],
        )
        .await
        {
            Ok(Some(picked)) => picked,
            Ok(None) => return,
            Err(err) => {
                tracing::warn!("pick plugin: {err}");
                return;
            }
        };
        review_package(picked).await;
    }));
}

/// Review a `.ntp` package that was already read (picked, or opened
/// from the system). Only its manifest is read: the plugin's code first
/// runs when the user presses Install.
#[sismo::function("settings::plugins_review_package")]
pub async fn review_package(picked: crate::files::Picked) {
    let name = picked.name.clone();
    let (tx, rx) = flume::bounded(1);
    // Unpacking a large package must not stall the interface.
    let spawned = std::thread::Builder::new()
        .name("plugin-review".into())
        .spawn(move || {
            sismo::scope!("settings::plugins_unpack");
            let reviewed = Staged::unpack(&picked.bytes)
                .map_err(|err| err.user_message())
                .and_then(|staged| match dynamic::inspect(staged.folder()) {
                    Ok(resolved) => Ok((staged, resolved)),
                    Err(err) => Err(err.user_message()),
                });
            let _ = tx.send(reviewed);
        });
    if let Err(err) = spawned {
        tracing::warn!("plugin review thread: {err}");
        return;
    }
    match rx.recv_async().await {
        Ok(Ok((staged, resolved))) => review_sheet(Arc::new(staged), &resolved.manifest),
        Ok(Err(why)) => incompatible(&name, why),
        Err(_) => {}
    }
}

#[sismo::function("settings::plugins_incompatible")]
fn incompatible(name: &str, why: String) {
    Sheet::titled(tr!("settings-plugins-incompatible", "name" => name))
        .child(Notice::new(NoticeTone::Danger, why))
        .footer(SheetFooter::new([
            Button::new(tr!("common-close"))
                .ghost()
                .on_press(|_| ModalController::get().close())
                .into_element(),
            Button::new(tr!("settings-plugins-choose-another"))
                .primary()
                .on_press(|_| {
                    ModalController::get().close();
                    install();
                })
                .into_element(),
        ]))
        .push();
}

#[sismo::function("settings::plugins_review_sheet")]
/// What the manifest says the plugin adds. Installing checks the plugin
/// adds exactly that; a manifest that says nothing only gets a hint.
fn declared_adds(declared: Option<&Declared>) -> Element {
    use freya::icons::lucide;
    let Some(declared) = declared.filter(|declared| !declared.is_empty()) else {
        return Text::new(tr!("settings-plugins-review-later"))
            .role(TextRole::Hint)
            .into_element();
    };
    let rows: Vec<Element> = declared
        .kinds
        .iter()
        .map(|kind| {
            ListRow::new(kind.label.clone())
                .subtitle(tr!("settings-plugins-review-kind"))
                .icon(lucide::file_text())
                .into_element()
        })
        .chain(declared.entries.iter().map(|entry| {
            ListRow::new(entry.label.clone())
                .subtitle(tr!("settings-plugins-review-entry"))
                .icon(lucide::plus())
                .into_element()
        }))
        .collect();
    rect()
        .width(Size::fill())
        .spacing(8.0)
        .maybe_child((!rows.is_empty()).then(|| {
            Section::new(tr!("settings-plugins-adds")).child(Group::default().children(rows))
        }))
        .maybe_child((declared.settings > 0).then(|| {
            Text::new(tr!("settings-plugins-review-settings", "count" => declared.settings))
                .role(TextRole::Hint)
        }))
        .into_element()
}

fn review_sheet(staged: Arc<Staged>, manifest: &PluginManifest) {
    use freya::icons::lucide;
    let name = manifest.name.clone();
    let version = manifest.version.clone();
    let subtitle = manifest.author.as_ref().map_or_else(
        || tr!("settings-plugins-review-version", "version" => version.clone()),
        |author| tr!("settings-plugins-review-subtitle", "version" => version.clone(), "author" => author.clone()),
    );
    Sheet::titled(tr!("settings-plugins-review-title", "name" => name.clone()))
        .subtitle(subtitle)
        .child(
            rect()
                .width(Size::fill())
                .spacing(14.0)
                .maybe_child(manifest.description.clone().map(Text::new))
                .child(declared_adds(manifest.declared.as_ref()))
                .child(Notice::new(
                    NoticeTone::Warning,
                    tr!("settings-plugins-review-warning"),
                )),
        )
        .footer(SheetFooter::new([
            Button::new(tr!("common-cancel"))
                .ghost()
                .on_press(|_| ModalController::get().close())
                .into_element(),
            Button::new(tr!("settings-plugins-review-install"))
                .primary()
                .icon(lucide::download())
                .on_press(move |_| {
                    ModalController::get().close();
                    match dynamic::install(staged.folder()) {
                        Ok(installed) => {
                            crate::plugins::content::index_library();
                            #[cfg(not(any(
                                target_os = "android",
                                target_os = "ios",
                                target_os = "tvos",
                                target_os = "watchos",
                                target_os = "visionos",
                            )))]
                            crate::app_actions::refresh();
                            Toasts::get().show(Toast::new(
                                tr!("settings-plugins-installed-toast", "name" => installed),
                            ));
                        }
                        Err(err) => {
                            tracing::warn!("install plugin {name}: {err}");
                            incompatible(&name, err.user_message());
                        }
                    }
                })
                .into_element(),
        ]))
        .push();
}
