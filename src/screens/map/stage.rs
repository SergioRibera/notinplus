//! The surface a map is seen on: it paints the scene, follows the hand
//! and keeps the view inside the map.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use freya::prelude::*;
// A key of the keyboard; `Key` names a card.
use freya::prelude::Key as Pressed;
use notin_i18n::tr;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{Divider, IconButton, tokens};

use crate::lasso;

use super::hand::{Act, HOLD, Hand, MOUSE, SLOP};
use super::paint::{Focus, LooseFrom, Painter, Target};
use super::scene::{End, Hit, Key, Level, Lit, Moved, Pointing, Scene, Spot};
use super::view::{Bounds, Content, Frame, View};

/// How long the map takes to get where it was sent.
const GLIDE: Duration = Duration::from_millis(240);
const GLIDE_STEPS: u16 = 15;
/// Step of the zoom buttons and keys.
const ZOOM_STEP: f32 = 1.25;
/// Push of the arrow keys, in stage pixels.
const NUDGE: f32 = 80.0;
/// Wheel travel to zoom, as on the canvas.
const WHEEL: f32 = 0.0015;
/// Extra reach of a finger over a mouse, in stage pixels.
const FINGER: f32 = 8.0;

/// Closest the map comes by itself to show one card.
const CLOSE: f32 = 0.8;

/// What the map is looked at for. Decides where it goes when its stage
/// or what it holds changes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Aim {
    /// All of it.
    #[default]
    Whole,
    /// One point of it, after something asked to see it.
    Point((f32, f32)),
    /// Wherever the user left it.
    Free,
}

/// What the map is and what covers its stage; read by gestures, which
/// run between renders.
#[derive(Clone, Debug, Default)]
struct Ground {
    content: Rc<Content>,
    frame: Frame,
    aim: Aim,
    /// Something was shown already.
    started: bool,
    /// Where the view is travelling to.
    bound: Option<View>,
}

/// Where a map is being looked at, shared by the stage and everything
/// that moves it: the zoom bar, the minimap, search.
///
/// Whoever moves the map may be gone before it gets there (a menu that
/// closes, a row that leaves), and a toast can outlive the map itself.
/// So journeys belong to the component that made the navigator, and once
/// that is gone moving the map does nothing.
#[derive(Clone)]
pub(super) struct Navigator {
    view: State<View>,
    /// Changes to stop a glide on its way.
    glide: Rc<Cell<u64>>,
    ground: Rc<RefCell<Ground>>,
    home: ScopeId,
}

impl PartialEq for Navigator {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.ground, &other.ground)
    }
}

impl std::fmt::Debug for Navigator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Navigator")
            .field("ground", &self.ground.borrow())
            .finish_non_exhaustive()
    }
}

/// A navigator that starts at `saved`, or showing everything.
pub(super) fn use_navigator(saved: Option<View>) -> Navigator {
    let view = use_state(move || saved.unwrap_or_default());
    use_hook(move || Navigator {
        view,
        glide: Rc::default(),
        ground: Rc::new(RefCell::new(Ground {
            aim: if saved.is_some() {
                Aim::Free
            } else {
                Aim::Whole
            },
            ..Ground::default()
        })),
        home: current_scope_id(),
    })
}

impl Navigator {
    /// The view now; subscribes the caller.
    #[must_use]
    pub(super) fn view(&self) -> View {
        *self.view.read()
    }

    /// The view now, as a copy: moving the map writes what this reads,
    /// so nobody may hold on to it.
    fn now(&self) -> View {
        self.view.try_peek().map(|view| *view).unwrap_or_default()
    }

    /// The view, when the user chose it.
    #[must_use]
    pub(super) fn chosen(&self) -> Option<View> {
        (self.ground.borrow().aim != Aim::Whole).then(|| self.now())
    }

    /// The part of the map on screen now, but for what is under the last
    /// `hidden` pixels of the stage.
    #[must_use]
    pub(super) fn seen(&self, hidden: f32) -> Bounds {
        let (_, mut frame) = self.stage();
        frame.height = (frame.height - hidden).max(1.0);
        self.now().visible(&frame)
    }

    /// What the map holds and the stage it is on.
    fn stage(&self) -> (Rc<Content>, Frame) {
        let ground = self.ground.borrow();
        (Rc::clone(&ground.content), ground.frame)
    }

    /// Where the view will be once it stops.
    fn ahead(&self) -> View {
        let bound = self.ground.borrow().bound;
        bound.unwrap_or_else(|| self.now())
    }

    /// What the map holds and the stage it is on changed.
    fn ground(&self, content: &Rc<Content>, frame: Frame) {
        let mut ground = self.ground.borrow_mut();
        let changed = ground.content != *content || ground.frame != frame;
        if !changed || frame.width <= 0.0 || frame.height <= 0.0 {
            return;
        }
        let covered = !frame.open().holds(&ground.frame.open());
        let first = !ground.started;
        ground.content = Rc::clone(content);
        ground.frame = frame;
        ground.started = true;
        let aim = ground.aim;
        drop(ground);
        match aim {
            Aim::Whole if first => self.show(View::first(content.around(), &frame)),
            Aim::Whole => self.show(View::fit(content.around(), &frame)),
            // What covers the stage now may cover what was asked for.
            Aim::Point(at) if covered => self.center(at),
            Aim::Point(_) | Aim::Free => {
                let to = self.ahead().settled(content, &frame);
                if to != self.ahead() {
                    self.glide(to);
                }
            }
        }
    }

