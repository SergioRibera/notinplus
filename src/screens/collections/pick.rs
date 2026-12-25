//! «Agregar a colección»: which collections and topics keep a place.
//! Every tap is saved at once.

use std::sync::Arc;

use freya::prelude::*;
use notin_i18n::tr;
use notin_plugin::bookmark::SourceRef;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Checkbox, Icon, ListRow, Popover, SearchField, Section, Sheet, Text, TextField, TextRole,
    Trailing, width_class,
};

use crate::collections::model::same_place;
use crate::collections::{self, Collection, Piece, PieceId, TopicId, live};
use crate::library::{ItemId, LibraryData};
use crate::state::LibraryView;

/// Collections offered before searching.
const RECENTS: usize = 6;
/// Tallest the list grows in a popover.
const LIST_HEIGHT: f32 = 320.0;

/// A place about to be kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub source: SourceRef,
    /// Its text, for kinds that cannot tell it later.
    pub text: Option<String>,
    /// Colour of the highlight it comes from.
    pub color: Option<[u8; 3]>,
}

impl Place {
    /// A place that tells its own text.
    #[must_use]
    pub const fn new(source: SourceRef) -> Self {
        Self {
            source,
            text: None,
            color: None,
        }
    }

    /// The `mark` a document of `kind` lists.
    #[must_use]
    pub fn mark(kind: &str, item: ItemId, mark: &notin_plugin::kind::Mark<Vec<u8>>) -> Self {
        use crate::plugins::builtin::canvas::{self, CanvasAnchor};
        use notin_plugin::Payload;
        let bookmark = (kind == canvas::KIND)
            .then(|| CanvasAnchor::from_bytes(&mark.anchor).ok()?.bookmark)
            .flatten();
        Self {
            source: bookmark.map_or_else(
                || SourceRef::Plugin {
                    plugin_id: kind.to_owned(),
                    item: item.0,
                    anchor: mark.anchor.clone(),
                    selection: None,
                },
                |id| SourceRef::Canvas {
                    bookmark: notin_plugin::BookmarkId::from_bytes(id),
                },
            ),
            text: Some(if mark.snippet.is_empty() {
                mark.title.clone()
            } else {
                mark.snippet.clone()
            }),
            color: mark.color,
        }
    }

    /// The whole document `item`.
    #[must_use]
    pub fn document(data: &LibraryData, item: ItemId) -> Option<Self> {
        let found = data.item(item)?;
        Some(Self::new(SourceRef::Plugin {
            plugin_id: found.kind.plugin_id.clone(),
            item: item.0,
            anchor: Vec::new(),
            selection: None,
        }))
    }

    fn piece(&self, topic: Option<TopicId>, note: String) -> Piece {
        let data = LibraryView::try_get().and_then(|view| view.peek_data());
        let selected = self.text.as_deref().or(match &self.source {
            SourceRef::Plugin { selection, .. } => selection.as_deref(),
            SourceRef::Canvas { .. } | SourceRef::External { .. } => None,
        });
        Piece {
            id: PieceId::fresh(),
            source: self.source.clone(),
            topic,
            saved: live::capture(&self.source, selected, data.as_deref()),
            color: self.color,
            note,
            added_at: crate::format::now(),
        }
    }

    /// Keep it in `item` under `topic`, or let it go when it is there.
    /// Picking a topic for a place kept under none moves it.
    #[sismo::function("collections::toggle")]
    pub fn toggle(&self, item: ItemId, topic: Option<TopicId>, note: &str) -> bool {
        let held = collections::get(item);
        if held.holds(&self.source, topic) {
            return collections::edit(item, |c| c.drop_place(&self.source, topic));
        }
        if topic.is_some() && held.holds(&self.source, None) {
            return collections::edit(item, |c| {
                for piece in &mut c.pieces {
                    if piece.topic.is_none() && same_place(&piece.source, &self.source) {
                        piece.topic = topic;
                    }
                }
            });
        }
        crate::references::pin(&self.source);
        let piece = self.piece(topic, note.trim().to_owned());
        collections::edit(item, |c| {
            c.add(piece);
        })
    }
}

/// Open the picker for `place`, hanging from `at` (window coordinates);
/// without a place to hang from, as a sheet.
#[sismo::function("collections::pick")]
pub fn open(place: Place, at: Option<Area>) {
    let title = tr!("collections-add-to");
    match at.filter(|_| !width_class().is_compact()) {
        Some(at) => Popover::new(
            at,
            Picker {
                place,
                popover: true,
            },
        )
        .width(360.0)
        .estimated_height(520.0)
        .sheet_title(title)
        .open(),
        None => Sheet::titled(title)
            .child(Picker {
                place,
                popover: false,
            })
            .open(),
    }
}

