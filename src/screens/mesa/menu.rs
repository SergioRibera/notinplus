//! The menu of a tab: what can be done with its document, with the tab
//! and with the pane it is in.

use std::sync::Arc;

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{Action, ActionEntry, ModalController, Sheet, TapExt, Text, TextRole, tokens};

use super::header::{FaceButton, TabLook};
use super::{MesaUi, Ops};
use crate::actions;
use crate::library::{
    ItemId, LibraryData, PaneId, PaneLayout, PaneTab, SplitOrientation, ViewSlot,
};
use crate::space::Spot;

/// The tab a menu is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TabMenu {
    pub(super) ops: Ops,
    pub(super) pane: PaneId,
    /// `None` when the pane is empty.
    pub(super) index: Option<usize>,
}

fn entry(
    label: String,
    icon: Bytes,
    keys: Option<&'static str>,
    f: impl Fn() + 'static,
) -> ActionEntry {
    let action = Action::closing(label, f).icon(icon);
    ActionEntry::Item(match keys {
        Some(keys) => action.shortcut(keys),
        None => action,
    })
}

impl TabMenu {
    /// Show it at `at`.
    #[sismo::function("mesa::tab_menu")]
    pub(super) fn show(self, data: &Arc<LibraryData>, at: CursorPoint) {
        actions::show(self.entries(data, at), at);
    }

    fn tab(self, data: &LibraryData) -> Option<(usize, PaneTab)> {
        let index = self.index?;
        let pane = data.workspace(self.ops.mesa)?.layout.find_leaf(self.pane)?;
        Some((index, pane.tabs.get(index)?.clone()))
    }

    pub(super) fn entries(self, data: &Arc<LibraryData>, at: CursorPoint) -> Vec<ActionEntry> {
        let mut entries = Vec::new();
        let tab = self.tab(data);
        let item = tab
            .as_ref()
            .and_then(|(_, tab)| tab.item())
            .filter(|item| data.item(*item).is_some_and(|i| i.trashed.is_none()));
        if let Some((_, tab)) = &tab {
            entries.extend(self.find(tab));
        }
        if let Some(item) = item {
            entries.extend(actions::for_open_item(data, item, at));
        }
        if let Some((index, tab)) = tab {
            entries.push(ActionEntry::Header(tr!("mesa-menu-tab").into()));
            entries.extend(self.tab_entries(data, index, &tab));
        }
        if !crate::space::room::single() {
            entries.extend(self.pane_entries(data));
        }
        if let Some(item) = item {
            entries.push(ActionEntry::Divider);
            entries.push(actions::trash(item));
        }
        entries
    }

    /// Search in the document, when its face can.
    fn find(self, tab: &PaneTab) -> Option<ActionEntry> {
        let slot = ViewSlot {
            workspace: self.ops.mesa,
            pane: self.pane,
        };
        crate::find::in_tab(tab, slot).map(|(doc, pane)| {
            entry(
                tr!("find-bar-open"),
                freya::icons::lucide::text_search(),
                (!crate::space::room::single()).then_some("Ctrl F"),
                move || crate::find::open(doc, pane),
            )
        })
    }

