//! The colour picker of texts, highlights and canvases: the colours a
//! tap away, the ones used lately and any other one.

use std::borrow::Cow;
use std::rc::Rc;
use std::time::Duration;

use freya::prelude::*;
use notin_i18n::tr;

use crate::color_wheel::ColorWheel;
use crate::components::{Icon, TapExt};
use crate::theme::{contrast_ratio, palette};
use crate::tokens::{radius, text};

/// How many recent colours are kept and shown.
const RECENTS: usize = 4;
/// Colours in each row.
const COLUMNS: usize = 6;
const DOT: f32 = 26.0;
/// Height of the area where a colour is adjusted.
const SQUARE: f32 = 120.0;
/// How long a colour rests before it counts as settled.
const SETTLE: Duration = Duration::from_millis(220);
/// Below this ratio text is hard to read.
const READABLE: f32 = 3.0;

/// Stores the recent colours.
type Save = Rc<dyn Fn(&[Color])>;

/// The colours adjusted lately, shared by every picker of the app.
#[derive(Clone)]
pub struct RecentColors {
    colors: State<Vec<Color>>,
    save: Save,
}

impl PartialEq for RecentColors {
    fn eq(&self, other: &Self) -> bool {
        self.colors == other.colors
    }
}

impl std::fmt::Debug for RecentColors {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecentColors").finish_non_exhaustive()
    }
}

impl RecentColors {
    /// Install the list for the whole app. `save` keeps it each time a
    /// colour joins. A hook.
    pub fn use_root(
        initial: impl FnOnce() -> Vec<Color>,
        save: impl Fn(&[Color]) + 'static,
    ) -> Self {
        let colors = use_state(initial);
        use_hook(move || {
            let recents = Self {
                colors,
                save: Rc::new(save),
            };
            provide_context_for_scope_id(recents.clone(), ScopeId::ROOT);
            recents
        })
    }

    #[must_use]
    pub fn try_get() -> Option<Self> {
        try_consume_root_context::<Self>()
    }

    /// Show `colors`, which came from another device.
    pub fn set(&self, colors: Vec<Color>) {
        let mut state = self.colors;
        state.set_if_modified(colors);
    }

    /// Put `color` first.
    pub fn remember(&self, color: Color) {
        let mut state = self.colors;
        let next = with_recent(&state.peek(), color);
        if *state.peek() != next {
            (self.save)(&next);
            state.set(next);
        }
    }

    /// Latest first; subscribes the caller.
    #[must_use]
    pub fn read(&self) -> Vec<Color> {
        self.colors.read().clone()
    }
}

/// `colors` with `color` first, once.
fn with_recent(colors: &[Color], color: Color) -> Vec<Color> {
    std::iter::once(color)
        .chain(colors.iter().copied().filter(|other| *other != color))
        .take(RECENTS)
        .collect()
}

/// The first circle: what the text has when no colour is chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirstColor {
    pub label: Cow<'static, str>,
    /// The colour that gives; `None` for no colour at all.
    pub color: Option<Color>,
}

/// Something the colour is read against, and what to say when it can
/// hardly be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContrastCheck {
    pub against: Color,
    pub warning: Cow<'static, str>,
}

impl ContrastCheck {
    #[must_use]
    pub fn new(against: Color, warning: impl Into<Cow<'static, str>>) -> Self {
        Self {
            against,
            warning: warning.into(),
        }
    }

    fn fails(&self, color: Color) -> bool {
        contrast_ratio(color, self.against) < READABLE
    }
}

/// What a picker reports.
type OnPick = Rc<dyn Fn(Option<Color>)>;
type OnAdjust = Rc<dyn Fn(Color)>;
type OnEnd = Rc<dyn Fn()>;

