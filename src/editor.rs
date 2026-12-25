//! The markdown editor as NotIn Plus uses it everywhere: notes, canvas text
//! boxes, annotations.
//!
//! On top of [`freya_markdown_editor`] it adds reference chips for
//! `notein://` links, a `/ref` section fed by search, links that open
//! through the shell, the theme of the active palette and the user's
//! markdown-marks setting.

pub(crate) mod crop;
mod forms;
pub(crate) mod images;
pub(crate) mod interlinear;
mod live;
mod snapshot;

pub use live::LIVE_QUOTE;
pub use snapshot::SnapshotSink;

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use freya::prelude::*;
use freya_markdown_editor::prelude::*;
use notin_i18n::tr;
use notin_plugin::bookmark::SourceRef;
use notin_plugin::services::Placement;
use notin_ui_kit::theme::{Palette, palette};
use notin_ui_kit::{Lazy, RefChip, press_anchor, tokens};

use crate::broken::menu::Link;
use crate::broken::{self, Home, Standing};
use crate::deep_link;
use crate::references::{self, Insert};
use crate::state::LibraryView;

/// Editor theme for the active palette.
#[must_use]
#[sismo::function("editor::theme")]
pub fn theme(p: &Palette) -> EditorTheme {
    let mut theme = if p.dark {
        EditorTheme::dark()
    } else {
        EditorTheme::light()
    };
    theme.body_size = tokens::text::BODY;
    theme.heading_sizes = [22.0, 19.0, 16.5, 15.0, 14.0, 13.5];
    let colors = &mut theme.colors;
    colors.text = p.t1;
    colors.muted = p.t2;
    colors.placeholder = p.t3;
    colors.accent = p.accent;
    colors.caret = p.accent;
    // The selection paints over highlights and backgrounds: an opaque one
    // hides the color just applied to the text it still covers.
    colors.selection = p.accent.with_a(if p.dark { 90 } else { 70 });
    colors.surface = p.s2;
    colors.border = p.line;
    colors.code_background = p.s3;
    colors.code_text = p.t1;
    colors.quote_bar = p.line_strong;
    colors.highlight = p.highlighters[0].with_a(180);
    colors.popup_background = p.s2;
    colors.popup_selected = p.s4;
    colors.popup_text = p.t1;
    colors.popup_muted = p.t2;
    theme
}

/// Whether editors show `**markdown**` marks near the caret.
#[must_use]
#[sismo::function("editor::show_marks")]
pub fn show_marks() -> bool {
    crate::settings::SettingsStore::try_get().is_some_and(|s| s.read().notes.show_markdown_marks)
}

/// Whether quoted content is inserted as a live quote.
#[must_use]
#[sismo::function("editor::live_quotes")]
pub fn live_quotes() -> bool {
    crate::settings::SettingsStore::try_get().is_none_or(|s| s.read().notes.live_quotes)
}

/// A configured [`MarkdownEditor`] over `value`, with nowhere to keep
/// pictures.
pub fn editor(value: impl Into<Writable<String>>, controller: EditorController) -> MarkdownEditor {
    configure(MarkdownEditor::new(value).controller(controller))
}

/// [`editor`] for a text box of `board`, which belongs to `item`: pictures
/// of other documents land on the canvas beside the box.
pub fn editor_on_board(
    value: impl Into<Writable<String>>,
    controller: EditorController,
    item: Option<crate::library::model::ItemId>,
    board: Arc<Mutex<crate::canvas::Board>>,
) -> MarkdownEditor {
    let sink = item.map_or(SnapshotSink::Nowhere, |item| SnapshotSink::Board {
        item,
        board,
    });
    configure_with(MarkdownEditor::new(value).controller(controller), sink)
}

