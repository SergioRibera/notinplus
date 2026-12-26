//! "Continuar" and the mesas: where the user left off, and every other
//! arrangement of open documents.

use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::{Palette, palette};
use notin_ui_kit::{Button, Icon, IconButton, TapExt, Text, TextRole, tokens, use_press_gesture};

use crate::library::{Desks, LibraryData, PaneLayout, SplitOrientation, Workspace, WorkspaceId};
use crate::references::kind_color;

const fn rgba(color: [u8; 4]) -> Color {
    Color::from_argb(color[3], color[0], color[1], color[2])
}

/// The mesa Home offers to continue: what is open here, else the mesa
/// used last.
fn continue_target(data: &LibraryData, desks: &Desks<'_>) -> Option<WorkspaceId> {
    let named = |id: &WorkspaceId| data.workspace(*id).is_some_and(|w| w.named);
    desks
        .open
        .filter(|w| !w.is_blank())
        .map(|w| w.id)
        .or_else(|| data.active_workspace().filter(named))
        .or_else(|| desks.saved.first().map(|w| w.id))
        .or_else(|| desks.open.map(|w| w.id))
}

fn mesa_meta(w: &Workspace, now: u64) -> String {
    format!(
        "{}, {}",
        tr!("home-desk-tab-count", "count" => w.tabs().count()),
        crate::format::ago(w.updated_at, now)
    )
}

/// Boxes of the panes of `layout`, drawn small.
#[sismo::function("home::mesa_miniature")]
fn miniature(layout: &PaneLayout, data: &LibraryData, p: &Palette) -> Element {
    match layout {
        PaneLayout::Leaf(pane) => {
            let kind = pane
                .tabs
                .get(pane.active_tab as usize)
                .and_then(crate::library::PaneTab::item)
                .and_then(|id| data.item(id))
                .and_then(|i| crate::plugins::kind_info(&i.kind.plugin_id));
            let tint = kind.map_or(p.t3, |k| kind_color(p, k.color));
            rect()
                .width(Size::fill())
                .height(Size::fill())
                .corner_radius(tokens::radius::XS)
                .background(p.s3)
                .padding(6.0)
                .spacing(4.0)
                .child(
                    rect()
                        .width(Size::percent(40.0))
                        .height(Size::px(4.0))
                        .corner_radius(2.0)
                        .background(tint),
                )
                .children((0..3).map(|i| {
                    rect()
                        .key(i)
                        .width(Size::percent(if i == 2 { 55.0 } else { 85.0 }))
                        .height(Size::px(3.0))
                        .corner_radius(2.0)
                        .background(p.line_strong)
                        .into_element()
                }))
                .into_element()
        }
        PaneLayout::Split {
            orientation,
            ratio,
            first,
            second,
        } => {
            let first_share = ratio.clamp(0.1, 0.9);
            let container = rect()
                .width(Size::fill())
                .height(Size::fill())
                .content(Content::Flex)
                .spacing(3.0);
            let container = match orientation {
                SplitOrientation::Horizontal => container.horizontal(),
                SplitOrientation::Vertical => container.vertical(),
            };
            let size = |share: f32| match orientation {
                SplitOrientation::Horizontal => (Size::flex(share), Size::fill()),
                SplitOrientation::Vertical => (Size::fill(), Size::flex(share)),
            };
            let (w1, h1) = size(first_share);
            let (w2, h2) = size(1.0 - first_share);
            container
                .child(rect().width(w1).height(h1).child(miniature(first, data, p)))
                .child(
                    rect()
                        .width(w2)
                        .height(h2)
                        .child(miniature(second, data, p)),
                )
                .into_element()
        }
    }
}

/// Where a mesa was made, when it was not on this device.
fn origin(w: &Workspace) -> Option<String> {
    let device = w.device?;
    let sync = crate::sync::snapshot();
    if sync.device == Some(device) {
        return None;
    }
    Some(sync.trusted.iter().find(|d| d.id == device).map_or_else(
        || tr!("home-desk-on-other-device"),
        |d| tr!("home-desk-on-device", "device" => d.name.clone()),
    ))
}

/// What a row of another device's open desk is called.
fn opened_on(w: &Workspace) -> String {
    let device = w.device;
    crate::sync::snapshot()
        .trusted
        .iter()
        .find(|d| Some(d.id) == device)
        .map_or_else(
            || tr!("home-open-on-other-device"),
            |d| tr!("home-open-on-device", "device" => d.name.clone()),
        )
}

/// Height of the card of the mesa to continue.
pub const MESA_CARD: f32 = 104.0;

