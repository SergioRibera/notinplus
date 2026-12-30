//! User settings (Ajustes): appearance, pen, notes and library.
//!
//! Stored and sent to the person's other devices by [`stored`]; one
//! reactive [`SettingsStore`] in the app root.
//! Screens read a section, edit it through [`SettingsStore::update`],
//! and the store writes the file and re-applies the appearance.

pub(crate) mod stored;

use freya::prelude::*;
use notin_i18n::{Lang, tr};
use notin_ui_kit::theme::{Appearance, TextSize, ThemeChoice, ThemeHandle, ThemeKind};

/// Theme the user picked.
#[istmo::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ThemePref {
    Automatic,
    #[default]
    Noche,
    Dia,
    Sepia,
    Contraste,
    Oled,
}

impl ThemePref {
    /// Settings order.
    pub const ALL: [Self; 6] = [
        Self::Automatic,
        Self::Noche,
        Self::Dia,
        Self::Sepia,
        Self::Contraste,
        Self::Oled,
    ];

    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Automatic => tr!("common-automatic"),
            Self::Noche => tr!("settings-theme-night"),
            Self::Dia => tr!("settings-theme-day"),
            Self::Sepia => tr!("settings-theme-sepia"),
            Self::Contraste => tr!("settings-theme-contrast"),
            Self::Oled => tr!("settings-theme-oled"),
        }
    }
}

impl From<ThemePref> for ThemeChoice {
    fn from(pref: ThemePref) -> Self {
        match pref {
            ThemePref::Automatic => Self::Automatic,
            ThemePref::Noche => Self::Fixed(ThemeKind::Noche),
            ThemePref::Dia => Self::Fixed(ThemeKind::Dia),
            ThemePref::Sepia => Self::Fixed(ThemeKind::Sepia),
            ThemePref::Contraste => Self::Fixed(ThemeKind::Contraste),
            ThemePref::Oled => Self::Fixed(ThemeKind::Oled),
        }
    }
}

/// Interface text size step.
#[istmo::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TextSizePref {
    Small,
    #[default]
    Default,
    Large,
    Larger,
}

impl TextSizePref {
    pub const ALL: [Self; 4] = [Self::Small, Self::Default, Self::Large, Self::Larger];

    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Small => tr!("settings-appearance-text-small"),
            Self::Default => tr!("settings-appearance-text-normal"),
            Self::Large => tr!("settings-appearance-text-large"),
            Self::Larger => tr!("settings-appearance-text-larger"),
        }
    }
}

impl From<TextSizePref> for TextSize {
    fn from(pref: TextSizePref) -> Self {
        match pref {
            TextSizePref::Small => Self::Small,
            TextSizePref::Default => Self::Default,
            TextSizePref::Large => Self::Large,
            TextSizePref::Larger => Self::Larger,
        }
    }
}

/// Settings › Apariencia.
#[istmo::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct AppearanceSettings {
    pub theme: ThemePref,
    /// Interface accent as RGB; `None` keeps the theme's own.
    pub accent: Option<[u8; 3]>,
    pub text_size: TextSizePref,
    pub reduce_motion: bool,
    /// Interface language; `None` follows the device.
    pub language: Option<Lang>,
}

impl AppearanceSettings {
    /// Language the interface shows: the chosen one, else `device`.
    #[must_use]
    pub fn interface_lang(&self, device: Lang) -> Lang {
        self.language.unwrap_or(device)
    }
}

/// Supported language of `locale`, else [`Lang::FALLBACK`].
fn lang_of(locale: Option<&istmo::plugins::Locale>) -> Lang {
    locale
        .and_then(|locale| Lang::from_locale(&locale.bcp47))
        .unwrap_or(Lang::FALLBACK)
}

/// Supported language of the device locale istmo reports.
fn device_lang() -> Lang {
    let locale = istmo::plugins::SystemInfoClient::acquire()
        .and_then(|info| info.current_locale())
        .map_err(|err| tracing::warn!("system locale: {err}"))
        .ok()
        .flatten();
    lang_of(locale.as_ref())
}

impl From<AppearanceSettings> for Appearance {
    fn from(s: AppearanceSettings) -> Self {
        Self {
            theme: s.theme.into(),
            accent: s.accent.map(|[r, g, b]| Color::from_rgb(r, g, b)),
            text_size: s.text_size.into(),
            reduce_motion: s.reduce_motion,
        }
    }
}

