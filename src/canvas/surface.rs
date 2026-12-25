//! The drawing surface: what the mouse, the wheel and the fingers do on
//! it. The pen reaches the [`Board`] through [`crate::pen_pump`].

use std::sync::{Arc, Mutex};
use std::time::Duration;

use freya::prelude::*;
use freya_canvas_bg::PageAttachment;

use super::{Board, HeldTool, Pointer, beautify, lock};
use crate::bookmark::SourceRef;
use crate::brush::InkPoint;
use crate::library::model::ItemId;

/// How long a finger rests before its menu opens.
const HOLD: Duration = Duration::from_millis(550);
/// Most a resting finger may wander (surface pixels).
const HOLD_SLOP: f32 = 12.0;

/// Builder for the per-page anchor ref kept when a point
/// lands over an attribution-aware background.
///
/// Takes the surface-level page attachment reported by
/// [`CanvasBackground::locate`] and returns the typed [`SourceRef`] the pin
/// should carry.
pub type AnchorSourceRef = Arc<dyn Fn(PageAttachment) -> SourceRef + Send + Sync + 'static>;

/// A press held on the page, as `(world, window)` points: `true` when the
/// face handled it (a word got selected) and no menu should open.
pub type TextPressRef = Arc<dyn Fn((f32, f32), (f32, f32)) -> bool + Send + Sync + 'static>;

/// A finger resting on the surface.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rest {
    at: (f32, f32),
    window: (f32, f32),
    since: std::time::Instant,
}

/// A window or element point as `f32`, the space the board works in.
#[expect(clippy::cast_possible_truncation, reason = "window coordinates")]
const fn point(at: CursorPoint) -> (f32, f32) {
    (at.x as f32, at.y as f32)
}

/// Pressure a mouse draws with.
const MOUSE_PRESSURE: u8 = 140;

/// The mouse at a surface point, as an ink sample.
const fn mouse_sample((x, y): (f32, f32)) -> InkPoint {
    InkPoint::new(x, y, MOUSE_PRESSURE, 0, 8_000)
}

/// The input handlers of one drawing surface.
#[derive(Clone)]
struct Surface {
    board: Arc<Mutex<Board>>,
    /// Window coordinates of the surface's top-left, to compare touches
    /// with pen samples (which come in window space).
    origin: State<(f32, f32)>,
    id: crate::pen_pump::CanvasSurfaceId,
    resting: State<Option<Rest>>,
    /// Item the canvas belongs to.
    item: Option<ItemId>,
    text_press: Option<TextPressRef>,
}

impl Surface {
    /// The surface was laid out: tell the pen pump where it is.
    #[sismo::function("canvas::surface_sized")]
    fn sized(&self, area: Area) {
        let rect = crate::pen_pump::SurfaceRect {
            min_x: area.min_x(),
            min_y: area.min_y(),
            max_x: area.max_x(),
            max_y: area.max_y(),
        };
        crate::pen_pump::register_canvas_surface(self.id, &self.board, rect);
        let mut origin = self.origin;
        origin.set_if_modified((rect.min_x, rect.min_y));
    }

    /// The wheel moves the sheet, sideways with Shift, and zooms around the
    /// pointer with Ctrl.
    #[sismo::function("canvas::surface_wheel")]
    fn wheel(&self, e: &WheelEventData) {
        #[expect(clippy::cast_possible_truncation, reason = "a wheel delta")]
        let by = (e.delta_x as f32, e.delta_y as f32);
        lock(&self.board).wheel(point(e.element_location), by);
    }

    /// Left uses the tool, middle pans, right opens the menu. Not when
    /// they echo the pen's own contact or button (libinput does so for
    /// tablets), nor over what floats on the canvas.
    #[sismo::function("canvas::surface_mouse_down")]
    fn mouse_down(&self, e: &MouseEventData) {
        let (gx, gy) = point(e.global_location);
        if crate::pen_pump::is_pen_near(gx, gy, crate::pen_pump::PEN_TOUCH_FILTER_RADIUS)
            || crate::ui_mask::contains(gx, gy)
        {
            return;
        }
        let at = point(e.element_location);
        match e.button {
            Some(MouseButton::Left) => {
                lock(&self.board).press_down(Pointer::Mouse, HeldTool::Own, mouse_sample(at));
            }
            Some(MouseButton::Middle) => lock(&self.board).pan_begin(gx, gy),
            Some(MouseButton::Right) => self.menu(at, (gx, gy)),
            _ => {}
        }
    }

