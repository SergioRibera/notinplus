//! Every setting by name, so the search of Settings finds the setting
//! and not only its section.

use notin_i18n::tr;
use notin_plugin::config::{ConfigFieldKind, ConfigValue};
use notin_plugin::fold;

use super::Section;
use super::apps::IS_PHONE;
use super::nav::{Place, Subpage};
use crate::app_actions::Switches;
use crate::settings::{
    ApprovePref, EntryRolePref, FingerDraw, PenDoubleTap, SettingsStore, TextSizePref, ThemePref,
    TrashRetention,
};

/// A setting of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Setting {
    Theme,
    Accent,
    TextSize,
    Language,
    ReduceMotion,
    Finger,
    Palm,
    DoubleTap,
    Beautify,
    SnapShapes,
    Brushes,
    Format,
    Quoting,
    ReferencesBeside,
    Space,
    TrashTime,
    Shortcuts,
    Export,
    Import,
    Recents,
    YourName,
    DeviceName,
    LinkDevice,
    Server,
    EntryRole,
    Approve,
    KeepInvites,
    InstallPlugin,
    AppsAccess,
    CommandLine,
    ForgetPermissions,
    CheckUpdates,
    DataFolder,
    Diagnostics,
    Licenses,
}

/// What a setting is called and says, and how it is now.
struct Described {
    title: String,
    /// What else finds it: its explanation and its options.
    words: Vec<String>,
    value: Option<String>,
}

impl Described {
    const fn new(title: String) -> Self {
        Self {
            title,
            words: Vec::new(),
            value: None,
        }
    }

    fn hint(mut self, hint: String) -> Self {
        self.words.push(hint);
        self
    }

    fn value(mut self, value: String) -> Self {
        self.value = Some(value);
        self
    }

    fn options(mut self, options: impl IntoIterator<Item = String>) -> Self {
        self.words.extend(options);
        self
    }

    fn switch(self, on: bool) -> Self {
        self.value(on_off(on))
    }
}

fn on_off(on: bool) -> String {
    if on {
        tr!("settings-value-on")
    } else {
        tr!("settings-value-off")
    }
}

impl Setting {
    pub(super) const ALL: [Self; 35] = [
        Self::Theme,
        Self::Accent,
        Self::TextSize,
        Self::Language,
        Self::ReduceMotion,
        Self::Finger,
        Self::Palm,
        Self::DoubleTap,
        Self::Beautify,
        Self::SnapShapes,
        Self::Brushes,
        Self::Format,
        Self::Quoting,
        Self::ReferencesBeside,
        Self::Space,
        Self::TrashTime,
        Self::Shortcuts,
        Self::Export,
        Self::Import,
        Self::Recents,
        Self::YourName,
        Self::DeviceName,
        Self::LinkDevice,
        Self::Server,
        Self::EntryRole,
        Self::Approve,
        Self::KeepInvites,
        Self::InstallPlugin,
        Self::AppsAccess,
        Self::CommandLine,
        Self::ForgetPermissions,
        Self::CheckUpdates,
        Self::DataFolder,
        Self::Diagnostics,
        Self::Licenses,
    ];

    pub(super) const fn section(self) -> Section {
        match self {
            Self::Theme | Self::Accent | Self::TextSize | Self::Language | Self::ReduceMotion => {
                Section::Appearance
            }
            Self::Finger
            | Self::Palm
            | Self::DoubleTap
            | Self::Beautify
            | Self::SnapShapes
            | Self::Brushes => Section::Pen,
            Self::Format | Self::Quoting | Self::ReferencesBeside => Section::Notes,
            Self::Space
            | Self::TrashTime
            | Self::Shortcuts
            | Self::Export
            | Self::Import
            | Self::Recents => Section::Library,
            Self::YourName | Self::DeviceName | Self::LinkDevice | Self::Server => Section::Devices,
            Self::EntryRole | Self::Approve | Self::KeepInvites => Section::Sharing,
            Self::InstallPlugin => Section::Plugins,
            Self::AppsAccess | Self::CommandLine | Self::ForgetPermissions => Section::Apps,
            Self::CheckUpdates | Self::DataFolder | Self::Diagnostics | Self::Licenses => {
                Section::About
            }
        }
    }

    /// Whether its row is on the page right now.
    fn is_shown(self) -> bool {
        match self {
            Self::CommandLine => !IS_PHONE && Switches::load().enabled,
            _ => true,
        }
    }

    fn described(self) -> Described {
        let settings = SettingsStore::get().peek();
        match self.section() {
            Section::Appearance => self.of_appearance(settings.appearance),
            Section::Pen => self.of_pen(&settings.pen),
            Section::Notes => self.of_notes(settings.notes),
            Section::Library => self.of_library(settings.library),
            Section::Sharing => self.of_sharing(settings.sessions),
            Section::Devices => self.of_devices(),
            Section::Plugins | Section::Apps | Section::About => self.of_the_rest(),
        }
    }

