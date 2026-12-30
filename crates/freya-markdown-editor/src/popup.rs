//! Menus and pickers anchored to a button, shared by the toolbar and the
//! block headers, and telling the host where they open.
//!
//! Hosts that route input outside freya, like a canvas taking stylus input
//! from a native backend, need to know which parts of the window a popup
//! covers so a tap on it does not reach what lies below.

use std::cell::Cell;
use std::fmt;
use std::rc::Rc;

use freya::prelude::*;

use crate::theme::EditorColors;

/// Space between a button and its popup.
const POPUP_GAP: f32 = 4.0;
/// Space kept between a popup and the window edges.
pub(crate) const POPUP_MARGIN: f32 = 8.0;
/// Height of a menu row: a comfortable touch target that still reads as a
/// list with a mouse.
pub(crate) const MENU_ROW: f32 = 40.0;
/// Travel that turns a touch in a popup into a scroll.
const SLOP: f64 = 8.0;

thread_local! {
    /// Where the last finger that scrolled a popup lifted, so the row under
    /// it ignores that lift. The rows are built by whoever owns the popup,
    /// outside its scope, hence no context.
    static LIFTED_AFTER_SCROLL: Cell<Option<CursorPoint>> = const { Cell::new(None) };
}

/// Whether `press` is the lift of a finger that scrolled a popup.
fn ends_a_scroll(press: &PressEventData) -> bool {
    let PressEventData::Touch(touch) = press else {
        return false;
    };
    let at = touch.global_location;
    LIFTED_AFTER_SCROLL
        .get()
        .is_some_and(|lift| (at.x - lift.x).abs() < 1.0 && (at.y - lift.y).abs() < 1.0)
}

/// Called with the window area of a popup the editor or its toolbar
/// opens, and with `None` once it closes. Provide it as context above the
/// editor and the toolbar.
#[derive(Clone)]
pub struct PopupReporter(Rc<dyn Fn(Option<Area>)>);

impl PopupReporter {
    #[must_use]
    pub fn new(report: impl Fn(Option<Area>) + 'static) -> Self {
        Self(Rc::new(report))
    }
}

impl PartialEq for PopupReporter {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for PopupReporter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PopupReporter").finish_non_exhaustive()
    }
}

/// Popup content that keeps the [`PopupReporter`] in context, if any,
/// informed of its area while mounted.
#[derive(Clone, PartialEq)]
pub(crate) struct ReportedPopup {
    pub(crate) child: Element,
}

impl Component for ReportedPopup {
    #[cfg_attr(feature = "sismo", sismo::function("markdown::reported_popup"))]
    fn render(&self) -> impl IntoElement {
        let reporter = use_try_consume::<PopupReporter>();
        use_drop({
            let reporter = reporter.clone();
            move || {
                #[cfg(feature = "sismo")]
                sismo::scope!("markdown::reported_popup_drop");
                if let Some(reporter) = reporter {
                    (reporter.0)(None);
                }
            }
        });
        rect()
            .on_sized(move |event: Event<SizedEventData>| {
                if let Some(reporter) = &reporter {
                    (reporter.0)(Some(event.area));
                }
            })
            .child(self.child.clone())
    }
}

/// How many popups are open below whoever provides it. The mouse moving
/// over a popup also moves over what lies under it, and no handler of the
/// popup can stop that: what reacts to the mouse has to look here.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct OpenPopups(State<usize>);

impl OpenPopups {
    pub(crate) fn new() -> Self {
        Self(State::create(0))
    }

    /// Whether any is open, following it.
    pub(crate) fn any(self) -> bool {
        *self.0.read() > 0
    }

    pub(crate) fn peek_any(self) -> bool {
        *self.0.peek() > 0
    }

    /// Nothing to do when whoever provides it is gone.
    fn change(mut self, change: impl FnOnce(usize) -> usize) {
        if let Some(mut open) = self.0.try_write() {
            *open = change(*open);
        }
    }
}

