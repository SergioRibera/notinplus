//! A piece on the page of its collection: what it says now, where it
//! comes from and why it was kept.

use freya::prelude::*;
use notin_i18n::tr;
use notin_plugin::bookmark::SourceRef;
use notin_plugin::services::Placement;
use notin_ui_kit::theme::{Palette, palette};
use notin_ui_kit::{
    Action, ActionEntry, Icon, IconButton, Tag, Text, TextRole, Toast, Toasts, press_point, tokens,
    use_press_gesture,
};

use super::pick::{self, Place};
use super::prompt::Prompt;
use crate::collections::live::{self, Shown, Standing};
use crate::collections::{self, CollectionAnchor, Piece, TopicId};
use crate::library::ItemId;
use crate::state::LibraryView;

/// Lines of text a card shows.
const TEXT_LINES: usize = 5;

/// What a piece was taken as, for the filters of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// Some text of a document.
    Highlight,
    Bookmark,
    /// A part of a note.
    Note,
    /// A whole document.
    Document,
}

impl Taken {
    pub const ALL: [Self; 4] = [Self::Highlight, Self::Bookmark, Self::Note, Self::Document];

    #[must_use]
    pub fn of(piece: &Piece) -> Self {
        match &piece.source {
            SourceRef::Canvas { .. } => Self::Bookmark,
            SourceRef::External { .. } => Self::Document,
            source if crate::references::place_of(source).is_some() => Self::Bookmark,
            source if live::is_whole(source) => Self::Document,
            SourceRef::Plugin { plugin_id, .. } if plugin_id == notin_notes::kind::KIND => {
                if piece.color.is_some() {
                    Self::Highlight
                } else {
                    Self::Note
                }
            }
            SourceRef::Plugin { .. } => Self::Highlight,
        }
    }

    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Highlight => tr!("collections-filter-highlights"),
            Self::Bookmark => tr!("collections-filter-bookmarks"),
            Self::Note => tr!("collections-filter-notes"),
            Self::Document => tr!("collections-filter-documents"),
        }
    }
}

/// One piece.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PieceCard {
    pub item: ItemId,
    pub piece: Piece,
    /// Drawn as the one a reference just opened.
    pub lit: bool,
    pub can_edit: bool,
}

/// The move of `piece` to another topic, one row each.
fn topics_menu(item: ItemId, piece: &Piece) -> Vec<ActionEntry> {
    let held = collections::get(item);
    let now = held.topic_of(piece);
    let id = piece.id;
    let row = move |label: String, topic: Option<TopicId>| {
        ActionEntry::Item(
            Action::closing(label, move || {
                collections::edit(item, |c| {
                    if let Some(piece) = c.piece_mut(id) {
                        piece.topic = topic;
                    }
                });
            })
            .checked(topic == now),
        )
    };
    let mut entries = vec![row(tr!("collections-no-topic"), None)];
    entries.extend(
        held.topics
            .iter()
            .map(|topic| row(topic.name.clone(), Some(topic.id))),
    );
    entries.push(ActionEntry::Divider);
    entries.push(ActionEntry::Item(
        Action::closing(tr!("collections-new-topic"), move || {
            super::page::name_topic(None, move |name| {
                collections::edit(item, |c| {
                    let topic = c.topic_named(&name, crate::format::now());
                    if let Some(piece) = c.piece_mut(id) {
                        piece.topic = Some(topic);
                    }
                });
            });
        })
        .icon(freya::icons::lucide::plus()),
    ));
    entries
}

impl PieceCard {
    #[sismo::function("collections::remove_piece")]
    fn remove(item: ItemId, piece: &Piece) {
        let id = piece.id;
        if !collections::edit(item, |c| c.pieces.retain(|p| p.id != id)) {
            return;
        }
        let piece = piece.clone();
        Toasts::get().show(Toast::new(tr!("collections-removed")).action(
            tr!("flows-undo"),
            move |()| {
                let piece = piece.clone();
                collections::edit(item, |c| {
                    c.add(piece);
                });
            },
        ));
    }