    fn of_appearance(self, now: crate::settings::AppearanceSettings) -> Described {
        match self {
            Self::Theme => Described::new(tr!("settings-appearance-theme"))
                .options(ThemePref::ALL.map(ThemePref::label))
                .value(now.theme.label()),
            Self::Accent => Described::new(tr!("settings-appearance-accent"))
                .hint(tr!("settings-appearance-accent-hint")),
            Self::TextSize => Described::new(tr!("settings-appearance-text-size"))
                .options(TextSizePref::ALL.map(TextSizePref::label))
                .value(now.text_size.label()),
            Self::Language => Described::new(tr!("settings-appearance-language"))
                .hint(tr!("settings-appearance-language-hint"))
                .options(notin_i18n::Lang::ALL.map(|lang| lang.native_name().to_owned()))
                .value(now.language.map_or_else(
                    || tr!("settings-appearance-language-device"),
                    |lang| lang.native_name().to_owned(),
                )),
            _ => Described::new(tr!("settings-appearance-reduce-motion"))
                .hint(tr!("settings-appearance-reduce-motion-hint"))
                .switch(now.reduce_motion),
        }
    }

    fn of_pen(self, now: &crate::settings::PenSettings) -> Described {
        match self {
            Self::Finger => Described::new(tr!("settings-pen-finger"))
                .hint(tr!("settings-pen-finger-hint"))
                .options(FingerDraw::ALL.map(FingerDraw::label))
                .value(now.finger_draws.label()),
            Self::Palm => Described::new(tr!("settings-pen-palm"))
                .hint(tr!("settings-pen-palm-hint"))
                .switch(now.palm_rejection),
            Self::DoubleTap => Described::new(tr!("settings-pen-double-tap"))
                .hint(tr!("settings-pen-double-tap-hint"))
                .options(PenDoubleTap::ALL.map(PenDoubleTap::label))
                .value(now.double_tap.label()),
            Self::Beautify => Described::new(tr!("settings-pen-beautify"))
                .hint(tr!("settings-pen-beautify-hint"))
                .switch(now.beautify_writing),
            Self::SnapShapes => Described::new(tr!("settings-pen-snap-shapes"))
                .hint(tr!("settings-pen-snap-shapes-hint"))
                .switch(now.snap_shapes),
            _ => Described::new(tr!("settings-brushes"))
                .hint(tr!("settings-brushes-row-hint"))
                .options(super::brushes::names()),
        }
    }

    fn of_notes(self, now: crate::settings::NotesSettings) -> Described {
        match self {
            Self::Format => {
                let options = [
                    tr!("settings-notes-format-rich"),
                    tr!("settings-notes-format-marks"),
                ];
                Described::new(tr!("settings-notes-format"))
                    .value(options[usize::from(now.show_markdown_marks)].clone())
                    .options(options)
            }
            Self::Quoting => {
                let options = [
                    tr!("settings-notes-quoting-live"),
                    tr!("settings-notes-quoting-copy"),
                ];
                Described::new(tr!("settings-notes-quoting"))
                    .value(options[usize::from(!now.live_quotes)].clone())
                    .options(options)
                    .hint(tr!("settings-notes-quoting-copy-hint"))
            }
            _ => Described::new(tr!("settings-notes-references-beside"))
                .hint(tr!("settings-notes-references-beside-hint"))
                .switch(now.open_refs_beside),
        }
    }

    fn of_library(self, now: crate::settings::LibrarySettings) -> Described {
        match self {
            Self::Space => Described::new(tr!("settings-library-usage")),
            Self::TrashTime => Described::new(tr!("settings-library-trash-keep"))
                .hint(tr!("settings-library-trash-hint"))
                .hint(tr!("common-trash"))
                .options(TrashRetention::ALL.map(TrashRetention::label))
                .value(now.trash_retention.label()),
            Self::Shortcuts => Described::new(tr!("settings-pen-shortcuts"))
                .hint(tr!("settings-pen-shortcuts-hint")),
            Self::Export => Described::new(tr!("settings-library-export"))
                .hint(tr!("settings-library-export-hint")),
            Self::Import => Described::new(tr!("settings-library-import"))
                .hint(tr!("settings-library-import-hint")),
            _ => Described::new(tr!("settings-library-recents-clear"))
                .hint(tr!("settings-library-recents")),
        }
    }

    fn of_devices(self) -> Described {
        let sync = crate::sync::snapshot();
        match self {
            Self::YourName => {
                let row = Described::new(tr!("settings-sessions-name"));
                match sync.user_name {
                    Some(name) => row.value(name),
                    None => row,
                }
            }
            Self::DeviceName => {
                let row = Described::new(tr!("settings-devices-this-device"));
                if sync.name.is_empty() {
                    row
                } else {
                    row.value(sync.name)
                }
            }
            Self::LinkDevice => Described::new(tr!("settings-devices-link-another"))
                .hint(tr!("settings-devices-scan-or-paste")),
            _ => Described::new(tr!("settings-devices-server"))
                .hint(tr!("settings-devices-server-none")),
        }
    }