    fn put(&self, view: View) {
        let mut state = self.view;
        if self.now() != view
            && let Some(mut state) = state.try_write()
        {
            *state = view;
        }
    }

    /// Show `view` now.
    fn show(&self, view: View) {
        self.stop();
        self.put(view);
    }

    /// Stop where it is.
    fn stop(&self) {
        self.glide.set(self.glide.get().wrapping_add(1));
        self.ground.borrow_mut().bound = None;
    }

    /// Travel to `to`, easing out; at once with reduced motion.
    #[sismo::function("map::glide")]
    fn glide(&self, to: View) {
        self.stop();
        if notin_ui_kit::reduce_motion() {
            self.put(to);
            return;
        }
        let from = self.now();
        if from == to || self.view.try_peek().is_none() {
            return;
        }
        self.ground.borrow_mut().bound = Some(to);
        let nav = self.clone();
        let token = nav.glide.get();
        spawn_in_scope(
            traced!("task::map::glide", async move {
                for step in 1..=GLIDE_STEPS {
                    timer(GLIDE / u32::from(GLIDE_STEPS)).await;
                    if nav.glide.get() != token {
                        return;
                    }
                    let t = 1.0 - (1.0 - f32::from(step) / f32::from(GLIDE_STEPS)).powi(3);
                    nav.put(from.toward(to, t));
                }
                nav.show(to);
            }),
            self.home,
        );
    }

    fn aim(&self, aim: Aim) {
        self.ground.borrow_mut().aim = aim;
    }

    /// Show everything.
    pub(super) fn fit(&self) {
        let (content, frame) = self.stage();
        self.aim(Aim::Whole);
        self.glide(View::fit(content.around(), &frame));
    }

    /// Zoom by `factor` around the middle of the stage.
    pub(super) fn zoom(&self, factor: f32) {
        let (content, frame) = self.stage();
        self.aim(Aim::Free);
        self.glide(
            self.ahead()
                .zoomed(frame.center(), factor, &content, &frame),
        );
    }

    /// Zoom by `factor` around the stage point `at`, as the wheel turns.
    fn zoom_at(&self, at: (f32, f32), factor: f32) {
        let (content, frame) = self.stage();
        self.aim(Aim::Free);
        self.show(self.now().zoomed(at, factor, &content, &frame));
    }

    /// Bring the map point `at` to the middle, close enough to read.
    pub(super) fn reveal(&self, at: (f32, f32)) {
        self.aim(Aim::Point(at));
        self.center(at);
    }

    fn center(&self, at: (f32, f32)) {
        let (content, frame) = self.stage();
        let scale = self.ahead().scale.max(CLOSE);
        self.glide(View::centered(at, scale, &frame).settled(&content, &frame));
    }

    /// Put the map point `at` in the middle now, as the minimap drags.
    fn look_at(&self, at: (f32, f32)) {
        let (content, frame) = self.stage();
        self.aim(Aim::Free);
        let scale = self.now().scale;
        self.show(View::centered(at, scale, &frame).settled(&content, &frame));
    }

    fn nudge(&self, dx: f32, dy: f32) {
        let (content, frame) = self.stage();
        self.aim(Aim::Free);
        let view = self.ahead();
        self.glide(
            View {
                tx: view.tx + dx,
                ty: view.ty + dy,
                ..view
            }
            .settled(&content, &frame),
        );
    }

    /// Follow a hand that pushes the map, past its edges as it may be.
    fn follow(&self, view: View) {
        let (content, frame) = self.stage();
        self.aim(Aim::Free);
        self.show(view.resisted(&content, &frame));
    }

    /// The hand let go: back inside the edges.
    fn settle(&self) {
        let (content, frame) = self.stage();
        self.glide(self.now().settled(&content, &frame));
    }

    /// Keys that move any map. Returns whether `key` was one of them.
    pub(super) fn key(&self, key: &Pressed) -> bool {
        match key {
            Pressed::Character(c) => match c.as_str() {
                "0" => self.fit(),
                "+" | "=" => self.zoom(ZOOM_STEP),
                "-" => self.zoom(1.0 / ZOOM_STEP),
                _ => return false,
            },
            Pressed::Named(NamedKey::ArrowLeft) => self.nudge(NUDGE, 0.0),
            Pressed::Named(NamedKey::ArrowRight) => self.nudge(-NUDGE, 0.0),
            Pressed::Named(NamedKey::ArrowUp) => self.nudge(0.0, NUDGE),
            Pressed::Named(NamedKey::ArrowDown) => self.nudge(0.0, -NUDGE),
            Pressed::Named(_) => return false,
        }
        true
    }
}

/// Something dragged in from outside the map, looking for a card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Incoming {
    pub(super) key: Key,
    /// Where it was picked up and where it is, in window coordinates.
    pub(super) from: CursorPoint,
    pub(super) at: CursorPoint,
}

impl Incoming {
    /// Whether it has left where it was picked up; until then it may be
    /// just a tap.
    fn dragged(&self) -> bool {
        (self.at.x - self.from.x).hypot(self.at.y - self.from.y) >= f64::from(SLOP)
    }
}

