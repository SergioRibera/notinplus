//! Following a reference to a point or a zone, from the press to the view
//! the canvas ends up with.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::*;
use crate::app::CanvasMount;
use crate::canvas::{Viewport, lock};
use crate::library::{PaneId, SplitOrientation, SplitSide, TabTarget, ViewSlot, WorkspaceId};
use crate::prefs::{DocView, ViewKey};

/// The active mesa is one for the whole library: one test at a time.
static DESK: Mutex<()> = Mutex::new(());

/// Where the canvas was left the last time: far from every place.
const LEFT_AT: Viewport = Viewport {
    tx: -900.0,
    ty: -700.0,
    scale: 0.4,
};

/// A note and an empty pane beside it, on the real screens.
pub(super) struct Desk {
    pub(super) runner: TestingRunner,
    pub(super) mesa: WorkspaceId,
    pub(super) note: PaneId,
    pub(super) beside: PaneId,
    _alone: MutexGuard<'static, ()>,
}

pub(super) fn body() -> Element {
    let data = crate::state::LibraryView::get().data();
    rect()
        .expanded()
        .child(super::super::mesa_view(
            data.and_then(|data| data.active_workspace()),
        ))
        .child(notin_ui_kit::ToastHost::new(0.0))
        .into_element()
}

/// A note of its own that says `text`: one open before keeps what it had.
pub(super) fn written_note(text: &str) -> ItemId {
    let handle = scratch::enter();
    let page = pollster::block_on(async {
        let mut lib = handle.lock().await;
        lib.create_item(
            ROOT_FOLDER,
            DocKind::plugin(notin_notes::kind::KIND),
            "Apuntes",
            None,
            Vec::new(),
            BackgroundStyle::Grid,
        )
        .await
        .expect("a note")
    });
    crate::plugins::content::write(
        page,
        notin_notes::kind::KIND,
        &notin_notes::kind::NoteContent::encode(text),
    );
    page
}

impl Desk {
    pub(super) fn new(size: (f32, f32), text: &str) -> Self {
        cited();
        Self::showing(size, written_note(text), None)
    }

    /// `page` and, beside it, `other` or an empty pane.
    pub(super) fn showing(size: (f32, f32), page: ItemId, other: Option<ItemId>) -> Self {
        Self::under(size, page, other, body)
    }

    /// As [`Self::showing`], with the screens `body` puts around.
    pub(super) fn under(
        size: (f32, f32),
        page: ItemId,
        other: Option<ItemId>,
        body: fn() -> Element,
    ) -> Self {
        let alone = DESK.lock().unwrap_or_else(PoisonError::into_inner);
        let handle = scratch::enter();
        let (mesa, note, beside) = pollster::block_on(async {
            let mut lib = handle.lock().await;
            let mesa = lib.create_workspace("", None).await.expect("a mesa");
            lib.set_active_workspace(Some(mesa)).await.expect("active");
            let note = lib.workspace(mesa).expect("made").layout.leaves()[0].id;
            lib.add_tab(mesa, note, TabTarget::Item(page))
                .await
                .expect("the note");
            let beside = lib
                .split_workspace_pane(mesa, note, SplitOrientation::Horizontal, SplitSide::Second)
                .await
                .expect("split");
            if let Some(other) = other {
                lib.add_tab(mesa, beside, TabTarget::Item(other))
                    .await
                    .expect("the other");
            }
            lib.focus_workspace_pane(mesa, Some(note))
                .await
                .expect("focused");
            (mesa, note, beside)
        });
        let app = super::super::shell_over(
            crate::state::use_library_root,
            body,
            size,
            notin_ui_kit::Gutters::default(),
        );
        let (runner, ()) = TestingRunner::new(app, size.into(), |_| (), 1.0);
        let mut desk = Self {
            runner,
            mesa,
            note,
            beside,
            _alone: alone,
        };
        desk.runner.run_in(|| {
            GlobalContexts::get().insert_context(freya::clipboard::Clipboard::create(None));
            // What is opened lands on the mesa on screen.
            let _ = crate::app::global_router().push(crate::route::Route::Space { id: mesa });
        });
        desk.settle();
        desk
    }