    /// Another place for a piece that lost its own.
    fn relink(&self) -> Option<ActionEntry> {
        let data = LibraryView::get().peek_data();
        let shown = live::show(&self.piece, data.as_deref());
        if shown.standing == Standing::Current {
            return None;
        }
        let link = crate::broken::menu::Link {
            home: Some(crate::broken::Home::Collection(self.item)),
            target: self.piece.source.clone(),
            label: live::plain(&shown.text),
            standing: crate::broken::standing(&self.piece.source, data.as_deref()),
        };
        Some(ActionEntry::Item(
            Action::closing(tr!("broken-relink"), move || link.clone().choose())
                .icon(freya::icons::lucide::link_2()),
        ))
    }

    /// Everything that can be done with the piece.
    #[expect(clippy::too_many_lines, reason = "one flat list of menu entries")]
    fn menu(&self, at: CursorPoint) {
        use freya::icons::lucide;
        let (item, piece) = (self.item, self.piece.clone());
        let source = piece.source.clone();
        let mut entries = vec![
            ActionEntry::Item(
                Action::closing(tr!("common-open"), {
                    let source = source.clone();
                    move || crate::plugins::navigate::open(&source, Placement::Here)
                })
                .icon(lucide::arrow_up_right()),
            ),
            ActionEntry::Item(
                Action::closing(tr!("collections-open-beside"), {
                    let source = source.clone();
                    move || crate::plugins::navigate::open(&source, Placement::Beside)
                })
                .icon(lucide::columns_2()),
            ),
            ActionEntry::Item(
                Action::closing(tr!("collections-cite"), {
                    let target = collections::reference(item, CollectionAnchor::Piece(piece.id));
                    move || {
                        let target = target.clone();
                        spawn_in_window(async move {
                            crate::cite::open(target, Area::new(at.to_f32(), Size2D::zero()));
                        });
                    }
                })
                .icon(lucide::quote()),
            ),
            ActionEntry::Item(
                Action::closing(tr!("collections-other"), {
                    let place = Place {
                        source,
                        text: Some(piece.saved.text.clone()),
                        color: piece.color,
                    };
                    move || {
                        pick::open_next(
                            place.clone(),
                            Some(Area::new(at.to_f32(), Size2D::zero())),
                        );
                    }
                })
                .icon(lucide::layers()),
            ),
        ];
        if self.can_edit {
            entries.push(ActionEntry::Divider);
            entries.extend(self.relink());
            entries.push(ActionEntry::Item(
                Action::closing(tr!("collections-move-topic"), {
                    let piece = piece.clone();
                    move || {
                        let entries = topics_menu(item, &piece);
                        spawn_in_window(async move { crate::actions::show(entries, at) });
                    }
                })
                .icon(lucide::folder_input())
                .submenu(),
            ));
            entries.push(ActionEntry::Item(
                Action::closing(
                    if piece.note.is_empty() {
                        tr!("collections-note-add")
                    } else {
                        tr!("collections-note-edit")
                    },
                    {
                        let (id, note) = (piece.id, piece.note.clone());
                        move || {
                            let note = note.clone();
                            spawn_in_window(async move {
                                Prompt {
                                    title: tr!("collections-note-title"),
                                    placeholder: tr!("collections-why"),
                                    initial: note,
                                    submit: tr!("common-save"),
                                    allow_empty: true,
                                }
                                .open(move |text| {
                                    collections::edit(item, |c| {
                                        if let Some(piece) = c.piece_mut(id) {
                                            piece.note = text;
                                        }
                                    });
                                });
                            });
                        }
                    },
                )
                .icon(lucide::message_square_text()),
            ));
            entries.push(ActionEntry::Divider);
            entries.push(ActionEntry::Item(
                Action::closing(tr!("collections-remove"), move || {
                    Self::remove(item, &piece);
                })
                .icon(lucide::trash_2())
                .danger(),
            ));
        }
        crate::actions::show(entries, at);
    }