/// Id the pointer of an event goes by in a [`Hand`].
const fn pointer(event: &PointerEventData) -> u64 {
    match event {
        PointerEventData::Mouse(_) => MOUSE,
        PointerEventData::Touch(touch) => touch.finger_id,
    }
}

/// What the user did on a map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Did {
    Select(Option<Spot>),
    Open(Spot),
    Line(Key),
    /// Put a card somewhere, its corner in map units.
    Place(Key, (f32, f32)),
    /// From a card or a row to another.
    Link(Spot, Spot),
}

/// What letting go of a line somewhere would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Aimed {
    pub(super) words: String,
    /// It would join the two; otherwise the words say why not.
    pub(super) lands: bool,
}

/// Says what a line from a place to another would do; nothing when there
/// is nothing to say.
pub(super) type Foresee = Callback<(Spot, Spot), Option<Aimed>>;

/// The surface of a map.
#[derive(Clone, PartialEq)]
pub(super) struct Stage {
    pub(super) scene: Rc<Scene>,
    pub(super) nav: Navigator,
    pub(super) selected: Option<Spot>,
    /// Cards that stay lit while none is selected.
    pub(super) lit: Option<Rc<HashSet<usize>>>,
    /// What covers each edge: left, top, right, bottom.
    pub(super) covered: (f32, f32, f32, f32),
    pub(super) incoming: State<Option<Incoming>>,
    /// What dragging the dot of the selected card does.
    pub(super) handle_hint: String,
    /// The same for a row, said to fingers.
    pub(super) row_hint: String,
    /// Asked while a line is drawn. Without it, any other card will do.
    pub(super) on_aim: Option<Foresee>,
    /// Cards are picked out instead of anything else.
    pub(super) picking: Option<Picking>,
    pub(super) on_do: EventHandler<Did>,
}

/// Picking cards out by drawing around them or tapping them.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Picking {
    /// The ones picked so far.
    pub(super) picked: Rc<HashSet<Key>>,
    pub(super) on_pick: EventHandler<HashSet<Key>>,
}

impl std::fmt::Debug for Stage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stage")
            .field("cards", &self.scene.cards.len())
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

/// What the hand has picked up.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
enum Held {
    #[default]
    Nothing,
    Card(Key, (f32, f32)),
    Line(Spot, (f32, f32)),
}

/// Everything the handlers of a stage share.
#[derive(Clone)]
struct Surface {
    scene: Rc<Scene>,
    nav: Navigator,
    selected: Option<End>,
    lit: Option<Rc<Lit>>,
    picking: Option<Picking>,
    /// What is being drawn around, in map units.
    outline: State<Vec<(f32, f32)>>,
    /// The row a mouse is over.
    hover: State<Option<Spot>>,
    /// What went down last was a finger.
    finger: State<bool>,
    hand: Rc<RefCell<Hand>>,
    /// Changes with each press, so an old hold does nothing.
    press: Rc<Cell<u64>>,
    held: State<Held>,
    area: State<Area>,
    on_do: EventHandler<Did>,
}

impl Surface {
    /// A press began or ended.
    fn turn(&self) -> u64 {
        let turn = self.press.get().wrapping_add(1);
        self.press.set(turn);
        turn
    }

    fn local(&self, at: CursorPoint) -> (f32, f32) {
        let origin = self.area.peek().origin;
        #[allow(clippy::cast_possible_truncation, reason = "window coordinates")]
        (at.x as f32 - origin.x, at.y as f32 - origin.y)
    }

    fn down(&self, id: u64, at: CursorPoint) {
        self.nav.stop();
        let at = self.local(at);
        let view = self.nav.now();
        let touch = id != MOUSE;
        let (mut finger, mut hover) = (self.finger, self.hover);
        finger.set_if_modified(touch);
        if touch {
            hover.set_if_modified(None);
        }
        let over = *hover.peek();
        let pointing = Pointing {
            selected: self.selected,
            hover: over.and_then(|spot| self.scene.end(spot)),
            finger: touch,
            slack: if touch { FINGER } else { 0.0 },
        };
        let hit = self.scene.hit(at, view, pointing, self.lit.as_deref());
        let act = {
            let mut hand = self.hand.borrow_mut();
            hand.pick(self.picking.is_some());
            hand.down(id, at, hit, &self.scene, view, Instant::now())
        };
        let turn = self.turn();
        self.act(act);
        if id != MOUSE && matches!(hit, Some(Hit::Card { .. })) {
            let surface = self.clone();
            spawn(traced!("task::map::hold", async move {
                timer(HOLD).await;
                if surface.press.get() == turn {
                    let act = surface.hand.borrow_mut().hold(&surface.scene);
                    surface.act(act);
                }
            }));
        }
    }

    fn moved(&self, id: u64, at: CursorPoint) {
        if !self.hand.borrow().busy() {
            return;
        }
        let (content, frame) = self.nav.stage();
        let act = self.hand.borrow_mut().moved(
            id,
            self.local(at),
            &self.scene,
            self.nav.now(),
            (&content, &frame),
            Instant::now(),
        );
        self.act(act);
    }