/// Colours to choose from and an area to adjust any other.
///
/// Choosing one of the circles is a decision ([`Self::on_pick`]): whoever
/// opened the picker closes it. Adjusting ([`Self::on_adjust`]) reports
/// every step so the colour shows as it changes, and joins the recent
/// colours once the picker goes away.
#[derive(Clone)]
pub struct ColorPicker {
    colors: Vec<Color>,
    first: Option<FirstColor>,
    current: Option<Color>,
    checks: Vec<ContrastCheck>,
    width: f32,
    square: f32,
    open: bool,
    only_adjust: bool,
    codeless: bool,
    on_pick: Option<OnPick>,
    on_adjust: Option<OnAdjust>,
    on_settle: Option<OnAdjust>,
    on_end: Option<OnEnd>,
}

/// Its callbacks may capture anything, so it never counts as unchanged.
impl PartialEq for ColorPicker {
    fn eq(&self, _other: &Self) -> bool {
        false
    }
}

impl std::fmt::Debug for ColorPicker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ColorPicker")
            .field("colors", &self.colors)
            .field("current", &self.current)
            .finish_non_exhaustive()
    }
}

impl ColorPicker {
    /// Width of the picker in a popover.
    pub const WIDTH: f32 = 252.0;

    #[must_use]
    pub fn new(colors: impl Into<Vec<Color>>, current: Option<Color>) -> Self {
        Self {
            colors: colors.into(),
            first: None,
            current,
            checks: Vec::new(),
            width: Self::WIDTH,
            square: SQUARE,
            open: false,
            only_adjust: false,
            codeless: false,
            on_pick: None,
            on_adjust: None,
            on_settle: None,
            on_end: None,
        }
    }

    /// Offer going back to `first`, before the colours.
    #[must_use]
    pub fn first(mut self, first: FirstColor) -> Self {
        self.first = Some(first);
        self
    }

    /// Warn when the colour is hard to read against any of `checks`.
    #[must_use]
    pub fn checks(mut self, checks: impl Into<Vec<ContrastCheck>>) -> Self {
        self.checks = checks.into();
        self
    }

    #[must_use]
    pub const fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Height of the area where a colour is adjusted.
    #[must_use]
    pub const fn square_height(mut self, height: f32) -> Self {
        self.square = height;
        self
    }

    /// Leave the circles out: whoever shows the picker has them already.
    #[must_use]
    pub const fn only_adjust(mut self) -> Self {
        self.only_adjust = true;
        self.open = true;
        self
    }

    /// Leave out the field with the code of the colour: whoever shows the
    /// picker has one.
    #[must_use]
    pub const fn codeless(mut self) -> Self {
        self.codeless = true;
        self
    }

    /// One of the circles was chosen; `None` for the first one.
    #[must_use]
    pub fn on_pick(mut self, on_pick: impl Fn(Option<Color>) + 'static) -> Self {
        self.on_pick = Some(Rc::new(on_pick));
        self
    }

    /// Called at every step while a colour is adjusted.
    #[must_use]
    pub fn on_adjust(mut self, on_adjust: impl Fn(Color) + 'static) -> Self {
        self.on_adjust = Some(Rc::new(on_adjust));
        self
    }

    /// Called with the colour once it rests, for changes too costly to
    /// make at every step, and at the latest when the picker goes away.
    #[must_use]
    pub fn on_settle(mut self, on_settle: impl Fn(Color) + 'static) -> Self {
        self.on_settle = Some(Rc::new(on_settle));
        self
    }

    /// Called when the picker goes away after adjusting a colour.
    #[must_use]
    pub fn on_end(mut self, on_end: impl Fn() + 'static) -> Self {
        self.on_end = Some(Rc::new(on_end));
        self
    }

