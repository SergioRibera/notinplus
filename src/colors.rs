//! Choosing colours: the picker of texts, highlights and ink, and the
//! colours adjusted lately, which follow the person between devices.

use std::rc::Rc;

use freya::prelude::*;
use freya_markdown_editor::prelude::Rgba;
use freya_markdown_editor::{ColorChooser, ColorRequest, ColorUse};
use notin_i18n::tr;
use notin_ui_kit::theme::ThemeKind;
use notin_ui_kit::{ColorPicker, ContrastCheck, FirstColor, Popover, RecentColors, palette};

use crate::settings::stored;

/// The colours adjusted lately, as stored.
pub(crate) fn recent() -> Vec<Color> {
    stored::recent_colors()
        .into_iter()
        .map(|[r, g, b]| Color::from_rgb(r, g, b))
        .collect()
}

/// Share the colours adjusted lately with every picker. A hook.
pub(crate) fn use_recent_root() -> RecentColors {
    RecentColors::use_root(recent, |colors| {
        stored::save_recent_colors(colors.iter().map(|c| [c.r(), c.g(), c.b()]).collect());
    })
}

/// What a note is read on: people open it in either theme, also those it
/// is shared with.
pub(crate) fn note_checks(purpose: ColorUse) -> Vec<ContrastCheck> {
    [
        (ThemeKind::Dia, tr!("colors-hard-to-read-light")),
        (ThemeKind::Noche, tr!("colors-hard-to-read-dark")),
    ]
    .into_iter()
    .map(|(kind, warning)| {
        let theme = kind.base();
        let against = match purpose {
            ColorUse::Text => theme.bg,
            ColorUse::Background => theme.t1,
        };
        ContrastCheck::new(against, warning)
    })
    .collect()
}

/// What ink and text of a canvas are read on.
pub(crate) fn paper_check(paper: Option<[u8; 4]>) -> Vec<ContrastCheck> {
    paper
        .map(|[r, g, b, _]| {
            ContrastCheck::new(Color::from_rgb(r, g, b), tr!("colors-hard-to-read-paper"))
        })
        .into_iter()
        .collect()
}

/// The colours texts offer.
pub(crate) fn text_colors() -> Vec<Color> {
    crate::editor::theme(&palette())
        .palette
        .into_iter()
        .map(Color::from)
        .collect()
}

pub(crate) fn rgba(color: Color) -> Rgba {
    Rgba::new(color.r(), color.g(), color.b(), color.a())
}

/// Any colour for a highlight: `on_color` gets it when it rests, since
/// each one is stored with the document.
pub(crate) fn open_highlight(on_color: Rc<dyn Fn(Option<[u8; 3]>)>, at: Area) {
    let settled = Rc::clone(&on_color);
    let bytes = |c: Color| [c.r(), c.g(), c.b()];
    let picker = ColorPicker::new(palette().highlighters.to_vec(), None)
        .only_adjust()
        .on_pick(move |color| {
            notin_ui_kit::ModalController::get().close();
            on_color(color.map(bytes));
        })
        .on_settle(move |color| settled(Some(bytes(color))));
    open(picker, at);
}

/// What the formatting bars of notes show to choose a colour.
#[must_use]
pub fn chooser() -> ColorChooser {
    thread_local! {
        static CHOOSER: ColorChooser = ColorChooser::new(note_picker);
    }
    CHOOSER.with(Clone::clone)
}

/// Show `picker` hanging from `at`; from the bottom on phones.
pub(crate) fn open(picker: ColorPicker, at: Area) {
    Popover::new(at, rect().padding(12.0).child(picker))
        .width(ColorPicker::WIDTH + 24.0)
        .estimated_height(120.0)
        .sheet_title(tr!("colors-title"))
        .open();
}

#[sismo::function("colors::note_picker")]
fn note_picker(request: ColorRequest) -> Element {
    let first = match request.purpose {
        ColorUse::Text => FirstColor {
            label: tr!("colors-default").into(),
            color: Some(palette().t1),
        },
        ColorUse::Background => FirstColor {
            label: tr!("colors-none").into(),
            color: None,
        },
    };
    let (picked, adjusted) = (request.clone(), request.clone());
    let picker = ColorPicker::new(text_colors(), request.current.map(Color::from))
        .first(first)
        .checks(note_checks(request.purpose))
        .on_pick(move |color| picked.pick(color.map(rgba)))
        .on_adjust(move |color| adjusted.adjust(rgba(color)));
    let picker = match request.width {
        Some(width) => picker.width(width),
        None => picker,
    };
    let picker = if request.only_adjust {
        picker.only_adjust().codeless()
    } else {
        picker
    };
    picker.on_end(move || request.end()).into_element()
}
