//! Settings: its sections, side by side on wide screens and a list
//! that opens each one on phones.

mod about;
mod appearance;
mod apps;
mod brushes;
mod devices;
mod find;
mod library;
mod nav;
mod notes;
mod pen;
mod plugins;
pub(crate) use plugins::review_package;
pub(crate) mod schema;
mod sharing;
mod shortcuts;

use freya::prelude::*;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    DialogHeader, Group, IconButton, ListRow, Modal, ModalController, SearchField, Text, TextRole,
    tokens, width_class,
};

use notin_i18n::tr;
use notin_plugin::fold;

use crate::settings::{EntryRolePref, FingerDraw, SettingsStore};

use crate::sync::SyncSnapshot;
use nav::{Nav, Page};

pub use devices::{open_link_sheet, open_pairing};
pub(crate) use find::Setting;
pub(crate) use nav::spot;

/// A section of Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Appearance,
    Pen,
    Notes,
    Library,
    Devices,
    Sharing,
    Plugins,
    /// What other programs may do; there are none to do it on phones.
    Apps,
    About,
}

/// The sections as the list shows them, under the name of their group.
type SectionGroup = (Option<fn() -> String>, &'static [Section]);

const GROUPS: &[SectionGroup] = &[
    (
        Some(|| tr!("settings-group-app")),
        &[Section::Appearance, Section::Pen, Section::Notes],
    ),
    (
        Some(|| tr!("settings-group-data")),
        &[Section::Library, Section::Devices, Section::Sharing],
    ),
    (
        Some(|| tr!("settings-group-extend")),
        &[Section::Plugins, Section::Apps],
    ),
    (None, &[Section::About]),
];

impl Section {
    pub const ALL: &[Self] = &[
        Self::Appearance,
        Self::Pen,
        Self::Notes,
        Self::Library,
        Self::Devices,
        Self::Sharing,
        Self::Plugins,
        Self::Apps,
        Self::About,
    ];

    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Appearance => tr!("settings-section-appearance"),
            Self::Pen => tr!("settings-section-pen"),
            Self::Notes => tr!("settings-section-notes"),
            Self::Library => tr!("settings-section-library"),
            Self::Devices => tr!("settings-section-devices"),
            Self::Sharing => tr!("settings-section-sessions"),
            Self::Plugins => tr!("settings-section-plugins"),
            Self::Apps => tr!("settings-section-apps"),
            Self::About => tr!("settings-section-about"),
        }
    }

    fn icon(self) -> Bytes {
        use freya::icons::lucide;
        match self {
            Self::Appearance => lucide::palette(),
            Self::Pen => lucide::pen_line(),
            Self::Notes => lucide::notebook_text(),
            Self::Library => lucide::library(),
            Self::Devices => lucide::monitor_smartphone(),
            Self::Sharing => lucide::users(),
            Self::Plugins => lucide::puzzle(),
            Self::Apps => lucide::blocks(),
            Self::About => lucide::info(),
        }
    }

    /// Words that find this section from the settings search, in the
    /// active language: one comma-separated message per section.
    fn keywords(self) -> String {
        match self {
            Self::Appearance => tr!("settings-keywords-appearance"),
            Self::Pen => tr!("settings-keywords-pen"),
            Self::Notes => tr!("settings-keywords-notes"),
            Self::Library => tr!("settings-keywords-library"),
            Self::Devices => tr!("settings-keywords-devices"),
            Self::Sharing => tr!("settings-keywords-sessions"),
            Self::Plugins => tr!("settings-keywords-plugins"),
            Self::Apps => tr!("settings-keywords-apps"),
            Self::About => tr!("settings-keywords-about"),
        }
    }

    fn matches(self, query: &str) -> bool {
        let query = fold(query.trim());
        fold(&self.label()).contains(&query)
            || fold(&self.keywords())
                .split(',')
                .any(|word| word.trim().contains(&query))
    }

    /// How the section is now, in a few words.
    fn summary(self, sync: &SyncSnapshot, space: Option<library::Usage>) -> String {
        let settings = SettingsStore::get().read();
        match self {
            Self::Appearance => tr!(
                "settings-summary-appearance",
                "theme" => settings.appearance.theme.label(),
                "size" => settings.appearance.text_size.label().to_lowercase(),
            ),
            Self::Pen => match settings.pen.finger_draws {
                FingerDraw::Automatic => tr!("settings-summary-pen-automatic"),
                FingerDraw::Always => tr!("settings-summary-pen-always"),
                FingerDraw::Never => tr!("settings-summary-pen-never"),
            },
            Self::Notes if settings.notes.show_markdown_marks => tr!("settings-notes-format-marks"),
            Self::Notes => tr!("settings-notes-format-rich"),
            Self::Library => space.map_or_else(
                || tr!("settings-library-usage-measuring"),
                |space| {
                    tr!(
                        "settings-summary-library",
                        "size" => crate::format::size(space.total()),
                    )
                },
            ),
            Self::Devices => tr!("settings-summary-devices", "count" => sync.trusted.len()),
            Self::Sharing => match settings.sessions.entry_role {
                EntryRolePref::Viewer => tr!("settings-summary-sharing-viewer"),
                EntryRolePref::Editor => tr!("settings-summary-sharing-editor"),
                EntryRolePref::CoOrganizer => tr!("settings-summary-sharing-co-organizer"),
            },
            Self::Plugins => {
                let catalog = crate::plugins::catalog();
                let active = catalog.plugins().iter().filter(|p| p.is_active()).count();
                drop(catalog);
                tr!("settings-summary-plugins", "count" => active)
            }
            Self::Apps if crate::app_actions::Switches::load().enabled => {
                tr!("settings-summary-apps-on")
            }
            Self::Apps => tr!("settings-summary-apps-off"),
            Self::About => crate::update::Updates::get()
                .read()
                .announced()
                .map_or_else(
                    || tr!("settings-about-version", "version" => crate::update::INSTALLED),
                    |release| tr!("update-newer", "version" => release.version.as_str()),
                ),
        }
    }

    #[sismo::function("settings::body")]
    fn body(self) -> Element {
        match self {
            Self::Appearance => appearance::Appearance.into_element(),
            Self::Pen => pen::Pen.into_element(),
            Self::Notes => notes::Notes.into_element(),
            Self::Library => library::Library.into_element(),
            Self::Devices => devices::Devices.into_element(),
            Self::Sharing => sharing::Sharing.into_element(),
            Self::Plugins => plugins::Plugins.into_element(),
            Self::Apps => apps::Apps.into_element(),
            Self::About => about::About.into_element(),
        }
    }
}

