//! The update chip on Home, the release card it opens, the download
//! sheet and the Settings rows.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use freya::icons::lucide;
use freya::prelude::*;
use freya_markdown_editor::prelude::use_editor_controller;
use istmo_installer::{InstallError, InstallerClient};
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Action, ActionEntry, ActionList, Button, Group, IconButton, ListRow, ModalController, Notice,
    NoticeTone, Popover, PopoverAlign, ProgressBar, Section, Sheet, SheetFooter, Tag, Text,
    TextRole, Toast, ToastTone, Toasts, Trailing, press_anchor, tokens, width_class,
};

use notin_i18n::tr;
use notin_plugin::UserMessage;

use crate::screens::settings::{Setting, spot};

use super::download::{self, Finish, Progress};
use super::{Asset, CheckStatus, Device, INSTALLED, Release, UpdateFailure, Updates};

/// How often the download sheet reads the byte count.
const PROGRESS_POLL: Duration = Duration::from_millis(120);

/// Home's announcement of a newer version: a tag on wide screens, an
/// accent icon on phones. Nothing when there is no news.
#[must_use]
pub fn chip(compact: bool) -> Option<Element> {
    let release = Updates::get().read().announced().cloned()?;
    let p = palette();
    let label = tr!("update-chip", "version" => release.version.as_str());
    Some(if compact {
        IconButton::new(lucide::sparkles(), label)
            .tint(p.accent)
            .dot(p.accent)
            .on_press(move |e: Event<PressEventData>| {
                open_release(Some(press_anchor(e.data())), &release);
            })
            .into_element()
    } else {
        Tag::new(label)
            .icon(lucide::sparkles())
            .active(true)
            .on_press(move |e: Event<PressEventData>| {
                open_release(Some(press_anchor(e.data())), &release);
            })
            .into_element()
    })
}

/// The release card: hanging from `anchor` (a bottom sheet on phones),
/// or as a sheet when opened from Settings.
pub fn open_release(anchor: Option<Area>, release: &Arc<Release>) {
    let title = tr!("update-release-title", "version" => release.version.as_str());
    let card = |framed| ReleaseCard {
        release: Arc::clone(release),
        framed,
    };
    match anchor {
        Some(anchor) => Popover::new(anchor, card(!notin_ui_kit::width_class().is_compact()))
            .width(440.0)
            .align(PopoverAlign::End)
            .estimated_height(520.0)
            .sheet_title(title)
            .open(),
        None => Sheet::titled(title).child(card(false)).push(),
    }
}

/// Close whatever the card was shown in.
fn close() {
    if ModalController::get().is_open() {
        ModalController::get().close();
    }
}

#[derive(Clone, PartialEq)]
struct ReleaseCard {
    release: Arc<Release>,
    /// Shown bare in a popover: the card brings its own title and
    /// padding, which a sheet would otherwise give it.
    framed: bool,
}

impl Component for ReleaseCard {
    fn render(&self) -> impl IntoElement {
        let release = &self.release;
        let assets: Vec<Asset> = release
            .assets_for(&Device::current())
            .into_iter()
            .cloned()
            .collect();
        let chosen = use_state(|| 0usize);
        let asset = assets
            .get(*chosen.read())
            .or_else(|| assets.first())
            .cloned();
        let subtitle = release.published_on().map_or_else(
            || tr!("update-release-installed", "installed" => INSTALLED),
            |day| tr!("update-release-installed-published", "installed" => INSTALLED, "day" => day),
        );
        let url = release.url.clone();
        let version = release.version.clone();
        rect()
            .width(Size::fill())
            .spacing(14.0)
            .padding(if self.framed { 18.0 } else { 0.0 })
            .maybe_child(self.framed.then(|| {
                Text::new(tr!("update-release-title", "version" => release.version.as_str()))
                    .role(TextRole::Title)
            }))
            .child(Text::new(subtitle).role(TextRole::Meta))
            .child(Notes {
                markdown: release.notes.clone(),
            })
            .child(
                Button::new(tr!("update-release-full-notes"))
                    .ghost()
                    .small()
                    .icon(lucide::arrow_up_right())
                    .on_press(move |_| crate::external::open_url(&url)),
            )
            .maybe_child(asset.as_ref().map(|asset| file_row(asset, &assets, chosen)))
            .child(actions(&version, &release.url, asset))
    }
}

/// The release notes, rendered read-only.
#[derive(Clone, PartialEq)]
struct Notes {
    markdown: String,
}

impl Component for Notes {
    fn render(&self) -> impl IntoElement {
        let controller = use_editor_controller();
        let value = use_state(|| strip_heading(&self.markdown).to_owned());
        crate::editor::editor(value, controller)
            .read_only(true)
            .theme(crate::editor::theme(&palette()))
            .width(Size::fill())
    }
}