/// Region menus, pickers and tooltips must stay inside, provided by the
/// toolbar to its buttons. `None` means the whole window.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PopupArea(pub(crate) Option<Area>);

/// Area popups may use: the closest [`PopupArea`], else the window.
#[cfg_attr(feature = "sismo", sismo::function("markdown::popup_bounds"))]
pub(crate) fn popup_bounds() -> Area {
    try_consume_context::<PopupArea>()
        .and_then(|area| area.0)
        .unwrap_or_else(|| {
            let window = *Platform::get().current_window().root_size.read();
            Area::new((0., 0.).into(), (window.width, window.height).into())
        })
}

/// Child with an optional popup that opens right under it, or right above
/// it when there is no room below, and never leaves the window: the anchor
/// can sit anywhere (top of a page, docked above a soft keyboard, scrolled
/// sideways).
///
/// With `on_dismiss`, a press outside both the child and the popup, or
/// Escape, asks to close it.
#[derive(Clone, PartialEq)]
pub(crate) struct Anchored {
    pub(crate) child: Element,
    pub(crate) popup: Option<Element>,
    pub(crate) on_dismiss: Option<EventHandler<()>>,
    /// Open over the child when it fits there.
    pub(crate) over: bool,
}

impl Anchored {
    pub(crate) const fn new(child: Element, popup: Option<Element>) -> Self {
        Self {
            child,
            popup,
            on_dismiss: None,
            over: false,
        }
    }

    pub(crate) const fn over(mut self) -> Self {
        self.over = true;
        self
    }

    pub(crate) fn on_dismiss(mut self, on_dismiss: impl FnMut() + 'static) -> Self {
        let mut on_dismiss = on_dismiss;
        self.on_dismiss = Some(EventHandler::new(move |()| on_dismiss()));
        self
    }
}

impl Component for Anchored {
    #[cfg_attr(feature = "sismo", sismo::function("markdown::anchored"))]
    fn render(&self) -> impl IntoElement {
        let mut anchor = use_state(Area::default);
        rect()
            .on_sized(move |event: Event<SizedEventData>| anchor.set_if_modified(event.area))
            .child(self.child.clone())
            .maybe_child(self.popup.clone().map(|child| Popup {
                child,
                anchor,
                on_dismiss: self.on_dismiss.clone(),
                over: self.over,
            }))
    }
}

/// The side a popup took, for as long as its button and the room stay.
#[derive(Clone, Copy, PartialEq)]
struct Side {
    anchor: Area,
    bounds: Area,
    over: bool,
}

/// What an [`Anchored`] opens. Measured anew each time it opens.
#[derive(Clone, PartialEq)]
struct Popup {
    child: Element,
    anchor: State<Area>,
    on_dismiss: Option<EventHandler<()>>,
    over: bool,
}