    /// A mouse went over `at` with nothing down.
    fn hovers(&self, at: CursorPoint) {
        if self.picking.is_some() || self.hand.borrow().busy() {
            return;
        }
        let mut hover = self.hover;
        let now = *hover.peek();
        let now = now.and_then(|spot| self.scene.end(spot));
        let over = self
            .scene
            .hovered(self.local(at), self.nav.now(), self.lit.as_deref(), now)
            .and_then(|end| self.scene.spot(end));
        hover.set_if_modified(over);
    }

    fn up(&self, id: u64) {
        if !self.hand.borrow().busy() {
            return;
        }
        self.turn();
        let act = self
            .hand
            .borrow_mut()
            .up(id, self.nav.now(), Instant::now());
        self.act(act);
    }

    /// What is done while cards are picked out. Returns whether `act` was
    /// that.
    fn pick(&self, picking: &Picking, act: Act) -> bool {
        let mut outline = self.outline;
        match act {
            Act::Outline(from, to) => {
                let view = self.nav.now();
                let (from, to) = (view.to_map(from), view.to_map(to));
                let step = lasso::STEP / view.scale.max(f32::EPSILON);
                let last = outline.peek().last().copied();
                let far = |(x, y): (f32, f32)| (to.0 - x).hypot(to.1 - y) >= step;
                if last.is_none_or(far) {
                    let mut outline = outline.write();
                    if last.is_none() {
                        outline.push(from);
                    }
                    outline.push(to);
                }
            }
            Act::Enclose => {
                let path = std::mem::take(&mut *outline.write());
                let caught = self.scene.enclosed(&path);
                // Around nothing says nothing about what is picked.
                if path.len() >= lasso::LEAST && !caught.is_empty() {
                    picking.on_pick.call(caught);
                }
            }
            Act::Select(Some(spot)) => {
                let mut picked = HashSet::clone(&picking.picked);
                if !picked.remove(&spot.card) {
                    picked.insert(spot.card);
                }
                picking.on_pick.call(picked);
            }
            Act::Cancel => {
                if !outline.peek().is_empty() {
                    outline.write().clear();
                }
            }
            Act::Select(None) | Act::Line(_) => {}
            _ => return false,
        }
        true
    }

    #[sismo::function("map::act")]
    fn act(&self, act: Option<Act>) {
        if let (Some(picking), Some(act)) = (&self.picking, act)
            && self.pick(picking, act)
        {
            return;
        }
        let mut held = self.held;
        match act {
            // The last two only while picking.
            None | Some(Act::Outline(..) | Act::Enclose) => {}
            Some(Act::Look(view)) => self.nav.follow(view),
            Some(Act::Settle) => self.nav.settle(),
            Some(Act::Select(key)) => self.on_do.call(Did::Select(key)),
            Some(Act::Open(key)) => self.on_do.call(Did::Open(key)),
            Some(Act::Line(key)) => self.on_do.call(Did::Line(key)),
            Some(Act::Carry(key, corner)) => held.set(Held::Card(key, corner)),
            Some(Act::Drop(key, corner)) => {
                self.nav.aim(Aim::Free);
                held.set(Held::Nothing);
                self.on_do.call(Did::Place(key, corner));
            }
            Some(Act::Draw(key, at)) => held.set(Held::Line(key, at)),
            Some(Act::Link(key, at)) => {
                held.set(Held::Nothing);
                if let Some(to) = self.drop_at(at).filter(|to| *to != key) {
                    self.on_do.call(Did::Link(key, to));
                }
            }
            Some(Act::Cancel) => {
                held.set_if_modified(Held::Nothing);
            }
        }
    }

    /// The card something let go at `at` lands on, and its row there.
    /// What covers the side of the stage covers the cards under it too.
    fn drop_at(&self, at: (f32, f32)) -> Option<Spot> {
        let (_, frame) = self.nav.stage();
        if at.0 > frame.width - frame.right {
            return None;
        }
        // Nothing is dimmed while a line is drawn.
        let end = self.scene.card_at(at, self.nav.now(), None, FINGER)?;
        self.scene.spot(end)
    }
}

/// What a selection lights, worked out once per scene and selection.
#[derive(Debug, Default)]
struct Lights(Option<Lighted>);

#[derive(Debug)]
struct Lighted {
    scene: Rc<Scene>,
    selected: Option<End>,
    lamp: Lamp,
    lit: Option<Rc<Lit>>,
}

/// The cards something else than a selection lights.
type Lamp = Option<Rc<HashSet<usize>>>;

impl Lights {
    fn of(&mut self, scene: &Rc<Scene>, selected: Option<End>, lamp: &Lamp) -> Option<Rc<Lit>> {
        if let Some(last) = &self.0
            && Rc::ptr_eq(&last.scene, scene)
            && last.selected == selected
            && last.lamp == *lamp
        {
            return last.lit.clone();
        }
        let lit = selected
            .map(|end| scene.lit(end))
            .or_else(|| lamp.as_ref().map(|cards| scene.lit_among(cards)))
            .map(Rc::new);
        self.0 = Some(Lighted {
            scene: Rc::clone(scene),
            selected,
            lamp: lamp.clone(),
            lit: lit.clone(),
        });
        lit
    }
}