/// One mesa: the panes drawn small, its name, what it holds and where
/// it comes from. The one to continue wears the accent.
#[derive(Clone, Debug, PartialEq)]
struct MesaCard {
    data: std::sync::Arc<LibraryData>,
    workspace: WorkspaceId,
    width: f32,
    current: bool,
}

impl MesaCard {
    /// What the card says: whether it is the one to continue, its name,
    /// its tabs and age, and where it was made.
    fn details(&self, w: &Workspace, p: &Palette) -> Rect {
        use freya::icons::lucide;
        let dot = w.color.map_or(p.accent, rgba);
        let from = origin(w);
        let now = crate::format::now();
        let id = w.id;
        rect()
            .width(Size::flex(1.0))
            .spacing(3.0)
            .child(
                rect()
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(6.0)
                    .child(
                        rect()
                            .width(Size::px(8.0))
                            .height(Size::px(8.0))
                            .corner_radius(tokens::radius::FULL)
                            .background(dot),
                    )
                    .child(
                        Text::new(if self.current {
                            tr!("home-desk-continue-heading")
                        } else {
                            tr!("home-desk-heading")
                        })
                        .role(TextRole::Label)
                        .color(if self.current {
                            p.accent_text
                        } else {
                            p.t3
                        }),
                    )
                    .maybe_child(w.pinned.then(|| {
                        Icon::new(lucide::pin())
                            .size(tokens::size::ICON_XS)
                            .color(p.t3)
                    })),
            )
            .child(
                Text::new(self.data.workspace_title(id))
                    .role(TextRole::Strong)
                    .lines(1),
            )
            .maybe_child(
                (self.data.open_desk_id() == Some(id) && !w.is_blank()).then(|| {
                    Text::new(self.data.workspace_summary(w))
                        .role(TextRole::Meta)
                        .color(p.t2)
                        .lines(1)
                }),
            )
            .child(Text::new(mesa_meta(w, now)).role(TextRole::Meta).lines(1))
            .maybe_child(from.map(|from| {
                rect()
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(4.0)
                    .child(
                        Icon::new(lucide::monitor_smartphone())
                            .size(tokens::size::ICON_XS)
                            .color(p.t3),
                    )
                    .child(Text::new(from).role(TextRole::Meta).lines(1))
            }))
    }
}

impl Component for MesaCard {
    #[sismo::function("home::mesa_card")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let gesture = use_press_gesture();
        let mut hovering = use_state(|| false);
        let Some(w) = self.data.workspace(self.workspace) else {
            return rect().into_element();
        };
        let id = w.id;
        let data = std::sync::Arc::clone(&self.data);
        let border = if self.current {
            p.accent
        } else if hovering() {
            p.line_strong
        } else {
            p.line
        };
        let text = self.details(w, &p);
        let body = rect()
            .width(Size::px(self.width))
            .height(Size::px(MESA_CARD))
            .padding(10.0)
            .corner_radius(tokens::radius::LG)
            .background(if self.current {
                p.accent_soft.with_a(90)
            } else {
                p.s1
            })
            .border(
                Border::new()
                    .fill(border)
                    .width(if self.current { 1.5 } else { 1.0 })
                    .alignment(BorderAlignment::Inner),
            )
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::Flex)
            .spacing(12.0)
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(self.data.workspace_title(id))
            .a11y_focusable(true)
            .on_pointer_enter(move |e: Event<PointerEventData>| {
                hovering.set(notin_ui_kit::is_mouse(&e));
            })
            .on_pointer_leave(move |_| hovering.set(false))
            .child(
                rect()
                    .width(Size::px(if self.width < 320.0 { 80.0 } else { 112.0 }))
                    .height(Size::fill())
                    .padding(5.0)
                    .corner_radius(tokens::radius::MD)
                    .background(p.s2)
                    .child(miniature(&w.layout, &self.data, &p)),
            )
            .child(text);
        gesture
            .apply(
                body,
                move || crate::space::open_space(id),
                move |at| crate::actions::show(crate::actions::for_mesa(&data, id), at),
            )
            .into_element()
    }
}

/// The card that starts a mesa, filling the row while there are few.
fn new_mesa_card(width: f32) -> Element {
    let p = palette();
    rect()
        .width(Size::px(width))
        .height(Size::px(MESA_CARD))
        .corner_radius(tokens::radius::LG)
        .border(
            Border::new()
                .fill(p.line_strong)
                .width(1.0)
                .alignment(BorderAlignment::Inner),
        )
        .center()
        .spacing(6.0)
        .a11y_role(AccessibilityRole::Button)
        .a11y_alt(tr!("home-desk-new"))
        .on_tap(|_| crate::flows::create::new_mesa())
        .child(
            Icon::new(freya::icons::lucide::plus())
                .size(20.0)
                .color(p.t2),
        )
        .child(Text::new(tr!("home-desk-new")).role(TextRole::Meta))
        .into_element()
}

