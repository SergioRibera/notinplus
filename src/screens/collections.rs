//! Collections on screen: their page, their cards on Home and how
//! something is added to them.

pub mod add;
pub mod page;
pub mod pick;
pub mod piece;
pub mod prompt;
pub mod relate;

use freya::prelude::*;
use notin_ui_kit::theme::ACCENT_SWATCHES;
use notin_ui_kit::{Icon, tokens};

use crate::library::{ItemId, LibraryData};

/// Drawn over the colour of a collection.
const ON_TILE: Color = Color::from_rgb(0x16, 0x16, 0x1A);

/// The colour of a collection: the one the user gave it, or one of its
/// own that never changes.
#[must_use]
pub fn color_of(data: Option<&LibraryData>, item: ItemId) -> Color {
    data.and_then(|data| data.item(item))
        .and_then(|item| item.color)
        .map_or_else(
            || ACCENT_SWATCHES[usize::from(item.0[0]) % ACCENT_SWATCHES.len()],
            |[r, g, b, a]| Color::from_argb(a, r, g, b),
        )
}

/// The mark of a collection: its colour with the layers on it.
#[must_use]
pub fn tile(color: Color, size: f32) -> Element {
    rect()
        .width(Size::px(size))
        .height(Size::px(size))
        .corner_radius(size * 0.22)
        .background(color)
        .center()
        .child(
            Icon::new(freya::icons::lucide::layers())
                .size(size * 0.55)
                .color(ON_TILE),
        )
        .into_element()
}

/// A square of a collection's colour, for rows.
#[must_use]
pub fn swatch(color: Color) -> Element {
    rect()
        .width(Size::px(16.0))
        .height(Size::px(16.0))
        .corner_radius(tokens::radius::XS)
        .background(color)
        .into_element()
}

/// Make a collection called `name` and hand it to `then`.
#[sismo::function("collections::create")]
pub fn create(name: String, then: impl FnOnce(ItemId) + 'static) {
    crate::state::edit(
        crate::state::LibraryEdit::CreateCollection,
        async move |lib| {
            let item = lib
                .create_item(
                    crate::library::ROOT_FOLDER,
                    crate::library::DocKind::plugin(crate::collections::KIND),
                    &name,
                    None,
                    Vec::new(),
                    crate::library::BackgroundStyle::Blank,
                )
                .await?;
            crate::plugins::content::write(
                item,
                crate::collections::KIND,
                &notin_plugin::Payload::to_bytes(&crate::collections::Collection::default()),
            );
            then(item);
            Ok(())
        },
    );
}
