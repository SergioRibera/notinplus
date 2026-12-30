//! Settings › Library: trash retention, copies in and out, space.

use std::sync::Arc;

use freya::prelude::*;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Group, ListRow, ModalController, Section, Segmented, Text, TextRole, Toast, Toasts, tokens,
    width_class,
};

use notin_i18n::tr;

use crate::flows::transfer::{self, ExportScope};
use crate::library::{ItemId, LibraryData, bodies};
use crate::settings::{SettingsStore, TrashRetention};
use crate::state::LibraryView;

/// Bytes on disk, by what holds them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Usage {
    documents: u64,
    pdfs: u64,
    trash: u64,
    /// The disk the library lives on; `None` when the system would not
    /// say.
    disk: Option<Disk>,
}

/// Size and free space of a disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Disk {
    total: u64,
    available: u64,
}

impl Disk {
    #[sismo::function("settings::library_of")]
    fn of(path: &std::path::Path) -> Option<Self> {
        fs4::statvfs(path)
            .inspect_err(|err| tracing::warn!("disk space of {}: {err}", path.display()))
            .ok()
            .map(|stats| Self {
                total: stats.total_space(),
                available: stats.available_space(),
            })
            .filter(|disk| disk.total > 0)
    }
}

impl Usage {
    #[sismo::function("settings::library_measure")]
    fn measure(live: &[ItemId], trashed: &[ItemId]) -> Self {
        let pdf = |id: ItemId| std::fs::metadata(bodies::pdf_path(id)).map_or(0, |m| m.len());
        let (documents, pdfs) = live.iter().fold((0, 0), |(docs, pdfs), id| {
            let pdf = pdf(*id);
            (
                docs + bodies::disk_usage(*id).saturating_sub(pdf),
                pdfs + pdf,
            )
        });
        Self {
            documents,
            pdfs,
            trash: trashed.iter().map(|id| bodies::disk_usage(*id)).sum(),
            disk: Disk::of(&bodies::root_dir()),
        }
    }

    /// What the rest of the disk's contents take: other apps and files.
    fn others(self) -> u64 {
        self.disk.map_or(0, |d| {
            d.total
                .saturating_sub(d.available)
                .saturating_sub(self.total())
        })
    }

    const fn total(self) -> u64 {
        self.documents + self.pdfs + self.trash
    }
}

/// The Library section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Library;

/// Measure the space the library takes, off the UI thread, once.
#[sismo::function("settings::library_use_usage")]
fn use_usage(data: Option<Arc<LibraryData>>) -> State<Option<Usage>> {
    let mut usage = use_state(|| None::<Usage>);
    use_hook(move || {
        let Some(data) = data else {
            return;
        };
        let live: Vec<ItemId> = data.live_items().map(|i| i.id).collect();
        let trashed: Vec<ItemId> = data
            .trash_entries()
            .into_iter()
            .filter_map(|e| match e.record {
                crate::library::TrashedRecord::Item(item) => Some(item.id),
                crate::library::TrashedRecord::Folder { .. } => None,
            })
            .collect();
        let (tx, rx) = flume::bounded(1);
        std::thread::spawn(move || {
            // The screen may be gone by then; nothing waits for it.
            let _ = tx.send(Usage::measure(&live, &trashed));
        });
        spawn(traced!("task::settings::usage", async move {
            if let Ok(measured) = rx.recv_async().await {
                usage.set(Some(measured));
            }
        }));
    });
    usage
}

/// What the app takes, against the whole disk it lives on: a bar split
/// by what holds the space, the rest of the disk's contents in a
/// quieter tone and the free part left empty.
#[sismo::function("settings::library_usage_view")]
fn usage_view(u: Usage) -> Element {
    let p = palette();
    let whole = u.disk.map_or_else(|| u.total(), |d| d.total).max(1);
    #[allow(clippy::cast_precision_loss)] // byte counts as proportions
    let share = |n: u64| (n as f32 / whole as f32 * 100.0).max(if n > 0 { 0.8 } else { 0.0 });
    let part = |bytes: u64, color: Color| {
        rect()
            .width(Size::percent(share(bytes)))
            .height(Size::fill())
            .background(color)
    };
    let legend = |color: Color, label: String| {
        rect()
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(6.0)
            .child(
                rect()
                    .width(Size::px(10.0))
                    .height(Size::px(10.0))
                    .corner_radius(3.0)
                    .background(color),
            )
            .child(Text::new(label).role(TextRole::Meta))
    };
    let size = crate::format::size;
    let others = p.t3.with_a(120);
    let summary = u.disk.map_or_else(
        || tr!("settings-library-usage-on-device"),
        |d| {
            tr!(
                "settings-library-usage-disk",
                "free" => size(d.available),
                "total" => size(d.total),
            )
        },
    );
    rect()
        .width(Size::fill())
        .spacing(10.0)
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .cross_align(Alignment::End)
                .content(Content::Flex)
                .spacing(8.0)
                .child(
                    Text::new(tr!("settings-library-usage-total", "size" => size(u.total())))
                        .role(TextRole::Title)
                        .fill(),
                )
                .child(Text::new(summary).role(TextRole::Meta)),
        )
        .child(
            rect()
                .width(Size::fill())
                .height(Size::px(10.0))
                .corner_radius(tokens::radius::FULL)
                .overflow(Overflow::Clip)
                .background(p.s3)
                .horizontal()
                .child(part(u.documents, p.accent))
                .child(part(u.pdfs, p.kinds.pdf))
                .child(part(u.trash, p.warn))
                .child(part(u.others(), others)),
        )
        .child(legend_rows(&[
            Some(legend(
                p.accent,
                tr!("settings-library-usage-documents", "size" => size(u.documents)),
            )),
            Some(legend(
                p.kinds.pdf,
                tr!("settings-library-usage-pdfs", "size" => size(u.pdfs)),
            )),
            Some(legend(
                p.warn,
                tr!("settings-library-usage-trash", "size" => size(u.trash)),
            )),
            u.disk.map(|_| {
                legend(
                    others,
                    tr!("settings-library-usage-others", "size" => size(u.others())),
                )
            }),
            u.disk.map(|d| {
                legend(
                    p.s3,
                    tr!("settings-library-usage-free", "size" => size(d.available)),
                )
            }),
        ]))
        .into_element()
}