/// One line of the list beside "Continuar".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Mesa(WorkspaceId),
    /// What another device has open.
    Elsewhere(WorkspaceId),
    /// Over the mesas that never got a name.
    Earlier,
    /// Starts a mesa when there is none.
    New,
}

/// The mesas Home lists: the one to continue, the saved ones, what the
/// other devices have open, and those that never got a name.
struct Listed {
    current: Option<WorkspaceId>,
    saved: Vec<WorkspaceId>,
    elsewhere: Vec<WorkspaceId>,
    earlier: Vec<WorkspaceId>,
}

impl From<&LibraryData> for Listed {
    #[sismo::function("home::mesas_listed")]
    fn from(data: &LibraryData) -> Self {
        let desks = data.desks(crate::sync::known_device());
        let current = continue_target(data, &desks);
        let ids = |list: &[&Workspace]| {
            list.iter()
                .map(|w| w.id)
                .filter(|id| Some(*id) != current)
                .collect()
        };
        Self {
            saved: ids(&desks.saved),
            elsewhere: desks.elsewhere.iter().map(|(_, w)| w.id).collect(),
            earlier: ids(&desks.earlier),
            current,
        }
    }
}

impl Listed {
    /// Saved mesas listed while folded.
    const SHOWN: usize = 3;

    /// Whether some are only seen unfolded.
    const fn folds(&self) -> bool {
        self.saved.len() > Self::SHOWN || !self.earlier.is_empty()
    }

    /// Every mesa there is to see unfolded.
    fn total(&self) -> usize {
        self.saved.len() + self.earlier.len() + usize::from(self.current.is_some())
    }

    fn lines(&self, expanded: bool) -> Vec<Line> {
        let shown = if expanded {
            self.saved.len()
        } else {
            Self::SHOWN
        };
        let mut lines: Vec<Line> = self
            .saved
            .iter()
            .take(shown)
            .copied()
            .map(Line::Mesa)
            .collect();
        lines.extend(self.elsewhere.iter().copied().map(Line::Elsewhere));
        if expanded && !self.earlier.is_empty() {
            lines.push(Line::Earlier);
            lines.extend(self.earlier.iter().copied().map(Line::Mesa));
        }
        if lines.is_empty() && self.current.is_some() {
            lines.push(Line::New);
        }
        lines
    }
}

/// One mesa as a row of the list beside "Continuar".
#[derive(Clone, Debug, PartialEq)]
struct MesaRow {
    data: std::sync::Arc<LibraryData>,
    workspace: WorkspaceId,
    height: f32,
    /// It is what another device has open: pressing it opens the same
    /// documents here.
    elsewhere: bool,
}

impl Component for MesaRow {
    #[sismo::function("home::mesa_row")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let gesture = use_press_gesture();
        let mut hovering = use_state(|| false);
        let Some(w) = self.data.workspace(self.workspace) else {
            return rect().into_element();
        };
        let id = w.id;
        let data = std::sync::Arc::clone(&self.data);
        let elsewhere = self.elsewhere;
        let title = if elsewhere {
            opened_on(w)
        } else {
            self.data.workspace_title(id)
        };
        let row = rect()
            .width(Size::fill())
            .height(Size::px(self.height))
            .padding((0.0, 10.0))
            .corner_radius(tokens::radius::MD)
            .background(if hovering() { p.s2 } else { Color::TRANSPARENT })
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::Flex)
            .spacing(10.0)
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(title.clone())
            .a11y_focusable(true)
            .on_pointer_enter(move |e: Event<PointerEventData>| {
                hovering.set(notin_ui_kit::is_mouse(&e));
            })
            .on_pointer_leave(move |_| hovering.set(false))
            .child(if elsewhere {
                Icon::new(freya::icons::lucide::monitor_smartphone())
                    .size(tokens::size::ICON_XS)
                    .color(p.t3)
                    .into_element()
            } else {
                rect()
                    .width(Size::px(8.0))
                    .height(Size::px(8.0))
                    .corner_radius(tokens::radius::FULL)
                    .background(w.color.map_or(p.t3, rgba))
                    .into_element()
            })
            .child(Text::new(title).role(TextRole::Strong).lines(1).fill())
            .maybe_child(w.pinned.then(|| {
                Icon::new(freya::icons::lucide::pin())
                    .size(tokens::size::ICON_XS)
                    .color(p.t3)
            }))
            .child(
                Text::new(mesa_meta(w, crate::format::now()))
                    .role(TextRole::Meta)
                    .lines(1),
            );
        gesture
            .apply(
                row,
                move || {
                    if elsewhere {
                        crate::space::bring(id);
                    } else {
                        crate::space::open_space(id);
                    }
                },
                move |at| crate::actions::show(crate::actions::for_mesa(&data, id), at),
            )
            .into_element()
    }
}

