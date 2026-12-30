//! A plugin's settings form, drawn from its schema with one fixed
//! control per field kind.

use std::sync::Arc;

use freya::prelude::*;
use notin_plugin::UserMessage;
use notin_plugin::config::{ConfigEnumOption, ConfigField, ConfigFieldKind, ConfigValue};
use notin_plugin::plugin::PluginSettings;
use notin_ui_kit::TapExt;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Action, ActionEntry, ActionList, Button, ButtonVariant, ColorWheel, ConfirmButton, Group,
    ListRow, Popover, PopoverAlign, PopoverSide, Segmented, Stepper, Switch, Text, TextField,
    TextRole, Trailing,
};

use notin_i18n::tr;

use super::nav::{Place, spot_at};

/// Widest integer range drawn as a stepper; wider ranges get a field.
const STEPPER_RANGE: i64 = 50;
/// Most enum options drawn as a segmented control.
const SEGMENTED_OPTIONS: usize = 4;

const fn rgba(packed: u32) -> Color {
    let [r, g, b, a] = packed.to_be_bytes();
    Color::from_argb(a, r, g, b)
}

#[sismo::function("settings::schema_packed")]
fn packed(color: Color) -> u32 {
    u32::from_be_bytes([color.r(), color.g(), color.b(), color.a()])
}

/// The settings form of one plugin.
#[derive(Clone)]
pub(crate) struct SchemaForm {
    /// The plugin they are the settings of, on its page of Settings.
    pub(crate) plugin: Option<String>,
    pub(crate) settings: Arc<dyn PluginSettings>,
}

impl PartialEq for SchemaForm {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.settings, &other.settings)
    }
}

impl std::fmt::Debug for SchemaForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SchemaForm").finish_non_exhaustive()
    }
}

impl Component for SchemaForm {
    #[sismo::function("settings::schema_form")]
    fn render(&self) -> impl IntoElement {
        let revision = use_state(|| 0u32);
        let _ = revision.read();
        let schema = self.settings.schema();
        let settings = Arc::clone(&self.settings);
        let rows: Vec<Element> = schema
            .fields
            .into_iter()
            .filter(|field| field.shown(|key| settings.get(key)))
            .map(|field| {
                let place = self.plugin.clone().map(|plugin| Place::Plugin {
                    plugin,
                    key: field.key.clone(),
                });
                let row = FieldRow {
                    settings: Arc::clone(&self.settings),
                    field,
                    revision,
                };
                match place {
                    Some(place) => spot_at(place, row),
                    None => row.into_element(),
                }
            })
            .collect();
        if rows.is_empty() {
            return Text::new(tr!("settings-plugins-no-settings"))
                .role(TextRole::Hint)
                .into_element();
        }
        Group::default().divided().children(rows).into_element()
    }
}

#[derive(Clone)]
struct FieldRow {
    settings: Arc<dyn PluginSettings>,
    field: ConfigField,
    revision: State<u32>,
}

impl PartialEq for FieldRow {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.settings, &other.settings) && self.field == other.field
    }
}

impl FieldRow {
    fn current(&self) -> ConfigValue {
        self.settings
            .get(&self.field.key)
            .unwrap_or_else(|| self.field.default.clone())
    }

