//! The [`MarkdownEditor`] component.

mod block;
pub(crate) mod formula;
mod grid;
pub(crate) mod header;
mod hint;
mod image;
mod link_bubble;
mod math;
mod paint;
mod properties;
mod reveal;
mod suggest;
mod table;
mod table_name;
mod text;

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::fmt;
use std::rc::Rc;

use freya::prelude::*;

pub use suggest::{
    BlockSuggestions, Suggestion, SuggestionAction, SuggestionGroup, SuggestionRun,
    SuggestionSource, SuggestionWays,
};

use self::block::{BlockView, TocEntry};
use self::formula::FormulaOverlays;
use self::suggest::{MenuSource, SlashMenu};
use crate::controller::{EditorController, EditorState, FoundText, ImagePicker, Line, RemoteCaret};
use crate::decorator::{Decorator, Decorators};
use crate::document::{Abbreviation, BlockId, BlockKind, Document, Inline, TextTarget};
use crate::ledger::Ledger;
use crate::markdown::{Dialect, Extensions, ParseOptions};
use crate::popup::PopupArea;
use crate::tap::{Swipe, TapExt as _};
use crate::theme::EditorTheme;

/// Text of the focused text field and its selection, as the platform input
/// method should see it. Offsets are bytes into `text`; `cursor == anchor`
/// for a plain caret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputContext {
    pub text: String,
    pub cursor: usize,
    pub anchor: usize,
}

/// Called when the input context changes other than by typing.
#[derive(Clone, Default)]
pub(crate) struct InputContextHandler(Option<InputContextCallback>);

type InputContextCallback = Rc<dyn Fn(&InputContext)>;

impl PartialEq for InputContextHandler {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl InputContextHandler {
    pub(crate) const fn is_set(&self) -> bool {
        self.0.is_some()
    }