impl Component for Popup {
    #[cfg_attr(feature = "sismo", sismo::function("markdown::popup"))]
    fn render(&self) -> impl IntoElement {
        let anchor = self.anchor;
        let open = use_hook(|| {
            let open = try_consume_context::<OpenPopups>();
            if let Some(open) = open {
                open.change(|count| count + 1);
            }
            open
        });
        use_drop(move || {
            if let Some(open) = open {
                open.change(|count| count.saturating_sub(1));
            }
        });
        let mut measured = use_state(Area::default);
        let side = use_hook(|| Rc::new(Cell::new(None::<Side>)));
        // Where a finger went down in the popup and whether it travelled.
        let touch = use_hook(|| Rc::new(Cell::new(None::<(CursorPoint, bool)>)));
        let bounds = popup_bounds();
        let window = *Platform::get().current_window().root_size.read();
        let at = *anchor.read();
        let size = measured.read().size;
        let shown = size.height > 0.;
        let over = side
            .get()
            .filter(|side| side.anchor == at && side.bounds == bounds)
            .map_or_else(
                || {
                    let fits_over =
                        at.min_y() - POPUP_GAP - size.height >= bounds.min_y() + POPUP_MARGIN;
                    (self.over && fits_over) || opens_over(at, size.height, bounds)
                },
                |side| side.over,
            );
        if shown {
            side.set(Some(Side {
                anchor: at,
                bounds,
                over,
            }));
        }
        let position = popup_position(at, (size.width, size.height), over, bounds, window);
        let (outside, escape) = (self.on_dismiss.clone(), self.on_dismiss.clone());
        rect()
            .layer(Layer::Overlay)
            .position(position)
            // Hidden until measured, so it never flashes out of place.
            .opacity(if shown { 1. } else { 0. })
            .on_sized(move |event: Event<SizedEventData>| {
                measured.set_if_modified(event.area);
            })
            .on_global_pointer_up(move |event: Event<PointerEventData>| {
                let Some(dismiss) = &outside else {
                    return;
                };
                let point = event.global_location();
                let inside = |area: Area| area.contains(point.to_f32());
                if !inside(*measured.peek()) && !inside(*anchor.peek()) {
                    dismiss.call(());
                }
            })
            .on_global_key_down(move |event: Event<KeyboardEventData>| {
                if event.key == Key::Named(NamedKey::Escape)
                    && let Some(dismiss) = &escape
                {
                    dismiss.call(());
                }
            })
            // The popup sits inside what it is anchored to: a touch or a
            // scroll in it must not also edit or scroll the note below.
            .on_pointer_down({
                let touch = Rc::clone(&touch);
                move |event: Event<PointerEventData>| {
                    event.stop_propagation();
                    if matches!(event.data(), PointerEventData::Touch(_)) {
                        touch.set(Some((event.global_location(), false)));
                    }
                }
            })
            .on_capture_global_pointer_move({
                let touch = Rc::clone(&touch);
                move |event: Event<PointerEventData>| {
                    if let Some((origin, travelled)) = touch.get() {
                        let at = event.global_location();
                        let far = (at.x - origin.x).hypot(at.y - origin.y) >= SLOP;
                        touch.set(Some((origin, travelled || far)));
                    }
                }
            })
            .on_capture_global_pointer_up({
                let touch = Rc::clone(&touch);
                move |event: Event<PointerEventData>| {
                    if let Some((_, true)) = touch.take() {
                        LIFTED_AFTER_SCROLL.set(Some(event.global_location()));
                    }
                }
            })
            .on_pointer_press(|event: Event<PointerEventData>| event.stop_propagation())
            .on_touch_start(|event: Event<TouchEventData>| event.stop_propagation())
            .on_wheel(|event: Event<WheelEventData>| event.stop_propagation())
            .child(ReportedPopup {
                child: self.child.clone(),
            })
    }
}

/// Whether a popup `height` tall for a button at `anchor` opens over it:
/// only where it does not fit under it and does over it.
fn opens_over(anchor: Area, height: f32, bounds: Area) -> bool {
    bounds.height() > 0.
        && anchor.max_y() + POPUP_GAP + height > bounds.max_y() - POPUP_MARGIN
        && anchor.min_y() - POPUP_GAP - height >= bounds.min_y() + POPUP_MARGIN
}

/// Where a `popup` sized `(width, height)` goes for a button at `anchor`,
/// kept inside `bounds`. It is laid out from the edge that stays put when
/// its size changes: the one next to the button, or the one of `bounds` it
/// leans on.
fn popup_position(
    anchor: Area,
    (width, height): (f32, f32),
    over: bool,
    bounds: Area,
    window: Size2D,
) -> Position {
    let (min_top, max_bottom) = (bounds.min_y() + POPUP_MARGIN, bounds.max_y() - POPUP_MARGIN);
    let (min_left, max_right) = (bounds.min_x() + POPUP_MARGIN, bounds.max_x() - POPUP_MARGIN);
    let (below, above) = (anchor.max_y() + POPUP_GAP, anchor.min_y() - POPUP_GAP);
    let position = Position::new_global();
    let position = if bounds.height() <= 0. {
        position.top(below)
    } else if over && above - height >= min_top {
        position.bottom(window.height - above)
    } else if !over && below + height <= max_bottom {
        position.top(below)
    } else if over || height > max_bottom - min_top {
        position.top(min_top)
    } else {
        position.bottom(window.height - max_bottom)
    };
    let left = anchor.min_x();
    if bounds.width() <= 0. {
        position.left(left)
    } else if left < min_left || width > max_right - min_left {
        position.left(min_left)
    } else if left + width > max_right {
        position.right(window.width - max_right)
    } else {
        position.left(left)
    }
}

