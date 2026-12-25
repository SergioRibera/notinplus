//! The links of the document that do not open, to repair or take away.

use freya::prelude::*;
use notin_i18n::tr;
use notin_plugin::bookmark::SourceRef;
use notin_ui_kit::{Button, Group, Lazy, ListRow, Section, Text, TextRole, press_anchor, tokens};

use crate::broken::menu::{self, Link};
use crate::broken::{self, Broken, Home};
use crate::library::ItemId;
use crate::state::LibraryView;

/// Nothing while every link opens. Its key is the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BrokenLinks {
    pub(crate) item: ItemId,
}

impl BrokenLinks {
    /// The links of `item` that do not open. Read in a task: reading its
    /// editor while rendering would list them again with every letter.
    fn use_list(self) -> State<Vec<Broken>> {
        let item = self.item;
        let saved = crate::pulse::use_pulse(crate::plugins::content::changes());
        let repaired = crate::pulse::use_pulse(broken::changes());
        let mut list = use_state(Vec::new);
        let when = use_reactive(&(saved, repaired));
        use_side_effect(move || {
            let _ = when.read();
            let data = LibraryView::get().data();
            spawn(async move {
                let found = data.as_deref().map_or_else(Vec::new, |data| {
                    Home::of(item, data).map_or_else(Vec::new, |home| home.broken(data))
                });
                list.set_if_modified(found);
            });
        });
        list
    }

    fn row(self, at: usize, link: &Broken) -> Element {
        let item = self.item;
        let label = if link.label.trim().is_empty() {
            tr!("broken-title")
        } else {
            link.label.clone()
        };
        let link = link.clone();
        let named = label.clone();
        let row = ListRow::new(label)
            .subtitle(menu::short(link.standing, link.times))
            .icon(freya::icons::lucide::unlink())
            .dense(true)
            .on_press(move |event: Event<PressEventData>| {
                let data = LibraryView::get().peek_data();
                Link {
                    home: data.and_then(|data| Home::of(item, &data)),
                    target: link.target.clone(),
                    label: named.clone(),
                    standing: link.standing,
                }
                .open(press_anchor(&event));
            });
        Lazy::new(row)
            .key(at)
            .height_hint(tokens::size::ROW)
            .into_element()
    }
}

impl Component for BrokenLinks {
    #[sismo::function("mesa::panel_broken")]
    fn render(&self) -> impl IntoElement {
        let list = self.use_list();
        let list = list.read();
        let (gone, unsure): (Vec<&Broken>, Vec<&Broken>) =
            list.iter().partition(|link| link.standing.is_broken());
        let rows = |links: &[&Broken]| {
            let rows: Vec<Element> = links
                .iter()
                .enumerate()
                .map(|(at, link)| self.row(at, link))
                .collect();
            Group::default().children(rows)
        };
        let item = self.item;
        let home = LibraryView::get()
            .peek_data()
            .and_then(|data| Home::of(item, &data))
            .filter(Home::is_editable);
        // Taking a piece out of a collection takes its text too: one by one.
        let keeps_text = home
            .as_ref()
            .is_some_and(|home| !matches!(home, Home::Collection(_)));
        let targets: Vec<SourceRef> = gone.iter().map(|link| link.target.clone()).collect();
        rect()
            .width(Size::fill())
            .spacing(18.0)
            .maybe_child((!gone.is_empty()).then(|| {
                Section::new(tr!("broken-section"))
                    .child(rows(&gone))
                    .maybe_child(keeps_text.then(|| {
                        Button::new(tr!("broken-remove-all"))
                            .ghost()
                            .small()
                            .icon(freya::icons::lucide::unlink())
                            .on_press(move |_| menu::remove(home.as_ref(), &targets))
                    }))
            }))
            .maybe_child((!unsure.is_empty()).then(|| {
                Section::new(tr!("broken-section-unsure"))
                    .child(rows(&unsure))
                    .child(Text::new(tr!("broken-section-unsure-hint")).role(TextRole::Hint))
            }))
    }

    fn render_key(&self) -> DiffKey {
        DiffKey::from(&self.item.0)
    }
}