/// The notes open with `## 0.2.0 — date`, which the card already says.
fn strip_heading(notes: &str) -> &str {
    let notes = notes.trim_start();
    if notes.starts_with("## ") {
        notes.split_once('\n').map_or("", |(_, rest)| rest)
    } else {
        notes
    }
}

/// The file that will download, with a menu of the other formats when
/// the platform has several (Linux).
fn file_row(asset: &Asset, all: &[Asset], chosen: State<usize>) -> Element {
    let others = all.len() > 1;
    let menu: Vec<ActionEntry> = all
        .iter()
        .enumerate()
        .map(|(index, other)| {
            ActionEntry::Item(
                Action::closing(other.format_label().into_owned(), move || {
                    let mut chosen = chosen;
                    chosen.set(index);
                })
                .subtitle(format!(
                    "{}, {}",
                    other.arch,
                    crate::format::size(other.size)
                ))
                .checked(other == asset),
            )
        })
        .collect();
    let hint = match Finish::current() {
        Finish::Install if cfg!(target_os = "android") => {
            tr!("update-file-hint-android")
        }
        Finish::Install => tr!("update-file-hint-install"),
        Finish::Reveal => tr!("update-file-hint-reveal"),
    };
    Group::default()
        .child(
            ListRow::new(tr!(
                "update-file",
                "format" => asset.format_label().into_owned(),
                "size" => crate::format::size(asset.size),
            ))
            .subtitle(hint)
            .icon(lucide::download())
            .trailing(if others {
                Trailing::Element(
                    Button::new(tr!("update-file-other-formats"))
                        .ghost()
                        .small()
                        .on_press(move |e: Event<PressEventData>| {
                            ActionList::new(menu.clone())
                                .width(280.0)
                                .show_at(press_anchor(e.data()));
                        })
                        .into_element(),
                )
            } else {
                Trailing::Text(String::new().into())
            }),
        )
        .into_element()
}

fn actions(version: &str, page: &str, asset: Option<Asset>) -> Element {
    let skip = version.to_owned();
    let primary = asset.map_or_else(
        || {
            let page = page.to_owned();
            Button::new(tr!("update-open-github"))
                .primary()
                .icon(lucide::arrow_up_right())
                .on_press(move |_| {
                    close();
                    crate::external::open_url(&page);
                })
        },
        |asset| {
            let version = version.to_owned();
            Button::new(tr!("update-download"))
                .primary()
                .icon(lucide::download())
                .on_press(move |_| {
                    close();
                    start_download(&version, asset.clone());
                })
        },
    );
    rect()
        .width(Size::fill())
        .horizontal()
        .cross_align(Alignment::Center)
        .content(Content::Flex)
        .spacing(8.0)
        .child(
            Button::new(tr!("update-skip"))
                .ghost()
                .small()
                .on_press(move |_| {
                    Updates::get().skip(&skip);
                    close();
                }),
        )
        .child(rect().width(Size::flex(1.0)))
        .child(
            Button::new(tr!("update-not-now"))
                .small()
                .on_press(|_| close()),
        )
        .child(primary)
        .into_element()
}

/// Open the download sheet; the download runs while it is open.
#[sismo::function("update::start_download")]
fn start_download(version: &str, asset: Asset) {
    Sheet::titled(tr!("update-downloading-title", "version" => version))
        .child(DownloadSheet { asset })
        .sticky()
        .open();
}

/// Where a download stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase {
    Downloading,
    Ready(PathBuf),
    /// Android sent the person to allow installs; "Install" retries.
    NeedsPermission(PathBuf),
    /// The installer is open (Windows) or showing (Android).
    Handed,
    Failed(UpdateFailure),
}

#[derive(Clone, PartialEq)]
struct DownloadSheet {
    asset: Asset,
}

