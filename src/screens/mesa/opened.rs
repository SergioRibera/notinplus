//! What a mesa has open, as a sheet on phones: go to a document, close
//! it with a press or a swipe, open another, or change of mesa.

use std::sync::Arc;

use freya::components::EnclosingScrollViews;
use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Button, Icon, IconButton, ListRow, ModalController, Sheet, TapExt, Text, TextRole, Trailing,
    tokens,
};

use super::header::TabLook;
use super::{Focus, Ops};
use crate::library::{LibraryData, PaneId, PaneTab, TabTarget};
use crate::space::Spot;
use crate::state::LibraryView;

/// How far a row goes before letting go of it closes it.
const FAR: f32 = 110.0;
/// How far a finger goes before it is a swipe and not a press.
const SLOP: f32 = 12.0;

#[sismo::function("mesa::opened_sheet")]
pub(super) fn open(ops: Ops) {
    sismo::marker("screen: open documents");
    Sheet::titled(tr!("mesa-opened-title"))
        .child(Opened { ops })
        .open();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Opened {
    ops: Ops,
}

impl Opened {
    /// The mesa these are open in; pressing it goes to another.
    #[sismo::function("mesa::opened_mesa")]
    fn mesa(self, data: &Arc<LibraryData>) -> Rect {
        let p = palette();
        let mesa = self.ops.mesa;
        let dot = data
            .workspace(mesa)
            .and_then(|w| w.color)
            .map_or(p.accent, |c| Color::from_argb(c[3], c[0], c[1], c[2]));
        let title = data.workspace_title(mesa);
        let data = Arc::clone(data);
        rect()
            .width(Size::fill())
            .height(Size::px(44.0))
            .padding((0.0, 14.0))
            .corner_radius(tokens::radius::MD)
            .background(p.s3)
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::Flex)
            .spacing(10.0)
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(tr!("mesa-bar-options"))
            .on_tap(move |e: Event<PressEventData>| {
                let at = notin_ui_kit::press_point(e.data());
                ModalController::get().close();
                crate::actions::show(crate::actions::mesa_selector(&data, mesa, at), at);
            })
            .child(
                rect()
                    .width(Size::px(9.0))
                    .height(Size::px(9.0))
                    .corner_radius(tokens::radius::FULL)
                    .background(dot),
            )
            .child(Text::new(title).role(TextRole::Strong).lines(1).fill())
            .child(
                Icon::new(freya::icons::lucide::chevron_down())
                    .size(16.0)
                    .color(p.t3),
            )
    }
}

impl Component for Opened {
    #[sismo::function("mesa::opened")]
    fn render(&self) -> impl IntoElement {
        let ops = self.ops;
        let root = rect().width(Size::fill()).spacing(tokens::space::MD);
        let Some(data) = LibraryView::get().data() else {
            return root;
        };
        let Some(mesa) = data.workspace(ops.mesa) else {
            return root;
        };
        let focus = Focus::of(mesa);
        let used = focus.as_ref().map(|f| f.pane);
        let rows: Vec<Element> = mesa
            .layout
            .leaves()
            .into_iter()
            .flat_map(|pane| {
                pane.tabs
                    .iter()
                    .enumerate()
                    .map(move |(index, tab)| (pane.id, index, tab))
            })
            .map(|(pane, index, tab)| {
                OpenedRow {
                    ops,
                    pane,
                    index,
                    tab: tab.clone(),
                    data: Arc::clone(&data),
                    current: focus
                        .as_ref()
                        .is_some_and(|f| f.pane == pane && f.index == index),
                }
                .into_element()
            })
            .collect();
        let hint = if rows.is_empty() {
            tr!("mesa-opened-none")
        } else {
            tr!("mesa-opened-hint")
        };
        root.child(self.mesa(&data))
            .child(rect().width(Size::fill()).children(rows))
            .maybe_child(used.map(|pane| {
                Button::new(tr!("mesa-opened-another"))
                    .tonal()
                    .full_width()
                    .icon(freya::icons::lucide::plus())
                    .on_press(move |_| {
                        ModalController::get().close();
                        ops.open(pane, Spot::Tab);
                    })
            }))
            .child(Text::new(hint).role(TextRole::Hint))
    }
}

