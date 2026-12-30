//! Settings › About: version, licenses and where the data lives.

use std::borrow::Cow;

use freya::prelude::*;
use notin_ui_kit::{Button, Group, ListRow, Section, Sheet, Toast, Toasts, Trailing};

use notin_i18n::tr;

use super::find::Setting;
use super::nav::spot;
use crate::diagnostics::ui::DiagnosticsSection;
use crate::update::ui::{UpdatesSection, VersionCard};

/// Third-party work the app ships with, and its license. Work and
/// license names stay as published; only descriptions are translated.
#[sismo::function("settings::about_third_party")]
fn third_party() -> [(Cow<'static, str>, Cow<'static, str>); 18] {
    let fixed = |name: &'static str, license: &'static str| (name.into(), license.into());
    [
        fixed("Freya", "MIT"),
        fixed("Skia", "BSD-3-Clause"),
        fixed("PDFium", "Apache-2.0 / BSD-3-Clause"),
        fixed("Loro", "MIT"),
        fixed("istmo", "MIT / Apache-2.0"),
        (tr!("settings-about-license-lucide").into(), "ISC".into()),
        fixed("Excalifont", "OFL-1.1"),
        (
            "Reina-Valera 1909".into(),
            tr!("settings-about-license-public-domain").into(),
        ),
        fixed("zstd", "BSD-3-Clause"),
        fixed("qrcode", "MIT / Apache-2.0"),
        fixed("wincode", "Apache-2.0"),
        fixed("Typst", "Apache-2.0"),
        fixed("MiTeX", "Apache-2.0"),
        fixed("mermaid-svg", "MIT"),
        fixed("resvg", "Apache-2.0 / MIT"),
        (tr!("settings-about-license-lora").into(), "OFL-1.1".into()),
        fixed("New Computer Modern Math", "GUST Font License"),
        fixed("Libertinus Serif", "OFL-1.1"),
    ]
}

#[sismo::function("settings::about_licenses")]
fn licenses() {
    Sheet::titled(tr!("settings-about-licenses"))
        .child(
            Group::default().children(third_party().map(|(name, license)| {
                ListRow::new(name)
                    .trailing(Trailing::Text(license))
                    .dense(true)
                    .into_element()
            })),
        )
        .push();
}

#[sismo::function("settings::about_data_folder")]
fn data_folder() -> String {
    crate::library::bodies::root_dir().display().to_string()
}

/// The About section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct About;

/// Where the data is, and the way to it.
#[sismo::function("settings::about_data_folder_row")]
fn data_folder_row() -> ListRow {
    let desktop = cfg!(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "windows"
    ));
    let action = if desktop {
        tr!("settings-about-data-folder-show")
    } else {
        tr!("settings-about-data-folder-copy")
    };
    ListRow::new(tr!("settings-about-data-folder"))
        .subtitle(tr!("settings-about-data-folder-hint"))
        .explained()
        .trailing(Trailing::Element(
            Button::new(action)
                .in_row()
                .on_press(move |_| {
                    let folder = data_folder();
                    if desktop {
                        crate::external::open_url(&format!("file://{folder}"));
                    } else if freya::clipboard::Clipboard::set(folder).is_ok() {
                        Toasts::get().show(Toast::new(tr!("settings-about-data-folder-copied")));
                    }
                })
                .into_element(),
        ))
}

impl Component for About {
    #[sismo::function("settings::about")]
    fn render(&self) -> impl IntoElement {
        let licenses_row = spot(
            Setting::Licenses,
            ListRow::new(tr!("settings-about-licenses"))
                .chevron()
                .on_press(|_| licenses()),
        );
        rect()
            .width(Size::fill())
            .spacing(24.0)
            .child(VersionCard)
            .child(UpdatesSection)
            .child(
                Section::new(tr!("settings-about-your-data")).child(
                    Group::default()
                        .divided()
                        .child(
                            ListRow::new(tr!("settings-about-stays-yours"))
                                .subtitle(tr!("settings-about-your-data-hint"))
                                .explained(),
                        )
                        .child(spot(Setting::DataFolder, data_folder_row())),
                ),
            )
            .child(DiagnosticsSection {
                title: tr!("settings-about-more"),
                after: licenses_row,
            })
            .into_element()
    }
}
