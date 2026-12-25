//! What can be done with a link that does not open: the menu on the link
//! itself and choosing where else it leads.

use freya::prelude::*;
use notin_i18n::tr;
use notin_plugin::bookmark::SourceRef;
use notin_plugin::services::Placement;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    EmptyState, Group, ListRow, ModalController, Popover, SearchField, Section, Sheet, Text,
    TextRole, Toast, ToastTone, Toasts, width_class,
};

use super::{Home, Standing, Swap, Undo};
use crate::library::ItemId;
use crate::references::{self, Insert};
use crate::state::LibraryView;

/// One link that does not open.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    /// Where it is written; `None` when it cannot be changed from here.
    pub home: Option<Home>,
    pub target: SourceRef,
    /// What it is called there.
    pub label: String,
    pub standing: Standing,
}

/// What is wrong with a link, in a sentence.
#[must_use]
pub fn reason(standing: Standing) -> String {
    match standing {
        Standing::Fine => String::new(),
        Standing::Deleted => tr!("broken-deleted"),
        Standing::PlaceDeleted => tr!("broken-place-deleted"),
        Standing::Trashed => tr!("broken-trashed"),
        Standing::NotHere => tr!("broken-not-here"),
        Standing::PlaceNotFound => tr!("broken-place-not-found"),
        Standing::NeedsPlugin => tr!("broken-needs-plugin"),
    }
}

/// `name` and, short, why it does not open.
#[must_use]
pub fn named(name: &str, standing: Standing) -> String {
    match standing {
        Standing::Fine => name.to_owned(),
        Standing::Trashed => tr!("broken-name-trashed", "name" => name),
        Standing::NotHere | Standing::PlaceNotFound => tr!("broken-name-not-here", "name" => name),
        Standing::NeedsPlugin => tr!("broken-name-needs-plugin", "name" => name),
        Standing::Deleted | Standing::PlaceDeleted => tr!("broken-name-deleted", "name" => name),
    }
}

/// Why a link does not open and how many `times` it is written, for a
/// row.
#[must_use]
pub fn short(standing: Standing, times: usize) -> String {
    let why = match standing {
        Standing::Fine => String::new(),
        Standing::Deleted => tr!("broken-short-deleted"),
        Standing::PlaceDeleted => tr!("broken-short-place-deleted"),
        Standing::Trashed => tr!("broken-short-trashed"),
        Standing::NotHere | Standing::PlaceNotFound => tr!("broken-short-not-here"),
        Standing::NeedsPlugin => tr!("broken-short-needs-plugin"),
    };
    if times > 1 {
        tr!("broken-short-times", "why" => why, "count" => times)
    } else {
        why
    }
}

impl Link {
    /// Open what can be done with it, hanging from `at`.
    #[sismo::function("broken::menu_open")]
    pub fn open(self, at: Area) {
        let home = self.home.clone().filter(Home::is_editable);
        let times = home.as_ref().map_or(0, |home| home.times(&self.target));
        // It may have been taken away while it was on screen.
        let home = home.filter(|_| times > 0);
        let title = if self.label.trim().is_empty() {
            tr!("broken-title")
        } else {
            self.label.clone()
        };
        Popover::new(
            at,
            Menu {
                link: Self { home, ..self },
                title: title.clone(),
                times,
            },
        )
        .width(320.0)
        .estimated_height(210.0)
        .sheet_title(title)
        .open();
    }

    /// Choose where else it leads.
    #[sismo::function("broken::choose")]
    pub fn choose(self) {
        Sheet::titled(tr!("broken-relink"))
            .subtitle(self.label.clone())
            .child(Targets { link: self })
            .push();
    }

    /// Lead to `target` from now on.
    fn relink(&self, target: &SourceRef) {
        let Some(home) = &self.home else {
            return;
        };
        let data = LibraryView::try_get().and_then(|view| view.peek_data());
        let label = references::display(target, data.as_deref()).label;
        let swap = Swap::To {
            target: target.clone(),
            label: label.clone(),
            quote: crate::cite::CiteForm::Live.markdown(target),
        };
        let done = home.change(std::slice::from_ref(&self.target), &swap);
        told(done, tr!("broken-relinked", "name" => label));
    }

    /// Leave only its text.
    fn remove(&self) {
        remove(self.home.as_ref(), std::slice::from_ref(&self.target));
    }
}

/// Take the links to `targets` away from `home`, keeping what they say.
#[sismo::function("broken::remove")]
pub fn remove(home: Option<&Home>, targets: &[SourceRef]) {
    let Some(home) = home else {
        return;
    };
    let count: usize = targets.iter().map(|target| home.times(target)).sum();
    let said = if matches!(home, Home::Collection(_)) {
        tr!("collections-removed")
    } else {
        tr!("broken-removed", "count" => count)
    };
    told(home.change(targets, &Swap::Unlink), said);
}

/// Say what was done, and offer to take it back.
fn told(done: Option<Undo>, text: String) {
    let toast = done.map_or_else(
        || Toast::new(tr!("broken-unchanged")).tone(ToastTone::Error),
        |undo| {
            Toast::new(text).action(tr!("flows-undo"), move |()| {
                if !undo.clone().run() {
                    Toasts::get().show(Toast::new(tr!("broken-undo-late")));
                }
            })
        },
    );
    Toasts::get().show(toast);
}