impl Component for DownloadSheet {
    fn render(&self) -> impl IntoElement {
        let mut phase = use_state(|| Phase::Downloading);
        let mut received = use_state(|| 0u64);
        let progress = use_hook({
            let asset = self.asset.clone();
            move || {
                let progress = Arc::new(Progress::default());
                let (tx, rx) = flume::bounded(1);
                {
                    let progress = Arc::clone(&progress);
                    let spawned = std::thread::Builder::new()
                        .name("notein-update-download".to_owned())
                        .spawn(move || {
                            let _ = tx.send(download::fetch(&asset, &progress));
                        });
                    if let Err(err) = spawned {
                        tracing::warn!("update download thread: {err}");
                    }
                }
                let watched = Arc::clone(&progress);
                // Bound to the sheet: closing it cancels the download, and
                // the poll must not write its states afterwards.
                spawn(async move {
                    let result = loop {
                        if let Ok(result) = rx.try_recv() {
                            break Some(result);
                        }
                        if rx.is_disconnected() {
                            break None;
                        }
                        received.set(watched.received());
                        async_io::Timer::after(PROGRESS_POLL).await;
                    };
                    received.set(watched.received());
                    match result {
                        Some(Ok(path)) => {
                            phase.set(Phase::Ready(path.clone()));
                            if Finish::current() == Finish::Install {
                                install(path, phase);
                            }
                        }
                        Some(Err(super::UpdateError::Cancelled)) | None => {}
                        Some(Err(err)) => {
                            tracing::warn!("update download: {err}");
                            phase.set(Phase::Failed(UpdateFailure::from(&err)));
                        }
                    }
                });
                progress
            }
        });
        use_drop({
            let progress = Arc::clone(&progress);
            move || progress.cancel()
        });
        let current = phase.read().clone();
        let total = self.asset.size.max(1);
        let got = (*received.read()).min(total);
        #[allow(clippy::cast_precision_loss)] // a progress fraction
        let fraction = got as f32 / total as f32;
        let p = palette();
        let status: Element = match &current {
            Phase::Downloading => Text::new(tr!(
                "update-download-progress",
                "done" => crate::format::size(got),
                "total" => crate::format::size(self.asset.size),
            ))
            .role(TextRole::Meta)
            .into_element(),
            Phase::Ready(path) => Notice::new(NoticeTone::Success, ready_text(path)).into_element(),
            Phase::NeedsPermission(_) => {
                Notice::new(NoticeTone::Warning, tr!("update-download-needs-permission"))
                    .into_element()
            }
            Phase::Handed => Notice::new(NoticeTone::Info, handed_text()).into_element(),
            Phase::Failed(failure) => {
                Notice::new(NoticeTone::Danger, failure.user_message()).into_element()
            }
        };
        rect()
            .width(Size::fill())
            .spacing(14.0)
            .child(
                Text::new(self.asset.name.clone())
                    .role(TextRole::Strong)
                    .lines(1),
            )
            .child(ProgressBar::new(fraction).color(match current {
                Phase::Failed(_) => p.danger,
                _ => p.accent,
            }))
            .child(status)
            .maybe_child(footer(&current, phase))
    }
}

/// The actions once the file is here. While it downloads, and once it is
/// handed over or failed, the header × is the way out (closing cancels
/// a download in progress).
fn footer(current: &Phase, phase: State<Phase>) -> Option<Element> {
    let buttons: Vec<Element> = match current {
        Phase::Downloading | Phase::Handed | Phase::Failed(_) => return None,
        Phase::Ready(path) | Phase::NeedsPermission(path) => {
            let path = path.clone();
            let main = match Finish::current() {
                Finish::Install => Button::new(tr!("update-install"))
                    .primary()
                    .on_press(move |_| install(path.clone(), phase)),
                Finish::Reveal => Button::new(tr!("update-reveal"))
                    .primary()
                    .icon(lucide::folder_open())
                    .on_press(move |_| reveal(&path)),
            };
            vec![
                Button::new(tr!("common-close"))
                    .on_press(|_| close())
                    .into_element(),
                main.into_element(),
            ]
        }
    };
    Some(SheetFooter::new(buttons).into_element())
}

fn ready_text(path: &std::path::Path) -> String {
    match Finish::current() {
        Finish::Install => tr!("update-download-ready"),
        Finish::Reveal => tr!("update-download-ready-at", "path" => path.display().to_string()),
    }
}

fn handed_text() -> String {
    if cfg!(target_os = "windows") {
        tr!("update-handed-windows")
    } else {
        tr!("update-handed-android")
    }
}

/// Hand `path` to the system installer.
#[sismo::function("update::install")]
fn install(path: PathBuf, mut phase: State<Phase>) {
    let client = match InstallerClient::acquire() {
        Ok(client) => client,
        Err(err) => {
            tracing::warn!("installer: {err}");
            reveal(&path);
            return;
        }
    };
    // Outlives the sheet so closing it does not drop the installer call;
    // the sheet may be gone by the time the installer answers.
    spawn_in_window(async move {
        let shown = path.display().to_string();
        let next = match client.install(shown).await.map_err(InstallError::from) {
            Ok(()) => Phase::Handed,
            Err(InstallError::NeedsPermission) => Phase::NeedsPermission(path),
            Err(InstallError::Unsupported) => {
                reveal(&path);
                return;
            }
            Err(err) => {
                tracing::warn!("install {}: {err}", path.display());
                Phase::Failed(UpdateFailure::Installer)
            }
        };
        if let Some(mut current) = phase.try_write() {
            *current = next;
        }
    });
}

/// Show the downloaded file's folder in the file manager.
#[sismo::function("update::reveal")]
fn reveal(path: &std::path::Path) {
    let folder = path.parent().unwrap_or(path);
    crate::external::open_url(&format!("file://{}", folder.display()));
}

