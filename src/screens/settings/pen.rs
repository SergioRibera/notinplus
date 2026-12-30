//! Settings › Pen.

use freya::prelude::*;
use notin_ui_kit::{Group, ListRow, Section, Segmented, Trailing};

use notin_i18n::tr;

use super::brushes::NewDocumentBrushes;
use super::find::Setting;
use super::nav::{BRUSHES, Nav, Subpage, spot, stays_here};
use crate::settings::{FingerDraw, PenDoubleTap, PenSettings, SettingsStore};

/// The Pen section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Pen;

/// Which of `all` is `now`.
fn index_of<T: PartialEq>(all: &[T], now: &T) -> usize {
    all.iter().position(|one| one == now).unwrap_or(0)
}

/// A switch that changes one of the pen settings.
fn switch(on: bool, change: fn(&mut PenSettings, bool)) -> Trailing {
    Trailing::Switch {
        on,
        on_toggle: EventHandler::new(move |on| {
            SettingsStore::get().update(|s| change(&mut s.pen, on));
        }),
    }
}

#[sismo::function("settings::pen_drawing")]
fn drawing(pen: &PenSettings) -> Group {
    Group::default()
        .divided()
        .child(spot(
            Setting::Finger,
            ListRow::new(tr!("settings-pen-finger"))
                .subtitle(tr!("settings-pen-finger-hint"))
                .explained()
                .choice(
                    Segmented::new(
                        FingerDraw::ALL.map(FingerDraw::label),
                        index_of(&FingerDraw::ALL, &pen.finger_draws),
                    )
                    .on_select(|i: usize| {
                        SettingsStore::get().update(|s| s.pen.finger_draws = FingerDraw::ALL[i]);
                    }),
                ),
        ))
        .child(spot(
            Setting::Palm,
            ListRow::new(tr!("settings-pen-palm"))
                .subtitle(tr!("settings-pen-palm-hint"))
                .trailing(switch(pen.palm_rejection, |pen, on| {
                    pen.palm_rejection = on;
                })),
        ))
        .child(spot(
            Setting::DoubleTap,
            ListRow::new(tr!("settings-pen-double-tap"))
                .subtitle(tr!("settings-pen-double-tap-hint"))
                .explained()
                .choice(
                    Segmented::new(
                        PenDoubleTap::ALL.map(PenDoubleTap::label),
                        index_of(&PenDoubleTap::ALL, &pen.double_tap),
                    )
                    .on_select(|i: usize| {
                        SettingsStore::get().update(|s| s.pen.double_tap = PenDoubleTap::ALL[i]);
                    }),
                ),
        ))
}

#[sismo::function("settings::pen_writing")]
fn writing(pen: &PenSettings) -> Group {
    Group::default()
        .divided()
        .child(spot(
            Setting::Beautify,
            ListRow::new(tr!("settings-pen-beautify"))
                .subtitle(tr!("settings-pen-beautify-hint"))
                .trailing(switch(pen.beautify_writing, |pen, on| {
                    pen.beautify_writing = on;
                })),
        ))
        .child(spot(
            Setting::SnapShapes,
            ListRow::new(tr!("settings-pen-snap-shapes"))
                .subtitle(tr!("settings-pen-snap-shapes-hint"))
                .trailing(switch(pen.snap_shapes, |pen, on| pen.snap_shapes = on)),
        ))
}

impl Component for Pen {
    #[sismo::function("settings::pen")]
    fn render(&self) -> impl IntoElement {
        let nav = Nav::get();
        if nav
            .sub
            .read()
            .as_ref()
            .is_some_and(|page| page.key == BRUSHES)
        {
            return NewDocumentBrushes.into_element();
        }
        let pen = SettingsStore::get().read().pen;
        rect()
            .width(Size::fill())
            .spacing(24.0)
            .child(Section::new(tr!("settings-pen-drawing")).child(drawing(&pen)))
            .child(Section::new(tr!("settings-pen-writing")).child(writing(&pen)))
            .child(
                Section::new(tr!("settings-pen-new-documents")).child(
                    Group::default().child(spot(
                        Setting::Brushes,
                        stays_here(
                            ListRow::new(tr!("settings-brushes"))
                                .subtitle(tr!("settings-brushes-row-hint")),
                        )
                        .explained()
                        .chevron()
                        .on_press(move |_| nav.enter(Subpage::brushes())),
                    )),
                ),
            )
            .into_element()
    }
}