/// Bring back everything that went to the trash with `item`.
fn restore(item: ItemId) {
    let batch = LibraryView::try_get()
        .and_then(|view| view.peek_data())
        .and_then(|data| data.item(item)?.trashed.map(|trashed| trashed.batch));
    if let Some(batch) = batch {
        crate::state::edit(crate::state::LibraryEdit::Restore, async move |lib| {
            lib.restore_batch(batch).await.map(drop)
        });
    }
}

#[derive(Clone, PartialEq)]
struct Menu {
    link: Link,
    title: String,
    /// How many times its home links there.
    times: usize,
}

impl Component for Menu {
    #[sismo::function("broken::menu")]
    fn render(&self) -> impl IntoElement {
        use freya::icons::lucide;
        let standing = self.link.standing;
        let mut rows = Vec::new();
        if standing == Standing::Trashed
            && let Some(item) = crate::collections::live::document_of(&self.link.target)
        {
            rows.push(
                ListRow::new(tr!("broken-restore"))
                    .icon(lucide::undo_2())
                    .on_press(move |_| {
                        ModalController::get().close();
                        restore(item);
                    })
                    .into_element(),
            );
        }
        if let Some(home) = &self.link.home {
            let link = self.link.clone();
            rows.push(
                ListRow::new(tr!("broken-relink"))
                    .icon(lucide::link_2())
                    .on_press(move |_| {
                        ModalController::get().close();
                        link.clone().choose();
                    })
                    .into_element(),
            );
            let link = self.link.clone();
            let row = if matches!(home, Home::Collection(_)) {
                ListRow::new(tr!("collections-remove"))
            } else {
                ListRow::new(tr!("broken-remove")).subtitle(tr!("broken-remove-hint"))
            };
            rows.push(
                row.icon(lucide::unlink())
                    .danger(true)
                    .on_press(move |_| {
                        ModalController::get().close();
                        link.remove();
                    })
                    .into_element(),
            );
        }
        if standing.opens() {
            let target = self.link.target.clone();
            rows.push(
                ListRow::new(tr!("broken-open"))
                    .icon(lucide::arrow_up_right())
                    .on_press(move |_| {
                        ModalController::get().close();
                        crate::plugins::navigate::open(&target, Placement::Preferred);
                    })
                    .into_element(),
            );
        }
        rect()
            .width(Size::fill())
            .padding(10.0)
            .spacing(10.0)
            .child(
                rect()
                    .width(Size::fill())
                    .padding((2.0, 6.0))
                    .spacing(4.0)
                    // On a phone it is the title of the sheet.
                    .maybe_child((!width_class().is_compact()).then(|| {
                        Text::new(self.title.clone())
                            .role(TextRole::Strong)
                            .lines(1)
                    }))
                    .child(Text::new(reason(standing)).role(TextRole::Hint))
                    .maybe_child((self.times > 1).then(|| {
                        Text::new(tr!("broken-times", "count" => self.times)).role(TextRole::Hint)
                    })),
            )
            .maybe_child((!rows.is_empty()).then(|| Group::default().children(rows)))
    }
}

/// Documents by name and the places inside them.
#[derive(Clone, PartialEq)]
struct Targets {
    link: Link,
}

impl Component for Targets {
    #[sismo::function("broken::targets")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let query = use_state(String::new);
        let data = LibraryView::get().data();
        let typed = query.read().trim().to_owned();
        let rows: Vec<Element> = references::suggestions(&typed, data.as_deref(), Vec::new())
            .into_iter()
            .filter(|found| {
                matches!(found.insert, Insert::Reference | Insert::Choose)
                    && found.target != self.link.target
            })
            .map(|found| {
                let link = self.link.clone();
                let shown = references::display(&found.target, data.as_deref());
                let (icon, color) = if found.insert == Insert::Choose {
                    (freya::icons::lucide::crosshair(), p.accent_text)
                } else {
                    (shown.icon, shown.color.resolve(&p))
                };
                let (target, insert) = (found.target, found.insert);
                ListRow::new(found.label)
                    .subtitle(found.subtitle)
                    .kind(icon, color)
                    .on_press(move |_| {
                        ModalController::get().close();
                        if insert == Insert::Choose {
                            let link = link.clone();
                            if let Some(canvas) = crate::collections::live::document_of(&target) {
                                crate::ink::choose::open(canvas, move |place| link.relink(&place));
                            }
                        } else {
                            link.relink(&target);
                        }
                    })
                    .into_element()
            })
            .collect();
        let empty = rows.is_empty();
        rect()
            .width(Size::fill())
            .spacing(12.0)
            .child(SearchField::new(query, tr!("broken-search")).auto_focus(true))
            .maybe_child((!empty).then(|| {
                Section::new(if typed.is_empty() {
                    tr!("flows-pickers-recent")
                } else {
                    tr!("flows-pickers-results")
                })
                .child(Group::default().children(rows))
            }))
            .maybe_child(empty.then(|| {
                EmptyState::new(
                    freya::icons::lucide::search(),
                    if typed.is_empty() {
                        tr!("flows-pickers-no-documents")
                    } else {
                        tr!("flows-pickers-no-match", "name" => typed.clone())
                    },
                )
            }))
    }
}