    pub(crate) fn call(&self, context: &InputContext) {
        if let Some(handler) = &self.0 {
            handler(context);
        }
    }
}

/// Called with the URL of a pressed link.
#[derive(Clone, Default)]
pub(crate) struct LinkHandler(Option<LinkCallback>);

type LinkCallback = Rc<dyn Fn(&str)>;

impl PartialEq for LinkHandler {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl LinkHandler {
    pub(crate) fn call(&self, url: &str) {
        if let Some(handler) = &self.0 {
            handler(url);
        }
    }
}

/// Offered every paste before the editor inserts it.
#[derive(Clone, Default)]
pub(crate) struct PasteHandler(Option<PasteCallback>);

type PasteCallback = Rc<dyn Fn(&str, EditorController) -> bool>;

impl PartialEq for PasteHandler {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl PasteHandler {
    pub(crate) fn call(&self, text: &str, controller: EditorController) -> bool {
        self.0
            .as_ref()
            .is_some_and(|handler| handler(text, controller))
    }
}

/// Called when a button of the editor put the caret in a text field, so a
/// soft keyboard that only opens for taps on the field itself can be asked
/// for.
#[derive(Clone, Default)]
pub(crate) struct KeyboardRequest(Option<Rc<dyn Fn()>>);

impl PartialEq for KeyboardRequest {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl KeyboardRequest {
    pub(crate) fn call(&self) {
        if let Some(handler) = &self.0 {
            handler();
        }
    }
}

/// A block as handed to [`MarkdownEditor::block_shell`], to be wrapped in
/// whatever the host puts around every block.
#[derive(Clone, PartialEq)]
pub struct BlockShell {
    pub block: BlockId,
    /// Height the block will most likely take, from its kind and text,
    /// for shells that hold its place before building it.
    pub height_hint: f32,
    /// Whether the block must be built even while off screen: the caret
    /// or someone else's caret is in it.
    pub pinned: bool,
    /// The block itself.
    pub content: Element,
}

impl fmt::Debug for BlockShell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BlockShell")
            .field("block", &self.block)
            .field("height_hint", &self.height_hint)
            .field("pinned", &self.pinned)
            .finish_non_exhaustive()
    }
}

/// Wraps every block, see [`MarkdownEditor::block_shell`].
#[derive(Clone, Default)]
struct BlockShellHandler(Option<Rc<dyn Fn(BlockShell) -> Element>>);

impl PartialEq for BlockShellHandler {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

impl BlockShellHandler {
    fn wrap(&self, shell: BlockShell) -> Element {
        match &self.0 {
            Some(handler) => handler(shell),
            None => shell.content,
        }
    }
}

/// Values every block needs, compared cheaply between renders.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each one is a separate fact about the editor"
)]
#[derive(Clone, PartialEq)]
pub(crate) struct Shared {
    pub(crate) controller: EditorController,
    pub(crate) theme: Rc<EditorTheme>,
    pub(crate) decorators: Decorators,
    pub(crate) slash: SlashMenu,
    pub(crate) on_link: LinkHandler,
    pub(crate) on_paste: PasteHandler,
    pub(crate) request_keyboard: KeyboardRequest,
    pub(crate) on_input_context: InputContextHandler,
    pub(crate) read_only: bool,
    /// Hides the wash of the selection, which would tint the colour.
    pub(crate) adjusting: bool,
    /// See [`EditorController::set_reading`].
    pub(crate) reading: bool,
    /// Row or column to mark, with its table.
    pub(crate) marked: Option<(BlockId, Line)>,
    /// Where the suggestions stick to the bottom, see
    /// [`MarkdownEditor::dock_suggestions`].
    pub(crate) dock: Option<Area>,
    pub(crate) reorderable: bool,
    pub(crate) syntax_reveal: bool,
    pub(crate) abbreviations: Rc<Vec<Abbreviation>>,
    /// Other people's carets, with the text field each is in.
    pub(crate) remote_carets: Rc<Vec<(TextTarget, RemoteCaret)>>,
    pub(crate) found: Rc<Vec<FoundText>>,
}

/// Hosts may hand a fresh one every render; that changes nothing shown.
#[derive(Clone, Default)]
struct LedgerHandle(Option<Rc<dyn Ledger>>);

impl PartialEq for LedgerHandle {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

/// Block based Markdown editor and viewer.
///
/// The markdown string in [`Self::new`] is the source of truth: it is parsed
/// on mount, re-parsed whenever it changes from outside, and rewritten (in
/// the configured [`Dialect`]) after every edit.
///
/// ```rust,no_run
/// # use freya::prelude::*;
/// # use freya_markdown_editor::prelude::*;
/// fn app() -> impl IntoElement {
///     let notes = use_state(|| String::from("# Hello\n\nStart **typing**"));
///     let controller = use_editor_controller();
///     rect()
///         .child(MarkdownToolbar::new(controller))
///         .child(
///             MarkdownEditor::new(notes)
///                 .controller(controller)
///                 .slash_menu()
///                 .placeholder("Write something…")
///                 .padding(16.)
///                 .expanded(),
///         )
/// }
/// ```
#[derive(Clone, PartialEq)]
pub struct MarkdownEditor {
    value: Option<Writable<String>>,
    controller: Option<EditorController>,
    read_only: Option<bool>,
    dialect: Dialect,
    extensions: Extensions,
    decorators: Decorators,
    theme: Option<EditorTheme>,
    placeholder: Option<Cow<'static, str>>,
    slash: SlashMenu,
    reorderable: bool,
    syntax_reveal: bool,
    on_link: LinkHandler,
    on_paste: PasteHandler,
    dock: Option<Area>,
    mentions: Option<Rc<str>>,
    request_keyboard: KeyboardRequest,
    on_input_context: InputContextHandler,
    block_shell: BlockShellHandler,
    ledger: LedgerHandle,
    image_picker: Option<ImagePicker>,
    popup_area: Option<Area>,
    remote_carets: Vec<RemoteCaret>,
    found: Rc<Vec<FoundText>>,
    layout: LayoutData,
    text_style: TextStyleData,
    key: DiffKey,
}

impl fmt::Debug for MarkdownEditor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MarkdownEditor")
            .field("dialect", &self.dialect)
            .field("read_only", &self.read_only)
            .field("decorators", &self.decorators)
            .finish_non_exhaustive()
    }
}

impl Default for MarkdownEditor {
    /// An editor driven only by its [`EditorController`].
    fn default() -> Self {
        Self {
            value: None,
            controller: None,
            read_only: None,
            dialect: Dialect::Rich,
            extensions: Extensions::default(),
            decorators: Decorators::default(),
            theme: None,
            placeholder: None,
            slash: SlashMenu::default(),
            reorderable: false,
            syntax_reveal: false,
            on_link: LinkHandler::default(),
            on_paste: PasteHandler::default(),
            request_keyboard: KeyboardRequest::default(),
            dock: None,
            mentions: None,
            on_input_context: InputContextHandler::default(),
            block_shell: BlockShellHandler::default(),
            ledger: LedgerHandle::default(),
            image_picker: None,
            popup_area: None,
            remote_carets: Vec::new(),
            found: Rc::default(),
            layout: LayoutData::default(),
            text_style: TextStyleData::default(),
            key: DiffKey::None,
        }
    }
}