/// Whether a finger draws on the canvas.
#[istmo::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FingerDraw {
    /// Draws until a pen is seen on this device; then the finger pans.
    #[default]
    Automatic,
    Always,
    Never,
}

impl FingerDraw {
    pub const ALL: [Self; 3] = [Self::Automatic, Self::Always, Self::Never];

    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Automatic => tr!("common-automatic"),
            Self::Always => tr!("common-yes"),
            Self::Never => tr!("common-no"),
        }
    }

    /// Resolve against whether this device has shown a pen.
    #[must_use]
    pub const fn finger_draws(self, pen_seen: bool) -> bool {
        match self {
            Self::Automatic => !pen_seen,
            Self::Always => true,
            Self::Never => false,
        }
    }
}

/// What a pen's double tap (where supported) does.
#[istmo::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PenDoubleTap {
    #[default]
    Eraser,
    LastBrush,
    Nothing,
}

impl PenDoubleTap {
    pub const ALL: [Self; 3] = [Self::Eraser, Self::LastBrush, Self::Nothing];

    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Eraser => tr!("settings-pen-tap-eraser"),
            Self::LastBrush => tr!("settings-pen-tap-last-brush"),
            Self::Nothing => tr!("settings-pen-tap-nothing"),
        }
    }
}

/// A creation entry by its plugin and entry ids.
#[istmo::message]
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntryKey {
    pub plugin: String,
    pub entry: String,
}

impl EntryKey {
    #[must_use]
    pub fn new(plugin: impl Into<String>, entry: impl Into<String>) -> Self {
        Self {
            plugin: plugin.into(),
            entry: entry.into(),
        }
    }
}

/// Settings › Lápiz y escritura.
#[istmo::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PenSettings {
    pub finger_draws: FingerDraw,
    /// Ignore hand contacts while the pen is down.
    pub palm_rejection: bool,
    pub double_tap: PenDoubleTap,
    /// Straighten and even out each handwritten word once it is done.
    pub beautify_writing: bool,
    /// Holding the pen still at the end of a stroke snaps it to a figure.
    pub snap_shapes: bool,
    /// The two bubbles above the + button.
    pub fab_shortcuts: [Option<EntryKey>; 2],
}

impl Default for PenSettings {
    fn default() -> Self {
        Self {
            finger_draws: FingerDraw::Automatic,
            palm_rejection: true,
            double_tap: PenDoubleTap::Eraser,
            beautify_writing: true,
            snap_shapes: true,
            fab_shortcuts: [None, None],
        }
    }
}

/// Settings › Notas.
#[istmo::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotesSettings {
    /// Show `**markdown**` marks near the caret instead of only the
    /// formatted text.
    pub show_markdown_marks: bool,
    /// Tapping a reference chip opens the target in the other pane.
    pub open_refs_beside: bool,
    /// Quoted content keeps showing what its source holds now, instead
    /// of being copied as text of the note.
    pub live_quotes: bool,
}

impl Default for NotesSettings {
    fn default() -> Self {
        Self {
            show_markdown_marks: false,
            open_refs_beside: true,
            live_quotes: true,
        }
    }
}

/// How long trashed records are kept.
#[istmo::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TrashRetention {
    Days7,
    #[default]
    Days30,
    Days90,
    Never,
}

impl TrashRetention {
    pub const ALL: [Self; 4] = [Self::Days7, Self::Days30, Self::Days90, Self::Never];

    #[must_use]
    pub const fn days(self) -> Option<u32> {
        match self {
            Self::Days7 => Some(7),
            Self::Days30 => Some(30),
            Self::Days90 => Some(90),
            Self::Never => None,
        }
    }

    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Days7 => tr!("settings-retention-days", "days" => 7),
            Self::Days30 => tr!("settings-retention-days", "days" => 30),
            Self::Days90 => tr!("settings-retention-days", "days" => 90),
            Self::Never => tr!("common-never"),
        }
    }

    /// Retention in milliseconds; `None` keeps forever.
    #[must_use]
    pub const fn millis(self) -> Option<u64> {
        crate::library::retention_millis(self.days())
    }
}

/// Order of the library grid.
#[istmo::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SortOrder {
    #[default]
    Modified,
    Created,
    Name,
    Kind,
}