    /// Everything a phone does with what it shows: its one bar has the
    /// room for this menu alone.
    #[sismo::function("mesa::phone_menu")]
    pub(super) fn show_on_phone(self, data: &Arc<LibraryData>, ui: MesaUi, at: CursorPoint) {
        use freya::icons::lucide;
        let ops = self.ops;
        let mut entries = Vec::new();
        let tab = self.tab(data);
        let item = tab
            .as_ref()
            .and_then(|(_, tab)| tab.item())
            .filter(|item| data.item(*item).is_some_and(|i| i.trashed.is_none()));
        if let Some((_, tab)) = &tab {
            entries.extend(self.find(tab));
        }
        if let Some(item) = item {
            entries.push(entry(
                tr!("mesa-document-panel"),
                lucide::list_tree(),
                None,
                move || ui.toggle_panel(),
            ));
            entries.extend(self.face_entries(data, item, at));
            entries.extend(actions::for_open_item(data, item, at));
        }
        if !entries.is_empty() {
            entries.push(ActionEntry::Divider);
        }
        let mesa = ops.mesa;
        entries.push(if data.workspace(mesa).is_some_and(|w| w.named) {
            entry(
                tr!("mesa-menu-share-desk"),
                lucide::share_2(),
                None,
                move || crate::flows::share_mesa(mesa),
            )
        } else {
            entry(
                tr!("mesa-menu-save-desk"),
                lucide::bookmark_plus(),
                None,
                move || crate::flows::save_as_mesa(mesa),
            )
        });
        if let Some((index, _)) = tab {
            let pane = self.pane;
            entries.push(entry(
                tr!("mesa-menu-move-desk"),
                lucide::layout_grid(),
                None,
                move || ops.ask_move_to_mesa(pane, index),
            ));
            entries.push(entry(tr!("common-close"), lucide::x(), None, move || {
                ops.close_tab_with_undo(pane, index);
            }));
        }
        if let Some(item) = item {
            entries.push(ActionEntry::Divider);
            entries.push(actions::trash(item));
        }
        actions::show(entries, at);
    }

    /// The buttons the face puts in a pane header, which a phone has not.
    fn face_entries(self, data: &LibraryData, item: ItemId, at: CursorPoint) -> Vec<ActionEntry> {
        let slot = ViewSlot {
            workspace: self.ops.mesa,
            pane: self.pane,
        };
        FaceButton::all(data, item, slot)
            .into_iter()
            .map(|button| {
                entry(button.label.clone(), button.icon.clone(), None, move || {
                    button.press(at);
                })
            })
            .collect()
    }

    fn tab_entries(self, data: &Arc<LibraryData>, index: usize, tab: &PaneTab) -> Vec<ActionEntry> {
        use freya::icons::lucide;
        let Self { ops, pane, .. } = self;
        let layout = data.workspace(ops.mesa).map(|w| &w.layout);
        let panes = layout.map_or(1, |layout| layout.leaves().len());
        let tabs = layout
            .and_then(|layout| layout.find_leaf(pane))
            .map_or(1, |pane| pane.tabs.len());
        let single = crate::space::room::single();
        let mut entries = Vec::new();
        if !single {
            entries.extend([
                entry(
                    tr!("mesa-menu-open-beside"),
                    lucide::columns_2(),
                    Some("Ctrl \\"),
                    move || ops.open(pane, Spot::Beside),
                ),
                entry(
                    tr!("mesa-menu-open-below"),
                    lucide::rows_2(),
                    Some("Ctrl Shift \\"),
                    move || ops.open(pane, Spot::Below),
                ),
            ]);
            // A draft is one view: it is kept by the canvas showing it.
            if tab.item().is_some() {
                let target = tab.target;
                entries.push(entry(
                    tr!("mesa-menu-duplicate-view"),
                    lucide::copy_plus(),
                    None,
                    move || crate::space::open_again(target, pane),
                ));
            }
            if panes > 1 {
                let data = Arc::clone(data);
                entries.push(entry(
                    tr!("mesa-menu-move-pane"),
                    lucide::move_right(),
                    None,
                    move || {
                        PaneMap::open(Arc::clone(&data), ops, pane, index);
                    },
                ));
            }
        }
        entries.push(entry(
            tr!("mesa-menu-move-desk"),
            lucide::layout_grid(),
            None,
            move || ops.ask_move_to_mesa(pane, index),
        ));
        let closing = tab.clone();
        entries.push(entry(
            tr!("mesa-tab-close"),
            lucide::x(),
            Some("Ctrl W"),
            move || ops.close_tab(pane, index, &closing),
        ));
        if tabs > 1 {
            entries.push(entry(
                tr!("mesa-menu-close-others"),
                lucide::x(),
                None,
                move || ops.close_others(pane, index),
            ));
        }
        entries
    }