thread_local! {
    /// Editors of document bodies, by document, for what is dropped on
    /// a document that is open: the host inserts it through the editor
    /// (caret, undo, collaboration) instead of under it.
    static BODY_EDITORS: std::cell::RefCell<std::collections::HashMap<crate::library::model::ItemId, Vec<EditorController>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// A mounted editor of `item`'s body: the one of the first pane showing
/// it.
#[must_use]
pub(crate) fn body_editor(item: crate::library::model::ItemId) -> Option<EditorController> {
    BODY_EDITORS.with(|editors| {
        let mut editors = editors.borrow_mut();
        let list = editors.get_mut(&item)?;
        list.retain(EditorController::is_mounted);
        list.first().copied()
    })
}

/// [`configure`] for the body of `item`: its images load from the item's
/// folder and new ones are stored there.
#[must_use]
#[sismo::function("editor::configure_for")]
pub fn configure_for(
    editor: MarkdownEditor,
    item: crate::library::model::ItemId,
) -> MarkdownEditor {
    if let Some(controller) = editor.controller_handle() {
        BODY_EDITORS.with(|editors| {
            let mut editors = editors.borrow_mut();
            let list = editors.entry(item).or_default();
            let known = list.contains(&controller);
            list.retain(|known| known.is_mounted() && *known != controller);
            if !known {
                // Its links can be listed from now on.
                broken::changes().beat();
            }
            list.push(controller);
        });
    }
    let images = images::ItemImages::new(item);
    configure_with(editor, SnapshotSink::Note(item))
        .image_picker(images.picker())
        .decorator(images)
}

/// Set `editor` up the way every editor in NotIn Plus is, with nowhere to
/// keep pictures of other documents.
#[must_use]
pub fn configure(editor: MarkdownEditor) -> MarkdownEditor {
    configure_with(editor, SnapshotSink::Nowhere)
}

/// Set `editor` up the way every editor in NotIn Plus is; pictures of other
/// documents ("Insert as image") go to `sink`.
#[sismo::function("editor::configure")]
pub fn configure_with(editor: MarkdownEditor, sink: SnapshotSink) -> MarkdownEditor {
    let home = editor.controller_handle().map(Home::Editor);
    let editor = editor
        .theme(theme(&palette()))
        // Menus stay in what the system bars and the keyboard leave visible.
        .popup_area(notin_ui_kit::safe_frame())
        .syntax_reveal(show_marks())
        // Long notes build their blocks as they scroll into view and drop
        // them again once they scroll away: every mounted text block
        // listens to global pointer events, so a note read end to end
        // must not keep hundreds of them alive.
        .block_shell(|block| {
            Lazy::new(block.content)
                .height_hint(block.height_hint)
                .pinned(block.pinned)
                .recycle(true)
                .into_element()
        })
        .decorator(SchemeEmbed::new(deep_link::SCHEME, move |embed| {
            let chip = Chip {
                home: home.clone().filter(|_| !embed.read_only),
                target: SourceRef::from_link(embed.url),
                written: embed.label.to_owned(),
                ink: embed.theme.colors.text,
                zoom: embed.theme.zoom,
            };
            if references::place_of(&chip.target).is_some() {
                PlaceChip(chip).into_element()
            } else {
                chip.into_element()
            }
        }))
        .decorator(live::LiveQuotes)
        .on_link(|url| {
            crate::plugins::navigate::open(&SourceRef::from_link(url), Placement::Preferred);
        })
        .on_paste({
            let sink = sink.clone();
            move |text, controller| {
                let place = references::pasted_link(text).filter(references::pictured);
                let Some(target) = place else {
                    return false;
                };
                forms::offer(target, controller, sink.clone());
                true
            }
        })
        .on_input_context(crate::soft_keyboard::input_context)
        .on_request_keyboard(crate::soft_keyboard::show_soon)
        .suggestions(
            SuggestionGroup::with_document(
                tr!("editor-suggest-references"),
                move |query, document| {
                    sismo::scope!("editor::reference_suggestions");
                    let data = LibraryView::get().data();
                    // What the note already cites ranks first among places inside
                    // documents (see `SearchQuery::near`).
                    let near = document
                        .link_urls()
                        .into_iter()
                        .filter(|url| url.starts_with(deep_link::SCHEME))
                        .map(SourceRef::from_link)
                        .collect();
                    references::suggestions(query, data.as_deref(), near)
                        .into_iter()
                        .filter(|found| found.insert != Insert::Image || sink.takes_pictures())
                        .map(|found| suggestion(found, &sink))
                        .collect()
                },
            )
            .keyword("ref"),
        )
        .slash_menu();
    #[cfg(feature = "math")]
    let editor = editor.decorator(freya_markdown_math::TypstMath);
    #[cfg(feature = "diagrams")]
    let editor = editor.decorator(freya_markdown_diagrams::MermaidDiagrams);
    editor
}

#[sismo::function("editor::suggestion")]
fn suggestion(found: references::Suggestion, sink: &SnapshotSink) -> Suggestion {
    match found.insert {
        Insert::Reference if references::pictured(&found.target) => {
            return place_suggestion(found, sink.clone());
        }
        Insert::Reference => {}
        Insert::Choose => return choose_suggestion(found, sink.clone()),
        Insert::Text => return quote_suggestion(found),
        Insert::Image => return snapshot_suggestion(found, sink.clone()),
    }
    let label = found.label.clone();
    let url = found.target.to_url();
    let action = match &found.target {
        SourceRef::Plugin {
            plugin_id,
            item,
            anchor,
            ..
        } => {
            let (kind, doc, anchor) = (
                plugin_id.clone(),
                notin_plugin::DocId(*item),
                anchor.clone(),
            );
            SuggestionAction::Run(SuggestionRun::new(move |controller| {
                sismo::scope!("editor::insert_reference");
                if let Some(kind) = crate::plugins::kind(&kind) {
                    kind.cited(doc, &anchor);
                }
                controller.insert_embed(&label, &url);
            }))
        }
        SourceRef::External { url } => SuggestionAction::InsertLink {
            label: found.label.clone(),
            url: url.clone(),
        },
        SourceRef::Canvas { .. } => SuggestionAction::InsertEmbed {
            label: found.label.clone(),
            url,
        },
    };
    Suggestion::new(found.label, action).detail(found.subtitle)
}

/// Entry for a place that is drawn: picking it asks how it goes in.
fn place_suggestion(found: references::Suggestion, sink: SnapshotSink) -> Suggestion {
    let data = LibraryView::get().peek_data();
    let shown = references::display(&found.target, data.as_deref());
    let target = found.target;
    let run = SuggestionRun::new(move |controller| {
        forms::offer(target.clone(), controller, sink.clone());
    });
    let entry = Suggestion::new(found.label, SuggestionAction::Run(run))
        .detail(found.subtitle)
        .picture(shown.icon, shown.color.resolve(&palette()));
    if found.nested { entry.nested() } else { entry }
}

/// Entry that opens the canvas `found` to choose a place on it.
fn choose_suggestion(found: references::Suggestion, sink: SnapshotSink) -> Suggestion {
    let canvas = crate::collections::live::document_of(&found.target);
    let run = SuggestionRun::new(move |controller| {
        let Some(canvas) = canvas else {
            return;
        };
        let sink = sink.clone();
        crate::ink::choose::open(canvas, move |target| {
            if controller.is_mounted() {
                forms::offer(target, controller, sink);
            }
        });
    });
    Suggestion::new(found.label, SuggestionAction::Run(run))
        .detail(found.subtitle)
        .picture(freya::icons::lucide::crosshair(), palette().accent_text)
}

/// Entry that inserts what `found` points at as a block quote.
#[sismo::function("editor::quote_suggestion")]
fn quote_suggestion(found: references::Suggestion) -> Suggestion {
    let target = found.target;
    let kind_lives = match &target {
        SourceRef::Plugin { plugin_id, .. } => {
            crate::plugins::kind(plugin_id).is_none_or(|kind| kind.quotes_live())
        }
        SourceRef::Canvas { .. } | SourceRef::External { .. } => true,
    };
    let live = live_quotes() && kind_lives;
    let run = SuggestionRun::new(move |controller| {
        sismo::scope!("editor::insert_quote");
        let data = LibraryView::get().data();
        let Some(quote) = references::quote(&target, data.as_deref()) else {
            return;
        };
        if let SourceRef::Plugin {
            plugin_id,
            item,
            anchor,
            ..
        } = &target
            && let Some(kind) = crate::plugins::kind(plugin_id)
        {
            kind.cited(notin_plugin::DocId(*item), anchor);
        }
        let markdown = if live {
            references::live_quote_markdown(&quote, &target)
        } else {
            references::quote_markdown(&quote, &target)
        };
        controller.insert_markdown(&markdown);
    });
    let detail = if live {
        tr!("editor-quote-live", "source" => found.subtitle)
    } else {
        tr!("editor-quote-copy", "source" => found.subtitle)
    };
    Suggestion::new(found.label, SuggestionAction::Run(run))
        .detail(detail)
        .icon("❝")
}

/// Entry that puts what `found` points at in the document as pictures.
#[sismo::function("editor::snapshot_suggestion")]
fn snapshot_suggestion(found: references::Suggestion, sink: SnapshotSink) -> Suggestion {
    let target = found.target;
    let run = SuggestionRun::new(move |controller| {
        snapshot::insert(target.clone(), &sink, controller);
    });
    Suggestion::new(found.label, SuggestionAction::Run(run))
        .detail(tr!("editor-snapshot-copy", "source" => found.subtitle))
        .icon("▣")
}

/// Close the surface the editor sits in before a chip navigates away
/// (popovers and cards install it).
#[derive(Clone)]
pub struct CloseOnNavigate(pub Rc<dyn Fn()>);

impl PartialEq for CloseOnNavigate {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for CloseOnNavigate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CloseOnNavigate").finish_non_exhaustive()
    }
}

