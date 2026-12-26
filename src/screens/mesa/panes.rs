//! The panes of a mesa: splits with a draggable divider, and leaves
//! that show their active document under its header.

use std::sync::Arc;
use std::time::{Duration, Instant};

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{Button, EmptyState, Icon, Text, TextRole, tokens};

use super::Ops;
use super::ghost::{GhostPane, ghost};
use super::header::{PaneHeader, TabDrag, TabLook};
use super::notices::TabNotice;
use crate::components::drag_drop::{DropZone, use_drag};
use crate::library::{
    LibraryData, Pane, PaneId, PaneTab, SplitOrientation, SplitSide, TabTarget, ViewSlot, Workspace,
};
use crate::space::Spot;
use crate::space::room::{self, Room, Shown};

/// Two presses on a divider this close together make both sides equal.
const DOUBLE_PRESS: Duration = Duration::from_millis(350);
/// How near an edge of a pane, as a share of it, a tab is dropped to
/// split it there.
const EDGE: f32 = 0.28;

/// Every pane of a mesa.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Panes {
    pub(super) data: Arc<LibraryData>,
    pub(super) mesa: Workspace,
    pub(super) ops: Ops,
    /// What the mesa has of the window.
    pub(super) room: Room,
}

impl Component for Panes {
    #[sismo::function("mesa::panes")]
    fn render(&self) -> impl IntoElement {
        let layout = &self.mesa.layout;
        let focused = super::Focus::of(&self.mesa).map(|f| f.pane);
        let single = notin_ui_kit::width_class().is_compact();
        let used = focused.and_then(|id| layout.find_leaf(id));
        let shown = match used {
            Some(pane) if single => Shown::only(pane, self.room),
            _ => Shown::of(layout, self.room, focused),
        };
        room::note(self.room, single, &shown);
        let all = layout.leaves().len();
        let hidden = shown.panes().len() < all;
        let ctx = Ctx {
            data: Arc::clone(&self.data),
            ops: self.ops,
            focused,
            can_close: all > 1,
            single,
            // Some do not show; the header steps through them.
            next: hidden
                .then(|| focused.and_then(|id| layout.next_leaf(id, false)))
                .flatten(),
        };
        let dragging = use_drag::<TabDrag>().read().is_some();
        rect()
            .width(Size::fill())
            .height(Size::fill())
            .child(node(&shown, &ctx))
            .maybe_child(dragging.then(|| DragCard {
                data: Arc::clone(&self.data),
                mesa: self.mesa.clone(),
            }))
    }
}

/// The tab being dragged, as a card under the pointer.
#[derive(Clone, Debug, PartialEq)]
struct DragCard {
    data: Arc<LibraryData>,
    mesa: Workspace,
}