impl Component for Stage {
    #[sismo::function("map::stage")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let scene = Rc::clone(&self.scene);
        let hand = use_hook(|| Rc::new(RefCell::new(Hand::default())));
        let painter = use_hook(|| Rc::new(RefCell::new(Painter::default())));
        let press = use_hook(|| Rc::new(Cell::new(0u64)));
        let held = use_state(Held::default);
        let mut area = use_state(Area::default);
        let mut incoming = self.incoming;
        let size = area.read().size;
        let selected = self.selected.and_then(|spot| scene.end(spot));
        let hover = use_state(|| None::<Spot>);
        let finger = use_state(|| false);
        let outline = use_state(Vec::new);
        let lights = use_hook(|| Rc::new(RefCell::new(Lights::default())));
        let lit = lights.borrow_mut().of(&scene, selected, &self.lit);

        let moved: Moved = match *held.read() {
            Held::Card(key, corner) => scene.position(key).map(|card| (card, corner)),
            _ => None,
        };
        let (left, top, right, bottom) = self.covered;
        let frame = Frame {
            width: size.width,
            height: size.height,
            left,
            top,
            right,
            bottom,
        };
        let surface = Surface {
            scene: Rc::clone(&scene),
            nav: self.nav.clone(),
            selected,
            lit: lit.clone(),
            picking: self.picking.clone(),
            outline,
            hover,
            finger,
            hand,
            press,
            held,
            area,
            on_do: self.on_do.clone(),
        };
        // The edges of the map hold still while a card is on its way.
        let nav = self.nav.clone();
        let known = use_hook(|| Rc::new(RefCell::new(None::<(Rc<Scene>, Rc<Content>)>)));
        #[cfg(test)]
        probe::see(&surface);
        let content = moved.is_none().then(|| {
            let mut known = known.borrow_mut();
            match &*known {
                Some((of, content)) if Rc::ptr_eq(of, &scene) => Rc::clone(content),
                _ => {
                    let content = Rc::new(scene.content());
                    *known = Some((Rc::clone(&scene), Rc::clone(&content)));
                    content
                }
            }
        });
        use_side_effect_with_deps(&(content, frame), move |(content, frame)| {
            if let Some(content) = content {
                nav.ground(content, *frame);
            }
        });

        let from = match (*held.read(), *incoming.read()) {
            (Held::Line(from, at), _) => Some((from, at)),
            (_, Some(coming)) if coming.dragged() => {
                Some((coming.key.into(), surface.local(coming.at)))
            }
            _ => None,
        };
        let loose = match (*held.read(), *incoming.read()) {
            (Held::Line(from, at), _) => scene.end(from).map(|end| (LooseFrom::Card(end), at)),
            (_, Some(coming)) => {
                from.map(|(_, at)| (LooseFrom::Stage(surface.local(coming.from)), at))
            }
            _ => None,
        };
        let reached = from.and_then(|(from, at)| {
            let to = surface.drop_at(at).filter(|to| *to != from)?;
            let aimed = self.on_aim.as_ref().map(|aim| aim.call((from, to)));
            Some((scene.end(to)?, aimed))
        });
        let (target, said) = match reached {
            // Nobody to ask: any other card will do.
            Some((end, None)) => (Some(end), None),
            Some((end, Some(Some(aimed)))) => {
                (aimed.lands.then_some(end), Some((aimed.words, end.card)))
            }
            Some((_, Some(None))) | None => (None, None),
        };
        let focus = Focus {
            selected,
            hover: hover.read().and_then(|spot| scene.end(spot)),
            finger: *finger.read(),
            // Anything may be reached while a line is drawn.
            lit: lit.filter(|_| loose.is_none()),
            moved,
            target,
            loose,
            said,
            hint: self.handle_hint.clone(),
            row_hint: if *finger.read() && Level::of(self.nav.view().scale) >= Level::Medium {
                self.row_hint.clone()
            } else {
                String::new()
            },
            picked: self.picking.as_ref().map(|picking| {
                let picked = picking.picked.iter();
                Rc::new(picked.filter_map(|key| scene.position(*key)).collect())
            }),
            outline: outline
                .read()
                .iter()
                .map(|&at| self.nav.view().to_stage(at))
                .collect(),
        };
        let view = self.nav.view();
        let shown = Rc::clone(&scene);
        let canvas = RenderCallback::new(move |ctx: &mut FillRenderContext| {
            let families: Vec<_> = ctx
                .text_style_state
                .font_families
                .iter()
                .cloned()
                .chain(freya_core::integration::default_fonts())
                .collect();
            let RenderTarget::Background {
                canvas,
                font_collection,
            } = &mut ctx.target
            else {
                return;
            };
            painter.borrow_mut().paint(
                &Target {
                    canvas,
                    fonts: font_collection,
                    families: &families,
                    palette: &p,
                },
                &shown,
                view,
                &frame,
                &focus,
            );
        });