/// Least height a list takes even where there is less room beside its line:
/// two rows and the edge of the next.
const LIST_MIN: f32 = 2.5 * MENU_ROW;

/// Where a list `(width, height)` goes for the text line at `line`, and the
/// height it may take there. It opens under the line, or over it when a list
/// `reach` tall has more room there; with a `reach` that does not follow the
/// height, the list keeps its side while it is filtered.
pub(crate) fn beside_line(
    line: Area,
    (width, height): (f32, f32),
    reach: f32,
    bounds: Area,
    window: Size2D,
) -> (Position, f32) {
    let (min_top, max_bottom) = (bounds.min_y() + POPUP_MARGIN, bounds.max_y() - POPUP_MARGIN);
    let room = max_bottom - min_top;
    if room <= 0. {
        return (
            popup_position(line, (width, height), false, bounds, window),
            height,
        );
    }
    // A line scrolled out of sight keeps its list at the edge it left by.
    let top = line.min_y().clamp(min_top, max_bottom);
    let bottom = line.max_y().clamp(top, max_bottom);
    let line = Area::new(
        (line.min_x(), top).into(),
        (line.width(), bottom - top).into(),
    );
    let under = max_bottom - bottom - POPUP_GAP;
    let above = top - POPUP_GAP - min_top;
    let over = reach > under && above > under;
    let beside = if over { above } else { under };
    let height = height.min(beside.max(LIST_MIN)).min(room);
    (
        popup_position(line, (width, height), over, bounds, window),
        height,
    )
}

pub(crate) fn popup_frame(colors: &EditorColors) -> Rect {
    rect()
        .padding(8.)
        .background(colors.popup_background)
        .corner_radius(10.)
        .border(
            Border::new()
                .width(1.)
                .alignment(BorderAlignment::Inner)
                .fill(colors.border),
        )
        .shadow(
            Shadow::new()
                .y(6.)
                .blur(18.)
                .color(Color::from_argb(70, 0, 0, 0)),
        )
}

/// One entry of a popup menu.
#[derive(Clone, PartialEq)]
pub(crate) struct MenuItem {
    pub(crate) text: String,
    /// Quieter text after the entry, cut short when it does not fit.
    pub(crate) detail: Option<String>,
    pub(crate) icon: Option<(Bytes, Color)>,
    pub(crate) selected: bool,
    pub(crate) on_press: EventHandler<()>,
}

impl MenuItem {
    pub(crate) fn new(text: impl Into<String>, on_press: impl FnMut() + 'static) -> Self {
        let mut on_press = on_press;
        Self {
            text: text.into(),
            detail: None,
            icon: None,
            selected: false,
            on_press: EventHandler::new(move |()| on_press()),
        }
    }

    pub(crate) fn icon(mut self, icon: Bytes, color: Color) -> Self {
        self.icon = Some((icon, color));
        self
    }