impl Component for DragCard {
    #[sismo::function("mesa::drag_card")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let drag = use_drag::<TabDrag>();
        let mut at = use_state(|| None::<CursorPoint>);
        let look = drag.read().and_then(|drag| {
            let pane = self.mesa.layout.find_leaf(drag.pane)?;
            Some(TabLook::of(pane.tabs.get(drag.index)?, &self.data))
        });
        let card = at.read().zip(look).map(|(at, look)| {
            let (x, y) = at.to_f32().to_tuple();
            rect()
                .position(Position::new_global().left(x - 24.0).top(y - 18.0))
                .layer(Layer::OverlayLevel(3))
                .interactive(false)
                .height(Size::px(36.0))
                .max_width(Size::px(240.0))
                .padding((0.0, 14.0, 0.0, 12.0))
                .corner_radius(tokens::radius::MD)
                .background(p.s4)
                .border(
                    Border::new()
                        .fill(p.accent)
                        .width(1.0)
                        .alignment(BorderAlignment::Inner),
                )
                .shadow(Shadow::new().y(10.0).blur(24.0).color(p.shadow))
                .horizontal()
                .cross_align(Alignment::Center)
                .spacing(8.0)
                .child(Icon::new(look.icon).size(16.0).color(look.tint))
                .child(Text::new(look.title).role(TextRole::Strong).lines(1))
        });
        rect()
            .position(Position::new_absolute().top(0.0).left(0.0))
            .width(Size::percent(100.0))
            .height(Size::percent(100.0))
            .interactive(false)
            .on_global_pointer_move(move |e: Event<PointerEventData>| {
                at.set(Some(e.global_location()));
            })
            .maybe_child(card)
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Ctx {
    data: Arc<LibraryData>,
    ops: Ops,
    focused: Option<PaneId>,
    can_close: bool,
    /// One pane at a time: a phone.
    single: bool,
    /// The pane the header's switcher goes to when some do not show.
    next: Option<PaneId>,
}

#[sismo::function("mesa::panes_node")]
fn node(shown: &Shown, ctx: &Ctx) -> Element {
    match shown {
        Shown::Pane { pane, room } => rect()
            .key(pane.id.0)
            .width(Size::fill())
            .height(Size::fill())
            .child(Leaf {
                pane: pane.clone(),
                room: *room,
                ctx: ctx.clone(),
            })
            .into_element(),
        Shown::Split {
            path,
            orientation,
            ratio,
            range,
            first,
            second,
        } => Split {
            path: path.clone(),
            orientation: *orientation,
            ratio: *ratio,
            range: *range,
            first: (**first).clone(),
            second: (**second).clone(),
            ctx: ctx.clone(),
        }
        .into_element(),
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Split {
    path: Vec<SplitSide>,
    orientation: SplitOrientation,
    ratio: f32,
    /// Shares of the first side that leave both big enough.
    range: (f32, f32),
    first: Shown,
    second: Shown,
    ctx: Ctx,
}

impl Split {
    fn ratio_at(&self, cursor: CursorPoint, area: Area) -> f32 {
        let a = area.to_f64();
        let (pos, start, len) = match self.orientation {
            SplitOrientation::Horizontal => (cursor.x, a.min_x(), a.width()),
            SplitOrientation::Vertical => (cursor.y, a.min_y(), a.height()),
        };
        if len <= 0.0 {
            return self.ratio;
        }
        #[allow(clippy::cast_possible_truncation)] // a ratio in 0..1
        let ratio = ((pos - start) / len) as f32;
        self.clamped(ratio)
    }

    const fn clamped(&self, ratio: f32) -> f32 {
        ratio.max(self.range.0).min(self.range.1)
    }
}

/// What the pointer is doing to a divider.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grip {
    Free,
    /// Pressed and not moved yet.
    Held,
    Moved(f32),
}

impl Component for Split {
    #[sismo::function("mesa::split")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let mut area = use_state(Area::default);
        let mut grip = use_state(|| Grip::Free);
        let mut pressed_at = use_state(|| None::<Instant>);
        let mut hovered = use_state(|| false);
        let held = *grip.read();
        let shown = match held {
            Grip::Moved(ratio) => ratio,
            Grip::Free | Grip::Held => self.ratio,
        };
        let ops = self.ctx.ops;
        let (container, first, second, divider) = match self.orientation {
            SplitOrientation::Horizontal => (
                rect().horizontal(),
                rect().width(Size::flex(shown)).height(Size::fill()),
                rect().width(Size::flex(1.0 - shown)).height(Size::fill()),
                rect()
                    .width(Size::px(room::DIVIDER))
                    .height(Size::fill())
                    .cursor(CursorIcon::ColResize),
            ),
            SplitOrientation::Vertical => (
                rect().vertical(),
                rect().width(Size::fill()).height(Size::flex(shown)),
                rect().width(Size::fill()).height(Size::flex(1.0 - shown)),
                rect()
                    .width(Size::fill())
                    .height(Size::px(room::DIVIDER))
                    .cursor(CursorIcon::RowResize),
            ),
        };
        let active = held != Grip::Free || *hovered.read();
        let line = if active { 3.0 } else { 1.0 };
        let handle = match self.orientation {
            SplitOrientation::Horizontal => rect().width(Size::px(line)).height(Size::fill()),
            SplitOrientation::Vertical => rect().width(Size::fill()).height(Size::px(line)),
        }
        .background(if active { p.accent } else { p.line });
        let (moving, evening) = (self.clone(), self.clone());
        let path = self.path.clone();
        container
            .width(Size::fill())
            .height(Size::fill())
            .content(Content::Flex)
            .on_sized(move |e: Event<SizedEventData>| area.set_if_modified(e.area))
            .on_global_pointer_move(move |e: Event<PointerEventData>| {
                if *grip.peek() != Grip::Free {
                    grip.set(Grip::Moved(
                        moving.ratio_at(e.global_location(), *area.peek()),
                    ));
                }
            })
            .on_global_pointer_up(move |_: Event<PointerEventData>| {
                let done = *grip.peek();
                if done != Grip::Free {
                    grip.set(Grip::Free);
                }
                if let Grip::Moved(ratio) = done {
                    ops.resize(path.clone(), ratio);
                }
            })
            .child(first.child(node(&self.first, &self.ctx)))
            .child(
                divider
                    .center()
                    .a11y_role(AccessibilityRole::Splitter)
                    .on_pointer_enter(move |e: Event<PointerEventData>| {
                        hovered.set(notin_ui_kit::is_mouse(&e));
                    })
                    .on_pointer_leave(move |_| hovered.set(false))
                    .on_pointer_down(move |e: Event<PointerEventData>| {
                        if !e.data().is_primary() {
                            return;
                        }
                        e.stop_propagation();
                        let twice = pressed_at
                            .peek()
                            .is_some_and(|at| at.elapsed() < DOUBLE_PRESS);
                        if twice {
                            pressed_at.set(None);
                            ops.resize(evening.path.clone(), evening.clamped(0.5));
                        } else {
                            pressed_at.set(Some(Instant::now()));
                            grip.set(Grip::Held);
                        }
                    })
                    .child(handle),
            )
            .child(second.child(node(&self.second, &self.ctx)))
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Leaf {
    pane: Pane,
    room: Room,
    ctx: Ctx,
}

/// The document of `tab`, mounted fresh per tab.
#[sismo::function("mesa::panes_body")]
fn body(tab: &PaneTab, data: &LibraryData, slot: ViewSlot) -> Element {
    use crate::app::{CanvasMount, CanvasPane};
    let inner = match tab.target {
        TabTarget::Item(id) => match data.item(id) {
            Some(item) if item.trashed.is_none() => {
                crate::plugins::faces::render(id, &item.kind, Some(slot))
            }
            _ => rect().expanded().into_element(),
        },
        TabTarget::Scratch(id) => crate::find::around(
            crate::find::scratch_doc(id),
            None,
            Some(slot),
            CanvasPane {
                mount: CanvasMount::Ephemeral(id),
            },
        ),
        TabTarget::Annotation(_) => rect().expanded().into_element(),
    };
    rect()
        .key(tab.target)
        .width(Size::fill())
        .height(Size::fill())
        .content(Content::Flex)
        .child(inner)
        .into_element()
}

impl Component for Leaf {
    #[sismo::function("mesa::leaf")]
    fn render(&self) -> impl IntoElement {
        use freya::icons::lucide;
        let p = palette();
        let drag = use_drag::<TabDrag>();
        let pane = self.pane.id;
        let ops = self.ctx.ops;
        let focused = self.ctx.focused == Some(pane);
        // One pane alone needs no telling.
        let in_use = focused && self.ctx.can_close && !self.ctx.single;
        let index = self.pane.active_tab as usize;
        let active = self.pane.tabs.get(index).cloned();
        let slot = ViewSlot {
            workspace: ops.mesa,
            pane,
        };
        let active_title = active
            .as_ref()
            .map(|tab| TabLook::of(tab, &self.ctx.data).title);
        let content = active.as_ref().map_or_else(
            || {
                EmptyState::new(lucide::layout_panel_left(), tr!("mesa-pane-empty-title"))
                    .body(tr!("mesa-pane-empty-body"))
                    .action(
                        rect()
                            .horizontal()
                            .spacing(8.0)
                            .child(
                                Button::new(tr!("mesa-pane-open-document"))
                                    .primary()
                                    .on_press(move |_| ops.open(pane, Spot::Tab)),
                            )
                            .child(
                                Button::new(tr!("mesa-tab-draft"))
                                    .tonal()
                                    .on_press(move |_| ops.new_scratch(pane)),
                            ),
                    )
                    .into_element()
            },
            |tab| {
                super::notices::missing(tab, &self.ctx.data, ops, pane, index)
                    .unwrap_or_else(|| body(tab, &self.ctx.data, slot))
            },
        );
        // The only tab of a pane has nowhere to go inside it.
        let lands = drag
            .read()
            .is_some_and(|drag| drag.pane != pane || self.pane.tabs.len() > 1);
        let shadow = ghost()
            .read()
            .filter(|g| g.pane == pane && g.spot != Spot::Tab);
        let take = move || {
            if !focused {
                ops.focus(pane);
            }
        };
        rect()
            .width(Size::fill())
            .height(Size::fill())
            .padding(2.0)
            .maybe_child(shadow.map(|g| GhostPane { spot: g.spot }))
            // Over the document, which fills the pane to its edges.
            .child(
                rect()
                    .position(Position::new_absolute().top(0.0).left(0.0))
                    .layer(Layer::Relative(200))
                    .interactive(false)
                    .width(Size::fill())
                    .height(Size::fill())
                    .corner_radius(tokens::radius::LG)
                    .border(
                        Border::new()
                            .fill(if in_use { p.accent } else { p.line })
                            .width(if in_use { 2.0 } else { 1.0 })
                            .alignment(BorderAlignment::Inner),
                    ),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::fill())
                    .content(Content::Flex)
                    .corner_radius(tokens::radius::LG)
                    .overflow(Overflow::Clip)
                    .background(p.s1)
                    // A text being written keeps the pointer event to
                    // itself, so the pane listens to what it comes from.
                    .on_mouse_down(move |_| take())
                    .on_touch_start(move |_| take())
                    // The bar of a phone does what the header does.
                    .maybe_child((!self.ctx.single).then(|| PaneHeader {
                        data: Arc::clone(&self.ctx.data),
                        pane: self.pane.clone(),
                        ops,
                        focused,
                        can_close: self.ctx.can_close,
                        next: self.ctx.next.filter(|_| focused),
                    }))
                    .maybe_child(active.map(|tab| TabNotice {
                        data: Arc::clone(&self.ctx.data),
                        tab,
                    }))
                    .child(
                        rect()
                            .width(Size::fill())
                            .height(Size::flex(1.0))
                            .content(Content::Flex)
                            .child(content)
                            .maybe_child(lands.then_some(DropArea {
                                pane,
                                ops,
                                room: self.room,
                                title: active_title,
                            })),
                    ),
            )
    }
}

/// Takes a dragged tab over a pane: in the middle as one tab more, near
/// an edge as a pane there. What it would take shows at its real size.
#[derive(Clone, Debug, PartialEq)]
struct DropArea {
    pane: PaneId,
    ops: Ops,
    room: Room,
    /// The document the pane shows.
    title: Option<String>,
}

impl DropArea {
    /// The edge a tab at `at`, in shares of the pane, splits; `None` for
    /// the middle, or when two panes do not fit that way.
    fn edge(&self, at: (f32, f32)) -> Option<SplitEdge> {
        [
            (SplitEdge::Left, at.0),
            (SplitEdge::Right, 1.0 - at.0),
            (SplitEdge::Top, at.1),
            (SplitEdge::Bottom, 1.0 - at.1),
        ]
        .into_iter()
        .filter(|(edge, far)| *far < EDGE && self.room.takes(edge.orientation()))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(edge, _)| edge)
    }

    fn label(&self, edge: Option<SplitEdge>) -> String {
        let Some(edge) = edge else {
            return tr!("mesa-drop-tab");
        };
        let Some(title) = self.title.clone() else {
            return tr!("mesa-ghost-beside");
        };
        match edge {
            SplitEdge::Left => tr!("mesa-drop-left", "title" => title),
            SplitEdge::Right => tr!("mesa-drop-right", "title" => title),
            SplitEdge::Top => tr!("mesa-drop-top", "title" => title),
            SplitEdge::Bottom => tr!("mesa-drop-bottom", "title" => title),
        }
    }

    /// What the tab takes of the pane when dropped now.
    fn target(&self, edge: Option<SplitEdge>) -> Rect {
        let p = palette();
        let at = Position::new_absolute();
        let (at, width, height) = match edge {
            None => (at.top(0.0).left(0.0), 100.0, 100.0),
            Some(SplitEdge::Left) => (at.top(0.0).left(0.0), 50.0, 100.0),
            Some(SplitEdge::Right) => (at.top(0.0).right(0.0), 50.0, 100.0),
            Some(SplitEdge::Top) => (at.top(0.0).left(0.0), 100.0, 50.0),
            Some(SplitEdge::Bottom) => (at.bottom(0.0).left(0.0), 100.0, 50.0),
        };
        let icon = match edge.map(SplitEdge::orientation) {
            None => super::ghost::icon(Spot::Tab),
            Some(SplitOrientation::Horizontal) => super::ghost::icon(Spot::Beside),
            Some(SplitOrientation::Vertical) => super::ghost::icon(Spot::Below),
        };
        rect()
            .position(at)
            .width(Size::percent(width))
            .height(Size::percent(height))
            .padding(6.0)
            .interactive(false)
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::fill())
                    .center()
                    .spacing(10.0)
                    .padding(12.0)
                    .corner_radius(tokens::radius::LG)
                    .background(p.accent_soft.with_a(235))
                    .border(
                        Border::new()
                            .fill(p.accent)
                            .width(2.0)
                            .alignment(BorderAlignment::Inner),
                    )
                    .child(Icon::new(icon).size(28.0).color(p.accent_text))
                    .child(
                        Text::new(self.label(edge))
                            .role(TextRole::Strong)
                            .color(p.accent_text)
                            .lines(1),
                    ),
            )
    }
}