    /// Store `value`; returns the plugin's refusal as text.
    fn setter(&self) -> impl Fn(ConfigValue) -> Option<String> + Clone + 'static {
        let settings = Arc::clone(&self.settings);
        let key = self.field.key.clone();
        let revision = self.revision;
        move |value| match settings.set(&key, value) {
            Ok(()) => {
                let mut revision = revision;
                let next = revision.peek().wrapping_add(1);
                revision.set(next);
                None
            }
            Err(err) => Some(err.user_message()),
        }
    }

    #[sismo::function("settings::schema_switch")]
    fn switch(&self, current: &ConfigValue, mut error: State<Option<String>>) -> Element {
        let set = self.setter();
        Switch::new(matches!(current, ConfigValue::Bool(true)))
            .on_toggle(move |on| error.set(set(ConfigValue::Bool(on))))
            .into_element()
    }

    #[sismo::function("settings::schema_stepper")]
    fn stepper(
        &self,
        current: &ConfigValue,
        (min, max): (i64, i64),
        mut error: State<Option<String>>,
    ) -> Element {
        let set = self.setter();
        let value = match current {
            ConfigValue::Int(n) => *n,
            _ => min,
        };
        Stepper::new(value, min, max)
            .on_change(move |n| error.set(set(ConfigValue::Int(n))))
            .into_element()
    }

    #[sismo::function("settings::schema_int_text")]
    fn int_text(
        &self,
        text: State<String>,
        (min, max): (i64, i64),
        mut error: State<Option<String>>,
    ) -> Element {
        let set = self.setter();
        rect()
            .width(Size::px(140.0))
            .child(TextField::new(text).on_submit(move |typed: String| {
                match typed.trim().parse::<i64>() {
                    Ok(n) if (min..=max).contains(&n) => error.set(set(ConfigValue::Int(n))),
                    _ => error.set(Some(
                        tr!("settings-plugins-field-range", "min" => min, "max" => max),
                    )),
                }
            }))
            .into_element()
    }

    #[sismo::function("settings::schema_slider")]
    fn slider(
        &self,
        current: &ConfigValue,
        (min, max, step): (f64, f64, f64),
        mut error: State<Option<String>>,
    ) -> Element {
        let set = self.setter();
        let value = match current {
            ConfigValue::Float(f) => *f,
            _ => min,
        };
        let span = (max - min).max(f64::EPSILON);
        rect()
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(8.0)
            .child(
                rect().width(Size::px(160.0)).child(
                    Slider::new(move |percent: f64| {
                        let raw = min + span * percent / 100.0;
                        let snapped = if step > 0.0 {
                            (raw / step).round() * step
                        } else {
                            raw
                        };
                        error.set(set(ConfigValue::Float(snapped.clamp(min, max))));
                    })
                    .value((value - min) / span * 100.0),
                ),
            )
            .child(Text::new(format!("{value:.2}")).role(TextRole::Meta))
            .into_element()
    }

    #[sismo::function("settings::schema_text")]
    fn text(&self, text: State<String>, max_len: u32, mut error: State<Option<String>>) -> Element {
        let set = self.setter();
        let max_len = max_len as usize;
        rect()
            .width(Size::px(220.0))
            .child(TextField::new(text).error(error.read().clone()).on_submit(
                move |typed: String| {
                    if typed.chars().count() > max_len {
                        error.set(Some(
                            tr!("settings-plugins-field-max-len", "max" => max_len),
                        ));
                    } else {
                        error.set(set(ConfigValue::String(typed)));
                    }
                },
            ))
            .into_element()
    }

    #[sismo::function("settings::schema_segmented")]
    fn segmented(
        &self,
        options: &[ConfigEnumOption],
        current: &ConfigValue,
        mut error: State<Option<String>>,
    ) -> Segmented {
        let set = self.setter();
        let selected = match current {
            ConfigValue::String(v) => options.iter().position(|o| o.value == *v).unwrap_or(0),
            _ => 0,
        };
        let values: Vec<String> = options.iter().map(|o| o.value.clone()).collect();
        Segmented::new(options.iter().map(|o| o.label.clone()), selected).on_select(
            move |i: usize| {
                if let Some(v) = values.get(i) {
                    error.set(set(ConfigValue::String(v.clone())));
                }
            },
        )
    }

    /// A button opening the options as a menu, for long lists.
    #[sismo::function("settings::schema_menu")]
    fn menu(
        &self,
        options: &[ConfigEnumOption],
        current: &ConfigValue,
        error: State<Option<String>>,
    ) -> Element {
        let set = self.setter();
        let chosen = match current {
            ConfigValue::String(v) => options.iter().find(|o| o.value == *v),
            _ => None,
        };
        let shown =
            chosen.map_or_else(|| tr!("settings-plugins-field-choose"), |o| o.label.clone());
        let options = options.to_vec();
        let selected = chosen.map(|o| o.value.clone());
        Button::new(shown)
            .ghost()
            .small()
            .icon(freya::icons::lucide::chevrons_up_down())
            .on_press(move |e: Event<PressEventData>| {
                let anchor = notin_ui_kit::press_anchor(e.data());
                let entries = options.iter().map(|o| {
                    let set = set.clone();
                    let value = o.value.clone();
                    ActionEntry::Item(
                        Action::new(o.label.clone(), move |()| {
                            notin_ui_kit::ModalController::get().close();
                            let mut error = error;
                            error.set(set(ConfigValue::String(value.clone())));
                        })
                        .checked(selected.as_deref() == Some(o.value.as_str())),
                    )
                });
                Popover::new(anchor, ActionList::new(entries).width(240.0))
                    .width(240.0)
                    .side(PopoverSide::Below)
                    .align(PopoverAlign::End)
                    .open();
            })
            .into_element()
    }

    #[sismo::function("settings::schema_color")]
    fn color(
        &self,
        current: &ConfigValue,
        error: State<Option<String>>,
        mut wheel_open: State<bool>,
    ) -> Element {
        let p = palette();
        let set = self.setter();
        let color = match current {
            ConfigValue::Color(c) => rgba(*c),
            _ => p.accent,
        };
        rect()
            .spacing(8.0)
            .cross_align(Alignment::End)
            .child(
                rect()
                    .width(Size::px(32.0))
                    .height(Size::px(32.0))
                    .corner_radius(16.0)
                    .background(color)
                    .border(
                        Border::new()
                            .fill(p.line_strong)
                            .width(1.0)
                            .alignment(BorderAlignment::Outer),
                    )
                    .a11y_role(AccessibilityRole::Button)
                    .a11y_alt(tr!("settings-plugins-field-color"))
                    .on_tap(move |_| {
                        let next = !wheel_open();
                        wheel_open.set(next);
                    }),
            )
            .maybe_child(wheel_open().then(|| {
                ColorWheel::new()
                    .swatches(notin_ui_kit::theme::ACCENT_SWATCHES.to_vec())
                    .allow_custom(true)
                    .initial(color)
                    .width(260.0)
                    .on_change(move |c: Color| {
                        let mut error = error;
                        error.set(set(ConfigValue::Color(packed(c))));
                    })
            }))
            .into_element()
    }

    /// The chosen file's name and a picker; the file is copied next to
    /// the plugin so it survives the original moving.
    #[sismo::function("settings::schema_file")]
    fn file(
        &self,
        extensions: &[String],
        current: &ConfigValue,
        error: State<Option<String>>,
    ) -> Element {
        let set = self.setter();
        let shown = match current {
            ConfigValue::FilePath(path) if !path.is_empty() => std::path::Path::new(path)
                .file_name()
                .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned()),
            _ => tr!("settings-plugins-field-no-file"),
        };
        let extensions = extensions.to_vec();
        let key = self.field.key.clone();
        rect()
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(8.0)
            .child(Text::new(shown).role(TextRole::Meta).lines(1))
            .child(Button::new(tr!("settings-plugins-field-choose-file")).ghost().small().on_press(move |_| {
                let set = set.clone();
                let extensions = extensions.clone();
                let key = key.clone();
                spawn(traced!("task::settings::schema_file", async move {
                    let exts: Vec<&str> = extensions.iter().map(String::as_str).collect();
                    match crate::files::pick(&tr!("settings-plugins-field-pick-file"), &exts, &[]).await {
                        Ok(Some(picked)) => {
                            let dir = crate::plugins::dynamic::plugins_dir()
                                .join(".files")
                                .join(&key);
                            let path = dir.join(&picked.name);
                            let stored = std::fs::create_dir_all(&dir)
                                .and_then(|()| std::fs::write(&path, &picked.bytes));
                            let mut error = error;
                            match stored {
                                Ok(()) => error.set(set(ConfigValue::FilePath(
                                    path.to_string_lossy().into_owned(),
                                ))),
                                Err(err) => {
                                    error
                                        .set(Some(tr!("settings-plugins-field-save-failed", "error" => err.user_message())));
                                }
                            }
                        }
                        Ok(None) => {}
                        Err(err) => tracing::warn!("plugin file: {err}"),
                    }
                }));
            }))
            .into_element()
    }

    /// A button; one with a confirmation asks for a second tap.
    #[sismo::function("settings::schema_action")]
    fn action(
        &self,
        button_label: &str,
        needs_confirm: bool,
        mut error: State<Option<String>>,
    ) -> Element {
        let set = self.setter();
        if needs_confirm {
            return ConfirmButton::new(button_label.to_owned(), move |()| {
                error.set(set(ConfigValue::Trigger));
            })
            .variant(ButtonVariant::Tonal)
            .into_element();
        }
        Button::new(button_label.to_owned())
            .tonal()
            .in_row()
            .on_press(move |_| error.set(set(ConfigValue::Trigger)))
            .into_element()
    }

    /// What changes the value, at the end of the row.
    fn control(
        &self,
        current: &ConfigValue,
        text: State<String>,
        error: State<Option<String>>,
        wheel_open: State<bool>,
    ) -> Element {
        match &self.field.kind {
            ConfigFieldKind::Bool => self.switch(current, error),
            ConfigFieldKind::Int { min, max } if max - min <= STEPPER_RANGE => {
                self.stepper(current, (*min, *max), error)
            }
            ConfigFieldKind::Int { min, max } => self.int_text(text, (*min, *max), error),
            ConfigFieldKind::Float { min, max, step } => {
                self.slider(current, (*min, *max, *step), error)
            }
            ConfigFieldKind::String { max_len } => self.text(text, *max_len, error),
            ConfigFieldKind::Enum { options } => self.menu(options, current, error),
            ConfigFieldKind::Color => self.color(current, error, wheel_open),
            ConfigFieldKind::FilePath { extensions } => self.file(extensions, current, error),
            ConfigFieldKind::Action {
                button_label,
                confirm,
            } => self.action(button_label, confirm.is_some(), error),
        }
    }
}