/// A [`Chip`] of a point or a zone: its name and colour change on the
/// canvas while the note is open.
#[derive(Clone, Debug, PartialEq)]
struct PlaceChip(Chip);

impl Component for PlaceChip {
    #[sismo::function("editor::place_chip")]
    fn render(&self) -> impl IntoElement {
        crate::pulse::use_pulse(crate::plugins::content::changes());
        self.0.draw()
    }
}

/// Inline chip for a `notein://` reference.
#[derive(Clone, Debug, PartialEq)]
struct Chip {
    /// Where it can be changed; `None` in a text that is only shown.
    home: Option<Home>,
    target: SourceRef,
    /// Label the link was written with.
    written: String,
    /// Text colour of the editor around it.
    ink: Color,
    zoom: f32,
}

impl Component for Chip {
    #[sismo::function("editor::chip")]
    fn render(&self) -> impl IntoElement {
        self.draw()
    }
}

impl Chip {
    fn draw(&self) -> Rect {
        let p = palette();
        let data = LibraryView::get().data();
        let mut shown = references::display(&self.target, data.as_deref());
        // A label written with more than the current one (a citation that
        // names its translation) keeps the extra; a renamed target does not
        // match and shows its new name.
        if !shown.broken
            && self.written.len() > shown.label.len()
            && self.written.starts_with(&shown.label)
        {
            shown.label.clone_from(&self.written);
        }
        let standing = if shown.broken || shown.deleted {
            broken::standing(&self.target, data.as_deref())
        } else {
            Standing::Fine
        };
        if standing != Standing::Fine && !shown.deleted && !self.written.trim().is_empty() {
            // What it was called says more than what is missing.
            shown.label.clone_from(&self.written);
        }
        // Only what is surely gone is called broken.
        let gone = standing.is_broken() || standing == Standing::NeedsPlugin;
        let target = self.target.clone();
        let link = (standing != Standing::Fine).then(|| Link {
            home: self.home.clone(),
            target: self.target.clone(),
            label: shown.label.clone(),
            standing,
        });
        let opens = link.is_none();
        rect()
            // It opened on pointer down; a card it sits in must not open too.
            .on_press(move |event: Event<PressEventData>| {
                event.stop_propagation();
                if let Some(link) = link.clone() {
                    link.open(press_anchor(&event));
                }
            })
            .on_pointer_down(move |event: Event<PointerEventData>| {
                sismo::scope!("editor::chip_open");
                event.stop_propagation();
                if !opens {
                    return;
                }
                let in_app = !matches!(target, SourceRef::External { .. });
                crate::plugins::navigate::open(&target, Placement::Preferred);
                if in_app && let Some(close) = try_consume_context::<CloseOnNavigate>() {
                    (close.0)();
                }
            })
            .child(
                RefChip::new(shown.label, shown.icon, shown.color.resolve(&p))
                    .broken(gone)
                    .faded(shown.deleted || (shown.broken && !gone))
                    .ink(self.ink)
                    .zoom(self.zoom),
            )
    }
}