/// The entries of the bar in columns: two, or one on phones.
fn legend_rows(entries: &[Option<Rect>]) -> Rect {
    let columns = if width_class().is_compact() { 1 } else { 2 };
    let entries: Vec<&Rect> = entries.iter().flatten().collect();
    rect()
        .width(Size::fill())
        .spacing(8.0)
        .children(entries.chunks(columns).enumerate().map(|(at, line)| {
            rect()
                .key(at)
                .width(Size::fill())
                .horizontal()
                .content(Content::Flex)
                .children(line.iter().enumerate().map(|(at, entry)| {
                    rect()
                        .key(at)
                        .width(Size::flex(1.0))
                        .child((*entry).clone())
                        .into_element()
                }))
                .into_element()
        }))
}

/// The files opened from outside the library that Home offers, and the
/// way to stop offering them.
#[sismo::function("settings::library_recents_section")]
fn recents_section(count: usize) -> Section {
    let row = ListRow::new(tr!("settings-library-recents-clear"))
        .subtitle(tr!("settings-library-recents-count", "count" => count))
        .icon(freya::icons::lucide::history());
    let row = if count == 0 {
        row
    } else {
        row.on_press(|_| {
            crate::external_files::clear_recents();
            Toasts::get().show(Toast::new(tr!("settings-library-recents-cleared")));
        })
    };
    Section::new(tr!("settings-library-recents"))
        .child(Text::new(tr!("settings-library-recents-hint")).role(TextRole::Hint))
        .child(Group::default().child(row))
}

/// How long the trash keeps things, and the way to it.
#[sismo::function("settings::library_trash_section")]
fn trash_section(retention: TrashRetention, trash_count: usize) -> Section {
    let index = TrashRetention::ALL
        .iter()
        .position(|r| *r == retention)
        .unwrap_or(1);
    Section::new(tr!("common-trash"))
        .child(Text::new(tr!("settings-library-trash-hint")).role(TextRole::Hint))
        .child(
            Segmented::new(TrashRetention::ALL.map(TrashRetention::label), index)
                .full_width()
                .on_select(move |i: usize| {
                    SettingsStore::get()
                        .update(|s| s.library.trash_retention = TrashRetention::ALL[i]);
                }),
        )
        .child(
            Group::default().child(
                ListRow::new(tr!("settings-library-trash-open"))
                    .subtitle(tr!("settings-library-trash-count", "count" => trash_count))
                    .icon(freya::icons::lucide::trash_2())
                    .chevron()
                    .on_press(|_| {
                        ModalController::get().close();
                        crate::screens::trash::open();
                    }),
            ),
        )
}

impl Component for Library {
    #[sismo::function("settings::library")]
    fn render(&self) -> impl IntoElement {
        use freya::icons::lucide;
        let retention = SettingsStore::get().read().library.trash_retention;
        let data = LibraryView::get().data();
        let trash_count = data
            .as_deref()
            .map_or(0, |d| crate::screens::trash::groups(d).len());
        let usage = use_usage(data);
        let recents = crate::external_files::use_recents();
        let recents = recents.read().len();
        let space = (*usage.read()).map_or_else(
            || {
                Text::new(tr!("settings-library-usage-measuring"))
                    .role(TextRole::Meta)
                    .into_element()
            },
            usage_view,
        );
        rect()
            .width(Size::fill())
            .spacing(24.0)
            .child(trash_section(retention, trash_count))
            .child(
                Section::new(tr!("settings-library-copies")).child(
                    Group::default()
                        .child(
                            ListRow::new(tr!("settings-library-export"))
                                .subtitle(tr!("settings-library-export-hint"))
                                .icon(lucide::download())
                                .chevron()
                                .on_press(|_| transfer::export(ExportScope::Library)),
                        )
                        .child(
                            ListRow::new(tr!("settings-library-import"))
                                .subtitle(tr!("settings-library-import-hint"))
                                .icon(lucide::upload())
                                .chevron()
                                .on_press(|_| transfer::import()),
                        ),
                ),
            )
            .child(recents_section(recents))
            .child(Section::new(tr!("settings-library-usage")).child(space))
            .into_element()
    }
}
