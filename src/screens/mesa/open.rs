//! "Open": what to open in a pane and where, as a tab, beside or below.
//! Nothing is split until something is chosen; the ghost shows where it
//! will go.

use freya::prelude::*;
use notin_i18n::tr;
use notin_plugin::catalog::CatalogEntry;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Button, DialogHeader, Group, Kbd, ListRow, Modal, ModalController, ScrollContent, SearchField,
    Section, Segment, Segmented, Text, TextRole, tokens, width_class,
};

use super::ghost::{self, Ghost};
use crate::flows::pickers;
use crate::library::{ItemId, PaneId, ScratchId, TabTarget, WorkspaceId};
use crate::references::kind_color;
use crate::space::room::{landing, single};
use crate::space::{self, OpenHint, Spot};
use crate::state::LibraryView;

/// Documents listed at most.
const SHOWN: usize = 40;
/// Below the tab strip, where the ghost of a tab shows.
const TOP: f32 = 108.0;
const HEIGHT: f32 = 580.0;

/// Choose what to open at `spot` of `pane`.
#[sismo::function("mesa::open_picker")]
pub(super) fn open(mesa: WorkspaceId, pane: PaneId, spot: Spot) {
    sismo::marker("screen: open picker");
    ModalController::get().open(
        Modal::new(OpenPicker { mesa, pane, spot })
            .manual()
            .instant()
            .dismiss_on_backdrop(true)
            .backdrop_alpha(100)
            .sheer(),
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct OpenPicker {
    mesa: WorkspaceId,
    pane: PaneId,
    /// Where it opens unless another place is chosen.
    spot: Spot,
}

fn spot_label(spot: Spot) -> String {
    match spot {
        Spot::Tab => tr!("mesa-open-as-tab"),
        Spot::Beside => tr!("mesa-open-beside"),
        Spot::Below => tr!("mesa-open-below"),
    }
}

/// Said when the place asked for has no room.
fn instead(wanted: Spot, lands: Spot) -> Option<String> {
    (wanted != lands).then(|| match lands {
        Spot::Tab => tr!("mesa-lands-tab"),
        Spot::Beside => tr!("mesa-lands-beside"),
        Spot::Below => tr!("mesa-lands-below"),
    })
}

impl OpenPicker {
    fn show(self, target: TabTarget, spot: Spot) {
        ModalController::get().close();
        space::open(
            target,
            OpenHint::At {
                pane: self.pane,
                spot,
            },
        );
    }

    /// Buttons that make something new, named as typed.
    #[sismo::function("mesa::open_picker_create")]
    fn create(self, typed: &str, spot: Spot) -> Element {
        let make = |entry: CatalogEntry| {
            let name = typed.to_owned();
            Button::new(entry.entry.label.to_string())
                .tonal()
                .small()
                .icon(entry.entry.icon.clone())
                .on_press(move |_| {
                    ModalController::get().close();
                    pickers::create_quick(entry.clone(), name.clone(), Some((self.pane, spot)));
                })
                .into_element()
        };
        Section::new(if typed.is_empty() {
            tr!("mesa-open-create")
        } else {
            tr!("mesa-open-create-named", "name" => typed)
        })
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(8.0))
                .spacing(8.0)
                .children(pickers::named_entries().into_iter().map(make))
                .child(
                    Button::new(tr!("mesa-tab-draft"))
                        .tonal()
                        .small()
                        .icon(freya::icons::lucide::pen_line())
                        .on_press(move |_| {
                            self.show(TabTarget::Scratch(ScratchId::fresh()), spot);
                        }),
                ),
        )
        .into_element()
    }

    /// What the arrow keys walk: the documents matching `needle`, the
    /// ones open here last.
    #[sismo::function("mesa::open_picker_found")]
    fn found(self, needle: &str) -> Vec<ItemId> {
        let Some(data) = LibraryView::get().data() else {
            return Vec::new();
        };
        let mut found: Vec<_> = data
            .live_items()
            .filter(|i| needle.is_empty() || i.name.to_lowercase().contains(needle))
            .collect();
        let mesa = data.workspace(self.mesa);
        found.sort_by_key(|i| {
            let open = mesa.is_some_and(|w| w.find_tab(TabTarget::Item(i.id)).is_some());
            (open, std::cmp::Reverse(i.updated_at))
        });
        found.into_iter().take(SHOWN).map(|i| i.id).collect()
    }

    #[sismo::function("mesa::open_picker_row")]
    fn row(self, item: ItemId, selected: bool, spot: Spot) -> Option<Element> {
        let p = palette();
        let data = LibraryView::get().data()?;
        let found = data.item(item)?;
        let info = crate::plugins::kind_info(&found.kind.plugin_id);
        let target = TabTarget::Item(item);
        let open_here = data
            .workspace(self.mesa)
            .is_some_and(|w| w.find_tab(target).is_some());
        let ago = crate::format::ago(found.updated_at, crate::format::now());
        let meta = match &info {
            _ if open_here => tr!("mesa-open-already"),
            Some(kind) => format!("{}, {ago}", kind.label),
            None => ago,
        };
        let mut row = ListRow::new(found.name.clone())
            .dense(true)
            .selected(selected)
            .meta(meta)
            .on_press(move |_| self.show(target, spot));
        if let Some(info) = info {
            row = row.kind(info.icon.clone(), kind_color(&p, info.color));
        }
        Some(row.into_element())
    }

    fn keys() -> Rect {
        let hint = |keys: &'static str, text: String| {
            rect()
                .horizontal()
                .cross_align(Alignment::Center)
                .spacing(6.0)
                .child(Kbd::new(keys))
                .child(Text::new(text).role(TextRole::Meta))
        };
        rect()
            .horizontal()
            .spacing(18.0)
            .child(hint("Enter", tr!("mesa-open-key-open")))
            .child(hint("Tab", tr!("mesa-open-key-place")))
    }
}

