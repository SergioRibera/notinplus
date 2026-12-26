//! The bar on top of a mesa: back, panel, name, search, who is here
//! and sharing.

use std::sync::Arc;

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::TapExt;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{Avatar, Button, IconButton, Kbd, Text, TextRole, tokens, width_class};

use super::header::TabLook;
use super::menu::TabMenu;
use super::{Focus, MesaUi, Ops};
use crate::library::{ItemId, LibraryData, PaneTab, WorkspaceId};

/// Most avatars shown before "+N".
const AVATARS: usize = 3;

fn anchor(e: &Event<PressEventData>) -> CursorPoint {
    notin_ui_kit::press_point(e.data())
}

/// People sharing any document of the mesa, online first.
#[sismo::function("mesa::bar_people")]
fn people(docs: &[ItemId]) -> Vec<(String, bool)> {
    let snapshot = crate::sync::snapshot();
    let mut out: Vec<(String, bool)> = Vec::new();
    for share in snapshot
        .shares
        .iter()
        .filter(|s| s.docs.iter().any(|d| docs.contains(d)))
    {
        if !share.is_owner && !out.iter().any(|(n, _)| *n == share.owner.name) {
            out.push((share.owner.name.clone(), share.owner_online));
        }
        for m in &share.members {
            if Some(m.member.device) != snapshot.device
                && !out.iter().any(|(n, _)| *n == m.member.name)
            {
                out.push((m.member.name.clone(), m.online));
            }
        }
    }
    out.sort_by_key(|(_, online)| !online);
    out
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct MesaBar {
    pub(super) data: Arc<LibraryData>,
    pub(super) mesa: WorkspaceId,
    pub(super) ui: MesaUi,
    pub(super) focus: Option<Focus>,
}

impl MesaBar {
    #[sismo::function("mesa::bar_open_palette")]
    fn open_palette(&self) -> impl FnMut(Event<PressEventData>) + 'static {
        let (data, focus) = (Arc::clone(&self.data), self.focus.clone());
        let (mesa, ui) = (self.mesa, self.ui);
        move |_| super::palette::open(Arc::clone(&data), Ops { mesa }, ui, focus.as_ref())
    }

    /// The mesa's colour and name; pressing it goes to another.
    #[sismo::function("mesa::bar_name")]
    fn name(&self) -> Rect {
        let p = palette();
        let mesa = self.mesa;
        let data = Arc::clone(&self.data);
        let dot = self
            .data
            .workspace(mesa)
            .and_then(|w| w.color)
            .map_or(p.accent, |c| Color::from_argb(c[3], c[0], c[1], c[2]));
        rect()
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(8.0)
            .padding((6.0, 10.0))
            .corner_radius(tokens::radius::MD)
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(tr!("mesa-bar-options"))
            .on_tap(move |e: Event<PressEventData>| {
                let at = anchor(&e);
                crate::actions::show(crate::actions::mesa_selector(&data, mesa, at), at);
            })
            .child(
                rect()
                    .width(Size::px(9.0))
                    .height(Size::px(9.0))
                    .corner_radius(tokens::radius::FULL)
                    .background(dot),
            )
            .child(
                rect().max_width(Size::px(320.0)).child(
                    Text::new(self.data.workspace_title(mesa))
                        .role(TextRole::Strong)
                        .lines(1),
                ),
            )
            .child(
                notin_ui_kit::Icon::new(freya::icons::lucide::chevron_down())
                    .size(14.0)
                    .color(p.t3),
            )
    }

    /// The search field look-alike that opens the palette.
    #[sismo::function("mesa::bar_search")]
    fn search(&self) -> Rect {
        let p = palette();
        rect()
            .width(Size::px(260.0))
            .height(Size::px(tokens::size::BUTTON_SM))
            .padding((0.0, 10.0))
            .corner_radius(tokens::radius::MD)
            .background(p.s2)
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::Flex)
            .spacing(8.0)
            .a11y_role(AccessibilityRole::SearchInput)
            .a11y_focusable(true)
            .on_tap(self.open_palette())
            .child(
                notin_ui_kit::Icon::new(freya::icons::lucide::search())
                    .size(14.0)
                    .color(p.t3),
            )
            .child(
                Text::new(tr!("mesa-bar-search"))
                    .role(TextRole::Meta)
                    .color(p.t3)
                    .fill(),
            )
            .child(Kbd::new("Ctrl K"))
    }

    /// Who else is on the mesa's documents; pressing opens sharing.
    #[sismo::function("mesa::bar_avatars")]
    fn avatars(&self) -> Option<Rect> {
        let p = palette();
        let mesa = self.mesa;
        let docs: Vec<ItemId> = self
            .data
            .workspace(mesa)
            .map(|w| {
                w.layout
                    .leaves()
                    .into_iter()
                    .flat_map(|p| p.tabs.iter())
                    .filter_map(PaneTab::item)
                    .collect()
            })
            .unwrap_or_default();
        let present = people(&docs);
        let more = present.len().saturating_sub(AVATARS);
        let _ = mesa;
        (!present.is_empty()).then(|| {
            rect()
                .horizontal()
                .cross_align(Alignment::Center)
                .spacing(-8.0)
                .a11y_alt(tr!("mesa-bar-people", "count" => present.len()))
                .on_tap(move |_| crate::screens::collab::session_for(&docs))
                .children(
                    present
                        .iter()
                        .take(AVATARS)
                        .enumerate()
                        .map(|(i, (name, online))| {
                            let initials: String = name
                                .split_whitespace()
                                .filter_map(|w| w.chars().next())
                                .take(2)
                                .collect::<String>()
                                .to_uppercase();
                            rect()
                                .key(i)
                                .child(
                                    Avatar::new(
                                        initials,
                                        notin_ui_kit::theme::ACCENT_SWATCHES[(i + 1) % 8],
                                    )
                                    .size(28.0)
                                    .presence(*online),
                                )
                                .into_element()
                        }),
                )
                .maybe_child((more > 0).then(|| {
                    rect()
                        .width(Size::px(28.0))
                        .height(Size::px(28.0))
                        .corner_radius(tokens::radius::FULL)
                        .background(p.s3)
                        .center()
                        .child(Text::new(format!("+{more}")).role(TextRole::Meta))
                }))
        })
    }
}