    fn of_sharing(self, now: crate::settings::SessionSettings) -> Described {
        match self {
            Self::EntryRole => Described::new(tr!("collab-entry-role"))
                .hint(tr!("settings-sessions-entry-role-hint"))
                .options(EntryRolePref::ALL.map(EntryRolePref::label))
                .value(now.entry_role.label()),
            Self::Approve => Described::new(tr!("collab-approve-entry"))
                .hint(tr!("settings-sessions-approve-hint"))
                .options(ApprovePref::ALL.map(ApprovePref::label))
                .value(now.approve.label()),
            _ => Described::new(tr!("settings-sessions-keep-invites"))
                .hint(tr!("settings-sessions-keep-invites-hint"))
                .options(TrashRetention::ALL.map(TrashRetention::label))
                .value(now.recent_retention.label()),
        }
    }

    fn of_the_rest(self) -> Described {
        match self {
            Self::InstallPlugin => Described::new(tr!("settings-plugins-install"))
                .hint(tr!("settings-plugins-install-hint")),
            Self::AppsAccess => Described::new(tr!("settings-apps-enabled"))
                .hint(tr!("settings-apps-enabled-hint"))
                .switch(Switches::load().enabled),
            Self::CommandLine => Described::new(tr!("settings-apps-command-line"))
                .switch(Switches::load().command_line_is_open),
            Self::ForgetPermissions => {
                Described::new(tr!("settings-apps-forget")).hint(tr!("settings-apps-forget-hint"))
            }
            Self::CheckUpdates => {
                Described::new(tr!("update-automatic")).hint(tr!("update-automatic-hint"))
            }
            Self::DataFolder => Described::new(tr!("settings-about-data-folder"))
                .hint(tr!("settings-about-data-folder-hint")),
            Self::Diagnostics => Described::new(tr!("settings-diagnostics-remote"))
                .hint(tr!("settings-diagnostics-remote-hint")),
            _ => Described::new(tr!("settings-about-licenses")),
        }
    }
}

/// A setting the search found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Found {
    pub(super) title: String,
    pub(super) value: Option<String>,
    pub(super) section: Section,
    pub(super) sub: Option<Subpage>,
    pub(super) place: Place,
}

/// How well `query` (folded) fits; the lower the better.
fn fit(query: &str, title: &str, words: &[String]) -> Option<u8> {
    let title = fold(title);
    if title.starts_with(query) {
        Some(0)
    } else if title.contains(query) {
        Some(1)
    } else {
        words
            .iter()
            .any(|word| fold(word).contains(query))
            .then_some(2)
    }
}

/// The settings that say `query` in their name, explanation or options,
/// those of the plugins included; best first.
#[sismo::function("settings::find")]
pub(super) fn settings(query: &str) -> Vec<Found> {
    let query = fold(query.trim());
    if query.is_empty() {
        return Vec::new();
    }
    let own = Setting::ALL
        .into_iter()
        .filter(|setting| setting.is_shown())
        .filter_map(|setting| {
            let about = setting.described();
            let fit = fit(&query, &about.title, &about.words)?;
            Some((
                fit,
                Found {
                    title: about.title,
                    value: about.value,
                    section: setting.section(),
                    sub: None,
                    place: Place::Own(setting),
                },
            ))
        });
    let mut found: Vec<(u8, Found)> = own.chain(of_plugins(&query)).collect();
    found.sort_by_key(|(fit, _)| *fit);
    found.into_iter().map(|(_, found)| found).collect()
}

fn of_plugins(query: &str) -> Vec<(u8, Found)> {
    let catalog = crate::plugins::catalog();
    let mut found = Vec::new();
    for plugin in catalog.plugins().iter().filter(|p| p.is_active()) {
        let Some(settings) = &plugin.settings else {
            continue;
        };
        for field in settings.schema().fields {
            if !field.shown(|key| settings.get(key)) {
                continue;
            }
            let mut words = vec![field.help.clone()];
            let now = settings
                .get(&field.key)
                .unwrap_or_else(|| field.default.clone());
            let value = match (&field.kind, now) {
                (ConfigFieldKind::Bool, ConfigValue::Bool(on)) => Some(on_off(on)),
                (ConfigFieldKind::Enum { options }, ConfigValue::String(now)) => {
                    words.extend(options.iter().map(|o| o.label.clone()));
                    options
                        .iter()
                        .find(|o| o.value == now)
                        .map(|o| o.label.clone())
                }
                _ => None,
            };
            if let Some(fit) = fit(query, &field.label, &words) {
                found.push((
                    fit,
                    Found {
                        title: field.label,
                        value,
                        section: Section::Plugins,
                        sub: Some(Subpage {
                            key: plugin.info.id.to_string(),
                            title: plugin.info.name.to_string(),
                        }),
                        place: Place::Plugin {
                            plugin: plugin.info.id.to_string(),
                            key: field.key,
                        },
                    },
                ));
            }
        }
    }
    drop(catalog);
    found
}