    fn pane_entries(self, data: &LibraryData) -> Vec<ActionEntry> {
        use freya::icons::lucide;
        let Self { ops, pane, .. } = self;
        let Some(next) = data
            .workspace(ops.mesa)
            .and_then(|w| w.layout.next_leaf(pane, false))
        else {
            return Vec::new();
        };
        vec![
            ActionEntry::Header(tr!("mesa-menu-pane").into()),
            entry(
                tr!("mesa-menu-next-pane"),
                lucide::arrow_right(),
                Some("F6"),
                move || ops.focus(next),
            ),
            entry(
                tr!("mesa-pane-close"),
                lucide::panel_right_close(),
                Some("Ctrl Shift W"),
                move || ops.close_pane(pane),
            ),
        ]
    }
}

/// The panes drawn as they are, to choose where a tab goes.
#[derive(Clone, Debug, PartialEq)]
struct PaneMap {
    data: Arc<LibraryData>,
    ops: Ops,
    pane: PaneId,
    index: usize,
}

impl PaneMap {
    const HEIGHT: f32 = 260.0;

    fn open(data: Arc<LibraryData>, ops: Ops, pane: PaneId, index: usize) {
        Sheet::titled(tr!("mesa-menu-move-pane"))
            .child(Self {
                data,
                ops,
                pane,
                index,
            })
            .open();
    }

    #[sismo::function("mesa::pane_map_node")]
    fn node(&self, layout: &PaneLayout) -> Rect {
        let p = palette();
        match layout {
            PaneLayout::Leaf(pane) => {
                let here = pane.id == self.pane;
                let shown = pane.shown().map_or_else(
                    || tr!("mesa-pane-empty-title"),
                    |tab| TabLook::of(tab, &self.data).title,
                );
                let (ops, from, index, to) = (self.ops, self.pane, self.index, pane.id);
                rect()
                    .width(Size::fill())
                    .height(Size::fill())
                    .center()
                    .spacing(4.0)
                    .padding(8.0)
                    .corner_radius(tokens::radius::MD)
                    .background(if here { p.s2 } else { p.accent_soft })
                    .border(
                        Border::new()
                            .fill(if here { p.line } else { p.accent })
                            .width(1.0)
                            .alignment(BorderAlignment::Inner),
                    )
                    .child(
                        Text::new(shown)
                            .role(TextRole::Strong)
                            .color(if here { p.t3 } else { p.accent_text })
                            .lines(1),
                    )
                    .child(
                        Text::new(if here {
                            tr!("mesa-pane-map-here")
                        } else {
                            tr!("home-desk-tab-count", "count" => pane.tabs.len())
                        })
                        .role(TextRole::Meta),
                    )
                    .maybe(!here, |r| {
                        r.a11y_role(AccessibilityRole::Button).on_tap(move |_| {
                            ModalController::get().close();
                            ops.move_tab(from, index, to);
                        })
                    })
            }
            PaneLayout::Split {
                orientation,
                ratio,
                first,
                second,
            } => {
                let share = ratio.clamp(0.25, 0.75);
                let side = |layout: &PaneLayout, share: f32| match orientation {
                    SplitOrientation::Horizontal => rect()
                        .width(Size::flex(share))
                        .height(Size::fill())
                        .child(self.node(layout)),
                    SplitOrientation::Vertical => rect()
                        .width(Size::fill())
                        .height(Size::flex(share))
                        .child(self.node(layout)),
                };
                rect()
                    .width(Size::fill())
                    .height(Size::fill())
                    .content(Content::Flex)
                    .spacing(6.0)
                    .maybe(*orientation == SplitOrientation::Horizontal, |r| {
                        r.horizontal()
                    })
                    .child(side(first, share))
                    .child(side(second, 1.0 - share))
            }
        }
    }
}

impl Component for PaneMap {
    #[sismo::function("mesa::pane_map")]
    fn render(&self) -> impl IntoElement {
        let root = rect().width(Size::fill()).height(Size::px(Self::HEIGHT));
        match self.data.workspace(self.ops.mesa) {
            Some(mesa) => root.child(self.node(&mesa.layout)),
            None => root,
        }
    }
}
