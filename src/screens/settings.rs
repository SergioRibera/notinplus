//! Settings: its sections, side by side on wide screens and a list
//! that opens each one on phones.

mod about;
mod appearance;
#[cfg(not(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "watchos",
    target_os = "visionos",
)))]
mod apps;
mod brushes;
mod devices;
mod library;
mod notes;
mod pen;
mod plugins;
pub(crate) use plugins::review_package;
pub(crate) mod schema;
mod sessions;

use freya::prelude::*;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    DialogHeader, ListRow, Modal, ModalController, SearchField, Text, TextRole, tokens, width_class,
};

use notin_i18n::tr;

pub use devices::{open_link_sheet, open_pairing};

/// A section of Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Appearance,
    Pen,
    Notes,
    Library,
    Devices,
    Sessions,
    Plugins,
    /// What other programs may do; there are none to do it on phones.
    #[cfg(not(any(
        target_os = "android",
        target_os = "ios",
        target_os = "tvos",
        target_os = "watchos",
        target_os = "visionos",
    )))]
    Apps,
    About,
}

impl Section {
    pub const ALL: &[Self] = &[
        Self::Appearance,
        Self::Pen,
        Self::Notes,
        Self::Library,
        Self::Devices,
        Self::Sessions,
        Self::Plugins,
        #[cfg(not(any(
            target_os = "android",
            target_os = "ios",
            target_os = "tvos",
            target_os = "watchos",
            target_os = "visionos",
        )))]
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
            Self::Sessions => tr!("settings-section-sessions"),
            Self::Plugins => tr!("settings-section-plugins"),
            #[cfg(not(any(
                target_os = "android",
                target_os = "ios",
                target_os = "tvos",
                target_os = "watchos",
                target_os = "visionos",
            )))]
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
            Self::Sessions => lucide::users(),
            Self::Plugins => lucide::puzzle(),
            #[cfg(not(any(
                target_os = "android",
                target_os = "ios",
                target_os = "tvos",
                target_os = "watchos",
                target_os = "visionos",
            )))]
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
            Self::Sessions => tr!("settings-keywords-sessions"),
            Self::Plugins => tr!("settings-keywords-plugins"),
            #[cfg(not(any(
                target_os = "android",
                target_os = "ios",
                target_os = "tvos",
                target_os = "watchos",
                target_os = "visionos",
            )))]
            Self::Apps => tr!("settings-keywords-apps"),
            Self::About => tr!("settings-keywords-about"),
        }
    }

    fn matches(self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty()
            || self.label().to_lowercase().contains(&query)
            || self
                .keywords()
                .split(',')
                .any(|k| k.trim().to_lowercase().contains(&query))
    }

    #[sismo::function("settings::body")]
    fn body(self) -> Element {
        match self {
            Self::Appearance => appearance::Appearance.into_element(),
            Self::Pen => pen::Pen.into_element(),
            Self::Notes => notes::Notes.into_element(),
            Self::Library => library::Library.into_element(),
            Self::Devices => devices::Devices.into_element(),
            Self::Sessions => sessions::Sessions.into_element(),
            Self::Plugins => plugins::Plugins.into_element(),
            #[cfg(not(any(
                target_os = "android",
                target_os = "ios",
                target_os = "tvos",
                target_os = "watchos",
                target_os = "visionos",
            )))]
            Self::Apps => apps::Apps.into_element(),
            Self::About => about::About.into_element(),
        }
    }
}

/// A page a section opened inside itself (one plugin's settings): the
/// header shows its title and the way back to the section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Subpage {
    pub(super) key: String,
    pub(super) title: String,
}

/// The open subpage, shared by the headers and the sections.
pub(super) fn use_subpage() -> State<Option<Subpage>> {
    use_consume::<State<Option<Subpage>>>()
}

/// Open Settings on its first section.
#[sismo::function("settings::open")]
pub fn open() {
    open_at(Section::default());
}