    /// The line under the text: where it comes from and how that is.
    fn source_line(shown: &Shown, p: &Palette) -> Rect {
        use freya::icons::lucide;
        let trashed = shown.standing == Standing::Trashed;
        let current = shown.standing == Standing::Current;
        let (icon, color) = if trashed {
            (lucide::triangle_alert(), p.warn)
        } else {
            (
                shown.icon.clone(),
                if current {
                    shown.color.resolve(p)
                } else {
                    p.t3
                },
            )
        };
        rect()
            .width(Size::fill())
            .horizontal()
            .cross_align(Alignment::Center)
            .content(Content::Flex)
            .spacing(6.0)
            .child(Icon::new(icon).size(tokens::size::ICON_XS).color(color))
            .child(
                rect().width(Size::flex(1.0)).child(
                    Text::new(if trashed {
                        tr!("collections-source-trashed", "source" => shown.source.as_str())
                    } else {
                        shown.source.clone()
                    })
                    .role(TextRole::Meta)
                    .color(if trashed { p.warn } else { p.t3 })
                    .lines(1),
                ),
            )
            .maybe_child(
                matches!(shown.standing, Standing::Copy | Standing::Gone)
                    .then(|| Tag::new(tr!("collections-saved-copy"))),
            )
    }
}

impl Component for PieceCard {
    #[sismo::function("collections::piece_card")]
    fn render(&self) -> impl IntoElement {
        crate::pulse::use_pulse(crate::plugins::content::changes());
        let p = palette();
        let gesture = use_press_gesture();
        let data = LibraryView::get().data();
        let shown = live::show(&self.piece, data.as_deref());
        let current = shown.standing == Standing::Current;
        let bar = match self.piece.color {
            _ if !current => p.line_strong,
            Some([r, g, b]) => Color::from_rgb(r, g, b),
            None => shown.color.resolve(&p),
        };
        let source = self.piece.source.clone();
        let (menu, more) = (self.clone(), self.clone());
        let text = rect()
            .width(Size::flex(1.0))
            .spacing(6.0)
            .padding((0.0, 0.0, 0.0, 14.0))
            // The colour of the piece, as tall as its text.
            .border(Border::new().fill(bar).width(BorderWidth {
                left: 3.0,
                ..BorderWidth::default()
            }))
            .child(
                Text::new(live::plain(&shown.text))
                    .color(if current { p.t1 } else { p.t2 })
                    .lines(TEXT_LINES),
            )
            .child(Self::source_line(&shown, &p))
            .maybe_child((!self.piece.note.is_empty()).then(|| {
                let theme = crate::editor::theme(&p);
                let zoom = tokens::text::LABEL / theme.body_size;
                crate::editor::Reading {
                    markdown: self.piece.note.clone(),
                    theme: theme.tinted(p.t2).zoomed(zoom),
                }
            }));
        let card = rect()
            .width(Size::fill())
            .corner_radius(tokens::radius::LG)
            .background(p.s2)
            .border(
                Border::new()
                    .fill(if self.lit { p.accent } else { p.line })
                    .width(if self.lit { 2.0 } else { 1.0 })
                    .alignment(BorderAlignment::Inner),
            )
            .padding((12.0, 8.0, 12.0, 14.0))
            .horizontal()
            .content(Content::Flex)
            .spacing(12.0)
            .a11y_role(AccessibilityRole::Button)
            .a11y_focusable(true)
            .child(text)
            .child(
                IconButton::new(freya::icons::lucide::ellipsis(), tr!("collections-more"))
                    .size(tokens::size::BUTTON_SM)
                    .on_press(move |e: Event<PressEventData>| {
                        e.stop_propagation();
                        more.menu(press_point(&e));
                    }),
            );
        gesture.apply(
            card,
            move || crate::plugins::navigate::open(&source, Placement::Preferred),
            move |at| menu.menu(at),
        )
    }
}