    /// `failing`'s warning in room enough for any of them; `None` when
    /// there is nothing to warn about.
    fn warning(&self, failing: Option<&ContrastCheck>) -> Option<Rect> {
        let p = palette();
        let line = |text: Cow<'static, str>| {
            rect()
                .width(Size::px(self.width))
                .horizontal()
                .content(Content::Flex)
                .cross_align(Alignment::Center)
                .spacing(6.0)
                .child(
                    Icon::new(freya::icons::lucide::triangle_alert())
                        .size(14.0)
                        .color(p.warn),
                )
                .child(
                    label()
                        .width(Size::flex(1.0))
                        .text(text)
                        .font_size(text::LABEL)
                        .color(p.t2),
                )
        };
        let longest = self
            .checks
            .iter()
            .map(|check| &check.warning)
            .max_by_key(|warning| warning.chars().count())?;
        Some(
            rect()
                .width(Size::px(self.width))
                .child(
                    line(longest.clone())
                        .opacity(0.0)
                        .a11y_role(AccessibilityRole::GenericContainer),
                )
                .maybe_child(failing.map(|check| {
                    line(check.warning.clone())
                        .position(Position::new_absolute().top(0.0).left(0.0))
                })),
        )
    }

    /// Whether the chosen colour is none of the circles.
    fn is_other(&self) -> bool {
        self.current
            .is_some_and(|current| !self.colors.contains(&current))
    }

    /// What each circle does, in order; the last one opens the area.
    fn choices(&self) -> Vec<Choice> {
        self.first
            .iter()
            .map(|first| Choice::First(first.clone()))
            .chain(self.colors.iter().copied().map(Choice::Color))
            .chain([Choice::Other])
            .collect()
    }
}

#[derive(Clone, PartialEq)]
enum Choice {
    First(FirstColor),
    Color(Color),
    Other,
}

/// The circle that stands for every other colour.
#[must_use]
pub fn rainbow() -> ConicGradient {
    [
        (255, 90, 90),
        (250, 204, 60),
        (90, 200, 110),
        (70, 190, 230),
        (120, 110, 240),
        (230, 100, 200),
        (255, 90, 90),
    ]
    .into_iter()
    .zip([0.0, 17.0, 33.0, 50.0, 67.0, 83.0, 100.0])
    .fold(ConicGradient::new(), |gradient, ((r, g, b), at)| {
        gradient.stop((Color::from_rgb(r, g, b), at))
    })
}

/// A circle inside its cell, ringed when chosen and outlined under the
/// keyboard.
fn circle(size: f32, chosen: bool, reached: bool) -> Rect {
    let p = palette();
    let (ring, thick) = if chosen || reached {
        (if reached { p.focus } else { p.t1 }, 2.0)
    } else {
        (p.line_strong, 1.0)
    };
    rect()
        .width(Size::px(size))
        .height(Size::px(size))
        .center()
        .corner_radius(radius::FULL)
        .border(
            Border::new()
                .fill(ring)
                .width(thick)
                .alignment(BorderAlignment::Outer),
        )
}

impl Choice {
    fn dot(&self, picker: &ColorPicker, reached: bool) -> Rect {
        match self {
            Self::First(first) => {
                let dot = circle(DOT, picker.current.is_none(), reached);
                match first.color {
                    Some(color) => dot.background(color),
                    None => dot.child(
                        Icon::new(freya::icons::lucide::ban())
                            .size(16.0)
                            .color(palette().t2),
                    ),
                }
            }
            Self::Color(color) => {
                circle(DOT, picker.current == Some(*color), reached).background(*color)
            }
            Self::Other => {
                let dot = circle(DOT, picker.is_other(), reached);
                match picker.current.filter(|_| picker.is_other()) {
                    Some(color) => dot.background(color),
                    None => dot.background(rainbow()).child(
                        Icon::new(freya::icons::lucide::plus())
                            .size(14.0)
                            .color(Color::WHITE),
                    ),
                }
            }
        }
    }

    fn name(&self) -> String {
        match self {
            Self::First(first) => first.label.to_string(),
            Self::Color(color) => color.to_hex_string(),
            Self::Other => tr!("kit-color-other"),
        }
    }
}