impl Component for OpenPicker {
    #[sismo::function("mesa::open_picker_render")]
    fn render(&self) -> impl IntoElement {
        let picker = *self;
        let query = use_state(String::new);
        let mut wanted = use_state(|| picker.spot);
        let mut highlighted = use_state(|| 0_usize);
        let mut shadow = ghost::ghost();
        use_side_effect(move || {
            shadow.set(Some(Ghost {
                pane: picker.pane,
                spot: landing(picker.pane, *wanted.read()),
            }));
        });
        use_side_effect(move || {
            let _typed = query.read();
            highlighted.set(0);
        });
        use_drop(move || shadow.set(None));

        let spot = *wanted.read();
        let typed = query.read().trim().to_owned();
        let found = self.found(&typed.to_lowercase());
        let selected = (*highlighted.read()).min(found.len().saturating_sub(1));
        let rows: Vec<Element> = found
            .iter()
            .enumerate()
            .filter_map(|(at, item)| self.row(*item, at == selected, spot))
            .collect();
        let room = notin_ui_kit::safe_frame().height();
        let places = !single();
        let chosen = Spot::ALL.iter().position(|s| *s == spot).unwrap_or(0);
        let count = found.len();
        let mut place = move |back: bool| {
            let step = if back { Spot::ALL.len() - 1 } else { 1 };
            wanted.set(Spot::ALL[(chosen + step) % Spot::ALL.len()]);
        };
        crate::screens::search::overlay_frame(TOP)
            .maybe(!width_class().is_compact(), |r| {
                r.max_height(Size::px(HEIGHT.min(room - TOP - 16.0)))
            })
            // Tab chooses the place; it does not leave the search.
            .on_key_down(move |e: Event<KeyboardEventData>| {
                if places && e.key == Key::Named(NamedKey::Tab) {
                    e.stop_propagation();
                }
            })
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                match &e.key {
                    Key::Named(NamedKey::Tab) if places => place(e.modifiers.shift()),
                    Key::Named(NamedKey::ArrowDown) => {
                        highlighted.set((selected + 1).min(count.saturating_sub(1)));
                    }
                    Key::Named(NamedKey::ArrowUp) => highlighted.set(selected.saturating_sub(1)),
                    Key::Named(NamedKey::Enter) => {
                        if let Some(item) = found.get(selected) {
                            picker.show(TabTarget::Item(*item), spot);
                        }
                    }
                    _ => return,
                }
                e.stop_propagation();
                e.prevent_default();
            })
            .child(
                DialogHeader::new(tr!("common-open")).on_close(|()| ModalController::get().close()),
            )
            .maybe_child(places.then(|| {
                Segmented::new(
                    Spot::ALL.map(|s| Segment::label(spot_label(s)).with_icon(ghost::icon(s))),
                    chosen,
                )
                .full_width()
                .on_select(move |at: usize| {
                    wanted.set(Spot::ALL.get(at).copied().unwrap_or_default());
                })
            }))
            .maybe_child(
                instead(spot, landing(self.pane, spot))
                    .filter(|_| places)
                    .map(|text| Text::new(text).role(TextRole::Hint)),
            )
            .child(SearchField::new(query, tr!("flows-pickers-search")).auto_focus(true))
            .child(
                ScrollView::new()
                    .width(Size::fill())
                    .height(Size::flex(1.0))
                    .child(ScrollContent::new(if rows.is_empty() {
                        Text::new(tr!("flows-pickers-no-documents"))
                            .role(TextRole::Hint)
                            .into_element()
                    } else {
                        Section::new(if typed.is_empty() {
                            tr!("flows-pickers-recent")
                        } else {
                            tr!("flows-pickers-results")
                        })
                        .child(Group::default().children(rows))
                        .into_element()
                    })),
            )
            .child(self.create(&typed, spot))
            .maybe_child(
                (!width_class().is_compact())
                    .then(|| Self::keys().padding((tokens::space::XS, 0.0, 0.0, 0.0))),
            )
    }
}