        let finger = surface.clone();
        let mouse_down = surface.clone();
        let mouse_move = surface.clone();
        let mouse_up = surface.clone();
        let wheel = surface.clone();
        let mouse_over = surface.clone();
        let mut left = hover;
        let cancel = surface;
        rect()
            .expanded()
            .background(canvas)
            .on_sized(move |e: Event<SizedEventData>| area.set_if_modified(e.area))
            .on_mouse_down(move |e: Event<MouseEventData>| {
                if matches!(e.button, Some(MouseButton::Left | MouseButton::Middle)) {
                    mouse_down.down(MOUSE, e.global_location);
                }
            })
            .on_mouse_move(move |e: Event<MouseEventData>| mouse_over.hovers(e.global_location))
            .on_pointer_leave(move |_: Event<PointerEventData>| {
                left.set_if_modified(None);
            })
            .on_global_pointer_move(move |e: Event<PointerEventData>| {
                let at = e.global_location();
                let coming = *incoming.peek();
                if let Some(coming) = coming {
                    incoming.set_if_modified(Some(Incoming { at, ..coming }));
                }
                mouse_move.moved(pointer(e.data()), at);
            })
            .on_global_pointer_up(move |e: Event<PointerEventData>| {
                let coming = *incoming.peek();
                if let Some(coming) = coming {
                    incoming.set(None);
                    let coming = Incoming {
                        at: e.global_location(),
                        ..coming
                    };
                    let at = mouse_up.local(coming.at);
                    if coming.dragged()
                        && let Some(to) = mouse_up.drop_at(at)
                    {
                        mouse_up.on_do.call(Did::Link(coming.key.into(), to));
                    }
                }
                mouse_up.up(pointer(e.data()));
            })
            .on_touch_start(move |e: Event<TouchEventData>| {
                finger.down(e.finger_id, e.global_location);
            })
            .on_touch_cancel(move |_: Event<TouchEventData>| {
                let act = cancel.hand.borrow_mut().cancel();
                cancel.act(Some(act));
                cancel.act(Some(Act::Settle));
            })
            .on_wheel(move |e: Event<WheelEventData>| {
                // Up is closer, as on a canvas. Only up and down zoom.
                #[expect(clippy::cast_possible_truncation, reason = "a wheel delta")]
                let factor = (e.delta_y as f32 * WHEEL).exp();
                wheel.nav.zoom_at(wheel.local(e.global_location), factor);
            })
    }
}

/// Zoom out, how close the map is, zoom in and show everything.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ZoomBar {
    pub(super) nav: Navigator,
}

impl Component for ZoomBar {
    #[sismo::function("map::zoom_bar")]
    fn render(&self) -> impl IntoElement {
        use freya::icons::lucide;
        let p = palette();
        let nav = |run: fn(&Navigator)| {
            let nav = self.nav.clone();
            move |_: Event<PressEventData>| run(&nav)
        };
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "between 2 and 200"
        )]
        let percent = (self.nav.view().scale * 100.0).round() as u32;
        panel()
            .horizontal()
            .cross_align(Alignment::Center)
            .padding(4.0)
            .spacing(2.0)
            .child(
                IconButton::new(lucide::minus(), tr!("map-zoom-out"))
                    .size(36.0)
                    .on_press(nav(|n| n.zoom(1.0 / ZOOM_STEP))),
            )
            .child(
                label()
                    .text(tr!("map-zoom-level", "percent" => percent))
                    .width(Size::px(52.0))
                    .text_align(TextAlign::Center)
                    .font_size(tokens::text::META)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .color(p.t1),
            )
            .child(
                IconButton::new(lucide::plus(), tr!("map-zoom-in"))
                    .size(36.0)
                    .on_press(nav(|n| n.zoom(ZOOM_STEP))),
            )
            .child(Divider::vertical(20.0))
            .child(
                IconButton::new(lucide::maximize(), tr!("map-fit"))
                    .size(36.0)
                    .on_press(nav(Navigator::fit)),
            )
    }
}

/// Something that sits over the map.
#[must_use]
pub(super) fn panel() -> Rect {
    let p = palette();
    rect()
        .corner_radius(tokens::radius::LG)
        .background(p.s1)
        .border(
            Border::new()
                .fill(p.line)
                .width(1.0)
                .alignment(BorderAlignment::Inner),
        )
}

/// Size of the minimap and the space around what it shows.
pub(super) const MINIMAP: (f32, f32) = (226.0, 130.0);
const MINIMAP_PAD: f32 = 12.0;

/// The whole map in small, with the part on screen outlined. Pressing or
/// dragging it goes there.
#[derive(Clone, PartialEq)]
pub(super) struct Minimap {
    pub(super) scene: Rc<Scene>,
    pub(super) nav: Navigator,
}

impl std::fmt::Debug for Minimap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Minimap").finish_non_exhaustive()
    }
}

/// The view that fits `content` in the minimap.
fn small(content: &Bounds) -> View {
    let (w, h) = (
        2.0f32.mul_add(-MINIMAP_PAD, MINIMAP.0),
        2.0f32.mul_add(-MINIMAP_PAD, MINIMAP.1),
    );
    let scale = (w / content.width().max(1.0)).min(h / content.height().max(1.0));
    let (cx, cy) = content.center();
    View {
        tx: cx.mul_add(-scale, MINIMAP.0 / 2.0),
        ty: cy.mul_add(-scale, MINIMAP.1 / 2.0),
        scale,
    }
}

