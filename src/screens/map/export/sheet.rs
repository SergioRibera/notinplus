//! Asking what of a map to export and how, and picking part of it out.

use std::collections::HashSet;
use std::rc::Rc;

use freya::icons::lucide;
use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::{palette, try_theme};
use notin_ui_kit::{
    Button, Group, Icon, ListRow, ModalController, Notice, NoticeTone, Text, TextRole, Trailing,
};

use super::super::scene::{Key as Card, Scene};
use super::super::stage::{Picking, panel};
use super::super::view::Bounds;
use super::{Options, Picture, fields};
use crate::flows::export_as::{Chosen, ExportSheet, Kept};

/// What there is of a map to export.
#[derive(Clone, Debug)]
pub(in crate::screens::map) struct Material {
    /// Name of the file to start with.
    pub(in crate::screens::map) name: String,
    /// The map with nothing chosen.
    pub(in crate::screens::map) whole: Rc<Scene>,
    /// The map as it is on screen, and the part of it there is room for.
    pub(in crate::screens::map) shown: (Rc<Scene>, Bounds),
    /// A chosen card with all it has, its place and its name.
    pub(in crate::screens::map) related: Option<(Rc<Scene>, usize, String)>,
}

/// Picking cards out of a map for its export sheet, while it lasts.
#[derive(Clone, Debug, PartialEq)]
struct Choice {
    picked: Rc<HashSet<Card>>,
    /// The sheet to come back to.
    kept: Kept,
}

/// Whether part of the map is being picked out, and what of it.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::screens::map) struct Choosing(State<Option<Choice>>);

impl std::fmt::Debug for Choosing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Choosing").field(&*self.0.peek()).finish()
    }
}

pub(in crate::screens::map) fn use_area() -> Choosing {
    Choosing(use_state(|| None))
}

impl Choosing {
    /// Whether it is being picked out; subscribes the caller.
    pub(in crate::screens::map) fn is_on(self) -> bool {
        self.0.read().is_some()
    }

    /// The same, without subscribing.
    pub(in crate::screens::map) fn is_on_now(self) -> bool {
        self.0.peek().is_some()
    }

    fn start(self, picked: Rc<HashSet<Card>>, kept: Kept) {
        let mut state = self.0;
        state.set(Some(Choice { picked, kept }));
    }

    /// What the stage needs while it is on; subscribes the caller.
    pub(in crate::screens::map) fn picking(self) -> Option<Picking> {
        let picked = Rc::clone(&self.0.read().as_ref()?.picked);
        let mut state = self.0;
        Some(Picking {
            picked,
            on_pick: EventHandler::new(move |cards| {
                if let Some(choice) = state.write().as_mut() {
                    choice.picked = Rc::new(cards);
                }
            }),
        })
    }

    /// Leave without exporting.
    pub(in crate::screens::map) fn cancel(self) {
        let mut state = self.0;
        state.set_if_modified(None);
    }

    /// Back to the sheet of `from` with what is picked, if anything is.
    pub(in crate::screens::map) fn finish(self, from: impl FnOnce() -> Material) {
        let now = self.0.peek().clone();
        let Some(choice) = now.filter(|choice| !choice.picked.is_empty()) else {
            return;
        };
        self.cancel();
        show(&from(), self, Some(choice));
    }
}

/// Which part of the map goes in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Whole,
    Shown,
    Area,
    Related,
}

/// What each scope would export.
#[derive(Debug)]
struct Pictures {
    whole: Option<Picture>,
    shown: Option<Picture>,
    area: Option<Picture>,
    related: Option<(Picture, String)>,
}

impl Pictures {
    fn of(from: &Material, picked: &HashSet<Card>) -> Self {
        let (scene, seen) = &from.shown;
        Self {
            whole: Picture::whole(from.whole.plain()),
            shown: Picture::part(scene.plain(), seen),
            area: Picture::among(&from.whole, picked),
            related: from.related.as_ref().and_then(|(scene, card, name)| {
                Some((Picture::around(scene, *card)?, name.clone()))
            }),
        }
    }

    fn get(&self, scope: Scope) -> Option<&Picture> {
        match scope {
            Scope::Whole => self.whole.as_ref(),
            Scope::Shown => self.shown.as_ref(),
            Scope::Area => self.area.as_ref(),
            Scope::Related => self.related.as_ref().map(|(picture, _)| picture),
        }
    }
}

/// Ask how to export `from`.
#[sismo::function("map::export_sheet")]
pub(in crate::screens::map) fn open(from: &Material, area: Choosing) {
    show(from, area, None);
}

fn show(from: &Material, area: Choosing, choice: Option<Choice>) {
    let picked = choice.as_ref().map(|choice| Rc::clone(&choice.picked));
    let picked = picked.unwrap_or_default();
    let pictures = Rc::new(Pictures::of(from, &picked));
    let first = if pictures.area.is_some() {
        Scope::Area
    } else {
        Scope::Whole
    };
    let scope = State::create_in_scope(first, ScopeId::ROOT);
    let accent = try_theme().and_then(|theme| theme.appearance().accent);
    let sheet = ExportSheet::new(
        from.name.clone(),
        (lucide::waypoints(), palette().accent),
        fields,
        choice.map(|choice| choice.kept),
    );
    let chosen = sheet.chosen();
    sheet
        .above(Scopes {
            scope,
            pictures: Rc::clone(&pictures),
            picked,
            area,
            chosen: chosen.clone(),
        })
        .below(TooLarge {
            scope,
            pictures: Rc::clone(&pictures),
            chosen,
        })
        .over()
        .open(move |values| {
            let picture = pictures.get(*scope.peek()).cloned();
            let options = Options::of(&values, accent);
            Box::new(move || {
                let picture = picture.ok_or_else(|| tr!("export-nothing"))?;
                let file = picture.render(&options);
                Ok(vec![file.ok_or_else(|| tr!("map-export-failed"))?])
            })
        });
}