impl MarkdownEditor {
    /// Edit the markdown held by `value`.
    #[must_use]
    pub fn new(value: impl Into<Writable<String>>) -> Self {
        Self {
            value: Some(value.into()),
            ..Self::default()
        }
    }

    /// Share state with toolbars and buttons. Without one the editor owns
    /// a private controller.
    #[must_use]
    pub const fn controller(mut self, controller: EditorController) -> Self {
        self.controller = Some(controller);
        self
    }

    /// The controller given with [`Self::controller`], for hosts that
    /// act on the editor from outside (inserting what was dropped on it).
    #[must_use]
    pub const fn controller_handle(&self) -> Option<EditorController> {
        self.controller
    }

    /// Force read only (`true`) or edit mode (`false`). When unset the
    /// controller's mode is used, so it can be toggled at runtime with
    /// [`EditorController::set_read_only`].
    #[must_use]
    pub const fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = Some(read_only);
        self
    }

    /// Dialect used when writing the value back. Defaults to
    /// [`Dialect::Rich`].
    #[must_use]
    pub const fn dialect(mut self, dialect: Dialect) -> Self {
        self.dialect = dialect;
        self
    }

    #[must_use]
    pub const fn extensions(mut self, extensions: Extensions) -> Self {
        self.extensions = extensions;
        self
    }

    #[must_use]
    pub fn decorator(mut self, decorator: impl Decorator + 'static) -> Self {
        self.decorators = self.decorators.with(decorator);
        self
    }

    #[must_use]
    pub fn decorators(mut self, decorators: Decorators) -> Self {
        self.decorators = decorators;
        self
    }

    #[must_use]
    pub fn theme(mut self, theme: EditorTheme) -> Self {
        self.theme = Some(theme);
        self
    }

    /// Hint shown while the document is empty.
    #[must_use]
    pub fn placeholder(mut self, placeholder: impl Into<Cow<'static, str>>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// Add a section to the `/` menu. Sources are listed in the order they
    /// are added.
    #[must_use]
    pub fn suggestions(mut self, source: impl SuggestionSource + 'static) -> Self {
        Rc::make_mut(&mut self.slash.0).push(MenuSource::Custom(Rc::new(source)));
        self
    }

    /// Enable the `/` menu with the built in [`BlockSuggestions`].
    #[must_use]
    pub fn slash_menu(mut self) -> Self {
        Rc::make_mut(&mut self.slash.0).push(MenuSource::Blocks);
        self
    }

    /// Show a drag handle next to every block (edit mode only), in the 20 px
    /// at its left: give the editor that much padding. Blocks can
    /// always be moved from code with [`EditorController::move_block`] and
    /// friends, or with Ctrl+Shift+Up/Down.
    #[must_use]
    pub const fn reorderable(mut self, reorderable: bool) -> Self {
        self.reorderable = reorderable;
        self
    }

    /// Show the markdown source of bold, italic, code, links and the other
    /// formatting with markdown syntax while the caret touches it, like
    /// Obsidian or Typora. Styling that only exists as HTML (underline,
    /// colors, fonts) keeps being edited visually.
    #[must_use]
    pub const fn syntax_reveal(mut self, syntax_reveal: bool) -> Self {
        self.syntax_reveal = syntax_reveal;
        self
    }

    /// Other people's carets and selections, drawn in their colors with
    /// their names.
    #[must_use]
    pub fn remote_carets(mut self, carets: Vec<RemoteCaret>) -> Self {
        self.remote_carets = carets;
        self
    }

    /// Words to wash, for a host that looks for them; see
    /// [`EditorController::found_bounds`] to bring one into view.
    #[must_use]
    pub fn found(mut self, found: Rc<Vec<FoundText>>) -> Self {
        self.found = found;
        self
    }

    /// Where the formulas of this document find the other ones, see
    /// [`Ledger`]. Call [`EditorController::refresh_values`] when what it
    /// says changes.
    #[must_use]
    pub fn ledger(mut self, ledger: Rc<dyn Ledger>) -> Self {
        self.ledger = LedgerHandle(Some(ledger));
        self
    }

    /// How people choose image files, see [`ImagePicker`]. It also turns on
    /// the image entries of the toolbar and the `/` menu.
    #[must_use]
    pub fn image_picker(mut self, picker: ImagePicker) -> Self {
        self.image_picker = Some(picker);
        self
    }

    /// Region (window coordinates) the menus of blocks and images must stay
    /// inside. Defaults to the window; pass the part left visible when
    /// something covers it, like a soft keyboard drawn over the window.
    #[must_use]
    pub const fn popup_area(mut self, area: Area) -> Self {
        self.popup_area = Some(area);
        self
    }

    /// Show the suggestions of `/` and `@` stuck to the bottom of `area`
    /// (window coordinates) and as wide, the best one last, next to what
    /// is under it, like a bar over the soft keyboard. `None` opens them
    /// beside the line.
    #[must_use]
    pub const fn dock_suggestions(mut self, area: Option<Area>) -> Self {
        self.dock = area;
        self
    }

    /// Open the suggestions of the group with this
    /// [`keyword`](SuggestionGroup::keyword) when typing `@`.
    #[must_use]
    pub fn mentions(mut self, keyword: impl Into<Rc<str>>) -> Self {
        self.mentions = Some(keyword.into());
        self
    }

    /// Called when one of the editor's own buttons (like the one that opens
    /// the source of a formula) puts the caret in a text field. Platforms
    /// whose soft keyboard only opens when the field itself is tapped show it
    /// from here.
    #[must_use]
    pub fn on_request_keyboard(mut self, request: impl Fn() + 'static) -> Self {
        self.request_keyboard = KeyboardRequest(Some(Rc::new(request)));
        self
    }

    /// Called when a link is pressed: always in read only mode, with Ctrl
    /// (or Cmd) held while editing.
    #[must_use]
    pub fn on_link(mut self, on_link: impl Fn(&str) + 'static) -> Self {
        self.on_link = LinkHandler(Some(Rc::new(on_link)));
        self
    }

    /// Offer `on_paste` the text about to be pasted, with the controller
    /// to insert something else for it. Returning `true` means the host
    /// takes care of it and the editor inserts nothing.
    #[must_use]
    pub fn on_paste(mut self, on_paste: impl Fn(&str, EditorController) -> bool + 'static) -> Self {
        self.on_paste = PasteHandler(Some(Rc::new(on_paste)));
        self
    }

    /// Called with the focused text field's text and selection when they
    /// change other than by typing: on focus, when the caret jumps, after
    /// edits the editor makes itself. Platform input methods that keep their
    /// own copy of the text (the Android soft keyboard) need it to suggest
    /// and correct words.
    #[must_use]
    pub fn on_input_context(mut self, on_input_context: impl Fn(&InputContext) + 'static) -> Self {
        self.on_input_context = InputContextHandler(Some(Rc::new(on_input_context)));
        self
    }

    /// Put `shell` around every block. Hosts use it to build blocks only
    /// as they scroll into view: the [`BlockShell`] carries a height to
    /// hold meanwhile and whether the block is needed off screen anyway.
    #[must_use]
    pub fn block_shell(mut self, shell: impl Fn(BlockShell) -> Element + 'static) -> Self {
        self.block_shell = BlockShellHandler(Some(Rc::new(shell)));
        self
    }
}