/// The version at the top of Settings › About: the new one with the way
/// to get it, or the installed one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VersionCard;

impl Component for VersionCard {
    fn render(&self) -> impl IntoElement {
        let snapshot = Updates::get().read();
        let Some(release) = snapshot.announced().map(Arc::clone) else {
            return Group::default()
                .child(
                    ListRow::new(tr!("update-release-title", "version" => INSTALLED))
                        .subtitle(tr!("update-installed-here")),
                )
                .into_element();
        };
        let p = palette();
        let version = release.version.clone();
        let asset = release
            .assets_for(&Device::current())
            .first()
            .map(|asset| (*asset).clone());
        let page = release.url.clone();
        let get = asset.map_or_else(
            || {
                Button::new(tr!("update-open-github"))
                    .on_press(move |_| crate::external::open_url(&page))
            },
            |asset| {
                let version = version.clone();
                Button::new(tr!("update-download"))
                    .on_press(move |_| start_download(&version, asset.clone()))
            },
        );
        let news = Button::new(tr!("update-news")).on_press(move |_| open_release(None, &release));
        let compact = width_class().is_compact();
        let slot = |button: Button| {
            let button = button.in_row();
            if compact {
                rect().width(Size::flex(1.0)).child(button.full_width())
            } else {
                rect().child(button)
            }
        };
        rect()
            .width(Size::fill())
            .padding(16.0)
            .spacing(14.0)
            .corner_radius(tokens::radius::XL)
            .background(p.accent_soft)
            .border(
                Border::new()
                    .fill(p.accent)
                    .width(1.0)
                    .alignment(BorderAlignment::Inner),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(2.0)
                    .child(
                        Text::new(tr!("update-available", "version" => version.as_str()))
                            .role(TextRole::Title),
                    )
                    .child(
                        Text::new(tr!("update-release-installed", "installed" => INSTALLED))
                            .role(TextRole::Meta),
                    ),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::Flex)
                    .spacing(10.0)
                    .child(slot(news))
                    .child(slot(get.primary())),
            )
            .into_element()
    }
}

/// Settings › About › Updates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpdatesSection;

impl Component for UpdatesSection {
    fn render(&self) -> impl IntoElement {
        let updates = Updates::get();
        let snapshot = updates.read();
        let checking = snapshot.status == CheckStatus::Checking;
        let last = if snapshot.record.fetched_at == 0 {
            tr!("update-never-checked")
        } else {
            tr!(
                "update-last-checked",
                "ago" => crate::format::ago(snapshot.record.fetched_at, crate::format::now())
                    .to_lowercase(),
            )
        };
        let (state, detail) = match snapshot.status {
            CheckStatus::Checking => (tr!("update-checking"), None),
            CheckStatus::Failed(failure) => (
                last,
                Some(tr!("errors-update-check", "reason" => failure.user_message())),
            ),
            CheckStatus::UpToDate if snapshot.newer.is_none() => {
                (tr!("update-up-to-date"), Some(last))
            }
            CheckStatus::UpToDate | CheckStatus::Idle => (last, None),
        };
        let state = ListRow::new(state).explained();
        let state = match detail {
            Some(detail) => state.subtitle(detail),
            None => state,
        };
        Section::new(tr!("update-section")).child(
            Group::default()
                .divided()
                .child(spot(
                    Setting::CheckUpdates,
                    ListRow::new(tr!("update-automatic"))
                        .subtitle(tr!("update-automatic-hint"))
                        .trailing(Trailing::Switch {
                            on: !snapshot.record.manual_only,
                            on_toggle: EventHandler::new(move |on| updates.set_automatic(on)),
                        }),
                ))
                .child(
                    state.trailing(Trailing::Element(
                        Button::new(tr!("update-check-now"))
                            .in_row()
                            .loading(checking)
                            .enabled(!checking)
                            .on_press(move |_| updates.check(true))
                            .into_element(),
                    )),
                )
                .maybe_child(snapshot.record.skipped.map(|skipped| {
                    ListRow::new(tr!("update-skipped"))
                        .subtitle(tr!("update-skipped-hint", "version" => skipped.as_str()))
                        .explained()
                        .trailing(Trailing::Element(
                            Button::new(tr!("update-unskip"))
                                .in_row()
                                .on_press(move |_| {
                                    updates.unskip();
                                    Toasts::get().show(
                                        Toast::new(tr!("update-unskipped-toast"))
                                            .tone(ToastTone::Info),
                                    );
                                })
                                .into_element(),
                        ))
                })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::strip_heading;

    #[test]
    fn the_card_drops_the_heading_the_notes_open_with() {
        assert_eq!(
            strip_heading("## 0.2.0 — 2026-10-26\n### New\n- x"),
            "### New\n- x"
        );
        assert_eq!(strip_heading("### New\n- x"), "### New\n- x");
    }
}