    /// What holding a finger or the right button does: open the point
    /// there, pick the word of the page under it, or show the menu.
    #[sismo::function("canvas::surface_menu")]
    fn menu(&self, at: (f32, f32), window: (f32, f32)) {
        let choosing = lock(&self.board).is_choosing();
        if choosing {
            return;
        }
        let (on_point, world) = {
            let mut board = lock(&self.board);
            let world = board.viewport().screen_to_world(at.0, at.1);
            (board.pick_place_at(at), world)
        };
        if on_point {
            return;
        }
        if let Some(on_text) = &self.text_press
            && on_text(world, window)
        {
            return;
        }
        crate::ink::sheet_menu(&self.board, self.item, world, window);
    }

    /// Open the menu if a finger still rests where it landed.
    fn rest(&self, at: (f32, f32), window: (f32, f32)) {
        let mut resting = self.resting;
        let rest = Rest {
            at,
            window,
            since: std::time::Instant::now(),
        };
        resting.set(Some(rest));
        let surface = self.clone();
        spawn(async move {
            async_io::Timer::after(HOLD).await;
            // Copied out first: a guard alive across `set` would panic.
            let current = *resting.peek();
            if current == Some(rest) {
                resting.set(None);
                // A finger that writes started a dot under the hold.
                lock(&surface.board).drop_contacts();
                surface.menu(rest.at, rest.window);
            }
        });
    }

    fn stop_resting(&self) {
        let mut resting = self.resting;
        let current = *resting.peek();
        if current.is_some() {
            resting.set(None);
        }
    }

    /// A touch that is not a finger pointing at something: the pen seen as
    /// a touch, or the palm resting while the pen is in use.
    fn is_not_a_finger(&self, (x, y): (f32, f32)) -> bool {
        let (ox, oy) = *self.origin.peek();
        if crate::pen_pump::is_pen_near(x + ox, y + oy, crate::pen_pump::PEN_TOUCH_FILTER_RADIUS) {
            return true;
        }
        let palm =
            crate::settings::SettingsStore::try_get().is_some_and(|s| s.peek().pen.palm_rejection);
        palm && crate::pen_pump::pen_in_use()
    }

    /// Touches arrive as global pointer events too; they are handled by
    /// the touch handlers in element space, so skip them here.
    #[sismo::function("canvas::surface_global_move")]
    fn global_move(&self, e: &PointerEventData) {
        if matches!(e, PointerEventData::Touch(_)) {
            return;
        }
        let (x, y) = point(e.global_location());
        let mut guard = lock(&self.board);
        if guard.is_panning() {
            guard.pan_move(x, y);
        } else {
            let (ox, oy) = *self.origin.peek();
            guard.press_move(Pointer::Mouse, mouse_sample((x - ox, y - oy)));
        }
    }

    #[sismo::function("canvas::surface_global_up")]
    fn global_up(&self, e: &PointerEventData) {
        if matches!(e, PointerEventData::Touch(_)) {
            return;
        }
        let (x, y) = point(e.global_location());
        let (ox, oy) = *self.origin.peek();
        let mut guard = lock(&self.board);
        match e.button() {
            Some(MouseButton::Left) => guard.press_up(Pointer::Mouse, (x - ox, y - oy)),
            // The mouse's own pan; a finger's ends with the finger.
            Some(MouseButton::Middle) => guard.pan_end(),
            Some(_) => {}
            None => {
                guard.pan_end();
                guard.press_up(Pointer::Mouse, (x - ox, y - oy));
            }
        }
    }

    /// A finger: ignored when it is the pen seen as touch, or the palm
    /// resting while the pen is in use.
    #[sismo::function("canvas::surface_touch_start")]
    fn touch_start(&self, e: &TouchEventData) {
        let at = point(e.element_location);
        if self.is_not_a_finger(at) {
            return;
        }
        let menuless = {
            let mut guard = lock(&self.board);
            guard.touch_down(e.finger_id, at.0, at.1);
            guard.is_gesture_active() || guard.is_choosing()
        };
        if menuless {
            self.stop_resting();
        } else {
            self.rest(at, point(e.global_location));
        }
    }