/// Open Settings: on its list on phones, on its first section elsewhere.
#[sismo::function("settings::open")]
pub fn open() {
    show(None);
}

/// Open Settings on `section`.
#[sismo::function("settings::open_at")]
pub fn open_at(section: Section) {
    show(Some(section));
}

fn show(start: Option<Section>) {
    sismo::marker("screen: settings");
    let compact = width_class().is_compact();
    let modal = Modal::new(Settings { start }).dismiss_on_backdrop(true);
    ModalController::get().open(if compact {
        modal.manual()
    } else {
        modal.center().width(880.0)
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Settings {
    /// `None` starts on the list on phones, on the first section elsewhere.
    start: Option<Section>,
}

impl Component for Settings {
    #[sismo::function("settings::settings")]
    fn render(&self) -> impl IntoElement {
        let nav = Nav::start(self.start);
        use_provide_context(|| nav);
        library::provide_space();
        if width_class().is_compact() {
            Phone { nav }.into_element()
        } else {
            Wide { nav }.into_element()
        }
    }
}

/// What the search found: settings, then sections.
#[sismo::function("settings::results")]
fn results(nav: Nav, query: &str, compact: bool) -> Rect {
    let settings = find::settings(query);
    let sections: Vec<Section> = Section::ALL
        .iter()
        .copied()
        .filter(|section| section.matches(query))
        .collect();
    if settings.is_empty() && sections.is_empty() {
        return rect()
            .width(Size::fill())
            .padding((8.0, 12.0))
            .child(Text::new(tr!("settings-search-empty", "query" => query)).role(TextRole::Hint));
    }
    let sought = nav.sought.read().clone();
    let rows = |rows: Vec<Element>| {
        if compact {
            Group::default()
                .divided_after_icons()
                .children(rows)
                .into_element()
        } else {
            rect().width(Size::fill()).children(rows).into_element()
        }
    };
    let row = |row: ListRow| {
        if compact {
            row.chevron()
        } else {
            row.dense(true)
        }
    };
    let settings_count = settings.len();
    let found: Vec<Element> = settings
        .into_iter()
        .map(|found| {
            let section = found.section.label();
            let about = match (compact, found.value.clone()) {
                (true, Some(value)) => {
                    tr!("settings-search-now", "section" => section, "value" => value)
                }
                (false, Some(value)) => value,
                (_, None) => section,
            };
            row(ListRow::new(found.title.clone()).subtitle(about))
                .icon(found.section.icon())
                .selected(!compact && sought.as_ref() == Some(&found.place))
                .on_press(move |_| nav.seek(found.section, found.sub.clone(), found.place.clone()))
                .into_element()
        })
        .collect();
    let sections_count = sections.len();
    let pages: Vec<Element> = sections
        .into_iter()
        .map(|section| {
            row(ListRow::new(section.label()))
                .icon(section.icon())
                .on_press(move |_| nav.go(section))
                .into_element()
        })
        .collect();
    let block = |title: String, list: Vec<Element>| {
        (!list.is_empty()).then(|| {
            rect()
                .width(Size::fill())
                .spacing(if compact { 10.0 } else { 6.0 })
                .child(caption(&title, compact))
                .child(rows(list))
        })
    };
    rect()
        .width(Size::fill())
        .spacing(16.0)
        .maybe_child(block(
            tr!("settings-search-settings", "count" => settings_count),
            found,
        ))
        .maybe_child(block(
            tr!("settings-search-sections", "count" => sections_count),
            pages,
        ))
}

/// The name of a group of the list.
fn caption(title: &str, compact: bool) -> Rect {
    rect()
        .width(Size::fill())
        .padding((0.0, if compact { 0.0 } else { 12.0 }))
        .child(
            label()
                .text(title.to_uppercase())
                .font_size(tokens::text::CAPTION)
                .font_weight(FontWeight::BOLD)
                .letter_spacing(tokens::text::LABEL_TRACKING)
                .color(palette().t3)
                .max_lines(1),
        )
}

/// The sections in their groups, each with how it is now.
#[derive(Clone, Copy, PartialEq)]
struct Overview {
    nav: Nav,
}

impl Component for Overview {
    #[sismo::function("settings::overview")]
    fn render(&self) -> impl IntoElement {
        let nav = self.nav;
        let sync = crate::sync::use_sync();
        let space = library::use_space();
        rect()
            .width(Size::fill())
            .spacing(20.0)
            .children(GROUPS.iter().map(|(title, sections)| {
                rect()
                    .width(Size::fill())
                    .spacing(10.0)
                    .maybe_child(title.map(|title| caption(&title(), true)))
                    .child(
                        Group::default()
                            .divided_after_icons()
                            .children(sections.iter().map(|section| {
                                let section = *section;
                                ListRow::new(section.label())
                                    .subtitle(section.summary(&sync.read(), *space.read()))
                                    .icon(section.icon())
                                    .chevron()
                                    .on_press(move |_| nav.go(section))
                                    .into_element()
                            })),
                    )
                    .into_element()
            }))
    }
}

/// Phones: the list, or one section with back; the whole screen.
#[derive(Clone, Copy, PartialEq)]
struct Phone {
    nav: Nav,
}

impl Phone {
    /// The list under its search, which takes the place of the title
    /// once it is used.
    fn list(self) -> [Element; 2] {
        let nav = self.nav;
        let query = nav.query.read().clone();
        let searching = *nav.searching.read() || !query.trim().is_empty();
        let field = SearchField::new(nav.query, tr!("settings-search-placeholder"))
            .height(tokens::size::HIT)
            .on_focus(move |()| {
                let mut searching = nav.searching;
                searching.set_if_modified(true);
            });
        let head = rect()
            .width(Size::fill())
            .maybe_child(
                (!searching)
                    .then(|| header_row(DialogHeader::new(tr!("common-settings"))).key("title")),
            )
            .child(
                rect()
                    .key("search")
                    .width(Size::fill())
                    .padding((if searching { 6.0 } else { 0.0 }, 0.0, 8.0, 0.0))
                    .horizontal()
                    .content(Content::Flex)
                    .cross_align(Alignment::Center)
                    .spacing(4.0)
                    .maybe_child(searching.then(|| {
                        IconButton::new(freya::icons::lucide::chevron_left(), tr!("kit-sheet-back"))
                            .size(tokens::size::BUTTON)
                            .key("back")
                            .on_press(move |_| {
                                nav.back();
                            })
                    }))
                    .child(rect().key("field").width(Size::flex(1.0)).child(field)),
            );
        let list = if query.trim().is_empty() {
            Overview { nav }.into_element()
        } else {
            results(nav, query.trim(), true).into_element()
        };
        let scroll = ScrollView::new()
            .width(Size::fill())
            .height(Size::flex(1.0))
            .child(notin_ui_kit::ScrollContent::new(
                rect()
                    .width(Size::fill())
                    .padding((8.0, 0.0, 32.0, 0.0))
                    .child(list),
            ));
        [head.key("list-head").into_element(), scroll.into_element()]
    }
}

fn header_row(header: DialogHeader) -> Rect {
    rect()
        .width(Size::fill())
        .height(Size::px(tokens::size::BAR))
        .cross_align(Alignment::Center)
        .main_align(Alignment::Center)
        .child(header)
}

/// The open page, starting over when what it shows is another.
fn page(nav: Nav, section: Section, padding: impl Into<Gaps>) -> Page {
    Page {
        section,
        padding: padding.into(),
        key: DiffKey::None,
    }
    .key((
        section as u8,
        nav.sub.read().as_ref().map(|page| page.key.clone()),
        format!("{:?}", nav.sought.read()),
    ))
}

impl Component for Phone {
    #[sismo::function("settings::phone")]
    fn render(&self) -> impl IntoElement {
        let nav = self.nav;
        let size = *Platform::get().current_window().root_size.read();
        let insets = *crate::hooks::use_safe_area_insets().read();
        let section = *nav.open.read();
        let content = section.map_or_else(
            || self.list(),
            |section| {
                let title = nav
                    .sub
                    .read()
                    .as_ref()
                    .map_or_else(|| section.label(), |page| page.title.clone());
                let back = EventHandler::new(move |()| {
                    nav.back();
                });
                [
                    header_row(DialogHeader::new(title).back(back))
                        .key("page-head")
                        .into_element(),
                    page(nav, section, (8.0, 0.0, 32.0, 0.0)).into_element(),
                ]
            },
        );
        rect()
            .position(Position::new_absolute().top(0.0).left(0.0))
            .width(Size::px(size.width))
            .height(Size::px(size.height))
            .background(palette().bg)
            .padding((
                insets.top,
                insets.right + 12.0,
                insets.bottom,
                insets.left + 12.0,
            ))
            .content(Content::Flex)
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                if e.key == Key::Named(NamedKey::BrowserBack) && nav.back() {
                    e.stop_propagation();
                }
            })
            .children(content)
    }
}

/// Wider screens: the list beside the open section.
#[derive(Clone, Copy, PartialEq)]
struct Wide {
    nav: Nav,
}

impl Wide {
    fn list(self) -> Rect {
        let nav = self.nav;
        let current = nav.open.read().unwrap_or_default();
        rect()
            .width(Size::fill())
            .spacing(14.0)
            .children(GROUPS.iter().map(|(title, sections)| {
                rect()
                    .width(Size::fill())
                    .spacing(4.0)
                    .maybe_child(title.map(|title| caption(&title(), false)))
                    .children(sections.iter().map(|section| {
                        let section = *section;
                        ListRow::new(section.label())
                            .icon(section.icon())
                            .dense(true)
                            .selected(current == section)
                            .on_press(move |_| nav.go(section))
                            .into_element()
                    }))
                    .into_element()
            }))
    }
}

impl Component for Wide {
    #[sismo::function("settings::wide")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let nav = self.nav;
        let section = nav.open.read().unwrap_or_default();
        let sub = nav.sub.read().clone();
        let title = sub
            .as_ref()
            .map_or_else(|| section.label(), |page| page.title.clone());
        let query = nav.query.read().clone();
        let list = if query.trim().is_empty() {
            self.list()
        } else {
            results(nav, query.trim(), false)
        };
        // Tall enough to browse, never past the system bars or the keyboard.
        let window = notin_ui_kit::safe_frame().height();
        let height = (window * 0.82).clamp(420.0, 760.0).min(window - 32.0);
        // The panes sit 1px inside the frame so neither covers its border.
        let inner = tokens::radius::XL - 1.0;
        rect()
            .width(Size::fill())
            .height(Size::px(height))
            .corner_radius(tokens::radius::XL)
            .overflow(Overflow::Clip)
            .background(p.bg)
            .border(
                Border::new()
                    .fill(p.line_strong)
                    .width(1.0)
                    .alignment(BorderAlignment::Inner),
            )
            .padding(1.0)
            .horizontal()
            .content(Content::Flex)
            .child(
                rect()
                    .width(Size::px(260.0))
                    .height(Size::fill())
                    .padding((16.0, 16.0, 0.0, 16.0))
                    .spacing(12.0)
                    .content(Content::Flex)
                    .corner_radius(CornerRadius::new(inner, 0.0, 0.0, inner))
                    .background(p.s1)
                    .child(Text::new(tr!("common-settings")).role(TextRole::Heading))
                    .child(
                        SearchField::new(nav.query, tr!("settings-search-placeholder"))
                            .height(38.0),
                    )
                    .child(
                        ScrollView::new()
                            .width(Size::fill())
                            .height(Size::flex(1.0))
                            .child(notin_ui_kit::ScrollContent::new(
                                rect()
                                    .width(Size::fill())
                                    .padding((4.0, 0.0, 16.0, 0.0))
                                    .child(list),
                            )),
                    ),
            )
            .child(
                rect()
                    .width(Size::flex(1.0))
                    .height(Size::fill())
                    .content(Content::Flex)
                    .child(
                        rect()
                            .width(Size::fill())
                            .height(Size::px(tokens::size::BAR))
                            .padding((0.0, 12.0, 0.0, 24.0))
                            .main_align(Alignment::Center)
                            .child(DialogHeader::new(title).maybe_back(sub.is_some().then(|| {
                                EventHandler::new(move |()| {
                                    nav.back();
                                })
                            }))),
                    )
                    .child(page(nav, section, (4.0, 24.0, 32.0, 24.0))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::find::Setting;
    use super::{GROUPS, Section};

    #[test]
    fn every_section_is_in_one_group() {
        for section in Section::ALL {
            let groups = GROUPS
                .iter()
                .filter(|(_, sections)| sections.contains(section))
                .count();
            assert_eq!(groups, 1, "{section:?}");
        }
    }

    #[test]
    fn every_section_has_a_setting_to_find() {
        for section in Section::ALL {
            assert!(
                Setting::ALL.iter().any(|s| s.section() == *section),
                "{section:?}"
            );
        }
    }
}