impl KeyExt for MarkdownEditor {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl LayoutExt for MarkdownEditor {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for MarkdownEditor {}

impl TextStyleExt for MarkdownEditor {
    fn text_style_data_mut(&mut self) -> &mut TextStyleData {
        &mut self.text_style
    }
}

#[derive(Default)]
struct Sync {
    text: Option<String>,
    revision: u64,
}

impl Component for MarkdownEditor {
    #[allow(
        clippy::too_many_lines,
        reason = "one pass over the document, block by block"
    )]
    #[cfg_attr(feature = "sismo", sismo::function("markdown::editor"))]
    fn render(&self) -> impl IntoElement {
        let context_theme = use_try_consume::<EditorTheme>();
        let theme = Rc::new(self.theme.clone().or(context_theme).unwrap_or_default());
        provide_context(PopupArea(self.popup_area));
        let parse = ParseOptions {
            extensions: self.extensions,
            embed: self.decorators.embed_filter(),
        };

        let initial = self
            .value
            .as_ref()
            .map(|value| value.peek().clone())
            .unwrap_or_default();
        let initial_parse = parse.clone();
        let owned = use_hook(move || {
            EditorController::create(Document::parse_with(&initial, &initial_parse))
        });
        crate::profile::mark_unmount();
        let controller = self.controller.unwrap_or(owned);
        use_hook(move || controller.set_parse_options(parse));
        if let Some(read_only) = self.read_only {
            controller.set_read_only(read_only);
        }
        controller.set_image_picker(self.image_picker.clone());
        controller.set_mentions(self.mentions.clone());
        controller.set_ledger(self.ledger.0.clone());
        use_hook(move || controller.refresh_values());

        use_value_sync(self.value.clone(), controller, self.dialect);

        let view = controller.view();
        let document = &view.document;
        crate::profile::count_document(document);
        let read_only = view.read_only;
        let shared = Shared {
            controller,
            theme: theme.clone(),
            decorators: self.decorators.clone(),
            slash: self.slash.clone(),
            on_link: self.on_link.clone(),
            on_paste: self.on_paste.clone(),
            request_keyboard: self.request_keyboard.clone(),
            on_input_context: self.on_input_context.clone(),
            read_only,
            adjusting: view.adjusting,
            reading: view.reading,
            marked: view.marked,
            dock: self.dock,
            reorderable: self.reorderable,
            syntax_reveal: self.syntax_reveal,
            abbreviations: Rc::new(document.abbreviations.clone()),
            remote_carets: Rc::new(remote_targets(document, &self.remote_carets)),
            found: Rc::clone(&self.found),
        };

        let empty = matches!(
            document.blocks(),
            [only] if matches!(&only.kind, BlockKind::Paragraph(content) if content.is_empty())
        );
        let placeholder = empty
            .then(|| self.placeholder.as_ref().map(ToString::to_string))
            .flatten();
        let toc = toc_entries(document);
        let focused = view.selection.map(|selection| selection.target);
        // Only the width: scrolling moves the area and must not re-render.
        let mut width = use_state(|| 0f32);
        let measured_width = *width.read();

        let request_keyboard = self.request_keyboard.clone();
        let swipe = use_hook(|| Rc::new(Cell::new(Swipe::default())));
        let (finger_down, finger_moved, finger_up) = (Rc::clone(&swipe), Rc::clone(&swipe), swipe);

        #[cfg(feature = "sismo")]
        sismo::scope!("markdown::editor_blocks");
        let blocks = document.blocks().iter().map(|block| {
            let toc_len = toc.len();
            let toc = if matches!(block.kind, BlockKind::TableOfContents) {
                toc.clone()
            } else {
                Vec::new()
            };
            let id = block.id;
            let caret = view
                .caret
                .filter(|request| request.selection.target.block == id);
            let focused = focused.filter(|target| target.block == id);
            // Not for a remote caret: mounting a block off screen to show it
            // lets its height change out of sight and shift what is in view.
            let pinned = caret.is_some() || focused.is_some();
            let height_hint = hint::height_hint(block, &theme, measured_width, toc_len);
            let content = BlockView {
                block: Rc::clone(block),
                ordinal: document.ordinal(id),
                caret,
                focused,
                toc,
                placeholder: placeholder.clone(),
                shared: shared.clone(),
            }
            .into_element();
            rect()
                .key(id)
                .width(Size::fill())
                .on_sized(move |event: Event<SizedEventData>| {
                    controller.record_block_area(id, event.area.min_y(), event.area.max_y());
                })
                .child(self.block_shell.wrap(BlockShell {
                    block: id,
                    height_hint,
                    pinned,
                    content,
                }))
                .into_element()
        });

        let mut text_style = TextStyleData {
            color: Some(theme.colors.text.into()),
            font_size: Some(theme.body_size.into()),
            ..TextStyleData::default()
        };
        overlay_text_style(&mut text_style, &self.text_style);

        rect()
            .layout(self.layout.clone())
            .text_style(text_style)
            .on_sized(move |event: Event<SizedEventData>| {
                controller.record_root_top(event.area.min_y());
                width.set_if_modified(event.area.width());
            })
            .on_pointer_down(move |event: Event<PointerEventData>| {
                if matches!(event.data(), PointerEventData::Touch(_)) {
                    finger_down.set(Swipe::starting(event.global_location()));
                }
            })
            .on_capture_global_pointer_move(move |event: Event<PointerEventData>| {
                finger_moved.set(finger_moved.get().moved(event.global_location()));
            })
            .on_capture_global_pointer_up(move |event: Event<PointerEventData>| {
                finger_up
                    .replace(Swipe::default())
                    .lifted(event.global_location());
            })
            .on_tap(move |_| {
                if view.reading {
                    controller.set_reading(false);
                    controller.focus_end();
                    request_keyboard.call();
                    return;
                }
                if !read_only && controller.peek(super::controller::EditorState::selection_is_none)
                {
                    controller.focus_end();
                }
            })
            .children(blocks)
            .maybe_child((!read_only || view.reading).then(|| FormulaOverlays {
                controller,
                theme: Rc::clone(&theme),
            }))
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

#[cfg_attr(feature = "sismo", sismo::function("markdown::toc_entries"))]
fn toc_entries(document: &Document) -> Vec<TocEntry> {
    if !document
        .blocks()
        .iter()
        .any(|block| matches!(block.kind, BlockKind::TableOfContents))
    {
        return Vec::new();
    }
    document
        .headings()
        .map(|(block, level, content)| TocEntry {
            block,
            level,
            text: Inline::plain_text(content),
        })
        .collect()
}

fn overlay_text_style(base: &mut TextStyleData, overlay: &TextStyleData) {
    base.color = overlay.color.clone().or_else(|| base.color.take());
    base.font_size = overlay.font_size.or(base.font_size);
    if !overlay.font_families.is_empty() {
        base.font_families.clone_from(&overlay.font_families);
    }
    base.text_align = overlay.text_align.or(base.text_align);
    base.text_height = overlay.text_height.or(base.text_height);
    base.text_overflow = overlay
        .text_overflow
        .clone()
        .or_else(|| base.text_overflow.take());
    base.text_shadows
        .extend(overlay.text_shadows.iter().copied());
    base.text_decoration = overlay.text_decoration.or(base.text_decoration);
    base.font_slant = overlay.font_slant.or(base.font_slant);
    base.font_weight = overlay.font_weight.or(base.font_weight);
    base.font_width = overlay.font_width.or(base.font_width);
    base.letter_spacing = overlay.letter_spacing.or(base.letter_spacing);
    base.font_features
        .extend(overlay.font_features.iter().cloned());
}

/// Keep `value` and the controller document in sync in both directions:
/// outside writes are parsed, edits are written back in `dialect`.
#[cfg_attr(feature = "sismo", sismo::function("markdown::use_value_sync"))]
fn use_value_sync(value: Option<Writable<String>>, controller: EditorController, dialect: Dialect) {
    let sync = use_hook(|| {
        Rc::new(RefCell::new(Sync {
            revision: controller.peek(EditorState::revision),
            ..Sync::default()
        }))
    });
    let dialect = use_reactive(&dialect);

    let incoming = value.clone();
    let incoming_sync = sync.clone();
    use_side_effect(move || {
        let Some(value) = &incoming else {
            return;
        };
        #[cfg(feature = "sismo")]
        sismo::scope!("markdown::value_sync_incoming");
        let text = value.read().clone();
        let mut sync = incoming_sync.borrow_mut();
        if sync.text.as_deref() == Some(text.as_str()) {
            return;
        }
        let fresh =
            sync.text.is_none() && controller.peek(|state| state.markdown(*dialect.peek())) == text;
        sync.text = Some(text.clone());
        if !fresh {
            controller.merge_markdown(&text);
        }
        sync.revision = controller.peek(EditorState::revision);
    });

    use_side_effect(move || {
        let revision = controller.revision();
        let Some(mut value) = value.clone() else {
            return;
        };
        // Written once, with what the adjustment ends in.
        if controller.peek(EditorState::is_adjusting) {
            return;
        }
        let mut sync = sync.borrow_mut();
        if revision == sync.revision {
            return;
        }
        sync.revision = revision;
        #[cfg(feature = "sismo")]
        sismo::scope!("markdown::value_sync_outgoing");
        let markdown = controller.peek(|state| state.written(*dialect.peek()));
        if sync.text.as_deref() != Some(markdown.as_str()) {
            sync.text = Some(markdown.clone());
            *value.write() = markdown;
        }
    });
}

/// `carets` with the text field of `document` each points at.
#[cfg_attr(feature = "sismo", sismo::function("markdown::remote_targets"))]
fn remote_targets(document: &Document, carets: &[RemoteCaret]) -> Vec<(TextTarget, RemoteCaret)> {
    if carets.is_empty() {
        return Vec::new();
    }
    let targets = document.targets();
    carets
        .iter()
        .filter_map(|caret| {
            let target = *targets.get(caret.position.target)?;
            Some((target, caret.clone()))
        })
        .collect()
}