/// Open Settings on `section`.
#[sismo::function("settings::open_at")]
pub fn open_at(section: Section) {
    sismo::marker("screen: settings");
    let compact = width_class().is_compact();
    let modal = Modal::new(Settings {
        start: (!compact).then_some(section),
    })
    .dismiss_on_backdrop(true);
    ModalController::get().open(if compact {
        modal.manual()
    } else {
        modal.center().width(880.0)
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Settings {
    /// `None` starts on the list (phones).
    start: Option<Section>,
}

/// The searchable list of sections.
#[sismo::function("settings::section_list")]
fn section_list(
    mut open: State<Option<Section>>,
    mut sub: State<Option<Subpage>>,
    query: State<String>,
    compact: bool,
) -> Rect {
    let text = query.read().clone();
    let current = *open.read();
    let nav: Vec<Element> = Section::ALL
        .iter()
        .copied()
        .filter(|s| s.matches(&text))
        .map(|section| {
            let row = ListRow::new(section.label())
                .icon(section.icon())
                .dense(!compact)
                .selected(!compact && current == Some(section))
                .on_press(move |_| {
                    sub.set(None);
                    open.set(Some(section));
                });
            if compact { row.chevron() } else { row }.into_element()
        })
        .collect();
    let none = nav.is_empty();
    rect()
        .width(Size::fill())
        .spacing(10.0)
        .child(SearchField::new(query, tr!("settings-search-placeholder")).height(38.0))
        .child(notin_ui_kit::Group::default().children(nav))
        .maybe_child(none.then(|| {
            Text::new(tr!("settings-search-empty", "query" => text.trim())).role(TextRole::Hint)
        }))
}

/// Phones: the list, or one section with back; the whole screen.
#[sismo::function("settings::phone_layout")]
fn phone_layout(
    mut open: State<Option<Section>>,
    mut sub: State<Option<Subpage>>,
    list: Rect,
) -> Element {
    let size = *Platform::get().current_window().root_size.read();
    let insets = *crate::hooks::use_safe_area_insets().read();
    let header = |title: String, back: bool| {
        let back = back.then(|| {
            EventHandler::new(move |()| {
                if sub.peek().is_some() {
                    sub.set(None);
                } else {
                    open.set(None);
                }
            })
        });
        rect()
            .width(Size::fill())
            .height(Size::px(tokens::size::BAR))
            .cross_align(Alignment::Center)
            .main_align(Alignment::Center)
            .child(DialogHeader::new(title).maybe_back(back))
    };
    let page = sub.read().clone();
    let (head, content) = open.read().map_or_else(
        || (header(tr!("common-settings"), false), list.into_element()),
        |section| {
            let title = page
                .as_ref()
                .map_or_else(|| section.label(), |p| p.title.clone());
            (header(title, true), section.body())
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
            if e.key == Key::Named(NamedKey::BrowserBack) && open.peek().is_some() {
                e.stop_propagation();
                if sub.peek().is_some() {
                    sub.set(None);
                } else {
                    open.set(None);
                }
            }
        })
        .child(head)
        .child(
            ScrollView::new()
                .width(Size::fill())
                .height(Size::flex(1.0))
                .child(notin_ui_kit::ScrollContent::new(
                    rect()
                        .width(Size::fill())
                        .padding((8.0, 0.0, 32.0, 0.0))
                        .child(content),
                )),
        )
        .into_element()
}

/// Wider screens: the list beside the open section.
#[sismo::function("settings::wide_layout")]
fn wide_layout(section: Section, mut sub: State<Option<Subpage>>, list: Rect) -> Element {
    let p = palette();
    let page = sub.read().clone();
    let title = page
        .as_ref()
        .map_or_else(|| section.label(), |p| p.title.clone());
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
                .padding(16.0)
                .spacing(12.0)
                .corner_radius(CornerRadius::new(inner, 0.0, 0.0, inner))
                .background(p.s1)
                .child(Text::new(tr!("common-settings")).role(TextRole::Heading))
                .child(list),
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
                        .child(
                            DialogHeader::new(title).maybe_back(
                                page.is_some()
                                    .then(|| EventHandler::new(move |()| sub.set(None))),
                            ),
                        ),
                )
                .child(
                    ScrollView::new()
                        .width(Size::fill())
                        .height(Size::flex(1.0))
                        .child(notin_ui_kit::ScrollContent::new(
                            rect()
                                .width(Size::fill())
                                .padding((4.0, 24.0, 32.0, 24.0))
                                .child(section.body()),
                        )),
                ),
        )
        .into_element()
}

impl Component for Settings {
    #[sismo::function("settings::settings")]
    fn render(&self) -> impl IntoElement {
        let start = self.start;
        let open = use_state(move || start);
        let sub: State<Option<Subpage>> = use_state(|| None);
        provide_context(sub);
        let query = use_state(String::new);
        let compact = width_class().is_compact();
        let list = section_list(open, sub, query, compact);
        if compact {
            phone_layout(open, sub, list)
        } else {
            let section = open.read().unwrap_or_default();
            wide_layout(section, sub, list)
        }
    }
}