impl SortOrder {
    pub const ALL: [Self; 4] = [Self::Modified, Self::Created, Self::Name, Self::Kind];

    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Modified => tr!("settings-sort-modified"),
            Self::Created => tr!("settings-sort-created"),
            Self::Name => tr!("common-name"),
            Self::Kind => tr!("settings-sort-kind"),
        }
    }
}

/// How the library shows its documents.
#[istmo::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ShelfLayout {
    #[default]
    Grid,
    List,
}

/// Settings › Plugins.
#[istmo::message]
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PluginPrefs {
    /// Ids of plugins the user turned off.
    pub disabled: Vec<String>,
}

/// Settings › Biblioteca, plus how Home was last arranged.
#[istmo::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct LibrarySettings {
    pub trash_retention: TrashRetention,
    pub sort: SortOrder,
    pub layout: ShelfLayout,
}

/// The role a new invitation grants by default.
#[istmo::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum EntryRolePref {
    Viewer,
    #[default]
    Editor,
    CoOrganizer,
}

impl EntryRolePref {
    pub const ALL: [Self; 3] = [Self::Viewer, Self::Editor, Self::CoOrganizer];

    #[must_use]
    pub const fn role(self) -> notin_sync::Role {
        match self {
            Self::Viewer => notin_sync::Role::Viewer,
            Self::Editor => notin_sync::Role::Editor,
            Self::CoOrganizer => notin_sync::Role::CoOrganizer,
        }
    }

    #[must_use]
    pub const fn of(role: notin_sync::Role) -> Self {
        match role {
            notin_sync::Role::Viewer => Self::Viewer,
            notin_sync::Role::Editor => Self::Editor,
            notin_sync::Role::CoOrganizer | notin_sync::Role::Owner => Self::CoOrganizer,
        }
    }

    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Viewer => tr!("collab-role-viewer"),
            Self::Editor => tr!("collab-role-editor"),
            Self::CoOrganizer => tr!("collab-role-co-organizer"),
        }
    }
}

/// Whether a new share asks an organizer before letting people in.
#[istmo::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ApprovePref {
    /// One-off sessions let people straight in; permanent shares and
    /// folders ask first.
    #[default]
    ByKind,
    Always,
    Never,
}

impl ApprovePref {
    pub const ALL: [Self; 3] = [Self::ByKind, Self::Always, Self::Never];

    /// Whether a share of `mode` (a folder counts as permanent) asks.
    #[must_use]
    pub const fn for_mode(self, mode: notin_sync::ShareMode) -> bool {
        match self {
            Self::ByKind => matches!(mode, notin_sync::ShareMode::Permanent),
            Self::Always => true,
            Self::Never => false,
        }
    }

    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::ByKind => tr!("settings-sessions-approve-by-kind"),
            Self::Always => tr!("settings-sessions-approve-always"),
            Self::Never => tr!("settings-sessions-approve-never"),
        }
    }
}

/// Settings › Sesiones: how this person shows up and what a new
/// invitation does.
#[istmo::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct SessionSettings {
    pub entry_role: EntryRolePref,
    pub approve: ApprovePref,
    /// How long invitations of sessions left or ended are kept, for
    /// going back in or opening them again.
    pub recent_retention: TrashRetention,
}

/// Every user setting.
#[istmo::message]
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Settings {
    pub appearance: AppearanceSettings,
    pub pen: PenSettings,
    pub notes: NotesSettings,
    pub library: LibrarySettings,
    pub plugins: PluginPrefs,
    pub sessions: SessionSettings,
}

static PEN_DOUBLE_TAP: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

impl Settings {
    /// The stored settings, outside the store (before the interface
    /// starts).
    #[must_use]
    pub fn load() -> Self {
        stored::load()
    }

    /// Uses the stored settings, the language among them, in a process
    /// without the interface.
    pub(crate) fn use_without_interface() {
        Self::load().publish(device_lang());
    }

    /// The pen shortcut action, readable off the UI thread (the pen
    /// pump runs on its own).
    #[must_use]
    pub fn current_pen_double_tap() -> PenDoubleTap {
        match PEN_DOUBLE_TAP.load(std::sync::atomic::Ordering::Relaxed) {
            1 => PenDoubleTap::LastBrush,
            2 => PenDoubleTap::Nothing,
            _ => PenDoubleTap::Eraser,
        }
    }