impl Component for DropArea {
    #[sismo::function("mesa::drop_area")]
    fn render(&self) -> impl IntoElement {
        let mut area = use_state(Area::default);
        let mut at = use_state(|| None::<(f32, f32)>);
        let from = (*use_drag::<TabDrag>().read()).map(|drag| drag.pane);
        let (pane, ops) = (self.pane, self.ops);
        // Its own pane has the tab already.
        let over = (*at.read())
            .map(|at| self.edge(at))
            .filter(|edge| edge.is_some() || from != Some(pane));
        let drop_at = over;
        rect()
            .position(Position::new_absolute().top(0.0).left(0.0))
            .layer(Layer::OverlayLevel(2))
            // `fill` would size it to what the content left over, not the pane.
            .width(Size::percent(100.0))
            .height(Size::percent(100.0))
            .on_sized(move |e: Event<SizedEventData>| area.set_if_modified(e.area))
            .on_global_pointer_move(move |e: Event<PointerEventData>| {
                let within = *area.peek();
                let (x, y) = e.global_location().to_f32().to_tuple();
                let share = (
                    (x - within.min_x()) / within.width().max(1.0),
                    (y - within.min_y()) / within.height().max(1.0),
                );
                let inside = (0.0..=1.0).contains(&share.0) && (0.0..=1.0).contains(&share.1);
                at.set_if_modified(inside.then_some(share));
            })
            .child(
                DropZone::new(
                    rect().width(Size::fill()).height(Size::fill()),
                    EventHandler::new(move |drag: TabDrag| match drop_at {
                        Some(Some(edge)) => ops.split_with_tab(drag.pane, drag.index, pane, edge),
                        Some(None) => ops.move_tab(drag.pane, drag.index, pane),
                        None => {}
                    }),
                )
                .width(Size::fill())
                .height(Size::fill()),
            )
            .maybe_child(over.map(|edge| self.target(edge)))
    }
}