impl MesaBar {
    /// What is open can be kept as a mesa; a mesa can be shared.
    fn keep_or_share(&self) -> Button {
        use freya::icons::lucide;
        let mesa = self.mesa;
        let named = self.data.workspace(mesa).is_some_and(|w| w.named);
        let blank = self
            .data
            .workspace(mesa)
            .is_none_or(crate::library::Workspace::is_blank);
        let (label, icon) = if named {
            (tr!("mesa-bar-share"), lucide::share_2())
        } else {
            (tr!("mesa-bar-save"), lucide::bookmark_plus())
        };
        let press = move |_: Event<PressEventData>| {
            if named {
                crate::flows::share_mesa(mesa);
            } else {
                crate::flows::save_as_mesa(mesa);
            }
        };
        Button::new(label)
            .tonal()
            .small()
            .icon(icon)
            .enabled(named || !blank)
            .on_press(press)
    }

    /// The one row of a phone: what is shown and where, the search, what
    /// else is open, and everything else in a menu.
    #[sismo::function("mesa::bar_phone")]
    fn phone(&self) -> Rect {
        use freya::icons::lucide;
        let p = palette();
        let (mesa, ui) = (self.mesa, self.ui);
        let ops = Ops { mesa };
        let tab = self.focus.as_ref().and_then(|f| f.tab.as_ref());
        let look = tab.map(|tab| TabLook::of(tab, &self.data));
        let item = tab.and_then(PaneTab::item);
        let title = self.data.workspace_title(mesa);
        let count = self.data.workspace(mesa).map_or(0, |w| w.tabs().count());
        let menu = self.focus.as_ref().map(|focus| TabMenu {
            ops,
            pane: focus.pane,
            index: focus.tab.is_some().then_some(focus.index),
        });
        let data = Arc::clone(&self.data);
        let mut names = rect()
            .width(Size::flex(1.0))
            .height(Size::fill())
            .main_align(Alignment::Center)
            .a11y_role(AccessibilityRole::Button)
            .on_tap(move |_| super::opened::open(ops));
        names = match look {
            Some(look) => names
                .child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .cross_align(Alignment::Center)
                        .content(Content::Flex)
                        .spacing(6.0)
                        .child(
                            notin_ui_kit::Icon::new(look.icon)
                                .size(16.0)
                                .color(look.tint),
                        )
                        .child(Text::new(look.title).role(TextRole::Strong).lines(1).fill()),
                )
                .child(Text::new(title).role(TextRole::Meta).lines(1)),
            None => names.child(Text::new(title).role(TextRole::Strong).lines(1)),
        };
        rect()
            .width(Size::fill())
            .height(Size::px(tokens::size::BAR))
            .padding((0.0, tokens::space::SM))
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::Flex)
            .spacing(4.0)
            .child(back())
            .child(names)
            .maybe_child(item.map(|item| rect().key(item).child(super::here::HereNow { item })))
            .child(
                IconButton::new(lucide::search(), tr!("mesa-bar-search"))
                    .on_press(self.open_palette()),
            )
            .child(
                rect()
                    .width(Size::px(40.0))
                    .height(Size::px(40.0))
                    .center()
                    .a11y_role(AccessibilityRole::Button)
                    .a11y_alt(tr!("mesa-bar-opened", "count" => count))
                    .on_tap(move |_| super::opened::open(ops))
                    .child(
                        rect()
                            .min_width(Size::px(22.0))
                            .height(Size::px(22.0))
                            .padding((0.0, 4.0))
                            .center()
                            .corner_radius(tokens::radius::SM)
                            .border(
                                Border::new()
                                    .fill(p.t2)
                                    .width(1.5)
                                    .alignment(BorderAlignment::Inner),
                            )
                            .child(
                                Text::new(count.to_string())
                                    .role(TextRole::Meta)
                                    .color(p.t1),
                            ),
                    ),
            )
            .maybe_child(menu.map(|menu| {
                IconButton::new(lucide::ellipsis(), tr!("mesa-more-actions")).on_press(
                    move |e: Event<PressEventData>| menu.show_on_phone(&data, ui, anchor(&e)),
                )
            }))
    }
}