impl Component for Minimap {
    #[sismo::function("map::minimap")]
    fn render(&self) -> impl IntoElement {
        use freya_engine::prelude::{Paint, PaintStyle, Rect as SkRect};
        let p = palette();
        let view = self.nav.view();
        let content = self.scene.extent();
        let small = small(&content);
        let frame = self.nav.ground.borrow().frame;
        let scene = Rc::clone(&self.scene);
        let mut dragging = use_state(|| false);
        let mut origin = use_state(Area::default);
        let go = {
            let nav = self.nav.clone();
            move |at: CursorPoint| {
                let corner = origin.peek().origin;
                #[allow(clippy::cast_possible_truncation, reason = "window coordinates")]
                let at = (at.x as f32 - corner.x, at.y as f32 - corner.y);
                nav.look_at(small.to_map(at));
            }
        };
        let press = go.clone();
        let canvas = RenderCallback::new(move |ctx: &mut FillRenderContext| {
            let RenderTarget::Background { canvas, .. } = &mut ctx.target else {
                return;
            };
            let mut paint = Paint::default();
            paint.set_anti_alias(true);
            for card in &scene.cards {
                let area = card.area();
                let (x0, y0) = small.to_stage((area.x0, area.y0));
                let (x1, y1) = small.to_stage((area.x1, area.y1));
                paint.set_color(card.tint.with_a(170));
                // An unfolded card may go past the end of the map.
                let y1 = y1.min(MINIMAP.1 - 2.0);
                let spot = SkRect::new(x0, y0, x1.max(x0 + 3.0), y1.max(y0 + 2.0));
                canvas.draw_round_rect(spot, 1.5, 1.5, &paint);
            }
            let shown = view.visible(&frame);
            let (x0, y0) = small.to_stage((shown.x0, shown.y0));
            let (x1, y1) = small.to_stage((shown.x1, shown.y1));
            // Past the end of the map it is a line on that side.
            let across = |x: f32| x.clamp(2.0, MINIMAP.0 - 2.0);
            let down = |y: f32| y.clamp(2.0, MINIMAP.1 - 2.0);
            let spot = SkRect::new(across(x0), down(y0), across(x1), down(y1));
            paint.set_color(p.accent.with_a(30));
            canvas.draw_round_rect(spot, 3.0, 3.0, &paint);
            paint.set_style(PaintStyle::Stroke);
            paint.set_stroke_width(1.5);
            paint.set_color(p.accent);
            canvas.draw_round_rect(spot, 3.0, 3.0, &paint);
        });
        panel()
            .width(Size::px(MINIMAP.0))
            .height(Size::px(MINIMAP.1))
            .a11y_alt(tr!("map-minimap"))
            .child(
                rect()
                    .expanded()
                    .background(canvas)
                    .on_sized(move |e: Event<SizedEventData>| origin.set_if_modified(e.area))
                    .on_pointer_down(move |e: Event<PointerEventData>| {
                        dragging.set(true);
                        press(e.global_location());
                    })
                    .on_global_pointer_move(move |e: Event<PointerEventData>| {
                        if *dragging.peek() {
                            go(e.global_location());
                        }
                    })
                    .on_global_pointer_up(move |_: Event<PointerEventData>| {
                        dragging.set_if_modified(false);
                    }),
            )
    }
}

/// Where things are on the last stage drawn on this thread, for tests
/// that press them: a map is painted, so it has no elements to find.
#[cfg(test)]
pub(in crate::screens) mod probe {
    use std::cell::RefCell;

    use super::{End, Key, Spot, Surface};
    use crate::screens::map::view::View;

    thread_local! {
        static LAST: RefCell<Option<Surface>> = const { RefCell::new(None) };
    }

    pub(super) fn see(surface: &Surface) {
        LAST.with(|last| *last.borrow_mut() = Some(surface.clone()));
    }

    fn last() -> Surface {
        LAST.with(|last| last.borrow().clone())
            .expect("a map on screen")
    }

    fn on_window(surface: &Surface, (x, y): (f32, f32)) -> (f64, f64) {
        let origin = surface.area.peek().origin;
        (f64::from(x + origin.x), f64::from(y + origin.y))
    }

    fn end(surface: &Surface, card: Key, row: Option<Key>) -> Option<End> {
        let end = surface.scene.end(Spot { card, row })?;
        (end.row.is_some() == row.is_some()).then_some(end)
    }

    /// The head of a card, or one of its rows while it shows it.
    pub(in crate::screens) fn at(card: Key, row: Option<Key>) -> Option<(f64, f64)> {
        let surface = last();
        let end = end(&surface, card, row)?;
        let area = surface.scene.area(end.card, None);
        let point = match row {
            Some(_) => surface.scene.middle(end),
            None => (area.center().0, area.y0 + 30.0),
        };
        Some(on_window(&surface, surface.nav.now().to_stage(point)))
    }

    /// The handle of a card or of one of its rows.
    pub(in crate::screens) fn handle(card: Key, row: Option<Key>) -> Option<(f64, f64)> {
        let surface = last();
        let end = end(&surface, card, row)?;
        let at = surface.scene.handle(end, surface.nav.now(), None)?;
        Some(on_window(&surface, at))
    }

    /// What is written over the lines, and where.
    pub(in crate::screens) fn labels() -> Vec<(String, (f64, f64))> {
        let surface = last();
        let scene = &surface.scene;
        scene
            .labels(
                &scene.routes(None),
                surface.nav.now(),
                surface.lit.as_deref(),
                None,
            )
            .into_iter()
            .map(|label| {
                let words = scene.lines[label.line].label.clone().unwrap_or_default();
                (words, on_window(&surface, label.at))
            })
            .collect()
    }