/// Which edge of a pane a dragged tab was dropped on: the side of the
/// split and where the new pane goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitEdge {
    Left,
    Right,
    Top,
    Bottom,
}

impl SplitEdge {
    #[must_use]
    pub const fn orientation(self) -> SplitOrientation {
        match self {
            Self::Left | Self::Right => SplitOrientation::Horizontal,
            Self::Top | Self::Bottom => SplitOrientation::Vertical,
        }
    }

    /// The side of the new split the pane with the dropped tab takes.
    #[must_use]
    pub const fn new_side(self) -> SplitSide {
        match self {
            Self::Left | Self::Top => SplitSide::First,
            Self::Right | Self::Bottom => SplitSide::Second,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SplitEdge;
    use crate::library::{SplitOrientation, SplitSide};

    #[test]
    fn split_edge_encodes_orientation_and_side() {
        assert_eq!(SplitEdge::Right.orientation(), SplitOrientation::Horizontal);
        assert_eq!(SplitEdge::Right.new_side(), SplitSide::Second);
        assert_eq!(SplitEdge::Left.new_side(), SplitSide::First);
        assert_eq!(SplitEdge::Bottom.orientation(), SplitOrientation::Vertical);
        assert_eq!(SplitEdge::Top.new_side(), SplitSide::First);
    }
}