/// Where `key` takes the highlight from `at` among `count` circles.
fn step(key: &Key, at: Option<usize>, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let Some(at) = at else {
        return matches!(
            key,
            Key::Named(
                NamedKey::ArrowLeft
                    | NamedKey::ArrowRight
                    | NamedKey::ArrowUp
                    | NamedKey::ArrowDown
            )
        )
        .then_some(0);
    };
    match key {
        Key::Named(NamedKey::ArrowLeft) => Some(at.saturating_sub(1)),
        Key::Named(NamedKey::ArrowRight) => Some((at + 1).min(last)),
        Key::Named(NamedKey::ArrowUp) => Some(at.checked_sub(COLUMNS).unwrap_or(at)),
        Key::Named(NamedKey::ArrowDown) => Some(if at + COLUMNS <= last {
            at + COLUMNS
        } else {
            at
        }),
        _ => None,
    }
}

impl Component for ColorPicker {
    #[cfg_attr(feature = "sismo", sismo::function("kit::color_picker"))]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let mut open = use_state(|| self.open || self.is_other());
        let mut shown = use_state(|| self.current);
        let mut reached = use_state(|| None::<usize>);
        let adjusted = use_state(|| None::<Color>);
        let mut resting = use_state(|| None::<Color>);
        let mut settling = use_state(|| None::<TaskHandle>);
        let focus = use_a11y();
        let recents = RecentColors::try_get();
        use_drop({
            let (recents, on_end) = (recents.clone(), self.on_end.clone());
            let on_settle = self.on_settle.clone();
            move || {
                if let (Some(on_settle), Some(color)) = (on_settle, *resting.peek()) {
                    on_settle(color);
                }
                let Some(color) = *adjusted.peek() else {
                    return;
                };
                if let Some(recents) = recents {
                    recents.remember(color);
                }
                if let Some(on_end) = on_end {
                    on_end();
                }
            }
        });
        let picker = Self {
            current: *shown.read(),
            ..self.clone()
        };
        let choices = picker.choices();
        let choose = {
            let on_pick = self.on_pick.clone();
            move |choice: &Choice| {
                let color = match choice {
                    Choice::Other => {
                        let next = !*open.peek();
                        open.set(next);
                        return;
                    }
                    Choice::First(_) => None,
                    Choice::Color(color) => Some(*color),
                };
                shown.set(color);
                if let Some(on_pick) = &on_pick {
                    on_pick(color);
                }
            }
        };
        let adjust = {
            let on_adjust = self.on_adjust.clone();
            let on_settle = self.on_settle.clone();
            let mut adjusted = adjusted;
            move |color: Color| {
                shown.set_if_modified(Some(color));
                adjusted.set_if_modified(Some(color));
                if let Some(on_adjust) = &on_adjust {
                    on_adjust(color);
                }
                let Some(on_settle) = on_settle.clone() else {
                    return;
                };
                resting.set(Some(color));
                let task = spawn(async move {
                    timer(SETTLE).await;
                    if let Some(color) = resting.write().take() {
                        on_settle(color);
                    }
                });
                if let Some(previous) = settling.write().replace(task) {
                    previous.cancel();
                }
            }
        };

        #[expect(clippy::cast_precision_loss, reason = "a handful of columns")]
        let cell = self.width / COLUMNS as f32;
        let keyed = choices.clone();
        let mut choose_key = choose.clone();
        let circles = (!self.only_adjust).then(|| {
            rect()
                .a11y_id(focus)
                .a11y_focusable(true)
                .a11y_auto_focus(true)
                .a11y_role(AccessibilityRole::RadioGroup)
                .on_key_down(move |event: Event<KeyboardEventData>| {
                    let at = *reached.peek();
                    if let Some(next) = step(&event.key, at, keyed.len()) {
                        event.stop_propagation();
                        event.prevent_default();
                        reached.set(Some(next));
                    } else if event.key == Key::Named(NamedKey::Enter)
                        && let Some(choice) = at.and_then(|at| keyed.get(at))
                    {
                        event.stop_propagation();
                        event.prevent_default();
                        choose_key(choice);
                    }
                })
                .children(choices.chunks(COLUMNS).enumerate().map(|(row, line)| {
                    rect()
                        .key(row)
                        .horizontal()
                        .children(line.iter().enumerate().map(|(column, choice)| {
                            let at = row * COLUMNS + column;
                            let mut choose = choose.clone();
                            let chosen = choice.clone();
                            rect()
                                .key(at)
                                .width(Size::px(cell))
                                .height(Size::px(cell.min(44.0)))
                                .center()
                                .cursor(CursorIcon::Pointer)
                                .a11y_role(if matches!(choice, Choice::Other) {
                                    AccessibilityRole::Button
                                } else {
                                    AccessibilityRole::RadioButton
                                })
                                .a11y_alt(choice.name())
                                .on_tap(move |_| choose(&chosen))
                                .child(choice.dot(&picker, *reached.read() == Some(at)))
                                .into_element()
                        }))
                        .into_element()
                }))
        });