    #[sismo::function("settings::publish")]
    fn publish(&self, device: Lang) {
        let code = match self.pen.double_tap {
            PenDoubleTap::Eraser => 0,
            PenDoubleTap::LastBrush => 1,
            PenDoubleTap::Nothing => 2,
        };
        PEN_DOUBLE_TAP.store(code, std::sync::atomic::Ordering::Relaxed);
        let lang = self.appearance.interface_lang(device);
        if lang != notin_i18n::Lang::current() {
            lang.make_current();
            crate::plugins::catalog::set_lang(lang);
        }
    }
}

/// Reactive settings, provided once at the app root.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SettingsStore {
    state: State<Settings>,
    theme: ThemeHandle,
    /// Supported language of the device locale, kept up to date.
    device: State<Lang>,
}

impl std::fmt::Debug for SettingsStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsStore").finish_non_exhaustive()
    }
}

impl SettingsStore {
    /// The store installed by [`use_settings_root`].
    #[must_use]
    pub fn get() -> Self {
        consume_root_context::<Self>()
    }

    /// The store, when called inside the app.
    #[must_use]
    pub fn try_get() -> Option<Self> {
        try_consume_root_context::<Self>()
    }

    /// Current settings; subscribes the caller.
    #[must_use]
    pub fn read(&self) -> Settings {
        self.state.read().clone()
    }

    /// Current settings without subscribing (event handlers).
    #[must_use]
    pub fn peek(&self) -> Settings {
        self.state.peek().clone()
    }

    /// Language the interface shows; subscribes the caller to the
    /// settings and to the device locale.
    #[must_use]
    pub fn interface_lang(&self) -> Lang {
        let device = *self.device.read();
        self.state.read().appearance.interface_lang(device)
    }

    /// Edit, persist and re-apply.
    #[sismo::function("settings::update")]
    pub fn update(&mut self, edit: impl FnOnce(&mut Settings)) {
        edit(&mut self.state.write());
        let settings = self.state.peek().clone();
        settings.publish(*self.device.peek());
        self.theme.set(settings.appearance.into());
        if let Err(err) = stored::save(&settings) {
            tracing::error!("settings save: {err}");
        }
    }
}

/// Load settings and install both the store and the theme root.
#[must_use]
pub fn use_settings_root() -> SettingsStore {
    let mut device = use_state(device_lang);
    let state = use_state(|| {
        let settings = stored::load();
        settings.publish(*device.peek());
        settings
    });
    let theme = notin_ui_kit::theme::use_theme_root(move || state.peek().appearance.into());
    let recents = crate::colors::use_recent_root();
    use_hook(move || {
        // The system language may change while the app runs, and the
        // platform can report it only after the first read.
        match istmo::plugins::SystemInfoClient::acquire() {
            Ok(info) => {
                let updates = info.locale_stream();
                spawn(traced!("task::settings::locale", async move {
                    while let Ok(locale) = updates.recv_async().await {
                        let lang = lang_of(Some(&locale));
                        if lang != *device.peek() {
                            device.set(lang);
                            state.peek().publish(lang);
                        }
                    }
                }));
            }
            Err(err) => tracing::warn!("system locale updates: {err}"),
        }
        // Parts that arrive from the person's other devices.
        let recents = recents.clone();
        let arrivals = stored::changes();
        spawn(traced!("task::settings::arrivals", async move {
            let (mut state, mut theme) = (state, theme);
            while let Ok(part) = arrivals.recv_async().await {
                if part == stored::Part::Handwriting {
                    if let Some(profile) = stored::handwriting() {
                        for board in crate::active_boards::all() {
                            crate::canvas::lock(&board).set_style_profile(profile.clone());
                        }
                    }
                    continue;
                }
                if part == stored::Part::Colors {
                    recents.set(crate::colors::recent());
                    continue;
                }
                let settings = stored::load();
                settings.publish(*device.peek());
                theme.set(settings.appearance.into());
                state.set(settings);
            }
        }));
        let store = SettingsStore {
            state,
            theme,
            device,
        };
        provide_context_for_scope_id(store, ScopeId::ROOT);
        store
    })
}

#[cfg(test)]
mod tests {
    use super::FingerDraw;

    #[test]
    fn automatic_finger_draw_follows_pen_presence() {
        assert!(FingerDraw::Automatic.finger_draws(false));
        assert!(!FingerDraw::Automatic.finger_draws(true));
        assert!(FingerDraw::Always.finger_draws(true));
        assert!(!FingerDraw::Never.finger_draws(false));
    }
}