/// A bordered editor field (annotation body, bookmark card).
#[derive(Clone, PartialEq)]
pub struct EditorField {
    value: Writable<String>,
    placeholder: Option<Cow<'static, str>>,
    min_height: f32,
    auto_focus: bool,
}

impl std::fmt::Debug for EditorField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditorField").finish_non_exhaustive()
    }
}

impl EditorField {
    #[must_use]
    pub fn new(value: impl Into<Writable<String>>) -> Self {
        Self {
            value: value.into(),
            placeholder: None,
            min_height: 96.0,
            auto_focus: false,
        }
    }

    #[must_use]
    pub fn placeholder(mut self, placeholder: impl Into<Cow<'static, str>>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    #[must_use]
    pub const fn min_height(mut self, height: f32) -> Self {
        self.min_height = height;
        self
    }

    #[must_use]
    pub const fn auto_focus(mut self) -> Self {
        self.auto_focus = true;
        self
    }
}

impl Component for EditorField {
    #[sismo::function("editor::field")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let controller = use_editor_controller();
        let auto_focus = self.auto_focus;
        use_hook(move || {
            if auto_focus {
                controller.focus_end();
            }
        });
        let focused = controller.has_focus();
        let mut field = editor(self.value.clone(), controller).width(Size::fill());
        if let Some(placeholder) = &self.placeholder {
            field = field.placeholder(placeholder.clone());
        }
        rect()
            .width(Size::fill())
            .min_height(Size::px(self.min_height))
            .padding((10.0, 12.0))
            .background(p.s3)
            .corner_radius(tokens::radius::MD)
            .maybe(focused, |r| {
                r.border(
                    Border::new()
                        .fill(p.accent)
                        .width(2.0)
                        .alignment(BorderAlignment::Inner),
                )
            })
            .child(field)
    }
}