        let start = picker
            .current
            .or_else(|| self.colors.get(1).copied())
            .unwrap_or(Color::RED);
        let area = open.read().then(|| {
            ColorWheel::new()
                .swatches(Vec::new())
                .alpha(false)
                .bare()
                .maybe(self.codeless, ColorWheel::codeless)
                .square_height(self.square)
                .initial(start)
                .width(self.width)
                .on_change(adjust)
        });
        let used = recents.map(|recents| recents.read()).unwrap_or_default();
        let recent = (!used.is_empty()).then(|| {
            rect()
                .width(Size::px(self.width))
                .horizontal()
                .content(Content::Flex)
                .cross_align(Alignment::Center)
                .child(
                    label()
                        .width(Size::flex(1.0))
                        .text(tr!("kit-color-recent"))
                        .font_size(text::LABEL)
                        .color(p.t2),
                )
                .children(used.into_iter().enumerate().map(|(at, color)| {
                    let mut choose = choose.clone();
                    rect()
                        .key(at)
                        .width(Size::px(36.0))
                        .height(Size::px(36.0))
                        .center()
                        .cursor(CursorIcon::Pointer)
                        .a11y_role(AccessibilityRole::Button)
                        .a11y_alt(color.to_hex_string())
                        .on_tap(move |_| choose(&Choice::Color(color)))
                        .child(circle(22.0, picker.current == Some(color), false).background(color))
                        .into_element()
                }))
        });
        let failing = picker
            .current
            .and_then(|color| self.checks.iter().find(|check| check.fails(color)));
        // While a colour is adjusted the warning comes and goes: its room
        // is kept, or the area would move under the finger.
        let warning = (*open.read() || failing.is_some())
            .then(|| self.warning(failing))
            .flatten();
        rect()
            .width(Size::px(self.width))
            .spacing(10.0)
            .maybe_child(circles)
            .maybe_child(area)
            .maybe_child(recent)
            .maybe_child(warning)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recent_colour_shows_once_and_first() {
        let colors: Vec<Color> = (0..4).map(|v| Color::from_rgb(v, 0, 0)).collect();
        let again = with_recent(&colors, colors[2]);
        assert_eq!(again, [colors[2], colors[0], colors[1], colors[3]]);
        let new = Color::from_rgb(9, 9, 9);
        assert_eq!(with_recent(&colors, new).len(), RECENTS);
        assert_eq!(with_recent(&colors, new)[0], new);
    }

    #[test]
    fn arrows_stay_among_the_circles() {
        let key = |named| Key::Named(named);
        assert_eq!(step(&key(NamedKey::ArrowDown), None, 12), Some(0));
        assert_eq!(step(&key(NamedKey::ArrowDown), Some(2), 12), Some(8));
        assert_eq!(step(&key(NamedKey::ArrowDown), Some(8), 12), Some(8));
        assert_eq!(step(&key(NamedKey::ArrowRight), Some(11), 12), Some(11));
        assert_eq!(step(&key(NamedKey::Enter), Some(1), 12), None);
    }
}