/// A file opened from outside the library, offered to continue with.
#[derive(Clone, Debug, PartialEq)]
struct ExternalRow {
    recent: crate::external_files::Recent,
    height: f32,
}

impl Component for ExternalRow {
    #[sismo::function("home::external_row")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let gesture = notin_ui_kit::use_press_gesture();
        let mut hovering = use_state(|| false);
        let recent = self.recent.clone();
        let forgotten = self.recent.clone();
        let tint = match self.recent.kind() {
            Some(crate::external_files::FileKind::Pdf) => p.kinds.pdf,
            _ => p.kinds.note,
        };
        let badge = self
            .recent
            .kind()
            .map_or("", crate::external_files::FileKind::badge);
        let row = rect()
            .width(Size::fill())
            .height(Size::px(self.height))
            .padding((0.0, 10.0))
            .corner_radius(tokens::radius::MD)
            .background(if hovering() { p.s2 } else { Color::TRANSPARENT })
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::Flex)
            .spacing(10.0)
            .a11y_role(AccessibilityRole::Button)
            .a11y_alt(self.recent.name.clone())
            .a11y_focusable(true)
            .on_pointer_enter(move |e: Event<PointerEventData>| {
                hovering.set(notin_ui_kit::is_mouse(&e));
            })
            .on_pointer_leave(move |_| hovering.set(false))
            .child(
                rect()
                    .width(Size::px(30.0))
                    .height(Size::px(18.0))
                    .corner_radius(tokens::radius::XS)
                    .background(tint.with_a(46))
                    .center()
                    .child(
                        label()
                            .text(badge)
                            .font_size(9.5)
                            .font_weight(FontWeight::BOLD)
                            .color(tint),
                    ),
            )
            .child(
                Text::new(self.recent.name.clone())
                    .role(TextRole::Strong)
                    .lines(1)
                    .fill(),
            )
            .child(notin_ui_kit::Tag::new(tr!("external-files-pill")))
            .child(
                Text::new(crate::format::ago(
                    self.recent.opened_at,
                    crate::format::now(),
                ))
                .role(TextRole::Meta)
                .lines(1),
            );
        gesture.apply(
            row,
            move || crate::external_files::reopen(&recent),
            move |at| {
                let forgotten = forgotten.clone();
                crate::actions::show(
                    vec![notin_ui_kit::ActionEntry::Item(
                        notin_ui_kit::Action::closing(tr!("external-files-forget"), move || {
                            forgotten.forget();
                        })
                        .icon(freya::icons::lucide::x()),
                    )],
                    at,
                );
            },
        )
    }
}

/// The row that starts a mesa when there is no other to list.
fn new_mesa_row(height: f32) -> Element {
    let p = palette();
    rect()
        .width(Size::fill())
        .height(Size::px(height))
        .padding((0.0, 10.0))
        .corner_radius(tokens::radius::MD)
        .horizontal()
        .cross_align(Alignment::Center)
        .spacing(10.0)
        .a11y_role(AccessibilityRole::Button)
        .a11y_alt(tr!("home-desk-new"))
        .on_tap(|_| crate::flows::create::new_mesa())
        .child(
            Icon::new(freya::icons::lucide::plus())
                .size(tokens::size::ICON_SM)
                .color(p.t2),
        )
        .child(Text::new(tr!("home-desk-new")).role(TextRole::Meta))
        .into_element()
}

/// The mesas: a card for the one to continue and, beside it (below on
/// phones), a short list of the rest that "Ver todas" unfolds in place.
#[derive(Clone, PartialEq)]
pub struct MesaStrip {
    pub data: std::sync::Arc<LibraryData>,
    /// Width the block has to fill.
    pub width: f32,
    pub compact: bool,
    /// Whether every mesa is listed, not only the first few.
    pub expanded: State<bool>,
    /// Files opened from outside the library lately, newest first.
    pub external: std::sync::Arc<Vec<crate::external_files::Recent>>,
}

impl std::fmt::Debug for MesaStrip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MesaStrip")
            .field("width", &self.width)
            .field("compact", &self.compact)
            .finish_non_exhaustive()
    }
}