    pub(super) fn settle(&mut self) {
        self.runner.poll_n(Duration::from_millis(20), 8);
        self.runner.sync_and_update();
        self.runner.render_to_surface();
    }

    pub(super) fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let since = Instant::now();
        while !done(self) {
            if since.elapsed() > Duration::from_secs(20) {
                self.runner.render_to_file(out("desk-waiting"));
                panic!("waiting: {what}");
            }
            std::thread::sleep(Duration::from_millis(10));
            self.settle();
        }
    }

    fn mount(&self, pane: PaneId) -> CanvasMount {
        CanvasMount::Item {
            id: cited().canvas,
            slot: Some(self.slot(pane)),
        }
    }

    pub(super) const fn slot(&self, pane: PaneId) -> ViewSlot {
        ViewSlot {
            workspace: self.mesa,
            pane,
        }
    }

    /// The canvas was left at [`LEFT_AT`] in `pane`.
    fn left(&self, pane: PaneId) {
        crate::prefs::save_view(
            ViewKey {
                item: cited().canvas,
                slot: Some(self.slot(pane)),
            },
            DocView::from_viewport(LEFT_AT, None),
        )
        .expect("saved");
    }

    pub(super) fn key(&mut self, key: &Key, modifiers: Modifiers) {
        for name in [KeyboardEventName::KeyDown, KeyboardEventName::KeyUp] {
            self.runner.send_event(PlatformEvent::Keyboard {
                name,
                key: key.clone(),
                code: Code::Unidentified,
                modifiers,
            });
            self.runner.sync_and_update();
        }
        self.settle();
    }

    pub(super) fn write(&mut self, text: &str) {
        for letter in text.chars() {
            self.key(&Key::Character(letter.to_string()), Modifiers::empty());
        }
    }

    pub(super) fn find(&self, text: &str) -> Option<(f64, f64)> {
        self.runner
            .find(|node, element| {
                Label::try_downcast(element)
                    .filter(|label| label.text.contains(text))
                    .map(|_| node.layout().area.center())
            })
            .map(|at| (f64::from(at.x), f64::from(at.y)))
    }

    pub(super) fn press(&mut self, text: &str) {
        self.until(text, |desk| desk.find(text).is_some());
        let at = self.find(text).expect("shown");
        self.runner.click_cursor(at);
        self.settle();
    }

    /// Whether the canvas in `pane` shows `place` in its middle, whole,
    /// and says so.
    fn shows(&self, pane: PaneId, place: BookmarkId) -> bool {
        let Some(board) = crate::active_boards::get(self.mount(pane)) else {
            return false;
        };
        let board = lock(&board);
        let Some(there) = board.view_on_place(place) else {
            return false;
        };
        let here = board.viewport();
        (here.tx - there.tx).abs() < 1.0
            && (here.ty - there.ty).abs() < 1.0
            && (here.scale - there.scale).abs() < 0.01
            && (board.doc().zone(place).is_some() || board.doc().bookmark(place).is_some())
    }

    fn arrives(&mut self, pane: PaneId, place: BookmarkId) {
        self.until("the place in the middle", |desk| desk.shows(pane, place));
        let board = crate::active_boards::get(self.mount(pane)).expect("open");
        assert_eq!(lock(&board).arrived(), Some(place), "it says which one");
        // And it stays there.
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(10));
            self.settle();
        }
        assert!(self.shows(pane, place), "nothing takes the view away");
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let mut lib = library_beside(&mut self.runner);
        pollster::block_on(lib.set_active_workspace(None)).ok();
        drop(lib);
        self.runner.run_in(|| {
            let _ = crate::app::global_router().push(crate::route::Route::Home);
        });
    }
}

fn written() -> String {
    let c = *cited();
    format!(
        "Primero {} y luego {}.",
        chip(c.zone, "Lado"),
        chip(c.point, "Entra")
    )
}

pub(super) const SIZES: [(f32, f32); 3] = [(1440.0, 860.0), (820.0, 1180.0), PHONE];

