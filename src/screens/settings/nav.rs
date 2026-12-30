//! Where Settings is: the open section, the page a section opened inside
//! itself, and the setting it was opened for.

use std::cell::Cell;
use std::rc::Rc;

use freya::components::{ScrollConfig, ScrollController, use_scroll_controller};
use freya::prelude::*;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{ListRow, tokens};

use notin_i18n::tr;

use super::Section;
use super::find::Setting;

/// The page with the brushes of new documents, inside Pen.
pub(super) const BRUSHES: &str = "brushes";

/// A page a section opened inside itself (one plugin's settings): the
/// header shows its title and the way back to the section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Subpage {
    pub(super) key: String,
    pub(super) title: String,
}

impl Subpage {
    pub(super) fn brushes() -> Self {
        Self {
            key: BRUSHES.to_owned(),
            title: tr!("settings-brushes"),
        }
    }
}

/// A setting as a place in a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Place {
    Own(Setting),
    Plugin { plugin: String, key: String },
}

/// Shared by the headers, the list and the sections.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Nav {
    pub(super) open: State<Option<Section>>,
    pub(super) sub: State<Option<Subpage>>,
    pub(super) sought: State<Option<Place>>,
    /// Phones: the search took the place of the title.
    pub(super) searching: State<bool>,
    pub(super) query: State<String>,
}

impl Nav {
    pub(super) fn start(section: Option<Section>) -> Self {
        Self {
            open: use_state(move || section),
            sub: use_state(|| None),
            sought: use_state(|| None),
            searching: use_state(|| false),
            query: use_state(String::new),
        }
    }

    /// The one of the Settings around the caller.
    pub(super) fn get() -> Self {
        use_consume::<Self>()
    }

    pub(super) fn go(mut self, section: Section) {
        self.sought.set(None);
        self.sub.set(None);
        self.open.set(Some(section));
    }

    /// Open the page of a setting, with it in sight and marked.
    pub(super) fn seek(mut self, section: Section, sub: Option<Subpage>, place: Place) {
        self.sought.set(Some(place));
        self.sub.set(sub);
        self.open.set(Some(section));
    }

    /// Go to `setting`, wherever it is.
    pub(super) fn show(self, setting: Setting) {
        self.seek(setting.section(), None, Place::Own(setting));
    }

    pub(super) fn enter(mut self, page: Subpage) {
        self.sought.set(None);
        self.sub.set(Some(page));
    }

    /// One step back; `false` when there is none.
    pub(super) fn back(mut self) -> bool {
        if self.open.peek().is_some() {
            self.sought.set(None);
            if self.sub.peek().is_some() {
                self.sub.set(None);
            } else {
                self.open.set(None);
            }
            return true;
        }
        if *self.searching.peek() {
            self.query.set(String::new());
            self.searching.set(false);
            return true;
        }
        false
    }
}

/// Brings the sought setting into view, and keeps it there while what is
/// above it still grows. It lets go once the person scrolls.
#[derive(Clone)]
struct Aim {
    scroll: ScrollController,
    view: Rc<Cell<Option<Area>>>,
    row: Rc<Cell<Option<Area>>>,
    /// Where it left the page.
    put: Rc<Cell<Option<i32>>>,
}

impl Aim {
    fn settle(&self) {
        let (Some(view), Some(row)) = (self.view.get(), self.row.get()) else {
            return;
        };
        let (_, y): (i32, i32) = self.scroll.into();
        if self.put.get().is_some_and(|put| put != y) {
            return;
        }
        if y == 0 && row.max_y() <= view.max_y() {
            self.put.set(Some(0));
            return;
        }
        #[expect(clippy::cast_possible_truncation, reason = "pixel offsets")]
        let past = (row.min_y() - view.min_y() - 40.0) as i32;
        let to = (y - past).min(0);
        self.put.set(Some(to));
        if to != y {
            let mut scroll = self.scroll;
            scroll.scroll_to_y(to);
        }
    }
}

/// The body of a section, scrolling. Give it a key per page, so each
/// starts at its top.
#[derive(Clone, PartialEq)]
pub(super) struct Page {
    pub(super) section: Section,
    pub(super) padding: Gaps,
    pub(super) key: DiffKey,
}

impl KeyExt for Page {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Component for Page {
    #[sismo::function("settings::page")]
    fn render(&self) -> impl IntoElement {
        let scroll = use_scroll_controller(ScrollConfig::default);
        let aim = use_provide_context(|| Aim {
            scroll,
            view: Rc::default(),
            row: Rc::default(),
            put: Rc::default(),
        });
        ScrollView::new_controlled(scroll)
            .width(Size::fill())
            .height(Size::flex(1.0))
            .on_sized(move |e: Event<SizedEventData>| {
                aim.view.set(Some(e.area));
                aim.settle();
            })
            .child(notin_ui_kit::ScrollContent::new(
                rect()
                    .width(Size::fill())
                    .padding(self.padding)
                    .child(self.section.body()),
            ))
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

/// A setting on its page: marked and in view when it was looked for.
#[derive(Clone, PartialEq)]
pub(super) struct Spot {
    place: Place,
    child: Element,
}

pub(crate) fn spot(setting: Setting, child: impl IntoElement) -> Element {
    spot_at(Place::Own(setting), child)
}

pub(super) fn spot_at(place: Place, child: impl IntoElement) -> Element {
    Spot {
        place,
        child: child.into_element(),
    }
    .into_element()
}

impl Component for Spot {
    #[sismo::function("settings::spot")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        // The form of a plugin is also shown outside Settings.
        let nav = use_try_consume::<Nav>();
        let aim = use_try_consume::<Aim>();
        let sought = nav.is_some_and(|nav| nav.sought.read().as_ref() == Some(&self.place));
        rect()
            .width(Size::fill())
            .corner_radius(tokens::radius::LG)
            .maybe(sought, |r| {
                r.background(p.accent_soft).border(
                    Border::new()
                        .fill(p.accent)
                        .width(2.0)
                        .alignment(BorderAlignment::Inner),
                )
            })
            .map(aim.filter(|_| sought), |r, aim| {
                r.on_sized(move |e: Event<SizedEventData>| {
                    aim.row.set(Some(e.area));
                    aim.settle();
                })
            })
            .child(self.child.clone())
    }
}

/// `row` marked as one that does not travel to the other devices.
pub(super) fn stays_here(row: ListRow) -> ListRow {
    row.mark(
        freya::icons::lucide::monitor_smartphone(),
        tr!("settings-stays-here"),
    )
}