/// Open the picker once what is on screen (a menu, a selection bar) has
/// closed.
pub fn open_next(place: Place, at: Option<Area>) {
    spawn_in_window(async move { open(place, at) });
}

#[derive(Clone, Debug, PartialEq)]
struct Picker {
    place: Place,
    popover: bool,
}

/// Collections split into the ones that already have to do with the
/// document of a place, best first, and the rest, latest first.
#[sismo::function("collections::ranked")]
fn ranked(
    data: &LibraryData,
    all: Vec<(ItemId, Arc<Collection>)>,
    source: &SourceRef,
) -> (Vec<ItemId>, Vec<ItemId>) {
    let document = live::document_of(source);
    let score = |held: &Collection| {
        held.pieces
            .iter()
            .filter(|p| document.is_some() && live::document_of(&p.source) == document)
            .count()
    };
    let mut suggested: Vec<(usize, ItemId)> = Vec::new();
    let mut rest: Vec<(u64, ItemId)> = Vec::new();
    for (id, held) in all {
        match score(&held) {
            0 => rest.push((collections::touched_at(data, id), id)),
            n => suggested.push((n, id)),
        }
    }
    suggested.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    rest.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    (
        suggested.into_iter().map(|(_, id)| id).collect(),
        rest.into_iter().map(|(_, id)| id).collect(),
    )
}

impl Picker {
    fn topic_row(
        &self,
        item: ItemId,
        held: &Collection,
        topic: TopicId,
        note: State<String>,
    ) -> Element {
        let name = held
            .topic(topic)
            .map_or_else(String::new, |t| t.name.clone());
        let on = held.holds(&self.place.source, Some(topic));
        let place = self.place.clone();
        ListRow::new(name)
            .key((item, topic))
            .indent(28.0)
            .dense(true)
            .trailing(Trailing::Element(check(
                Some(tr!("collections-topic-hint")),
                on,
            )))
            .on_press(move |_| {
                place.toggle(item, Some(topic), &note.peek());
            })
            .into_element()
    }

    /// The row of a collection and, when it has to do with the place, the
    /// rows of its topics.
    fn rows(
        &self,
        data: &LibraryData,
        item: ItemId,
        needle: &str,
        suggested: bool,
        note: State<String>,
    ) -> Vec<Element> {
        let held = collections::get(item);
        let source = &self.place.source;
        let on = held.holds(source, None);
        let place = self.place.clone();
        let hint = suggested.then(|| tr!("collections-cites-this"));
        let mut rows = vec![
            ListRow::new(data.item(item).map_or_else(String::new, |i| i.name.clone()))
                .key(item)
                .leading(notin_ui_kit::Leading::Element(super::swatch(
                    super::color_of(Some(data), item),
                )))
                .trailing(Trailing::Element(check(hint, on)))
                .enabled(crate::sync::can_edit(item))
                .on_press(move |_| {
                    place.toggle(item, None, &note.peek());
                })
                .into_element(),
        ];
        let inside = held.mentions(source);
        rows.extend(
            held.topics
                .iter()
                .filter(|topic| {
                    if needle.is_empty() {
                        suggested || inside
                    } else {
                        inside || notin_plugin::fold(&topic.name).contains(needle)
                    }
                })
                .map(|topic| self.topic_row(item, &held, topic.id, note)),
        );
        rows
    }

    /// Write the note on every piece of the place.
    fn write_note(&self, note: &str) {
        let Some(data) = LibraryView::try_get().and_then(|view| view.peek_data()) else {
            return;
        };
        let note = note.trim();
        for (item, held) in collections::all(&data) {
            let differs = held
                .pieces
                .iter()
                .any(|p| same_place(&p.source, &self.place.source) && p.note != note);
            if differs {
                collections::edit(item, |c| {
                    for piece in &mut c.pieces {
                        if same_place(&piece.source, &self.place.source) {
                            note.clone_into(&mut piece.note);
                        }
                    }
                });
            }
        }
    }
}

/// What a row says at its end, and whether it is picked.
fn check(hint: Option<String>, on: bool) -> Element {
    rect()
        .horizontal()
        .cross_align(Alignment::Center)
        .spacing(10.0)
        .maybe_child(hint.map(|hint| Text::new(hint).role(TextRole::Meta).lines(1)))
        .child(Checkbox::new(on))
        .into_element()
}

