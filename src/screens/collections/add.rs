//! «Agregar» on a collection's page: documents and places inside them,
//! found by searching everything.

use freya::prelude::*;
use notin_i18n::tr;
use notin_plugin::bookmark::SourceRef;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{Checkbox, EmptyState, ListRow, SearchField, Sheet, Trailing};

use super::pick::Place;
use crate::collections::{self, TopicId};
use crate::library::ItemId;
use crate::references::{self, Insert};
use crate::state::LibraryView;

/// Open it for `item`; what is picked goes under `topic`.
#[sismo::function("collections::add_sheet")]
pub fn open(item: ItemId, topic: Option<TopicId>) {
    let name = LibraryView::get()
        .peek_data()
        .and_then(|data| data.item(item).map(|i| i.name.clone()))
        .unwrap_or_default();
    Sheet::titled(tr!("collections-add-title", "name" => name))
        .child(Add { item, topic })
        .open();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Add {
    item: ItemId,
    topic: Option<TopicId>,
}

/// Whether `source` is the collection itself.
fn is_self(source: &SourceRef, item: ItemId) -> bool {
    matches!(source, SourceRef::Plugin { item: target, .. } if *target == item.0)
}

impl Component for Add {
    #[sismo::function("collections::add")]
    fn render(&self) -> impl IntoElement {
        crate::pulse::use_pulse(collections::changes());
        let p = palette();
        let query = use_state(String::new);
        let data = LibraryView::get().data();
        let held = collections::get(self.item);
        let (item, topic) = (self.item, self.topic);
        let rows: Vec<Element> =
            references::suggestions(&query.read(), data.as_deref(), Vec::new())
                .into_iter()
                .filter(|found| found.insert == Insert::Reference && !is_self(&found.target, item))
                .enumerate()
                .map(|(i, found)| {
                    let shown = references::display(&found.target, data.as_deref());
                    let on = held.holds(&found.target, topic);
                    let place = Place::new(found.target);
                    ListRow::new(found.label)
                        .key(i)
                        .subtitle(found.subtitle)
                        .kind(shown.icon, shown.color.resolve(&p))
                        .trailing(Trailing::Element(Checkbox::new(on).into_element()))
                        .on_press(move |_| {
                            place.toggle(item, topic, "");
                        })
                        .into_element()
                })
                .collect();
        let empty = rows.is_empty();
        rect()
            .width(Size::fill())
            .spacing(12.0)
            .child(SearchField::new(query, tr!("collections-add-search")).auto_focus(true))
            .children(rows)
            .maybe_child(empty.then(|| {
                EmptyState::new(
                    freya::icons::lucide::search(),
                    tr!("collections-add-nothing"),
                )
            }))
    }
}