impl Component for FieldRow {
    #[sismo::function("settings::field_row")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let current = self.current();
        let error = use_state(|| None::<String>);
        let text = use_state({
            let current = current.clone();
            move || match current {
                ConfigValue::String(s) | ConfigValue::FilePath(s) => s,
                ConfigValue::Int(n) => n.to_string(),
                ConfigValue::Float(f) => f.to_string(),
                ConfigValue::Bool(_) | ConfigValue::Color(_) | ConfigValue::Trigger => {
                    String::new()
                }
            }
        });
        let wheel_open = use_state(|| false);
        let row = ListRow::new(self.field.label.clone())
            .subtitle(self.field.help.clone())
            .explained();
        let row = match &self.field.kind {
            ConfigFieldKind::Enum { options } if options.len() <= SEGMENTED_OPTIONS => {
                row.choice(self.segmented(options, &current, error))
            }
            _ => row.trailing(Trailing::Element(
                self.control(&current, text, error, wheel_open),
            )),
        };
        rect()
            .width(Size::fill())
            .child(row)
            .maybe_child(error.read().clone().map(|why| {
                rect()
                    .padding((0.0, 16.0, 10.0, 16.0))
                    .child(Text::new(why).role(TextRole::Meta).color(p.danger))
            }))
    }
}