impl Component for Picker {
    #[sismo::function("collections::picker")]
    fn render(&self) -> impl IntoElement {
        crate::pulse::use_pulse(collections::changes());
        let query = use_state(String::new);
        // The note already on the place, wherever it is kept.
        let source = self.place.source.clone();
        let note = use_state(move || {
            LibraryView::try_get()
                .and_then(|view| view.peek_data())
                .into_iter()
                .flat_map(|data| collections::all(&data))
                .flat_map(|(_, held)| held.pieces.clone())
                .find(|p| same_place(&p.source, &source) && !p.note.is_empty())
                .map(|p| p.note)
                .unwrap_or_default()
        });
        let touched = use_state(|| false);
        let closing = self.clone();
        use_drop(move || {
            if *touched.peek() {
                closing.write_note(&note.peek());
            }
        });
        let Some(data) = LibraryView::get().data() else {
            return rect().into_element();
        };
        let typed = query.read().trim().to_owned();
        let needle = notin_plugin::fold(&typed);
        let all = collections::all(&data);
        let exact = all.iter().any(|(id, _)| {
            data.item(*id)
                .is_some_and(|i| notin_plugin::fold(&i.name) == needle)
        });
        // The order is the one the picker opened with: a row that is
        // tapped does not jump away.
        let order = use_hook(|| std::rc::Rc::new(ranked(&data, all.clone(), &self.place.source)));
        let (mut suggested, mut rest) = (order.0.clone(), order.1.clone());
        let live = |id: &ItemId| all.iter().any(|(held, _)| held == id);
        suggested.retain(live);
        rest.retain(live);
        let fresh: Vec<ItemId> = all
            .iter()
            .map(|(id, _)| *id)
            .filter(|id| !suggested.contains(id) && !rest.contains(id))
            .collect();
        rest.splice(0..0, fresh);
        let list: Vec<Element> = if needle.is_empty() {
            let group = |title: String, ids: &[ItemId], near: bool| {
                (!ids.is_empty()).then(|| {
                    Section::new(title)
                        .child(
                            rect().width(Size::fill()).children(
                                ids.iter()
                                    .flat_map(|id| self.rows(&data, *id, "", near, note)),
                            ),
                        )
                        .into_element()
                })
            };
            rest.truncate(RECENTS);
            [
                group(tr!("collections-suggested"), &suggested, true),
                group(tr!("collections-recent"), &rest, false),
            ]
            .into_iter()
            .flatten()
            .collect()
        } else {
            all.iter()
                .filter(|(id, held)| {
                    data.item(*id)
                        .is_some_and(|i| notin_plugin::fold(&i.name).contains(&needle))
                        || held
                            .topics
                            .iter()
                            .any(|t| notin_plugin::fold(&t.name).contains(&needle))
                })
                .flat_map(|(id, _)| self.rows(&data, *id, &needle, false, note))
                .collect()
        };
        let none = all.is_empty() && typed.is_empty();
        let make = (!typed.is_empty() && !exact).then(|| {
            let (place, name) = (self.place.clone(), typed.clone());
            let mut query = query;
            ListRow::new(tr!("collections-create-named", "name" => typed.as_str()))
                .icon(freya::icons::lucide::plus())
                .on_press(move |_| {
                    let place = place.clone();
                    super::create(name.clone(), move |item| {
                        place.toggle(item, None, &note.peek());
                    });
                    query.set(String::new());
                })
                .into_element()
        });
        let p = palette();
        let list = rect()
            .width(Size::fill())
            .spacing(10.0)
            .children(list)
            .maybe_child(make)
            .maybe_child(none.then(|| {
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .content(Content::Flex)
                    .spacing(10.0)
                    .padding((8.0, 4.0))
                    .child(
                        Icon::new(freya::icons::lucide::layers())
                            .size(20.0)
                            .color(p.t3),
                    )
                    .child(
                        rect()
                            .width(Size::flex(1.0))
                            .child(Text::new(tr!("collections-first-hint")).role(TextRole::Hint)),
                    )
            }));
        rect()
            .width(Size::fill())
            .spacing(12.0)
            .padding(if self.popover { 14.0 } else { 0.0 })
            .maybe_child(
                self.popover
                    .then(|| notin_ui_kit::DialogHeader::new(tr!("collections-add-to"))),
            )
            .child(
                SearchField::new(query, tr!("collections-search-or-create"))
                    .auto_focus(self.popover),
            )
            .child(if self.popover {
                ScrollView::new()
                    .width(Size::fill())
                    .height(Size::auto())
                    .max_height(Size::px(LIST_HEIGHT))
                    .child(notin_ui_kit::ScrollContent::new(list))
                    .into_element()
            } else {
                list.into_element()
            })
            .child(
                TextField::new(note)
                    .placeholder(tr!("collections-why"))
                    .max_len(400)
                    .on_change(move |_| {
                        let mut touched = touched;
                        touched.set_if_modified(true);
                    }),
            )
            .child(Text::new(tr!("collections-saved-on-tap")).role(TextRole::Hint))
            .into_element()
    }
}