    pub(crate) fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub(crate) const fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// The row painted for this entry. `after` runs once the entry's own
    /// action did, typically to close the menu.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::menu_row"))]
    pub(crate) fn row(
        &self,
        key: usize,
        colors: &EditorColors,
        after: Option<EventHandler<()>>,
    ) -> Element {
        let on_press = self.on_press.clone();
        rect()
            .key(key)
            .width(Size::fill())
            .height(Size::px(MENU_ROW))
            .padding((0., 10.))
            .corner_radius(6.)
            .horizontal()
            .content(Content::flex())
            .spacing(10.)
            .cross_align(Alignment::center())
            .background(if self.selected {
                colors.popup_selected
            } else {
                Color::TRANSPARENT
            })
            .cursor(CursorIcon::Pointer)
            .on_press(move |event: Event<PressEventData>| {
                event.stop_propagation();
                if ends_a_scroll(event.data()) {
                    return;
                }
                on_press.call(());
                if let Some(after) = &after {
                    after.call(());
                }
            })
            .maybe_child(self.icon.clone().map(|(icon, color)| {
                SvgViewer::new(icon)
                    .color(color)
                    .width(Size::px(16.))
                    .height(Size::px(16.))
            }))
            .child(
                label()
                    .font_size(13.5)
                    .color(colors.popup_text)
                    .max_lines(1)
                    .text_overflow(TextOverflow::Ellipsis)
                    .width(if self.detail.is_some() {
                        Size::auto()
                    } else {
                        Size::flex(1.)
                    })
                    .text(self.text.clone()),
            )
            .maybe_child(self.detail.clone().map(|detail| {
                label()
                    .width(Size::flex(1.))
                    .font_size(12.)
                    .font_family("monospace")
                    .color(colors.popup_muted)
                    .max_lines(1)
                    .text_overflow(TextOverflow::Ellipsis)
                    .text_align(TextAlign::End)
                    .text(detail)
            }))
            .into_element()
    }
}

/// One of the buttons of a [`choice_row`].
pub(crate) struct Choice {
    pub(crate) icon: Bytes,
    pub(crate) name: String,
    pub(crate) selected: bool,
    pub(crate) enabled: bool,
    pub(crate) on_press: EventHandler<()>,
}

impl Choice {
    pub(crate) fn enabled(self, enabled: bool) -> Self {
        Self { enabled, ..self }
    }
}

/// A menu row named `text` with a button for each way to do it.
pub(crate) fn choice_row(
    key: usize,
    text: &str,
    colors: &EditorColors,
    choices: impl IntoIterator<Item = Choice>,
) -> Element {
    let buttons = choices.into_iter().map(|choice| {
        let on_press = choice.on_press;
        rect()
            .width(Size::px(36.))
            .height(Size::px(32.))
            .center()
            .corner_radius(6.)
            .background(if choice.selected {
                colors.popup_selected
            } else {
                Color::TRANSPARENT
            })
            .opacity(if choice.enabled { 1. } else { 0.35 })
            .a11y_alt(choice.name)
            .maybe(choice.enabled, |button| {
                button
                    .cursor(CursorIcon::Pointer)
                    .on_press(move |event: Event<PressEventData>| {
                        event.stop_propagation();
                        if !ends_a_scroll(event.data()) {
                            on_press.call(());
                        }
                    })
            })
            .child(
                SvgViewer::new(choice.icon)
                    .color(colors.popup_text)
                    .width(Size::px(17.))
                    .height(Size::px(17.)),
            )
            .into_element()
    });
    rect()
        .key(key)
        .width(Size::fill())
        .height(Size::px(MENU_ROW))
        .padding((0., 4., 0., 10.))
        .horizontal()
        .content(Content::flex())
        .cross_align(Alignment::center())
        .child(
            label()
                .width(Size::flex(1.))
                .font_size(13.5)
                .color(colors.popup_text)
                .max_lines(1)
                .text(text.to_owned()),
        )
        .children(buttons)
        .into_element()
}

/// Colors of a text field inside a popup.
pub(crate) fn input_colors(colors: &EditorColors) -> InputColorsThemePartial {
    InputColorsThemePartial {
        background: Some(colors.code_background.into()),
        focus_background: Some(colors.code_background.into()),
        color: Some(colors.popup_text.into()),
        placeholder_color: Some(colors.popup_muted.into()),
        border_fill: Some(colors.border.into()),
        focus_border_fill: Some(colors.accent.into()),
    }
}