#[test]
fn a_chip_opens_its_canvas_at_the_place() {
    let c = *cited();
    let (zone, point) = (
        ("Lado de alta presión", c.zone),
        ("Entra la turbina", c.point),
    );
    let [desktop, tablet, phone] = SIZES;
    for (size, (name, place), left) in [
        (desktop, zone, false),
        (desktop, point, true),
        (tablet, zone, true),
        (phone, point, false),
        (phone, zone, true),
    ] {
        let mut desk = Desk::new(size, &written());
        let beside = desk.beside;
        if left {
            desk.left(beside);
        }
        desk.press(name);
        desk.arrives(beside, place);
    }
}

/// Something else uses the library all the time: every look at it waits.
fn while_busy(run: impl FnOnce()) {
    let done = AtomicBool::new(false);
    let handle = scratch::enter();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::Acquire) {
                let held = pollster::block_on(handle.lock());
                std::thread::sleep(Duration::from_millis(250));
                drop(held);
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        let _finished = Finished(&done);
        run();
    });
}

struct Finished<'a>(&'a AtomicBool);

impl Drop for Finished<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

#[test]
fn a_canvas_that_takes_long_to_open_still_goes_to_the_place() {
    let c = *cited();
    for (name, place) in [
        ("Lado de alta presión", c.zone),
        ("Entra la turbina", c.point),
    ] {
        let mut desk = Desk::new(SIZES[0], &written());
        let beside = desk.beside;
        desk.left(beside);
        while_busy(|| {
            desk.press(name);
            desk.arrives(beside, place);
        });
    }
}

#[test]
fn an_open_canvas_moves_to_the_place() {
    let c = *cited();
    let mut desk = Desk::new(SIZES[0], &written());
    let beside = desk.beside;
    desk.press("Entra la turbina");
    desk.arrives(beside, c.point);
    let board = crate::active_boards::get(desk.mount(beside)).expect("open");
    lock(&board).set_places_hidden(true);
    drop(board);
    desk.press("Lado de alta presión");
    desk.arrives(beside, c.zone);
    let board = crate::active_boards::get(desk.mount(beside)).expect("open");
    assert!(!lock(&board).places_hidden(), "hidden ones come back");
}

#[test]
fn a_canvas_behind_another_tab_comes_forward_at_the_place() {
    let c = *cited();
    let mut desk = Desk::new(SIZES[0], &written());
    let note = desk.note;
    desk.left(note);
    let mut lib = library_beside(&mut desk.runner);
    pollster::block_on(async {
        lib.add_tab(desk.mesa, note, TabTarget::Item(c.canvas))
            .await
            .expect("a tab");
        lib.focus_pane_tab(desk.mesa, note, 0).await.expect("shown");
    });
    drop(lib);
    crate::space::notify_changed();
    desk.settle();
    desk.press("Lado de alta presión");
    desk.arrives(note, c.zone);
}

#[test]
fn a_live_crop_a_search_result_and_an_old_link_lead_to_the_place_too() {
    let c = *cited();
    let mut desk = Desk::new(SIZES[0], "x");
    let crop = desk
        .runner
        .run_in(|| crate::cite::CiteForm::Live.markdown(&link(c.zone)))
        .expect("a live crop");
    drop(desk);
    desk = Desk::new(SIZES[0], &crop);
    let beside = desk.beside;
    desk.press("Lado de alta presión");
    desk.arrives(beside, c.zone);
    // As the search, the panel and the collections do.
    desk.runner.run_in(|| {
        crate::plugins::navigate::open(&link(c.point), notin_plugin::services::Placement::Here);
    });
    desk.arrives(beside, c.point);
    // As links written before places belonged to their canvas.
    desk.runner.run_in(|| {
        crate::plugins::navigate::open(
            &SourceRef::Canvas {
                bookmark: notin_plugin::ids::BookmarkId(c.zone.0),
            },
            notin_plugin::services::Placement::Beside,
        );
    });
    desk.arrives(beside, c.zone);
    desk.runner.render_to_file(out("visit-arrived"));
}