/// The parts of the map there are to choose from.
#[derive(Clone)]
struct Scopes {
    scope: State<Scope>,
    pictures: Rc<Pictures>,
    picked: Rc<HashSet<Card>>,
    area: Choosing,
    chosen: Chosen,
}

impl PartialEq for Scopes {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.pictures, &other.pictures)
    }
}

impl Component for Scopes {
    #[sismo::function("map::export_scopes")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let mut scope = self.scope;
        let now = *scope.read();
        let mark = |on: bool| {
            Trailing::Element(
                Icon::new(if on {
                    lucide::circle_check()
                } else {
                    lucide::circle()
                })
                .size(20.0)
                .color(if on { p.accent } else { p.t3 })
                .into_element(),
            )
        };
        let row = |of: Scope, title: String, more: String| {
            ListRow::new(title)
                .subtitle(more)
                .selected(now == of)
                .trailing(mark(now == of))
                .on_press(move |_| scope.set_if_modified(of))
        };
        let cards = |scope: Scope| {
            self.pictures.get(scope).map_or_else(
                String::new,
                |picture| tr!("map-export-cards", "count" => picture.scene.cards.len()),
            )
        };
        let draw = {
            let this = self.clone();
            move || {
                let kept = this.chosen.keep();
                ModalController::get().close();
                this.area.start(Rc::clone(&this.picked), kept);
            }
        };
        let part = if self.pictures.area.is_some() {
            row(
                Scope::Area,
                tr!("map-export-area"),
                tr!("map-export-picked", "count" => self.picked.len()),
            )
            .trailing(Trailing::Element(
                Button::new(tr!("map-export-area-change"))
                    .tonal()
                    .small()
                    .on_press(move |_| draw())
                    .into_element(),
            ))
        } else {
            ListRow::new(tr!("map-export-area"))
                .subtitle(tr!("map-export-area-hint"))
                .chevron()
                .on_press(move |_| draw())
        };
        Group::default()
            .child(row(
                Scope::Whole,
                tr!("map-export-whole"),
                cards(Scope::Whole),
            ))
            .maybe_child(self.pictures.shown.is_some().then(|| {
                row(
                    Scope::Shown,
                    tr!("map-export-shown"),
                    tr!("map-export-shown-hint"),
                )
            }))
            .maybe_child(self.pictures.related.as_ref().map(|(_, name)| {
                row(
                    Scope::Related,
                    tr!("map-export-related", "name" => name.clone()),
                    cards(Scope::Related),
                )
            }))
            .child(part)
    }
}

/// Says when an image would be larger than an image may be.
#[derive(Clone)]
struct TooLarge {
    scope: State<Scope>,
    pictures: Rc<Pictures>,
    chosen: Chosen,
}

impl PartialEq for TooLarge {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.pictures, &other.pictures)
    }
}

impl Component for TooLarge {
    #[sismo::function("map::export_size")]
    fn render(&self) -> impl IntoElement {
        let options = Options::of(&self.chosen.use_values(), None);
        let picture = self.pictures.get(*self.scope.read());
        rect().width(Size::fill()).maybe_child(
            picture
                .and_then(|picture| too_large(picture, &options))
                .map(|words| {
                    Notice::new(NoticeTone::Warning, tr!("map-export-large")).detail(words)
                }),
        )
    }
}

/// What to say about an image of `picture` that does not come out as
/// large as `options` ask for.
pub(super) fn too_large(picture: &Picture, options: &Options) -> Option<String> {
    options.image?;
    let pixels = picture.pixels(options.scale);
    pixels.capped.then(|| {
        tr!(
            "map-export-large-detail",
            "width" => pixels.width,
            "height" => pixels.height,
        )
    })
}

/// How to pick part of the map out, and what to do with it.
#[derive(Clone, PartialEq)]
pub(in crate::screens::map) struct AreaBar {
    pub(in crate::screens::map) area: Choosing,
    pub(in crate::screens::map) compact: bool,
    pub(in crate::screens::map) on_done: EventHandler<()>,
}

impl std::fmt::Debug for AreaBar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AreaBar").finish_non_exhaustive()
    }
}

impl Component for AreaBar {
    #[sismo::function("map::export_area_bar")]
    fn render(&self) -> impl IntoElement {
        let picked = self.area.0.read().as_ref().map_or(0, |c| c.picked.len());
        let (area, done) = (self.area, self.on_done.clone());
        let words = if picked == 0 {
            tr!("map-export-area-how")
        } else {
            tr!("map-export-picked", "count" => picked)
        };
        let hint = Text::new(words).role(TextRole::Body);
        let buttons = rect()
            .horizontal()
            .spacing(8.0)
            .child(
                Button::new(tr!("common-cancel"))
                    .ghost()
                    .on_press(move |_| area.cancel()),
            )
            .child(
                Button::new(tr!("map-export-area-use"))
                    .primary()
                    .enabled(picked > 0)
                    .on_press(move |_| done.call(())),
            );
        let bar = panel().cross_align(Alignment::Center);
        if self.compact {
            bar.width(Size::fill())
                .padding(12.0)
                .spacing(10.0)
                .child(hint)
                .child(buttons)
        } else {
            bar.horizontal()
                .padding((10.0, 10.0, 10.0, 18.0))
                .spacing(20.0)
                .child(hint)
                .child(buttons)
        }
    }
}
