//! Live quotes of places that are drawn, not written: a card with the part
//! of the canvas as it is now and its name under it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use freya::prelude::*;
use freya_markdown_editor::EditorTheme;
use notin_i18n::tr;
use notin_plugin::bookmark::SourceRef;
use notin_plugin::services::Placement;
use notin_ui_kit::theme::palette;

use super::CloseOnNavigate;
use super::snapshot::{self, Unpictured};
use crate::broken::menu::{Link, named};
use crate::broken::{self, Home, Standing};
use crate::library::{ItemId, bodies};
use crate::references;
use crate::state::LibraryView;

/// Shortest pause between two pictures of the same place.
const PAUSE: Duration = Duration::from_millis(900);
/// Pictures kept for quotes that scroll out of view and back.
const KEPT: usize = 24;
/// Tallest a picture gets.
const MAX_HEIGHT: f32 = 420.0;
/// Around the picture.
const PAD: f32 = 10.0;

/// When a picture was taken: another one is worth taking only once this
/// differs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Stamp {
    ink: Option<SystemTime>,
    len: u64,
    /// The paper and the rest of what the library knows of the document.
    item: u64,
}

impl Stamp {
    fn of(item: ItemId) -> Self {
        let ink = std::fs::metadata(bodies::doc_path(item)).ok();
        let mut hasher = DefaultHasher::new();
        if let Some(found) = LibraryView::try_get()
            .and_then(|view| view.peek_data())
            .and_then(|data| data.item(item).cloned())
        {
            found.color.hash(&mut hasher);
            format!("{:?}", found.background).hash(&mut hasher);
        }
        Self {
            ink: ink.as_ref().and_then(|meta| meta.modified().ok()),
            len: ink.map_or(0, |meta| meta.len()),
            item: hasher.finish(),
        }
    }
}

/// A place as it looked at `stamp`.
#[derive(Debug, PartialEq)]
struct Picture {
    key: u64,
    png: Bytes,
    /// Height over width.
    ratio: f32,
}

#[derive(Clone, Debug, PartialEq)]
enum Crop {
    Loading,
    Shown(Rc<Picture>),
    Missing,
}

thread_local! {
    static PICTURES: RefCell<HashMap<String, (Stamp, Rc<Picture>)>> =
        RefCell::new(HashMap::new());
}

fn kept(target: &SourceRef) -> Option<(Stamp, Rc<Picture>)> {
    PICTURES.with_borrow(|kept| kept.get(&target.to_url()).cloned())
}

fn keep(target: &SourceRef, stamp: Stamp, picture: &Rc<Picture>) {
    let url = target.to_url();
    PICTURES.with_borrow_mut(|kept| {
        if kept.len() >= KEPT && !kept.contains_key(&url) {
            kept.clear();
        }
        kept.insert(url, (stamp, Rc::clone(picture)));
    });
}

/// Take the picture of `target`.
async fn take(target: &SourceRef) -> Result<Rc<Picture>, Unpictured> {
    let taken = snapshot::pictures(target)
        .await?
        .into_iter()
        .next()
        .ok_or(Unpictured::Empty)?;
    let mut hasher = DefaultHasher::new();
    taken.png.hash(&mut hasher);
    #[expect(clippy::cast_precision_loss, reason = "pixel sizes")]
    let ratio = taken.height as f32 / taken.width.max(1) as f32;
    Ok(Rc::new(Picture {
        key: hasher.finish(),
        png: Bytes::from(taken.png),
        ratio,
    }))
}

/// The picture of `target`, taken again when its document changes. The task
/// ends with the component.
fn use_crop(target: &SourceRef) -> State<Crop> {
    let target = target.clone();
    let start = kept(&target);
    let mut crop = use_state(|| {
        start.as_ref().map_or(Crop::Loading, |(_, picture)| {
            Crop::Shown(Rc::clone(picture))
        })
    });
    use_hook(move || {
        let Some(item) = crate::collections::live::document_of(&target) else {
            crop.set(Crop::Missing);
            return;
        };
        let changes = crate::plugins::content::changes().listen();
        let mut taken = start.map(|(stamp, _)| stamp);
        spawn(async move {
            loop {
                let stamp = Stamp::of(item);
                if taken != Some(stamp) {
                    let now = take(&target).await.map_or(Crop::Missing, |picture| {
                        keep(&target, stamp, &picture);
                        Crop::Shown(picture)
                    });
                    taken = Some(stamp);
                    crop.set_if_modified(now);
                    async_io::Timer::after(PAUSE).await;
                }
                if changes.recv_async().await.is_err() {
                    return;
                }
                changes.drain().for_each(drop);
            }
        });
    });
    crop
}