/// Thin line between groups of menu entries.
pub(crate) fn menu_separator(colors: &EditorColors) -> Element {
    rect()
        .width(Size::fill())
        .height(Size::px(1.))
        .margin((4., 6.))
        .background(colors.border)
        .into_element()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use freya::prelude::*;
    use freya_testing::prelude::*;

    use super::Anchored;

    const WIDTH: f32 = 150.;

    thread_local! {
        static BUTTON: Cell<(f32, f32)> = const { Cell::new((0., 0.)) };
        static HEIGHT: Cell<f32> = const { Cell::new(0.) };
        static GROWING: Cell<Option<State<f32>>> = const { Cell::new(None) };
    }

    fn app() -> Element {
        let height = use_state(|| HEIGHT.get());
        use_hook(|| GROWING.set(Some(height)));
        let (left, top) = BUTTON.get();
        let popup = rect()
            .width(Size::px(WIDTH))
            .height(Size::px(*height.read()));
        rect()
            .expanded()
            .child(
                rect()
                    .position(Position::new_absolute().left(left).top(top))
                    .child(Anchored::new(
                        rect()
                            .width(Size::px(30.))
                            .height(Size::px(30.))
                            .into_element(),
                        Some(popup.into_element()),
                    )),
            )
            .into_element()
    }

    /// The places a popup `height` tall shows in, from the first frame on.
    fn places(runner: &mut TestingRunner) -> Vec<Area> {
        let mut places: Vec<Area> = Vec::new();
        for _ in 0..6 {
            runner.sync_and_update();
            let shown = runner.find(|node, element| {
                let area = node.layout().area;
                let popup = (area.width() - WIDTH).abs() < 0.5;
                let seen = element.effect().and_then(|effect| effect.opacity);
                (popup && seen == Some(1.)).then_some(area)
            });
            if let Some(area) = shown
                && places.last() != Some(&area)
            {
                places.push(area);
            }
        }
        places
    }

    fn open(button: (f32, f32), height: f32, window: (f32, f32)) -> (TestingRunner, Area) {
        BUTTON.set(button);
        HEIGHT.set(height);
        let (mut runner, ()) = TestingRunner::new(app, window.into(), |_| {}, 1.);
        let places = places(&mut runner);
        assert_eq!(places.len(), 1, "it moved: {places:?}");
        (runner, places[0])
    }

    fn grow(runner: &mut TestingRunner, height: f32) -> Vec<Area> {
        runner.run_in(|| {
            let mut growing = GROWING.get().expect("open");
            growing.set(height);
        });
        places(runner)
    }

    #[test]
    fn opens_below_when_it_fits() {
        let (_, at) = open((100., 10.), 200., (800., 600.));
        assert!((at.min_y() - 44.).abs() < 0.5 && (at.min_x() - 100.).abs() < 0.5);
    }

    #[test]
    fn opens_above_near_the_bottom_and_grows_from_its_button() {
        let (mut runner, at) = open((100., 550.), 200., (800., 600.));
        assert!((at.max_y() - 546.).abs() < 0.5);
        // Small enough to fit under the button too: it stays where it was.
        for height in [320., 8., 120.] {
            for at in grow(&mut runner, height) {
                assert!((at.max_y() - 546.).abs() < 0.5, "jumped: {at:?}");
            }
        }
    }

    #[test]
    fn stays_inside_the_window() {
        for button in [(280., 100.), (-40., 300.), (280., 560.)] {
            let (mut runner, at) = open(button, 480., (320., 600.));
            // What no longer fits beside its button leaves it to stay whole.
            let bigger = grow(&mut runner, 584.);
            for at in bigger.last().into_iter().chain([&at]) {
                assert!(at.min_x() >= 7.5 && at.max_x() <= 312.5, "{at:?}");
                assert!(at.min_y() >= 7.5 && at.max_y() <= 592.5, "{at:?}");
            }
        }
    }
}