#[derive(Clone, Debug, PartialEq)]
struct OpenedRow {
    ops: Ops,
    pane: PaneId,
    index: usize,
    tab: PaneTab,
    data: Arc<LibraryData>,
    current: bool,
}

/// A finger on a row.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Swipe {
    None,
    /// Down at a point, and not yet known to be a swipe.
    Down(f32, f32),
    /// Sideways from an abscissa.
    Going(f32),
}

impl Component for OpenedRow {
    #[sismo::function("mesa::opened_row")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let mut swipe = use_state(|| Swipe::None);
        // A move goes first to who was drawn last: drawn again at the
        // press, the row reads it before the sheet that scrolls.
        let _ = swipe.read();
        let mut far = use_state(|| 0.0_f32);
        let scroll_views = use_hook(EnclosingScrollViews::get);
        let look = TabLook::of(&self.tab, &self.data);
        let (ops, pane, index) = (self.ops, self.pane, self.index);
        let kind = match self.tab.target {
            TabTarget::Item(item) => self
                .data
                .item(item)
                .and_then(|i| crate::plugins::kind_info(&i.kind.plugin_id))
                .map(|k| k.label.to_string()),
            TabTarget::Scratch(_) | TabTarget::Annotation(_) => None,
        };
        let mut row = ListRow::new(look.title)
            .kind(look.icon, look.tint)
            .selected(self.current)
            .on_press(move |_| {
                if *far.peek() != 0.0 {
                    return;
                }
                ModalController::get().close();
                ops.select_tab(pane, index);
            })
            .trailing(Trailing::Element(
                IconButton::new(freya::icons::lucide::x(), tr!("mesa-tab-close"))
                    .size(tokens::size::BUTTON_SM)
                    .on_press(move |_| ops.close_tab_with_undo(pane, index))
                    .into_element(),
            ));
        if let Some(kind) = kind {
            row = row.subtitle(kind);
        }
        let gone = *far.read();
        rect()
            .key(self.tab.target)
            .width(Size::fill())
            .corner_radius(tokens::radius::MD)
            .overflow(Overflow::Clip)
            .maybe(gone.abs() > FAR, |r| r.background(p.danger.with_a(50)))
            .on_pointer_down(move |e: Event<PointerEventData>| {
                let (x, y) = e.global_location().to_f32().to_tuple();
                far.set_if_modified(0.0);
                swipe.set(Swipe::Down(x, y));
            })
            // Read before the sheet scrolls with it.
            .on_capture_global_pointer_move(move |e: Event<PointerEventData>| {
                let (x, y) = e.global_location().to_f32().to_tuple();
                let now = *swipe.peek();
                match now {
                    Swipe::Going(from) => far.set(x - from),
                    Swipe::Down(from, _) if (x - from).abs() > SLOP => {
                        swipe.set(Swipe::Going(from));
                        far.set(x - from);
                        scroll_views.take_over_drag();
                    }
                    // It is the list that moves.
                    Swipe::Down(_, from) if (y - from).abs() > SLOP => swipe.set(Swipe::None),
                    // Not known yet: the sheet waits too.
                    Swipe::Down(..) => e.prevent_default(),
                    Swipe::None => {}
                }
            })
            .on_global_pointer_up(move |_: Event<PointerEventData>| {
                let was = *swipe.peek();
                swipe.set_if_modified(Swipe::None);
                if !matches!(was, Swipe::Going(_)) {
                    return;
                }
                let closes = far.peek().abs() > FAR;
                if closes {
                    ops.close_tab_with_undo(pane, index);
                }
                // The press this lift makes comes after it.
                spawn(async move {
                    async_io::Timer::after(std::time::Duration::from_millis(30)).await;
                    far.set(0.0);
                });
            })
            .child(rect().width(Size::fill()).offset_x(gone).child(row))
    }
}