impl MesaStrip {
    /// Files opened from outside the library listed first.
    const EXTERNAL_SHOWN: usize = 3;
    /// The section label and the space under it.
    const HEADER: f32 = 36.0;
    /// The "Ver todas" button.
    const MORE: f32 = 32.0;
    const GAP: f32 = 12.0;

    const fn row_height(compact: bool) -> f32 {
        if compact {
            tokens::size::HIT
        } else {
            tokens::size::HIT_DESKTOP
        }
    }

    fn list_height(listed: &Listed, external: usize, compact: bool, expanded: bool) -> f32 {
        #[allow(clippy::cast_precision_loss)] // a handful of rows
        let rows = (listed.lines(expanded).len() + external.min(Self::EXTERNAL_SHOWN)) as f32;
        let more = if listed.folds() { Self::MORE } else { 0.0 };
        rows.mul_add(Self::row_height(compact), more)
    }

    /// Height of the whole block for `data` and `external` files opened
    /// from outside the library, as laid out by `render`.
    #[must_use]
    #[sismo::function("home::mesa_strip_height")]
    pub fn height(data: &LibraryData, external: usize, compact: bool, expanded: bool) -> f32 {
        let listed = Listed::from(data);
        let list = Self::list_height(&listed, external, compact, expanded);
        let body = if !compact {
            MESA_CARD.max(list)
        } else if list > 0.0 {
            MESA_CARD + Self::GAP + list
        } else {
            MESA_CARD
        };
        Self::HEADER + body
    }

    fn card_width(&self) -> f32 {
        if self.compact {
            self.width
        } else {
            (self.width * 0.42).clamp(260.0, 400.0)
        }
    }

    #[sismo::function("home::mesa_list")]
    fn list(&self, listed: &Listed) -> Element {
        let mut expanded = self.expanded;
        let open = expanded();
        let row = Self::row_height(self.compact);
        let total = listed.total();
        let rows = listed.lines(open).into_iter().map(|line| match line {
            Line::Mesa(workspace) | Line::Elsewhere(workspace) => MesaRow {
                data: std::sync::Arc::clone(&self.data),
                workspace,
                height: row,
                elsewhere: matches!(line, Line::Elsewhere(_)),
            }
            .into_element(),
            Line::Earlier => rect()
                .height(Size::px(row))
                .padding((0.0, 10.0))
                .main_align(Alignment::Center)
                .child(Text::new(tr!("home-desks-earlier")).role(TextRole::Label))
                .into_element(),
            Line::New => new_mesa_row(row),
        });
        rect()
            .width(if self.compact {
                Size::fill()
            } else {
                Size::flex(1.0)
            })
            .max_width(Size::px(640.0))
            .children(
                self.external
                    .iter()
                    .take(Self::EXTERNAL_SHOWN)
                    .map(|recent| {
                        ExternalRow {
                            recent: recent.clone(),
                            height: row,
                        }
                        .into_element()
                    }),
            )
            .children(rows)
            .maybe_child(listed.folds().then(|| {
                Button::new(if open {
                    tr!("home-desk-show-less")
                } else {
                    tr!("home-desk-show-all", "count" => total)
                })
                .ghost()
                .small()
                .on_press(move |_| expanded.toggle())
            }))
            .into_element()
    }
}

impl Component for MesaStrip {
    #[sismo::function("home::mesa_strip")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let listed = Listed::from(&*self.data);
        let card = self.card_width();
        let first = listed.current.map_or_else(
            || new_mesa_card(card),
            |workspace| {
                MesaCard {
                    data: std::sync::Arc::clone(&self.data),
                    workspace,
                    width: card,
                    current: true,
                }
                .into_element()
            },
        );
        let body = rect().width(Size::fill()).spacing(Self::GAP);
        let body = if self.compact {
            body
        } else {
            body.horizontal().content(Content::Flex)
        };
        rect()
            .width(Size::fill())
            .height(Size::px(Self::height(
                &self.data,
                self.external.len(),
                self.compact,
                *self.expanded.read(),
            )))
            .spacing(8.0)
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::px(28.0))
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .content(Content::Flex)
                    .child(
                        Text::new(tr!("home-desks-heading"))
                            .role(TextRole::Label)
                            .color(p.t3)
                            .fill(),
                    )
                    .child(
                        IconButton::new(freya::icons::lucide::plus(), tr!("home-desk-new"))
                            .size(tokens::size::BUTTON_SM)
                            .on_press(|_| crate::flows::create::new_mesa()),
                    ),
            )
            .child(body.child(first).child(self.list(&listed)))
    }
}