    /// The row a mouse is over.
    pub(in crate::screens) fn hovered() -> Option<Key> {
        let hover = *last().hover.peek();
        hover?.row
    }

    /// Cards with their corners, and an area.
    type Shape = (Vec<(Key, (f32, f32))>, [f32; 4]);

    /// The corners of the cards, and the area the minimap shows.
    pub(in crate::screens) fn shape() -> Shape {
        let surface = last();
        let cards = surface.scene.cards.iter().map(|c| (c.key, c.corner));
        let all = surface.scene.extent();
        (cards.collect(), [all.x0, all.y0, all.x1, all.y1])
    }

    /// Look at everything from `scale`.
    pub(in crate::screens) fn look_from(scale: f32) {
        let surface = last();
        let view = surface.nav.now();
        surface.nav.aim(super::Aim::Free);
        surface.nav.show(View { scale, ..view });
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    use freya::prelude::*;
    use freya_testing::prelude::*;

    use super::{Navigator, use_navigator};
    use crate::screens::map::view::{Bounds, Content, Frame, View};

    const FRAME: Frame = Frame {
        width: 1000.0,
        height: 600.0,
        left: 0.0,
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
    };

    thread_local! {
        static NAV: RefCell<Option<Navigator>> = const { RefCell::new(None) };
        static SHOWN: RefCell<Option<State<(bool, bool)>>> = const { RefCell::new(None) };
    }

    /// A map, and a menu over it that moves the map as it closes.
    fn app() -> Element {
        let mut shown = use_state(|| (true, true));
        SHOWN.with(|s| *s.borrow_mut() = Some(shown));
        let (map, menu) = *shown.read();
        rect()
            .expanded()
            .maybe_child(map.then_some(Map))
            .maybe_child(menu.then(|| {
                rect().expanded().on_mouse_down(move |_| {
                    shown.write().1 = false;
                    nav().fit();
                })
            }))
            .into_element()
    }

    #[derive(PartialEq)]
    struct Map;

    impl Component for Map {
        fn render(&self) -> impl IntoElement {
            let nav = use_navigator(None);
            let _ = nav.view();
            NAV.with(|n| *n.borrow_mut() = Some(nav));
            rect()
        }
    }

    fn nav() -> Navigator {
        NAV.with(|n| n.borrow().clone()).expect("a map")
    }

    fn content() -> Rc<Content> {
        let card = |x: f32, y: f32| Bounds::new(x, y, x + 220.0, y + 52.0);
        Rc::new(Content::new(vec![card(0.0, 0.0), card(3000.0, 2000.0)]))
    }

    fn runner() -> TestingRunner {
        let (mut runner, ()) = TestingRunner::new(app, (400.0, 300.0).into(), |_| (), 1.0);
        runner.sync_and_update();
        runner.run_in(|| nav().ground(&content(), FRAME));
        runner
    }

    fn arrive(runner: &mut TestingRunner) {
        runner.poll(Duration::from_millis(5), super::GLIDE * 3);
    }

    #[test]
    fn a_menu_that_closes_does_not_stop_the_map() {
        let mut runner = runner();
        runner.run_in(|| nav().look_at((0.0, 0.0)));
        runner.press_cursor((10.0, 10.0));
        arrive(&mut runner);
        let whole = View::fit(content().around(), &FRAME);
        assert_eq!(runner.run_in(|| nav().now()), whole);
    }

    #[test]
    fn what_covers_the_stage_on_the_way_does_not_cover_what_was_asked_for() {
        let mut runner = runner();
        let at = (3110.0, 2026.0);
        runner.run_in(|| nav().reveal(at));
        runner.poll(Duration::from_millis(5), Duration::from_millis(60));
        let covered = Frame {
            right: 360.0,
            ..FRAME
        };
        runner.run_in(|| nav().ground(&content(), covered));
        arrive(&mut runner);
        let shown = runner.run_in(|| nav().now()).to_stage(at);
        assert!((shown.0 - 320.0).abs() < 1.0, "{shown:?}");
        // Nothing covers it any more: it stays where it is.
        runner.run_in(|| nav().ground(&content(), FRAME));
        arrive(&mut runner);
        assert_eq!(runner.run_in(|| nav().now()).to_stage(at), shown);
    }

    #[test]
    fn a_map_that_closed_is_not_moved() {
        let mut runner = runner();
        runner.run_in(|| nav().zoom(2.0));
        runner.poll(Duration::from_millis(5), Duration::from_millis(60));
        runner.run_in(|| {
            let mut shown = SHOWN.with(|s| *s.borrow()).expect("the app");
            shown.set((false, false));
        });
        runner.sync_and_update();
        arrive(&mut runner);
        runner.run_in(|| {
            nav().fit();
            nav().zoom(1.5);
            nav().zoom_at((3.0, 3.0), 0.5);
            nav().look_at((0.0, 0.0));
            nav().settle();
        });
        arrive(&mut runner);
    }

    #[test]
    fn quick_steps_of_zoom_add_up() {
        let mut runner = runner();
        runner.run_in(|| {
            nav().look_at((0.0, 0.0));
            let before = nav().now().scale;
            nav().zoom(1.25);
            nav().zoom(1.25);
            assert!((nav().ahead().scale / before - 1.5625).abs() < 0.01);
        });
        arrive(&mut runner);
    }
}