    #[sismo::function("canvas::surface_touch_move")]
    fn touch_move(&self, e: &TouchEventData) {
        let (x, y) = point(e.element_location);
        let resting = *self.resting.peek();
        if resting.is_some_and(|r| (x - r.at.0).hypot(y - r.at.1) >= HOLD_SLOP) {
            self.stop_resting();
        }
        lock(&self.board).touch_move(e.finger_id, x, y);
    }

    #[sismo::function("canvas::surface_touch_end")]
    fn touch_end(&self, e: &TouchEventData) {
        self.stop_resting();
        lock(&self.board).touch_up(e.finger_id);
    }

    #[sismo::function("canvas::surface_touch_cancel")]
    fn touch_cancel(&self, e: &TouchEventData) {
        self.stop_resting();
        lock(&self.board).touch_cancel(e.finger_id);
    }

    /// The mouse cursor feeds the overlay like pen hover does.
    #[sismo::function("canvas::surface_pointer_move")]
    fn pointer_move(&self, e: &PointerEventData) {
        lock(&self.board).set_pointer(Some(point(e.element_location())));
    }
}

#[sismo::function("canvas::drawing_surface")]
pub fn drawing_surface(
    board: &Arc<Mutex<Board>>,
    text_editor: crate::canvas_text::TextEditorSlot,
    item: Option<ItemId>,
    anchor_source: Option<AnchorSourceRef>,
    text_press: Option<TextPressRef>,
) -> impl IntoElement {
    use_hook(|| lock(board).set_point_source(anchor_source));
    // Read once: a background swap remounts the surface.
    let backdrop = lock(board)
        .background()
        .viewport_backdrop()
        .unwrap_or_else(|| freya_engine::prelude::Color::from_rgb(250, 250, 248));
    let backdrop = Color::from_argb(backdrop.a(), backdrop.r(), backdrop.g(), backdrop.b());
    // Pen settings and reduced motion reach the board here; the read
    // subscribes, so a change in Settings re-applies them.
    if let Some(settings) = crate::settings::SettingsStore::try_get() {
        let pen = settings.read().pen;
        lock(board).set_beautify_options(beautify::Options {
            writing: pen.beautify_writing,
            shapes: pen.snap_shapes,
            animate: !notin_ui_kit::reduce_motion(),
        });
    }
    // Keyed per mount, so two surfaces of one board (a document open in
    // two panes) each keep their pen-pump entry.
    let id = use_hook(crate::pen_pump::allocate_canvas_surface_id);
    use_drop(move || {
        sismo::scope!("canvas::surface_drop");
        crate::pen_pump::unregister_canvas_surface(id);
    });
    let surface = Surface {
        board: Arc::clone(board),
        origin: use_state(|| (0.0_f32, 0.0_f32)),
        id,
        resting: use_state(|| None),
        item,
        text_press,
    };
    let on = |handler: fn(&Surface, &PointerEventData)| {
        let surface = surface.clone();
        move |e: Event<PointerEventData>| handler(&surface, &e)
    };
    let touch = |handler: fn(&Surface, &TouchEventData)| {
        let surface = surface.clone();
        move |e: Event<TouchEventData>| handler(&surface, &e)
    };
    let leave_board = Arc::clone(board);
    rect()
        .width(Size::fill())
        .height(Size::fill())
        .background(backdrop)
        .on_sized({
            let surface = surface.clone();
            move |e: Event<SizedEventData>| surface.sized(e.area)
        })
        .on_wheel({
            let surface = surface.clone();
            move |e: Event<WheelEventData>| surface.wheel(&e)
        })
        .on_mouse_down({
            let surface = surface.clone();
            move |e: Event<MouseEventData>| surface.mouse_down(&e)
        })
        .on_global_pointer_move(on(Surface::global_move))
        .on_global_pointer_up(on(Surface::global_up))
        .on_touch_start(touch(Surface::touch_start))
        .on_touch_move(touch(Surface::touch_move))
        .on_touch_end(touch(Surface::touch_end))
        .on_touch_cancel(touch(Surface::touch_cancel))
        .on_pointer_move(on(Surface::pointer_move))
        .on_pointer_leave(move |_: Event<PointerEventData>| {
            lock(&leave_board).set_pointer(None);
        })
        // Canvases paint in element-local coordinates, the space pen
        // samples arrive in; text boxes sit between their layers' passes.
        .child(crate::canvas_text::CanvasLayers {
            board: Arc::clone(board),
            editor: text_editor,
            item,
        })
}