/// The card of a pictured place.
#[derive(Clone, PartialEq)]
pub(crate) struct LiveCrop {
    pub(crate) target: SourceRef,
    /// Its name as written when inserted.
    pub(crate) label: String,
    pub(crate) theme: EditorTheme,
    /// Where its link can be changed.
    pub(crate) home: Option<Home>,
}

impl Component for LiveCrop {
    #[sismo::function("editor::live_crop")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        // Names and colours change without the drawing.
        crate::pulse::use_pulse(crate::plugins::content::changes());
        let crop = use_crop(&self.target);
        let mut width = use_state(|| 0.0_f32);
        let data = LibraryView::get().data();
        let shown = references::display(&self.target, data.as_deref());
        let px = |length: f32| length * self.theme.zoom;
        let gone = shown.broken;
        let (canvas, paper) = crate::collections::live::document_of(&self.target)
            .and_then(|item| {
                data.as_ref()?
                    .item(item)
                    .map(|item| (item.name.clone(), item.color))
            })
            .unzip();
        let [r, g, b, a] = paper
            .flatten()
            .unwrap_or(crate::plugins::builtin::canvas::UNTINTED_PAPER);
        let paper = Color::from_argb(a, r, g, b);
        let target = self.target.clone();
        let picture = match &*crop.read() {
            _ if gone => None,
            Crop::Missing => None,
            Crop::Loading => Some(
                rect()
                    .width(Size::fill())
                    .height(Size::px(px(160.0)))
                    .into_element(),
            ),
            Crop::Shown(picture) => {
                let room = PAD.mul_add(-2.0 * self.theme.zoom, *width.read()).max(1.0);
                let height = (room * picture.ratio).min(px(MAX_HEIGHT));
                Some(
                    rect()
                        .width(Size::fill())
                        .height(Size::px(height.max(1.0)))
                        .cross_align(Alignment::Center)
                        .overflow(Overflow::Clip)
                        .corner_radius(px(5.0))
                        .background(paper)
                        .child(
                            ImageViewer::new((picture.key, picture.png.clone()))
                                .width(Size::px(height / picture.ratio.max(f32::EPSILON)))
                                .height(Size::px(height)),
                        )
                        .into_element(),
                )
            }
        };
        let standing = if gone || shown.deleted {
            broken::standing(&self.target, data.as_deref())
        } else {
            Standing::Fine
        };
        let name = if gone && !self.label.is_empty() {
            self.label.clone()
        } else {
            shown.label.clone()
        };
        let link = (standing != Standing::Fine).then(|| Link {
            home: self.home.clone(),
            target: self.target.clone(),
            label: name.clone(),
            standing,
        });
        let name = named(&name, standing);
        rect()
            .width(Size::fill())
            .corner_radius(px(10.0))
            .overflow(Overflow::Clip)
            .background(p.s2)
            .border(
                Border::new()
                    .width(px(1.0))
                    .alignment(BorderAlignment::Inner)
                    .fill(p.line_strong),
            )
            .a11y_role(AccessibilityRole::Link)
            .a11y_alt(name.clone())
            .cursor(CursorIcon::Pointer)
            .on_sized(move |e: Event<SizedEventData>| width.set_if_modified(e.area.width()))
            .on_press(move |event: Event<PressEventData>| {
                event.stop_propagation();
                if let Some(link) = link.clone() {
                    link.open(notin_ui_kit::press_anchor(&event));
                    return;
                }
                crate::plugins::navigate::open(&target, Placement::Preferred);
                if let Some(close) = try_consume_context::<CloseOnNavigate>() {
                    (close.0)();
                }
            })
            .maybe_child(picture.map(|picture| {
                rect()
                    .width(Size::fill())
                    .padding((px(PAD), px(PAD), 0.0, px(PAD)))
                    .child(picture)
            }))
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::Center)
                    .padding((px(9.0), px(12.0)))
                    .spacing(px(8.0))
                    .child(
                        SvgViewer::new(shown.icon)
                            .color(if gone { p.t3 } else { shown.color.resolve(&p) })
                            .width(Size::px(px(15.0)))
                            .height(Size::px(px(15.0))),
                    )
                    .child(
                        label()
                            .max_width(Size::flex(1.0))
                            .color(if gone { p.t3 } else { p.t1 })
                            .font_size(px(13.5))
                            .font_weight(FontWeight::BOLD)
                            .max_lines(1)
                            .text_overflow(TextOverflow::Ellipsis)
                            .text(name),
                    )
                    .maybe_child(canvas.map(|canvas| {
                        label()
                            .color(p.t3)
                            .font_size(px(12.5))
                            .max_lines(1)
                            .text(canvas)
                    })),
            )
            .maybe_child((!gone && *crop.read() == Crop::Missing).then(|| {
                rect().padding((0.0, px(12.0), px(10.0), px(12.0))).child(
                    label()
                        .color(p.t3)
                        .font_size(px(12.5))
                        .text(tr!("editor-crop-missing")),
                )
            }))
    }
}