fn back() -> IconButton {
    IconButton::new(
        freya::icons::lucide::arrow_left(),
        tr!("mesa-bar-back-home"),
    )
    .on_press(|_| {
        crate::screens::home::open_folder(crate::screens::home::Browse::get().folder());
    })
}

/// What the open desk is, said once under the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct OpenDeskHint;

impl Component for OpenDeskHint {
    #[sismo::function("mesa::open_desk_hint")]
    fn render(&self) -> impl IntoElement {
        rect()
            .width(Size::fill())
            .padding((0.0, tokens::space::MD, tokens::space::XS, tokens::space::MD))
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::Flex)
            .spacing(tokens::space::SM)
            .child(
                Text::new(tr!("mesa-open-desk-hint"))
                    .role(TextRole::Meta)
                    .fill(),
            )
            .child(
                IconButton::new(freya::icons::lucide::x(), tr!("common-close"))
                    .size(tokens::size::BUTTON_SM)
                    .on_press(|_| {
                        crate::state::edit(crate::state::LibraryEdit::SaveDesk, async move |lib| {
                            lib.explain_open_desk()
                        });
                    }),
            )
    }
}

impl Component for MesaBar {
    #[sismo::function("mesa::mesa_bar")]
    fn render(&self) -> impl IntoElement {
        use freya::icons::lucide;
        // Re-render when shares change, for the avatars.
        let _sync = crate::sync::use_sync().read().shares.len();
        if width_class().is_compact() {
            return self.phone();
        }
        let ui = self.ui;
        let panel_open = *self.ui.panel.read();
        rect()
            .width(Size::fill())
            .height(Size::px(tokens::size::BAR))
            .padding((0.0, tokens::space::SM))
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::Flex)
            .spacing(4.0)
            .child(back())
            .child(
                IconButton::new(lucide::list_tree(), tr!("mesa-document-panel"))
                    .active(panel_open)
                    .on_press(move |_| ui.toggle_panel()),
            )
            .child(
                rect()
                    .width(Size::flex(1.0))
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .child(self.name()),
            )
            .child(self.search())
            .maybe_child(self.avatars())
            .child(self.keep_or_share())
    }
}
