//! Shared editor state and the command API used by toolbars, shortcuts and
//! integrators.

mod values;

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use freya::prelude::*;

use crate::document::{
    Align, Atom, Block, BlockId, BlockKind, BlockType, CalloutKind, Caret, CellPos, Column,
    ColumnAlign, Document, Inline, Link, MarkFamily, MarkKind, Rgba, Summary, Table, TextRole,
    TextTarget, moved_index, utf16_len,
};
use crate::editor::SuggestionAction;
use crate::markdown::{Dialect, ParseOptions};

use self::values::Values;
pub(crate) use self::values::{FormulaRequest, Naming, NewFormula, NewPin, OpenFormula, Picking};

const HISTORY_LIMIT: usize = 256;
const TYPING_GROUP: Duration = Duration::from_millis(900);

/// Selection inside a single text target, in UTF-16 code units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub target: TextTarget,
    pub anchor: usize,
    pub head: usize,
}

/// Where the caret goes when the cells of a table change.
enum CaretMove {
    To(CellPos),
    /// Along with the cell it is in.
    Follow(Box<dyn Fn(CellPos) -> CellPos>),
}

impl Selection {
    #[must_use]
    pub const fn caret(target: TextTarget, offset: usize) -> Self {
        Self {
            target,
            anchor: offset,
            head: offset,
        }
    }

    #[must_use]
    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    #[must_use]
    pub const fn is_collapsed(&self) -> bool {
        self.anchor == self.head
    }
}

impl From<Caret> for Selection {
    fn from(caret: Caret) -> Self {
        Self::caret(caret.target, caret.offset)
    }
}

/// Request for the editor owning `selection.target` to move its caret and
/// take focus. `seq` grows monotonically so each request applies once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CaretRequest {
    pub(crate) seq: u64,
    pub(crate) selection: Selection,
}

pub(crate) struct EditorView {
    pub(crate) document: Rc<Document>,
    pub(crate) selection: Option<Selection>,
    pub(crate) caret: Option<CaretRequest>,
    pub(crate) read_only: bool,
    pub(crate) adjusting: bool,
    pub(crate) reading: bool,
    pub(crate) marked: Option<(BlockId, Line)>,
}

/// Formatting at the current selection, for toolbars.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent flags a toolbar reads to enable its buttons"
)]
pub struct ActiveFormat {
    pub target: Option<TextTarget>,
    pub block_type: Option<BlockType>,
    pub role: Option<TextRole>,
    pub align: Align,
    pub in_table: bool,
    pub has_selection: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub read_only: bool,
    marks: Vec<MarkKind>,
}

impl ActiveFormat {
    #[must_use]
    pub fn has(&self, family: MarkFamily) -> bool {
        self.marks.iter().any(|mark| mark.family() == family)
    }

    #[must_use]
    pub fn mark(&self, family: MarkFamily) -> Option<&MarkKind> {
        self.marks.iter().find(|mark| mark.family() == family)
    }

    #[must_use]
    pub fn link(&self) -> Option<&Link> {
        match self.mark(MarkFamily::Link) {
            Some(MarkKind::Link(link)) => Some(link),
            _ => None,
        }
    }

    #[must_use]
    pub fn color(&self) -> Option<Rgba> {
        match self.mark(MarkFamily::Color) {
            Some(MarkKind::Color(color)) => Some(*color),
            _ => None,
        }
    }

    #[must_use]
    pub fn background(&self) -> Option<Rgba> {
        match self.mark(MarkFamily::Background) {
            Some(MarkKind::Background(color)) => Some(*color),
            _ => None,
        }
    }

    #[must_use]
    pub fn font_family(&self) -> Option<&str> {
        match self.mark(MarkFamily::FontFamily) {
            Some(MarkKind::FontFamily(family)) => Some(family),
            _ => None,
        }
    }

    #[must_use]
    pub fn font_size(&self) -> Option<u16> {
        match self.mark(MarkFamily::FontSize) {
            Some(MarkKind::FontSize(size)) => Some(*size),
            _ => None,
        }
    }

    /// Whether inline formatting commands make sense right now.
    #[must_use]
    pub fn can_format(&self) -> bool {
        !self.read_only && self.role == Some(TextRole::Rich)
    }
}

/// Formatting toggled with a collapsed caret, applied to the next insert.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Pending {
    Add(MarkKind),
    Remove(MarkFamily),
}

#[derive(Clone)]
struct Snapshot {
    document: Rc<Document>,
    selection: Option<Selection>,
}

#[derive(Default)]
struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    group: Option<(TextTarget, Instant)>,
}

pub(crate) struct EditorState {
    /// Shared with the render that reads it, so a render never copies
    /// the document and an edit only copies it while a render still
    /// holds the previous one.
    document: Rc<Document>,
    revision: u64,
    /// How many of the revisions came from [`EditorController::merge_markdown`].
    merged: u64,
    selection: Option<Selection>,
    caret: Option<CaretRequest>,
    caret_seq: u64,
    pending: Vec<Pending>,
    history: History,
    read_only: bool,
    parse: ParseOptions,
    /// Rich copy of the last text copied from the editor, reused on paste
    /// when the system clipboard still holds the same plain text.
    clipboard: Option<(String, Inline)>,
    /// Where blocks were last laid out. Written from layout callbacks, so
    /// it never notifies.
    layout: Rc<RefCell<BlockLayout>>,
    /// Text the focused field shows and the model had when it last
    /// matched, so typing into a field that missed text merged in
    /// meanwhile (an input method composing) is replayed over it. Written
    /// while rendering, so it never notifies.
    shown: Rc<RefCell<Option<(TextTarget, String)>>>,
    /// Text field holding the keyboard focus.
    focused: Option<TextTarget>,
    /// How the host lets people choose an image, if it does. Hosts may
    /// hand a fresh one every render, so swapping it never notifies.
    image_picker: Rc<RefCell<Option<ImagePicker>>>,
    /// Undo and redo held outside, see [`OuterHistory`].
    outer_history: Option<Rc<dyn OuterHistory>>,
    /// Markdown the document of revision `.0` was read from, written back
    /// as is instead of serialized again.
    source: Option<(u64, Rc<str>)>,
    /// Atom whose menu is open.
    atom_menu: Option<AtomSlot>,
    adjusting: Adjusting,
    /// Read only until the text is touched, see
    /// [`EditorController::set_reading`].
    reading: bool,
    /// Whether the row or the column of the caret is marked in its table.
    marked: Option<Axis>,
    /// Keyword of the suggestions `@` opens.
    mentions: Option<Rc<str>>,
    /// An `@` put in by a button, whose suggestions are still to open.
    mention: Option<(TextTarget, usize)>,
    /// Where the caret was when the text went back to being read.
    left: Option<Selection>,
    /// Height of the suggestions stuck under the text.
    docked: f32,
    values: Values,
}

/// The rows or the columns of a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis {
    Row,
    Column,
}

/// A whole row or column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Line {
    Row(usize),
    Column(usize),
}

/// A change being tried out, see [`EditorController::adjust`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Adjusting {
    /// An adjusting edit is being made right now.
    editing: bool,
    /// Revision the last adjusting edit left. Any other edit moves past
    /// it, which ends the adjustment.
    revision: Option<u64>,
}

/// Names the teardown of an editor's undo history in profiles.
#[cfg(feature = "sismo")]
impl Drop for EditorState {
    fn drop(&mut self) {
        sismo::scope!("markdown::state_drop");
        sismo::counter!(
            "markdown.history_len",
            self.history.undo.len() + self.history.redo.len()
        );
        drop(std::mem::take(&mut self.history));
    }
}

/// Where the editor, its blocks and its caret are, in window coordinates.
#[derive(Default)]
struct BlockLayout {
    root: Option<f32>,
    /// Top and bottom edge of every block.
    blocks: HashMap<BlockId, (f32, f32)>,
    /// The tables in view, in window coordinates.
    tables: HashMap<BlockId, Area>,
    /// Measures the caret of the focused text field.
    caret: Option<(TextTarget, CaretProbe)>,
    /// Measures the found text being shown.
    found: Option<(TextTarget, CaretProbe)>,
}

/// Top and bottom edge of the caret, measured on the latest layout.
pub(crate) type CaretProbe = Rc<dyn Fn() -> Option<CaretSpot>>;

/// The caret in the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CaretSpot {
    pub(crate) left: f32,
    pub(crate) top: f32,
    pub(crate) bottom: f32,
}

impl EditorState {
    /// The document to edit, copied first if a render still reads it.
    fn document_mut(&mut self) -> &mut Document {
        Rc::make_mut(&mut self.document)
    }

    fn new(document: Document) -> Self {
        Self {
            document: Rc::new(document),
            revision: 0,
            merged: 0,
            selection: None,
            caret: None,
            caret_seq: 0,
            pending: Vec::new(),
            history: History::default(),
            read_only: false,
            parse: ParseOptions::default(),
            clipboard: None,
            layout: Rc::default(),
            shown: Rc::default(),
            focused: None,
            image_picker: Rc::default(),
            outer_history: None,
            source: None,
            atom_menu: None,
            adjusting: Adjusting::default(),
            reading: false,
            marked: None,
            mentions: None,
            mention: None,
            left: None,
            docked: 0.0,
            values: Values::default(),
        }
    }

    pub(crate) fn document(&self) -> &Document {
        &self.document
    }

    pub(crate) const fn revision(&self) -> u64 {
        self.revision
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::state_markdown"))]
    pub(crate) fn markdown(&self, dialect: Dialect) -> String {
        self.document.to_markdown(dialect)
    }

    /// The markdown to hand back for the current document: the text it
    /// was read from when nothing was edited since, else it serialized.
    pub(crate) fn written(&self, dialect: Dialect) -> String {
        match &self.source {
            Some((revision, text)) if *revision == self.revision => text.to_string(),
            _ => self.markdown(dialect),
        }
    }

    /// The row or column of the caret, while it is marked.
    fn marked_line(&self) -> Option<(BlockId, Line)> {
        let target = self.selection?.target;
        let cell = target.cell?;
        let line = match self.marked? {
            Axis::Row => Line::Row(cell.row),
            Axis::Column => Line::Column(cell.column),
        };
        Some((target.block, line))
    }

    /// Whether the last thing done here was adjusting a change that is
    /// not final yet.
    pub(crate) fn is_adjusting(&self) -> bool {
        self.adjusting.revision == Some(self.revision)
    }

    pub(crate) fn focused_target(&self) -> Option<TextTarget> {
        self.selection.map(|selection| selection.target)
    }

    pub(crate) const fn selection_is_none(&self) -> bool {
        self.selection.is_none()
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_record"))]
    fn record(&mut self, group: Option<TextTarget>) {
        // The step an adjustment takes back was recorded when it began.
        if self.adjusting.editing && self.is_adjusting() {
            return;
        }
        let now = Instant::now();
        let grouped = matches!(
            (group, self.history.group),
            (Some(target), Some((last, at))) if target == last && now.duration_since(at) < TYPING_GROUP
        );
        if !grouped {
            self.history.undo.push(Snapshot {
                document: self.document.clone(),
                selection: self.selection,
            });
            if self.history.undo.len() > HISTORY_LIMIT {
                self.history.undo.remove(0);
            }
        }
        self.history.group = group.map(|target| (target, now));
        self.history.redo.clear();
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_changed"))]
    fn changed(&mut self) {
        self.document_mut().ensure_editable();
        self.settle();
        self.revision += 1;
        if self.adjusting.editing {
            self.adjusting.revision = Some(self.revision);
        }
    }

    /// Bring the formulas that use values from elsewhere up to date.
    fn settle(&mut self) -> bool {
        if !self.document.has_linked_formulas() {
            return false;
        }
        Rc::make_mut(&mut self.document).settle(self.values.outside.borrow().as_ref())
    }

    const fn request_caret(&mut self, selection: Selection) {
        self.caret_seq += 1;
        self.caret = Some(CaretRequest {
            seq: self.caret_seq,
            selection,
        });
        self.selection = Some(selection);
    }

    /// Re-issue the current selection so a remounted editor picks it up.
    const fn refresh_caret(&mut self) {
        // Asking for the caret takes the focus from what adjusts, and
        // marks leave the field mounted.
        if self.adjusting.editing {
            return;
        }
        if let Some(selection) = self.selection {
            self.request_caret(selection);
        }
    }

    /// See [`EditorController::merge_markdown`].
    fn merge(&mut self, markdown: &str) {
        let mut document = Document::parse_with(markdown, &self.parse);
        document.keep_identity(&self.document);
        let kept = self.selection.and_then(|selection| {
            let index = self
                .document
                .targets()
                .iter()
                .position(|target| *target == selection.target)?;
            let text = self
                .document
                .inline(selection.target)
                .map(|inline| inline.text().to_owned())?;
            Some((index, text, selection))
        });
        self.document = Rc::new(document);
        self.history = History::default();
        self.merged += 1;
        let Some((index, text, selection)) = kept else {
            self.selection = None;
            self.pending.clear();
            self.changed();
            return;
        };
        if let Some(now) = self.document.inline(selection.target) {
            let now = now.text();
            let moved = clamp(
                &self.document,
                Selection {
                    anchor: follow_edit(&text, now, selection.anchor),
                    head: follow_edit(&text, now, selection.head),
                    ..selection
                },
            );
            // An unmoved caret is left alone: asking for it again
            // would reset the field under the person typing there.
            if moved != selection {
                self.request_caret(moved);
            }
            self.changed();
            return;
        }
        self.selection = None;
        let targets = self.document.targets();
        let same_text = targets
            .iter()
            .enumerate()
            .filter(|(_, target)| {
                self.document
                    .inline(**target)
                    .is_some_and(|inline| inline.text() == text)
            })
            .min_by_key(|(at, _)| at.abs_diff(index))
            .map(|(_, target)| *target);
        match same_text.or_else(|| targets.get(index).or_else(|| targets.last()).copied()) {
            Some(target) => {
                let moved = Selection {
                    target,
                    ..selection
                };
                self.request_caret(clamp(&self.document, moved));
            }
            None => self.pending.clear(),
        }
        self.changed();
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_rich_selection"))]
    fn rich_selection(&self) -> Option<Selection> {
        self.selection
            .filter(|selection| self.document.role(selection.target) == Some(TextRole::Rich))
    }

    /// The target to act on, defaulting to the end of the document.
    fn target_or_last(&self) -> Option<TextTarget> {
        self.selection
            .map(|selection| selection.target)
            .or_else(|| self.document.targets().last().copied())
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_apply_mark"))]
    fn apply_mark(&mut self, apply: impl FnOnce(&mut Inline, Range<usize>), pending: Pending) {
        let Some(selection) = self.rich_selection() else {
            return;
        };
        if selection.is_collapsed() {
            self.pending.retain(|existing| match (existing, &pending) {
                (Pending::Add(a), Pending::Add(b)) => a.family() != b.family(),
                (Pending::Add(a), Pending::Remove(family))
                | (Pending::Remove(family), Pending::Add(a)) => a.family() != *family,
                (Pending::Remove(a), Pending::Remove(b)) => a != b,
            });
            self.pending.push(pending);
            self.refresh_caret();
            return;
        }
        self.record(None);
        if let Some(inline) = self.document_mut().inline_mut(selection.target) {
            apply(inline, selection.range());
        }
        self.changed();
        self.refresh_caret();
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::state_active_format"))]
    fn active_format(&self) -> ActiveFormat {
        let mut format = ActiveFormat {
            can_undo: !self.history.undo.is_empty(),
            can_redo: !self.history.redo.is_empty(),
            read_only: self.read_only,
            ..ActiveFormat::default()
        };
        let Some(selection) = self.selection else {
            return format;
        };
        let Some(block) = self.document.block(selection.target.block) else {
            return format;
        };
        format.target = Some(selection.target);
        format.block_type = block.kind.block_type();
        format.role = self.document.role(selection.target);
        format.align = block.align;
        format.in_table = selection.target.cell.is_some();
        format.has_selection = !selection.is_collapsed();

        let Some(inline) = self.document.inline(selection.target) else {
            return format;
        };
        let range = selection.range();
        let families = [
            MarkFamily::Strong,
            MarkFamily::Emphasis,
            MarkFamily::Underline,
            MarkFamily::Strikethrough,
            MarkFamily::Code,
            MarkFamily::Highlight,
            MarkFamily::Superscript,
            MarkFamily::Subscript,
            MarkFamily::Spoiler,
        ];
        format.marks = families
            .into_iter()
            .filter(|family| inline.covers(range.clone(), *family))
            .filter_map(|family| inline.find_mark(range.clone(), family).cloned())
            .collect();
        for family in [
            MarkFamily::Link,
            MarkFamily::Color,
            MarkFamily::Background,
            MarkFamily::FontFamily,
            MarkFamily::FontSize,
        ] {
            if let Some(kind) = inline.find_mark(range.clone(), family) {
                format.marks.push(kind.clone());
            }
        }
        if selection.is_collapsed() {
            for pending in &self.pending {
                match pending {
                    Pending::Add(kind) => {
                        format.marks.retain(|mark| mark.family() != kind.family());
                        format.marks.push(kind.clone());
                    }
                    Pending::Remove(family) => {
                        format.marks.retain(|mark| mark.family() != *family);
                    }
                }
            }
        }
        format
    }
}

/// A caret or selection in a document, by where its text field falls in
/// reading order (see [`Document::targets`]) and UTF-16 offsets in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextPosition {
    pub target: usize,
    pub anchor: usize,
    pub head: usize,
}

/// Undo and redo kept outside the editor, by whoever holds the text.
///
/// A document merged with others undoes only what was typed here, which
/// the editor, holding whole earlier texts, cannot. Set with
/// [`EditorController::set_outer_history`]; the editor then undoes through it.
pub trait OuterHistory {
    /// Take back the last edit; the markdown the text reads now, `None`
    /// when there was nothing to take back.
    fn undo(&self) -> Option<String>;
    /// Make again the last edit taken back; like [`Self::undo`].
    fn redo(&self) -> Option<String>;
    fn can_undo(&self) -> bool;
    fn can_redo(&self) -> bool;
}

/// Someone else's caret, drawn in their color with their name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteCaret {
    pub position: TextPosition,
    pub name: String,
    pub color: Color,
}

/// Words of the text to wash, for a host that looks for them. Set with
/// [`MarkdownEditor::found`](crate::MarkdownEditor::found).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundText {
    pub target: TextTarget,
    /// UTF-16 code units inside [`Inline::text`].
    pub range: Range<usize>,
    /// The one being shown: washed stronger, and what
    /// [`EditorController::found_bounds`] measures.
    pub current: bool,
}

/// Where an atom (an image, an inline formula) sits: the text field holding
/// it and which of its atoms it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtomSlot {
    pub target: TextTarget,
    /// Index into [`Inline::atoms`].
    pub atom: usize,
}

/// What an [`ImagePicker`] is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageRequest {
    /// A new image at the caret: finish with
    /// [`EditorController::insert_image`].
    Insert,
    /// Another file for an image already there: finish with
    /// [`EditorController::set_image_url`].
    Replace(AtomSlot),
}

/// Lets people choose an image file.
///
/// The host opens its picker, stores the file wherever images live for the
/// document and answers through the controller it is handed. Without one, the editor offers no way to add
/// or replace images besides typing markdown.
#[derive(Clone)]
pub struct ImagePicker(Rc<dyn Fn(EditorController, ImageRequest)>);

impl ImagePicker {
    pub fn new(pick: impl Fn(EditorController, ImageRequest) + 'static) -> Self {
        Self(Rc::new(pick))
    }
}

impl PartialEq for ImagePicker {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for ImagePicker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImagePicker").finish_non_exhaustive()
    }
}

/// Handle to the shared state of a [`MarkdownEditor`](crate::MarkdownEditor).
///
/// It is `Copy`: create it with [`use_editor_controller`], hand it to the
/// editor with [`MarkdownEditor::controller`](crate::MarkdownEditor::controller)
/// and to any toolbar or button that needs to drive the editor.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct EditorController {
    state: State<EditorState>,
}

impl std::fmt::Debug for EditorController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditorController").finish_non_exhaustive()
    }
}

/// Create a controller owned by the calling component.
#[must_use]
pub fn use_editor_controller() -> EditorController {
    use_hook(|| EditorController::create(Document::default()))
}

/// Create a controller seeded with a markdown string.
pub fn use_editor_controller_with(markdown: impl FnOnce() -> String) -> EditorController {
    use_hook(|| EditorController::create(Document::parse(&markdown())))
}

impl EditorController {
    /// Create a controller outside of a hook, e.g. in a root context.
    #[must_use]
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_create"))]
    pub fn create(document: Document) -> Self {
        Self {
            state: State::create(EditorState::new(document)),
        }
    }

    /// Whether the component owning this controller is still mounted.
    /// Work that finishes after an `.await` (a file picker, a render off
    /// the UI thread) checks it before editing: every edit panics once
    /// the owner is gone.
    #[must_use]
    pub fn is_mounted(&self) -> bool {
        self.state.try_peek().is_some()
    }

    fn update<R>(&self, update: impl FnOnce(&mut EditorState) -> R) -> R {
        let mut state = self.state;
        let mut guard = state.write();
        update(&mut guard)
    }

    fn read<R>(&self, read: impl FnOnce(&EditorState) -> R) -> R {
        read(&self.state.read())
    }

    pub(crate) fn peek<R>(&self, read: impl FnOnce(&EditorState) -> R) -> R {
        read(&self.state.peek())
    }

    // Queries. Reading through these subscribes the calling component.

    /// Clone of the current document.
    #[must_use]
    pub fn document(&self) -> Document {
        self.read(|state| Document::clone(&state.document))
    }

    /// Run `read` against the current document without cloning it.
    pub fn with_document<R>(&self, read: impl FnOnce(&Document) -> R) -> R {
        self.read(|state| read(&state.document))
    }

    #[must_use]
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_markdown"))]
    pub fn markdown(&self, dialect: Dialect) -> String {
        self.read(|state| state.document.to_markdown(dialect))
    }

    /// Grows by one on every document change.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.read(|state| state.revision)
    }

    /// Like [`Self::revision`], counting only the changes made in this
    /// editor: text merged in from elsewhere ([`Self::merge_markdown`])
    /// leaves it as it is.
    #[must_use]
    pub fn local_revision(&self) -> u64 {
        self.read(|state| state.revision - state.merged)
    }

    #[must_use]
    pub fn selection(&self) -> Option<Selection> {
        self.read(|state| state.selection)
    }

    /// Where the caret is in a form another device can find in the same
    /// document, unlike block ids, which are this process's own.
    #[must_use]
    pub fn text_position(&self) -> Option<TextPosition> {
        self.read(|state| {
            let selection = state.selection?;
            let target = state
                .document
                .targets()
                .iter()
                .position(|target| *target == selection.target)?;
            Some(TextPosition {
                target,
                anchor: selection.anchor,
                head: selection.head,
            })
        })
    }

    #[must_use]
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_active_format"))]
    pub fn active_format(&self) -> ActiveFormat {
        self.read(EditorState::active_format)
    }

    #[must_use]
    pub fn is_read_only(&self) -> bool {
        self.read(|state| state.read_only)
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        self.read(|state| {
            state
                .outer_history
                .as_ref()
                .map_or(!state.history.undo.is_empty(), |outer| outer.can_undo())
        })
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        self.read(|state| {
            state
                .outer_history
                .as_ref()
                .map_or(!state.history.redo.is_empty(), |outer| outer.can_redo())
        })
    }

    /// Undo and redo through `history` instead of the editor's own;
    /// `None` goes back to the editor's.
    pub fn set_outer_history(&self, history: Option<Rc<dyn OuterHistory>>) {
        self.update(|state| state.outer_history = history);
    }

    // Content.

    /// Replace the document with parsed markdown, dropping history.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_load_markdown"))]
    pub fn load_markdown(&self, markdown: &str) {
        self.update(|state| {
            state.document = Rc::new(Document::parse_with(markdown, &state.parse));
            state.history = History::default();
            state.selection = None;
            state.pending.clear();
            state.changed();
        });
    }

    /// Show `markdown`, a version of this text its [`OuterHistory`] went
    /// back or forth to: blocks left as they were keep their identity
    /// and the caret goes to the end of what changed, so the step shows.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_restore_markdown"))]
    pub fn restore_markdown(&self, markdown: &str) {
        self.update(|state| {
            let mut document = Document::parse_with(markdown, &state.parse);
            document.keep_identity(&state.document);
            let caret = changed_caret(&state.document, &document);
            state.document = Rc::new(document);
            state.history = History::default();
            state.pending.clear();
            state.changed();
            state.source = Some((state.revision, markdown.into()));
            match caret.or(state.selection) {
                Some(caret) if state.document.inline(caret.target).is_some() => {
                    state.request_caret(clamp(&state.document, caret));
                }
                _ => state.selection = None,
            }
        });
    }

    /// Replace the document with parsed markdown that arrived from
    /// elsewhere while this editor may be in use: history goes, blocks
    /// left as they were keep their identity (see
    /// [`Document::keep_identity`]) and the selection stays on the same
    /// text. In a field that is still there it moves with the text typed
    /// before it; otherwise it goes to the field with the same text
    /// nearest to where it was, clamped to what is there now. Marks
    /// waiting for the next typed text survive, since the caret they
    /// belong to does.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_merge_markdown"))]
    pub fn merge_markdown(&self, markdown: &str) {
        self.update(|state| {
            state.merge(markdown);
            // What others wrote is not written again, not even where its
            // results were not up to date: two devices would take turns.
            state.source = Some((state.revision, markdown.into()));
        });
    }

    /// Replace the document, keeping it undoable.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_set_document"))]
    pub fn set_document(&self, document: Document) {
        self.update(|state| {
            state.record(None);
            state.document = Rc::new(document);
            state.selection = None;
            state.changed();
        });
    }

    /// Options used by [`Self::load_markdown`] and markdown paste.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_set_parse_options"))]
    pub fn set_parse_options(&self, options: ParseOptions) {
        self.update(|state| state.parse = options);
    }

    pub fn set_read_only(&self, read_only: bool) {
        if self.peek(|state| state.read_only) != read_only {
            self.update(|state| state.read_only = read_only);
        }
        if self.peek(|state| state.reading) {
            self.update(|state| state.reading = false);
        }
    }

    pub fn toggle_read_only(&self) {
        self.set_read_only(!self.peek(|state| state.read_only));
    }

    /// Show the text to be read by someone who may also write it: links
    /// open and check boxes answer at the first touch, and touching the
    /// text starts writing there.
    pub fn set_reading(&self, reading: bool) {
        self.set_read_only(reading);
        if reading {
            self.update(|state| {
                state.reading = true;
                state.left = state.selection.take();
                state.marked = None;
            });
        }
    }

    /// Whether the text is shown as [`Self::set_reading`] leaves it.
    #[must_use]
    pub fn is_reading(&self) -> bool {
        self.read(|state| state.reading)
    }

    /// Leave [`Self::set_reading`] with the caret at `offset` of `target`.
    pub(crate) fn write_at(&self, target: TextTarget, offset: usize) {
        self.set_reading(false);
        self.focus(target, offset);
    }

    /// Mark the row or the column of the caret in its table.
    pub(crate) fn mark_line(&self, axis: Option<Axis>) {
        if self.peek(|state| state.marked) != axis {
            self.update(|state| state.marked = axis);
        }
    }

    pub(crate) fn set_mentions(&self, keyword: Option<Rc<str>>) {
        if self.peek(|state| state.mentions != keyword) {
            self.update(|state| state.mentions = keyword);
        }
    }

    pub(crate) fn mentions(&self) -> Option<Rc<str>> {
        self.peek(|state| state.mentions.clone())
    }

    /// Whether `@` offers something, see
    /// [`MarkdownEditor::mentions`](crate::MarkdownEditor::mentions).
    #[must_use]
    pub fn can_mention(&self) -> bool {
        self.read(|state| state.mentions.is_some())
    }

    /// How much of the text the suggestions stuck to its bottom cover, see
    /// [`MarkdownEditor::dock_suggestions`](crate::MarkdownEditor::dock_suggestions).
    #[must_use]
    pub fn docked_suggestions(&self) -> f32 {
        self.read(|state| state.docked)
    }

    pub(crate) fn set_docked(&self, height: f32) {
        if self.peek(|state| (state.docked - height).abs() > f32::EPSILON) {
            self.update(|state| state.docked = height);
        }
    }

    /// Put an `@` at the caret, apart from the word before it, and offer
    /// what it can cite.
    pub fn start_mention(&self) {
        let before = self.peek(|state| {
            let selection = state.rich_selection()?;
            let start = selection.range().start;
            let text = state.document.inline(selection.target)?.text().to_owned();
            Some(
                start > 0
                    && !text
                        .chars()
                        .scan(0, |at, c| {
                            *at += c.len_utf16();
                            Some((*at, c))
                        })
                        .find(|(end, _)| *end >= start)
                        .is_some_and(|(_, c)| c.is_whitespace()),
            )
        });
        let Some(glued) = before else {
            return;
        };
        self.insert_text(if glued { " @" } else { "@" });
        self.update(|state| {
            state.mention = state
                .selection
                .map(|selection| (selection.target, selection.head.saturating_sub(1)));
        });
    }

    /// Where the `@` of [`Self::start_mention`] is, once, for the field
    /// that holds it.
    pub(crate) fn take_mention(&self, target: TextTarget) -> Option<usize> {
        let at = self.peek(|state| {
            state
                .mention
                .filter(|(holder, _)| *holder == target)
                .map(|(_, at)| at)
        })?;
        self.update(|state| state.mention = None);
        Some(at)
    }

    /// Make an edit that is one more step of the same change, like a
    /// colour while it is being picked. It shows at once, but the value
    /// bound to the editor only gets the result, and all of it is taken
    /// back with one undo, once [`Self::end_adjust`] is called or the
    /// document is edited in any other way.
    pub fn adjust(&self, edit: impl FnOnce(&Self)) {
        self.update(|state| state.adjusting.editing = true);
        edit(self);
        self.update(|state| state.adjusting.editing = false);
    }

    /// Keep what [`Self::adjust`] left.
    pub fn end_adjust(&self) {
        if self.is_mounted() && self.peek(|state| state.adjusting.revision.is_some()) {
            self.update(|state| state.adjusting.revision = None);
        }
    }

    /// The markdown with the adjustment in progress, which the bound
    /// value does not have yet. Hosts that merge text from elsewhere put
    /// it in first.
    #[must_use]
    pub fn adjusted_markdown(&self, dialect: Dialect) -> Option<String> {
        self.peek(|state| state.is_adjusting().then(|| state.written(dialect)))
    }

    // Inline formatting.

    /// Toggle a mark over the selection (or for the next typed text).
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_toggle_mark"))]
    pub fn toggle_mark(&self, kind: MarkKind) {
        let active = self.peek(|state| state.active_format().has(kind.family()));
        if active {
            self.clear_mark(kind.family());
        } else {
            self.set_mark(kind);
        }
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_set_mark"))]
    pub fn set_mark(&self, kind: MarkKind) {
        self.update(|state| {
            let pending = Pending::Add(kind.clone());
            state.apply_mark(|inline, range| inline.add_mark(range, kind), pending);
        });
    }

    /// Mark `range` of `target`, wherever the selection is.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_mark_range"))]
    pub fn mark_range(&self, target: TextTarget, range: Range<usize>, kind: MarkKind) {
        self.edit_marks(target, |inline| inline.add_mark(range, kind));
    }

    /// Take the marks of `families` away from `range` of `target`.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_unmark_range"))]
    pub fn unmark_range(&self, target: TextTarget, range: Range<usize>, families: &[MarkFamily]) {
        self.edit_marks(target, |inline| {
            for family in families {
                inline.remove_family(range.clone(), *family);
            }
        });
    }

    fn edit_marks(&self, target: TextTarget, edit: impl FnOnce(&mut Inline)) {
        self.update(|state| {
            if state.document.role(target) != Some(TextRole::Rich) {
                return;
            }
            state.record(None);
            if let Some(inline) = state.document_mut().inline_mut(target) {
                edit(inline);
            }
            state.changed();
            state.refresh_caret();
        });
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_clear_mark"))]
    pub fn clear_mark(&self, family: MarkFamily) {
        self.update(|state| {
            state.apply_mark(
                |inline, range| inline.remove_family(range, family),
                Pending::Remove(family),
            );
        });
    }

    /// Remove every mark from the selection.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_clear_formatting"))]
    pub fn clear_formatting(&self) {
        self.update(|state| {
            let Some(selection) = state.rich_selection() else {
                return;
            };
            state.pending.clear();
            if selection.is_collapsed() {
                return;
            }
            state.record(None);
            if let Some(inline) = state.document_mut().inline_mut(selection.target) {
                let families: Vec<MarkFamily> = inline
                    .marks()
                    .iter()
                    .map(|mark| mark.kind.family())
                    .collect();
                for family in families {
                    inline.remove_family(selection.range(), family);
                }
            }
            state.changed();
            state.refresh_caret();
        });
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_set_color"))]
    pub fn set_color(&self, color: Option<Rgba>) {
        match color {
            Some(color) => self.set_mark(MarkKind::Color(color)),
            None => self.clear_mark(MarkFamily::Color),
        }
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_set_background"))]
    pub fn set_background(&self, color: Option<Rgba>) {
        match color {
            Some(color) => self.set_mark(MarkKind::Background(color)),
            None => self.clear_mark(MarkFamily::Background),
        }
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_set_font_family"))]
    pub fn set_font_family(&self, family: Option<String>) {
        match family {
            Some(family) => self.set_mark(MarkKind::FontFamily(family)),
            None => self.clear_mark(MarkFamily::FontFamily),
        }
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_set_font_size"))]
    pub fn set_font_size(&self, size: Option<u16>) {
        match size {
            Some(size) => self.set_mark(MarkKind::FontSize(size)),
            None => self.clear_mark(MarkFamily::FontSize),
        }
    }

    /// Link the selection to `url`, or unlink it with `None`. With a
    /// collapsed caret inside a link the whole link is updated.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_set_link"))]
    pub fn set_link(&self, url: Option<String>) {
        self.update(|state| {
            let Some(selection) = state.rich_selection() else {
                return;
            };
            let Some(inline) = state.document.inline(selection.target) else {
                return;
            };
            let range = if selection.is_collapsed() {
                inline
                    .mark_at(selection.head.saturating_sub(1), MarkFamily::Link)
                    .or_else(|| inline.mark_at(selection.head, MarkFamily::Link))
                    .map(|mark| mark.range.clone())
            } else {
                Some(selection.range())
            };
            let Some(range) = range else {
                return;
            };
            state.record(None);
            if let Some(inline) = state.document_mut().inline_mut(selection.target) {
                match url {
                    Some(url) => inline.add_mark(range, MarkKind::Link(Link::new(url))),
                    None => inline.remove_family(range, MarkFamily::Link),
                }
            }
            state.changed();
            state.refresh_caret();
        });
    }

    // Insertion.

    /// Insert plain text at the caret, replacing the selection.
    /// Insert `text` into `block`: at its caret when it has one, else at
    /// its end, leaving the caret after it.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_insert_text_in"))]
    pub fn insert_text_in(&self, block: BlockId, text: &str) {
        self.update(|state| {
            let target = TextTarget::from(block);
            let Some(len) = state.document.inline(target).map(Inline::len) else {
                return;
            };
            let range = state
                .selection
                .filter(|selection| selection.target == target)
                .map_or(len..len, |selection| selection.range());
            state.record(None);
            let Some(inline) = state.document_mut().inline_mut(target) else {
                return;
            };
            let inserted = inline.replace(range, text);
            state.changed();
            state.request_caret(Selection::caret(target, inserted.end));
        });
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_insert_text"))]
    pub fn insert_text(&self, text: &str) {
        self.insert_inline(Inline::from(text));
    }

    /// Insert `label` linked to `url`.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_insert_link"))]
    pub fn insert_link(&self, label: &str, url: &str) {
        let mut inline = Inline::from(label);
        inline.add_mark(0..inline.len(), MarkKind::Link(Link::new(url)));
        self.insert_inline(inline);
    }

    /// Insert an atomic embed (a link claimed by a decorator).
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_insert_embed"))]
    pub fn insert_embed(&self, label: &str, url: &str) {
        self.insert_atom(Atom::Embed {
            url: url.to_owned(),
            label: label.to_owned(),
            title: None,
        });
    }

    // Images.

    /// Use `picker` to choose images; `None` hides the image actions.
    pub fn set_image_picker(&self, picker: Option<ImagePicker>) {
        let slot = self.peek(|state| state.image_picker.clone());
        let toggled = slot.borrow().is_some() != picker.is_some();
        *slot.borrow_mut() = picker;
        if toggled {
            // Only whether there is one shows in the interface.
            self.update(|_| ());
        }
    }

    /// Whether the host can choose image files.
    #[must_use]
    pub fn can_pick_image(&self) -> bool {
        self.read(|state| state.image_picker.borrow().is_some())
    }

    /// Open the menu of the atom at `slot`, or close it with `None`.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_open_atom_menu"))]
    pub(crate) fn open_atom_menu(&self, slot: Option<AtomSlot>) {
        if self.peek(|state| state.atom_menu != slot) {
            self.update(|state| state.atom_menu = slot);
        }
    }

    /// Atom whose menu is open.
    pub(crate) fn atom_menu(&self) -> Option<AtomSlot> {
        self.read(|state| state.atom_menu)
    }

    /// Ask the host for an image, see [`ImagePicker`].
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_request_image"))]
    pub fn request_image(&self, request: ImageRequest) {
        let picker = self.peek(|state| state.image_picker.borrow().clone());
        if let Some(picker) = picker {
            (picker.0)(*self, request);
        }
    }

    /// Add an image after the caret's block, or in place of an empty one.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_insert_image"))]
    pub fn insert_image(&self, url: &str, alt: &str) {
        // The system's picker takes the keyboard away, which can end the
        // writing the image was asked from.
        if self.peek(|state| state.reading) {
            self.set_reading(false);
            self.update(|state| state.selection = state.left.take());
        }
        let mut content = Inline::default();
        content.insert_atom(
            0,
            Atom::Image {
                url: url.to_owned(),
                alt: alt.to_owned(),
                title: None,
            },
        );
        self.insert_block(BlockKind::Paragraph(content));
    }

    /// Point the image at `slot` to another file.
    pub fn set_image_url(&self, slot: AtomSlot, url: &str) {
        self.edit_image(slot, |current, _| url.clone_into(current));
    }

    /// Describe the image at `slot` for people who cannot see it.
    pub fn set_image_alt(&self, slot: AtomSlot, alt: &str) {
        let alt = alt.trim();
        self.edit_image(slot, |_, current| alt.clone_into(current));
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_edit_image"))]
    fn edit_image(&self, slot: AtomSlot, edit: impl FnOnce(&mut String, &mut String)) {
        self.update(|state| {
            let Some(Atom::Image { url, alt, .. }) = state
                .document
                .inline(slot.target)
                .and_then(|inline| inline.atoms().get(slot.atom))
            else {
                return;
            };
            let (mut new_url, mut new_alt) = (url.clone(), alt.clone());
            edit(&mut new_url, &mut new_alt);
            if (&new_url, &new_alt) == (url, alt) {
                return;
            }
            state.record(None);
            if let Some(Atom::Image { url, alt, .. }) = state
                .document_mut()
                .inline_mut(slot.target)
                .and_then(|inline| inline.atom_mut(slot.atom))
            {
                *url = new_url;
                *alt = new_alt;
            }
            state.changed();
        });
    }

    /// Change the TeX of the inline formula at `slot`.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_set_math"))]
    pub fn set_math(&self, slot: AtomSlot, tex: &str) {
        self.update(|state| {
            let Some(Atom::Math { tex: current }) = state
                .document
                .inline(slot.target)
                .and_then(|inline| inline.atoms().get(slot.atom))
            else {
                return;
            };
            if current == tex {
                return;
            }
            state.record(None);
            if let Some(Atom::Math { tex: current }) = state
                .document_mut()
                .inline_mut(slot.target)
                .and_then(|inline| inline.atom_mut(slot.atom))
            {
                tex.clone_into(current);
            }
            state.changed();
        });
    }

    /// Take the image at `slot` out of the document.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_remove_image"))]
    pub fn remove_image(&self, slot: AtomSlot) {
        self.update(|state| {
            let Some(at) = state
                .document
                .inline(slot.target)
                .and_then(|inline| inline.atom_position(slot.atom))
            else {
                return;
            };
            state.record(None);
            if let Some(inline) = state.document_mut().inline_mut(slot.target) {
                inline.replace(at..at + 1, "");
            }
            state.changed();
            state.request_caret(Selection::caret(slot.target, at));
        });
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_insert_atom"))]
    pub fn insert_atom(&self, atom: Atom) {
        let mut inline = Inline::default();
        inline.insert_atom(0, atom);
        self.insert_inline(inline);
    }

    /// Insert rich inline content at the caret.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_insert_inline"))]
    pub fn insert_inline(&self, content: Inline) {
        self.update(|state| {
            let Some(target) = state.target_or_last() else {
                return;
            };
            let selection = state
                .selection
                .filter(|selection| selection.target == target)
                .unwrap_or_else(|| {
                    let end = state.document.inline(target).map_or(0, Inline::len);
                    Selection::caret(target, end)
                });
            let plain = state.document.role(target) == Some(TextRole::Plain);
            state.record(None);
            let Some(inline) = state.document_mut().inline_mut(target) else {
                return;
            };
            let range = selection.range();
            inline.replace(range.clone(), "");
            let length = content.len();
            if plain {
                inline.replace(range.start..range.start, &content.plain_text());
            } else {
                inline.insert_inline(range.start, content);
            }
            state.changed();
            state.request_caret(Selection::caret(target, range.start + length));
        });
    }

    /// [`Self::insert_markdown`] at the caret, or after the last block
    /// when nobody is typing (something dropped on a note): one undo step
    /// either way.
    #[cfg_attr(
        feature = "sismo",
        sismo::function("markdown::ctl_insert_markdown_anywhere")
    )]
    pub fn insert_markdown_anywhere(&self, markdown: &str) {
        if self.peek(|state| state.selection.is_some()) {
            self.insert_markdown(markdown);
            return;
        }
        self.update(|state| {
            let parsed = Document::parse_with(markdown, &state.parse);
            state.record(None);
            let document = state.document_mut();
            // An empty paragraph closing the note is where the caret
            // rests, not content: the insert takes its place.
            if let Some(last) = document.blocks().last()
                && matches!(&last.kind, BlockKind::Paragraph(content) if content.is_empty())
            {
                let id = last.id;
                document.remove(id);
            }
            for block in parsed.blocks() {
                document.insert(usize::MAX, (**block).clone());
            }
            document.ensure_editable();
            state.changed();
        });
    }

    /// Paste markdown at the caret: one paragraph is inserted inline, more
    /// blocks split the current one around them.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_insert_markdown"))]
    pub fn insert_markdown(&self, markdown: &str) {
        self.update(|state| {
            let parsed = Document::parse_with(markdown, &state.parse);
            let Some(selection) = state.selection else {
                return;
            };
            let target = selection.target;
            // Parsing adds an empty paragraph after a trailing list or
            // table; the pasted content does not need it.
            let blocks = match parsed.blocks() {
                [rest @ .., last]
                    if !rest.is_empty()
                        && matches!(&last.kind, BlockKind::Paragraph(content) if content.is_empty()) =>
                {
                    rest
                }
                blocks => blocks,
            };
            let single = match blocks {
                [only] => match &only.kind {
                    BlockKind::Paragraph(content) => Some(content.clone()),
                    _ => None,
                },
                _ => None,
            };
            let rich = state.document.role(target) == Some(TextRole::Rich);
            if let Some(content) = single.filter(|_| rich) {
                state.record(None);
                if let Some(inline) = state.document_mut().inline_mut(target) {
                    let range = selection.range();
                    inline.replace(range.clone(), "");
                    let end = range.start + content.len();
                    inline.insert_inline(range.start, content);
                    state.changed();
                    state.request_caret(Selection::caret(target, end));
                }
                return;
            }
            if target.cell.is_some() || !rich {
                return;
            }
            let Some(index) = state.document.index_of(target.block) else {
                return;
            };
            state.record(None);
            let range = selection.range();
            let length = state.document_mut().inline_mut(target).map_or(0, |inline| {
                inline.replace(range.clone(), "");
                inline.len()
            });
            let (at_start, at_end) = (range.start == 0, range.start == length);
            // Text left after the caret keeps it; the pasted blocks go
            // around the current one without leaving empty blocks behind.
            let rest = if at_start || at_end {
                (!at_end).then_some(target.block)
            } else {
                state
                    .document_mut()
                    .split(target, range.start)
                    .map(|caret| caret.target.block)
            };
            let first = if at_start { index } else { index + 1 };
            let mut last = None;
            for (at, block) in (first..).zip(blocks) {
                last = Some(state.document_mut().insert(
                    at,
                    Block {
                        id: BlockId::fresh(),
                        ..Block::clone(block)
                    },
                ));
            }
            let replaced = at_start
                && at_end
                && last.is_some()
                && matches!(
                    state.document.block(target.block).map(|block| &block.kind),
                    Some(BlockKind::Paragraph(_))
                );
            if replaced {
                state.document_mut().remove(target.block);
            }
            let end_of_last = last.and_then(|id| {
                let target = state
                    .document
                    .targets()
                    .into_iter()
                    .rfind(|target| target.block == id)?;
                let length = state.document.inline(target)?.len();
                Some(Selection::caret(target, length))
            });
            let caret = rest
                .map(|rest| Selection::caret(TextTarget::from(rest), 0))
                .or(end_of_last)
                .unwrap_or_else(|| Selection::caret(TextTarget::from(last.unwrap_or(target.block)), 0));
            state.document_mut().ensure_editable();
            state.changed();
            state.request_caret(caret);
        });
    }

    // Blocks.

    /// Convert the block holding the caret.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_set_block_type"))]
    pub fn set_block_type(&self, block_type: BlockType) {
        let block = self.peek(|state| {
            state
                .selection
                .filter(|s| s.target.cell.is_none())
                .map(|s| s.target.block)
        });
        if let Some(block) = block {
            self.set_type_of(block, block_type);
        }
    }

    /// Convert `block`, wherever the caret is.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_set_type_of"))]
    pub fn set_type_of(&self, block: BlockId, block_type: BlockType) {
        self.update(|state| {
            let mut document = Document::clone(&state.document);
            if document.set_type(block, block_type) {
                state.record(None);
                state.document = Rc::new(document);
                state.changed();
                state.refresh_caret();
            }
        });
    }

    /// Replace the YAML of a front matter block.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_set_front_matter"))]
    pub fn set_front_matter(&self, block: BlockId, yaml: &str) {
        self.update(|state| {
            if let Some(BlockKind::FrontMatter(current)) =
                state.document.block(block).map(|block| &block.kind)
                && current.text() != yaml
            {
                state.record(None);
                if let Some(BlockKind::FrontMatter(current)) = state
                    .document_mut()
                    .block_mut(block)
                    .map(|block| &mut block.kind)
                {
                    *current = Inline::from(yaml);
                }
                state.changed();
            }
        });
    }

    /// Rename a callout; an empty title falls back to the kind's name.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_set_callout_title"))]
    pub fn set_callout_title(&self, block: BlockId, title: &str) {
        let title = title.trim();
        let wanted = (!title.is_empty()).then(|| title.to_owned());
        self.update(|state| {
            if let Some(BlockKind::Callout { title: current, .. }) =
                state.document.block(block).map(|block| &block.kind)
                && *current != wanted
            {
                state.record(None);
                if let Some(BlockKind::Callout { title, .. }) = state
                    .document_mut()
                    .block_mut(block)
                    .map(|block| &mut block.kind)
                {
                    *title = wanted;
                }
                state.changed();
            }
        });
    }

    /// Rename the summary of a `<details>` block.
    #[cfg_attr(
        feature = "sismo",
        sismo::function("markdown::ctl_set_details_summary")
    )]
    pub fn set_details_summary(&self, block: BlockId, summary: &str) {
        let wanted = summary.trim().to_owned();
        self.update(|state| {
            if let Some(BlockKind::Details {
                summary: current, ..
            }) = state.document.block(block).map(|block| &block.kind)
                && *current != wanted
            {
                state.record(None);
                if let Some(BlockKind::Details { summary, .. }) = state
                    .document_mut()
                    .block_mut(block)
                    .map(|block| &mut block.kind)
                {
                    *summary = wanted;
                }
                state.changed();
            }
        });
    }

    /// Change the kind of a callout, keeping its title and content.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_set_callout_kind"))]
    pub fn set_callout_kind(&self, block: BlockId, kind: CalloutKind) {
        self.update(|state| {
            if let Some(Block {
                kind: BlockKind::Callout { kind: current, .. },
                ..
            }) = state.document.block(block)
                && *current != kind
            {
                state.record(None);
                if let Some(BlockKind::Callout { kind: current, .. }) = state
                    .document_mut()
                    .block_mut(block)
                    .map(|block| &mut block.kind)
                {
                    *current = kind;
                }
                state.changed();
            }
        });
    }

    /// Set setting `key` of a transclusion to `value`, or drop it with
    /// `None` (see [`Transclusion::set_attr`]). One undo step.
    ///
    /// [`Transclusion::set_attr`]: crate::document::Transclusion::set_attr
    #[cfg_attr(
        feature = "sismo",
        sismo::function("markdown::ctl_set_transclusion_attr")
    )]
    pub fn set_transclusion_attr(&self, block: BlockId, key: &str, value: Option<&str>) {
        self.update(|state| {
            if state.read_only {
                return;
            }
            let Some(Block {
                kind: BlockKind::Transclusion(current),
                ..
            }) = state.document.block(block)
            else {
                return;
            };
            if current.attr(key) == value {
                return;
            }
            let mut next = current.clone();
            if !next.set_attr(key, value) {
                return;
            }
            state.record(None);
            if let Some(slot) = state.document_mut().block_mut(block) {
                slot.kind = BlockKind::Transclusion(next);
            }
            state.changed();
        });
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_set_align"))]
    pub fn set_align(&self, align: Align) {
        self.update(|state| {
            let Some(selection) = state.selection else {
                return;
            };
            state.record(None);
            if let Some(block) = state.document_mut().block_mut(selection.target.block) {
                block.align = align;
            }
            state.changed();
            state.refresh_caret();
        });
    }

    pub fn indent(&self) {
        self.shift_depth(1);
    }

    pub fn outdent(&self) {
        self.shift_depth(-1);
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_shift_depth"))]
    fn shift_depth(&self, delta: i8) {
        self.update(|state| {
            let Some(selection) = state.selection else {
                return;
            };
            let mut document = Document::clone(&state.document);
            if document.indent(selection.target.block, delta) {
                state.record(None);
                state.document = Rc::new(document);
                state.changed();
                state.refresh_caret();
            }
        });
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_toggle_task"))]
    pub fn toggle_task(&self, block: BlockId) {
        self.update(|state| {
            if state.read_only && !state.reading {
                return;
            }
            state.record(None);
            if state.document_mut().toggle_task(block) {
                state.changed();
            }
        });
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_set_code_language"))]
    pub fn set_code_language(&self, block: BlockId, language: &str) {
        self.update(|state| {
            state.record(None);
            if let Some(BlockKind::Code {
                language: current, ..
            }) = state
                .document_mut()
                .block_mut(block)
                .map(|block| &mut block.kind)
            {
                language.clone_into(current);
                state.changed();
            }
        });
    }

    /// Insert a block after the current one (replacing it when it is an
    /// empty paragraph) and move the caret into it.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_insert_block"))]
    pub fn insert_block(&self, kind: BlockKind) {
        self.update(|state| {
            state.record(None);
            let current = state.selection.map(|selection| selection.target.block);
            let replace = current.and_then(|id| {
                state
                    .document
                    .block(id)
                    .filter(|block| {
                        matches!(&block.kind, BlockKind::Paragraph(content) if content.is_empty())
                    })
                    .map(|block| block.id)
            });
            let block = Block::from(kind);
            let id = match (replace, current) {
                (Some(id), _) => {
                    if let Some(slot) = state.document_mut().block_mut(id) {
                        slot.kind = block.kind;
                    }
                    id
                }
                (None, Some(anchor)) => state.document_mut().insert_after(anchor, block),
                (None, None) => {
                    let end = state.document.blocks().len();
                    state.document_mut().insert(end, block)
                }
            };
            state.document_mut().ensure_editable();
            let caret = first_target_from(&state.document, id);
            state.changed();
            if let Some(target) = caret {
                state.request_caret(Selection::caret(target, 0));
            }
        });
    }

    pub fn insert_table(&self, columns: usize, rows: usize) {
        self.insert_block(BlockKind::Table(Table::new(columns, rows)));
    }

    pub fn insert_divider(&self) {
        self.insert_block(BlockKind::Divider);
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_remove_block"))]
    pub fn remove_block(&self, block: BlockId) {
        self.update(|state| {
            state.record(None);
            let next = state
                .document
                .index_of(block)
                .and_then(|index| state.document.blocks().get(index + 1))
                .map(|next| next.id);
            state.document_mut().remove(block);
            state.changed();
            let target = next
                .and_then(|next| first_target_from(&state.document, next))
                .or_else(|| state.document.targets().last().copied());
            if let Some(target) = target {
                state.request_caret(Selection::caret(target, 0));
            }
        });
    }

    /// Move a block by `delta` positions (negative moves up).
    pub fn move_block(&self, block: BlockId, delta: isize) {
        self.reorder(|document| document.move_block(block, delta));
    }

    /// Move a block to `index` in the document.
    pub fn move_block_to(&self, block: BlockId, index: usize) {
        self.reorder(|document| document.move_block_to(block, index));
    }

    /// Move `block` to the position of `target`, as a drop on `target`.
    pub fn move_block_onto(&self, block: BlockId, target: BlockId) {
        self.reorder(|document| document.move_block_onto(block, target));
    }

    /// Move the block holding the caret by `delta` positions.
    pub fn move_current_block(&self, delta: isize) {
        if let Some(block) = self.peek(|state| state.selection.map(|s| s.target.block)) {
            self.move_block(block, delta);
        }
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_reorder"))]
    fn reorder(&self, edit: impl FnOnce(&mut Document) -> bool) {
        self.update(|state| {
            let mut document = Document::clone(&state.document);
            if edit(&mut document) {
                state.record(None);
                state.document = Rc::new(document);
                state.changed();
                state.refresh_caret();
            }
        });
    }

    /// Insert an empty row before row `at` of the table `block` and put the
    /// caret in it. The header stays first.
    pub fn table_insert_row(&self, block: BlockId, at: usize) {
        self.edit_table_cells(block, |table| {
            let row = at.clamp(1, table.rows().len());
            table.insert_row(row);
            Some(CaretMove::To(CellPos {
                row,
                column: usize::from(table.has_check_column() && table.columns().len() > 1),
            }))
        });
    }

    /// Insert an empty column before column `at` of the table `block` and
    /// put the caret in its header.
    pub fn table_insert_column(&self, block: BlockId, at: usize) {
        self.edit_table_cells(block, |table| {
            let column = at.clamp(usize::from(table.has_check_column()), table.columns().len());
            table.insert_column(column);
            Some(CaretMove::To(CellPos { row: 0, column }))
        });
    }

    pub fn table_remove_row(&self, block: BlockId, row: usize) {
        self.edit_table_cells(block, |table| {
            table.remove_row(row).then(|| {
                let last = table.rows().len() - 1;
                CaretMove::Follow(Box::new(move |cell| CellPos {
                    row: if cell.row > row {
                        cell.row - 1
                    } else {
                        cell.row
                    }
                    .min(last),
                    ..cell
                }))
            })
        });
    }

    pub fn table_remove_column(&self, block: BlockId, column: usize) {
        self.edit_table_cells(block, |table| {
            table.remove_column(column).then(|| {
                let last = table.columns().len() - 1;
                CaretMove::Follow(Box::new(move |cell| CellPos {
                    column: if cell.column > column {
                        cell.column - 1
                    } else {
                        cell.column
                    }
                    .min(last),
                    ..cell
                }))
            })
        });
    }

    /// Copy row `row` of the table `block` right under itself.
    pub fn table_duplicate_row(&self, block: BlockId, row: usize) {
        self.edit_table_cells(block, |table| {
            table.duplicate_row(row).then(|| {
                CaretMove::Follow(Box::new(move |cell| CellPos {
                    row: cell.row + usize::from(cell.row > row),
                    ..cell
                }))
            })
        });
    }

    /// Copy column `column` of the table `block` right after itself.
    pub fn table_duplicate_column(&self, block: BlockId, column: usize) {
        self.edit_table_cells(block, |table| {
            table.duplicate_column(column).then(|| {
                CaretMove::Follow(Box::new(move |cell| CellPos {
                    column: cell.column + usize::from(cell.column > column),
                    ..cell
                }))
            })
        });
    }

    /// Take row `from` of the table `block` to position `to`. The caret goes
    /// along.
    pub fn table_move_row(&self, block: BlockId, from: usize, to: usize) {
        self.edit_table_cells(block, |table| {
            table.move_row(from, to).then(|| {
                CaretMove::Follow(Box::new(move |cell| CellPos {
                    row: moved_index(cell.row, from, to),
                    ..cell
                }))
            })
        });
    }

    /// Take column `from` of the table `block` to position `to`. The caret
    /// goes along.
    pub fn table_move_column(&self, block: BlockId, from: usize, to: usize) {
        self.edit_table_cells(block, |table| {
            table.move_column(from, to).then(|| {
                CaretMove::Follow(Box::new(move |cell| CellPos {
                    column: moved_index(cell.column, from, to),
                    ..cell
                }))
            })
        });
    }

    /// Order the rows of the table `block` by `column`, see
    /// [`Table::sort_rows`].
    pub fn table_sort(&self, block: BlockId, column: usize, descending: bool) {
        self.edit_table_cells(block, |table| {
            table.sort_rows(column, descending).map(|places| {
                CaretMove::Follow(Box::new(move |cell| CellPos {
                    row: places.get(cell.row).copied().unwrap_or(cell.row),
                    ..cell
                }))
            })
        });
    }

    /// Align the text of `column` of the table `block`.
    pub fn table_set_align(&self, block: BlockId, column: usize, align: ColumnAlign) {
        self.edit_table_block(block, |table| {
            let changed = table.columns().get(column).is_some_and(|now| *now != align);
            table.set_align(column, align);
            changed
        });
    }

    /// Give the table `block` a check column, see
    /// [`Table::add_check_column`].
    pub fn table_add_checks(&self, block: BlockId) {
        self.edit_table_cells(block, |table| {
            let before = table.columns().len();
            table.add_check_column().then(|| {
                let added = table.columns().len() - before;
                CaretMove::Follow(Box::new(move |cell| CellPos {
                    column: if added == 0 && cell.row > 0 {
                        cell.column.max(1)
                    } else {
                        cell.column + added
                    },
                    ..cell
                }))
            })
        });
    }

    /// Tick or untick body row `row` of the table `block`.
    pub fn table_toggle_check(&self, block: BlockId, row: usize) {
        self.edit_table_block(block, |table| table.toggle_check(row));
    }

    /// Show `summary` under `column` of the table `block`, or nothing.
    pub fn table_set_summary(&self, block: BlockId, column: Column, summary: Option<Summary>) {
        self.edit_table_block(block, |table| table.set_summary(column, summary));
    }

    /// Add a column computed by `formula` to the table `block`.
    pub fn table_add_computed(&self, block: BlockId, header: &str, formula: &str) {
        self.edit_table_block(block, |table| {
            table.add_computed(header, formula);
            true
        });
    }

    pub fn table_set_computed(&self, block: BlockId, index: usize, header: &str, formula: &str) {
        self.edit_table_block(block, |table| table.set_computed(index, header, formula));
    }

    pub fn table_remove_computed(&self, block: BlockId, index: usize) {
        self.edit_table_block(block, |table| table.remove_computed(index));
    }

    /// An undoable edit of the table `block` that leaves the caret alone.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_edit_table_block"))]
    fn edit_table_block(&self, block: BlockId, edit: impl FnOnce(&mut Table) -> bool) {
        self.update(|state| {
            if state.read_only {
                return;
            }
            let mut document = Document::clone(&state.document);
            let Some(BlockKind::Table(table)) =
                document.block_mut(block).map(|block| &mut block.kind)
            else {
                return;
            };
            if !edit(table) {
                return;
            }
            state.record(None);
            state.document = Rc::new(document);
            state.changed();
            // The caret may have sat in a cell that is gone.
            if state.selection.is_some_and(|selection| {
                selection.target.block == block && state.document.inline(selection.target).is_none()
            }) {
                state.selection = None;
            }
        });
    }

    /// An undoable edit of the table `block` that changes which cells there
    /// are, telling where the caret goes.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_edit_table"))]
    fn edit_table_cells(&self, block: BlockId, edit: impl FnOnce(&mut Table) -> Option<CaretMove>) {
        self.update(|state| {
            if state.read_only {
                return;
            }
            let mut document = Document::clone(&state.document);
            let Some(BlockKind::Table(table)) =
                document.block_mut(block).map(|block| &mut block.kind)
            else {
                return;
            };
            let Some(caret) = edit(table) else {
                return;
            };
            let current = state
                .selection
                .filter(|selection| selection.target.block == block);
            let next = match caret {
                CaretMove::To(cell) => Some(Selection::caret(
                    TextTarget {
                        block,
                        cell: Some(cell),
                    },
                    0,
                )),
                CaretMove::Follow(place) => current.and_then(|selection| {
                    Some(Selection {
                        target: TextTarget {
                            block,
                            cell: Some(place(selection.target.cell?)),
                        },
                        ..selection
                    })
                }),
            };
            state.record(None);
            state.document = Rc::new(document);
            state.changed();
            let next = next.filter(|next| state.document.inline(next.target).is_some());
            match next {
                Some(next) => state.request_caret(clamp(&state.document, next)),
                None if current.is_some() => state.selection = None,
                None => {}
            }
        });
    }

    // History.

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_undo"))]
    pub fn undo(&self) {
        if let Some(outer) = self.peek(|state| state.outer_history.clone()) {
            if let Some(markdown) = outer.undo() {
                self.restore_markdown(&markdown);
            }
            return;
        }
        self.update(|state| {
            let Some(snapshot) = state.history.undo.pop() else {
                return;
            };
            state.history.redo.push(Snapshot {
                document: std::mem::replace(&mut state.document, snapshot.document),
                selection: state.selection,
            });
            state.history.group = None;
            state.pending.clear();
            state.changed();
            match snapshot.selection {
                Some(selection) => state.request_caret(clamp(&state.document, selection)),
                None => state.selection = None,
            }
        });
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_redo"))]
    pub fn redo(&self) {
        if let Some(outer) = self.peek(|state| state.outer_history.clone()) {
            if let Some(markdown) = outer.redo() {
                self.restore_markdown(&markdown);
            }
            return;
        }
        self.update(|state| {
            let Some(snapshot) = state.history.redo.pop() else {
                return;
            };
            state.history.undo.push(Snapshot {
                document: std::mem::replace(&mut state.document, snapshot.document),
                selection: state.selection,
            });
            state.history.group = None;
            state.changed();
            match snapshot.selection {
                Some(selection) => state.request_caret(clamp(&state.document, selection)),
                None => state.selection = None,
            }
        });
    }

    // Focus.

    /// Move the caret to `offset` inside `target` and focus it.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_focus"))]
    pub fn focus(&self, target: impl Into<TextTarget>, offset: usize) {
        let target = target.into();
        self.update(|state| {
            state.request_caret(clamp(&state.document, Selection::caret(target, offset)));
        });
    }

    pub fn focus_start(&self) {
        if let Some(target) = self.peek(|state| state.document.targets().first().copied()) {
            self.focus(target, 0);
        }
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_focus_end"))]
    pub fn focus_end(&self) {
        let end = self.peek(|state| {
            let target = state.document.targets().last().copied()?;
            Some((target, state.document.inline(target).map_or(0, Inline::len)))
        });
        if let Some((target, offset)) = end {
            self.focus(target, offset);
        }
    }

    /// Move the caret out of block `id`: to the end of the text before it,
    /// else to the start of the one after it.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_focus_beside"))]
    pub(crate) fn focus_beside(&self, id: BlockId) {
        let beside = self.peek(|state| {
            let document = &state.document;
            let targets = document.targets();
            let first = targets.iter().position(|target| target.block == id)?;
            let last = targets.iter().rposition(|target| target.block == id)?;
            match first.checked_sub(1).and_then(|before| targets.get(before)) {
                Some(&before) => Some((before, document.inline(before).map_or(0, Inline::len))),
                None => targets.get(last + 1).map(|&after| (after, 0)),
            }
        });
        if let Some((target, offset)) = beside {
            self.focus(target, offset);
        }
    }

    /// Distance in logical pixels from the top of the editor to block
    /// `id`, as last laid out. Add it to wherever the editor sits inside
    /// your `ScrollView` to scroll a heading into view. `None` until the
    /// block has been laid out.
    #[must_use]
    pub fn block_offset(&self, id: BlockId) -> Option<f32> {
        self.peek(|state| {
            let layout = state.layout.borrow();
            Some(layout.blocks.get(&id)?.0 - layout.root?)
        })
    }

    /// Top and bottom edge of block `id`, measured like
    /// [`block_offset`](Self::block_offset).
    #[must_use]
    pub fn block_bounds(&self, id: BlockId) -> Option<(f32, f32)> {
        self.peek(|state| {
            let layout = state.layout.borrow();
            let (top, bottom) = *layout.blocks.get(&id)?;
            let root = layout.root?;
            Some((top - root, bottom - root))
        })
    }

    /// Top and bottom edge of the caret while the editor has the focus,
    /// measured like [`block_offset`](Self::block_offset). Lets the page
    /// keep the line being typed visible, e.g. above a soft keyboard.
    #[must_use]
    pub fn caret_bounds(&self) -> Option<(f32, f32)> {
        let (probe, root) = self.peek(|state| {
            let layout = state.layout.borrow();
            Some((layout.caret.as_ref()?.1.clone(), layout.root?))
        })?;
        let caret = probe()?;
        Some((caret.top - root, caret.bottom - root))
    }

    /// Top and bottom edge of the [`FoundText`] being shown, measured like
    /// [`block_offset`](Self::block_offset). `None` until it is laid out,
    /// which a block far from what is on screen waits to be near for.
    #[must_use]
    pub fn found_bounds(&self) -> Option<(f32, f32)> {
        let (probe, root) = self.peek(|state| {
            let layout = state.layout.borrow();
            Some((layout.found.as_ref()?.1.clone(), layout.root?))
        })?;
        let found = probe()?;
        Some((found.top - root, found.bottom - root))
    }

    /// Where `target` drew the text being shown; `None` once it draws none.
    pub(crate) fn track_found(&self, target: TextTarget, probe: Option<CaretProbe>) {
        self.peek(|state| {
            let mut layout = state.layout.borrow_mut();
            if let Some(probe) = probe {
                layout.found = Some((target, probe));
            } else if layout.found.as_ref().is_some_and(|(at, _)| *at == target) {
                layout.found = None;
            }
        });
    }

    /// The caret in window coordinates while the editor has the focus, for
    /// hosts that open something of their own there.
    #[must_use]
    pub fn caret_area(&self) -> Option<Area> {
        let probe = self.peek(|state| {
            let layout = state.layout.borrow();
            Some(layout.caret.as_ref()?.1.clone())
        })?;
        let caret = probe()?;
        Some(Area::new(
            (caret.left, caret.top).into(),
            (1.0, caret.bottom - caret.top).into(),
        ))
    }

    /// Whether one of the editor's text fields holds the keyboard focus.
    #[must_use]
    pub fn has_focus(&self) -> bool {
        self.read(|state| state.focused.is_some())
    }

    /// Fix (or release with `None`) the anchor of heading `id`, see
    /// [`Document::set_heading_anchor`]. Not an undoable edit: it only
    /// keeps links stable.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_set_heading_anchor"))]
    pub fn set_heading_anchor(&self, id: BlockId, anchor: Option<String>) {
        self.update(|state| {
            if state.document_mut().set_heading_anchor(id, anchor) {
                state.changed();
            }
        });
    }

    pub(crate) fn record_root_top(&self, top: f32) {
        self.peek(|state| state.layout.borrow_mut().root = Some(top));
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_record_block_area"))]
    pub(crate) fn record_block_area(&self, id: BlockId, top: f32, bottom: f32) {
        self.peek(|state| {
            state.layout.borrow_mut().blocks.insert(id, (top, bottom));
        });
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_track_focus"))]
    pub(crate) fn track_focus(&self, target: TextTarget, focused: bool, probe: CaretProbe) {
        self.peek(|state| {
            let mut layout = state.layout.borrow_mut();
            if focused {
                layout.caret = Some((target, probe));
            } else if layout
                .caret
                .as_ref()
                .is_some_and(|(owner, _)| *owner == target)
            {
                layout.caret = None;
            }
        });
        let current = self.peek(|state| state.focused);
        let next = match (focused, current) {
            (true, current) if current != Some(target) => Some(target),
            (false, Some(current)) if current == target => None,
            _ => return,
        };
        self.update(|state| state.focused = next);
    }

    // Internal hooks used by the text editors.

    /// Everything the editor root needs for one render, subscribing to it.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_view"))]
    pub(crate) fn view(&self) -> EditorView {
        self.read(|state| EditorView {
            document: Rc::clone(&state.document),
            selection: state.selection,
            caret: state.caret,
            read_only: state.read_only,
            adjusting: state.is_adjusting(),
            reading: state.reading,
            marked: state.marked_line(),
        })
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_set_selection"))]
    pub(crate) fn set_selection(&self, selection: Selection) {
        let current = self.peek(|state| state.selection);
        if current == Some(selection) {
            return;
        }
        self.update(|state| {
            let moved = state.selection.is_none_or(|previous| {
                previous.target != selection.target || previous.head != selection.head
            });
            if moved {
                state.pending.clear();
                state.history.group = None;
            }
            state.selection = Some(selection);
        });
    }

    /// `target` shows `text`, as the model has it now; `None` forgets it.
    pub(crate) fn remember_shown(&self, target: TextTarget, text: Option<String>) {
        self.peek(|state| {
            let mut shown = state.shown.borrow_mut();
            match text {
                Some(text) => *shown = Some((target, text)),
                None if shown.as_ref().is_some_and(|(at, _)| *at == target) => *shown = None,
                None => {}
            }
        });
    }

    /// What `target` showed when it last matched the model, see
    /// [`Self::remember_shown`].
    pub(crate) fn shown_text(&self, target: TextTarget) -> Option<String> {
        self.peek(|state| {
            let shown = state.shown.borrow();
            shown
                .as_ref()
                .filter(|(at, _)| *at == target)
                .map(|(_, text)| text.clone())
        })
    }

    /// Show `selection` in its field, setting the field from the model again.
    pub(crate) fn request_selection(&self, selection: Selection) {
        self.update(|state| state.request_caret(selection));
    }

    /// Apply the new rope text of `target`. Returns whether the model text
    /// now differs from what the caller typed (autoformat or shortcuts), so
    /// the caller must resync from the model.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_edit_text"))]
    pub(crate) fn edit_text(
        &self,
        target: TextTarget,
        text: &str,
        hint: usize,
        selection: Selection,
    ) -> bool {
        self.update(|state| {
            let Some(current) = state.document.inline(target) else {
                return false;
            };
            if current.text() == text {
                let moved = state.selection.is_none_or(|previous| {
                    previous.target != target || previous.head != selection.head
                });
                if moved {
                    state.pending.clear();
                }
                state.selection = Some(selection);
                return false;
            }
            let escaped = deleted_up_to_mark_end(current, text, hint);
            let previous_header = target
                .cell
                .filter(|cell| cell.row == 0)
                .map(|_| current.plain_text());
            state.record(Some(target));
            let role = state.document.role(target);
            let pending = std::mem::take(&mut state.pending);
            let Some(inline) = Rc::make_mut(&mut state.document).inline_mut(target) else {
                return false;
            };
            let Some(change) = inline.apply_text(text, hint) else {
                return false;
            };
            if role == Some(TextRole::Rich) {
                state
                    .pending
                    .extend(escaped.into_iter().map(Pending::Remove));
            }
            let inserted_len = utf16_len(&change.inserted);
            let inserted = change.range.start..change.range.start + inserted_len;
            let mut selection = selection;
            let mut resync = false;

            if role == Some(TextRole::Rich) {
                if !inserted.is_empty() {
                    for pending in pending {
                        match pending {
                            Pending::Add(kind) => inline.add_mark(inserted.clone(), kind),
                            Pending::Remove(family) => {
                                inline.remove_family(inserted.clone(), family);
                            }
                        }
                    }
                }
                if inserted_len == 1
                    && let Some((cursor, family)) = inline.autoformat(inserted.end)
                {
                    selection = Selection::caret(target, cursor);
                    state.pending.push(Pending::Remove(family));
                    resync = true;
                }
            }

            let shortcut =
                (role == Some(TextRole::Rich) && target.cell.is_none() && inserted_len > 0)
                    .then(|| {
                        state
                            .document_mut()
                            .apply_block_shortcut(target.block, selection.head)
                    })
                    .flatten();
            // Formulas name columns by header: a renamed header keeps them pointing.
            if let (Some(previous), Some(cell)) = (previous_header, target.cell)
                && let Some(BlockKind::Table(table)) = state
                    .document_mut()
                    .block_mut(target.block)
                    .map(|block| &mut block.kind)
            {
                let header = table.header(cell.column);
                table.rename_in_formulas(cell.column, &previous, &header);
            }
            state.changed();
            if let Some(caret) = shortcut {
                state.request_caret(caret.into());
                return true;
            }
            if resync {
                state.request_caret(selection);
            } else {
                state.selection = Some(selection);
            }
            resync
        })
    }

    /// Stop the marks that end at a collapsed caret at `pos` from applying
    /// to the next typed text. Returns whether any mark was escaped.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_escape_marks"))]
    pub(crate) fn escape_marks(&self, target: TextTarget, pos: usize) -> bool {
        let families: Vec<MarkFamily> = self.peek(|state| {
            let Some(inline) = state.document.inline(target) else {
                return Vec::new();
            };
            inline
                .kinds_at(pos)
                .into_iter()
                .filter(|kind| kind.is_inclusive())
                .map(MarkKind::family)
                .filter(|family| inline.mark_at(pos, *family).is_none())
                .filter(|family| {
                    !state.pending.iter().any(
                        |pending| matches!(pending, Pending::Remove(removed) if removed == family),
                    )
                })
                .collect()
        });
        if families.is_empty() {
            return false;
        }
        self.update(|state| {
            for family in families {
                state.pending.retain(|pending| match pending {
                    Pending::Add(kind) => kind.family() != family,
                    Pending::Remove(_) => true,
                });
                state.pending.push(Pending::Remove(family));
            }
        });
        true
    }

    /// Replace the whole content of `target` after an edit made on its
    /// markdown source.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_replace_inline"))]
    pub(crate) fn replace_inline(&self, target: TextTarget, inline: Inline, selection: Selection) {
        self.update(|state| {
            if state.document.inline(target) == Some(&inline) {
                state.selection = Some(selection);
                return;
            }
            state.record(Some(target));
            state.pending.clear();
            if let Some(current) = state.document_mut().inline_mut(target) {
                *current = inline;
            }
            state.changed();
            state.selection = Some(selection);
        });
    }

    pub(crate) fn peek_inline(&self, target: TextTarget) -> Option<Inline> {
        self.peek(|state| state.document.inline(target).cloned())
    }

    pub(crate) fn parse_options(&self) -> ParseOptions {
        self.peek(|state| state.parse.clone())
    }

    /// Enter: split the block, or open a code block on `` ```lang ``.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_split"))]
    pub(crate) fn split(&self, target: TextTarget, selection: Range<usize>) {
        self.update(|state| {
            state.record(None);
            if let Some(inline) = state.document_mut().inline_mut(target) {
                inline.replace(selection.clone(), "");
            }
            let fence = state
                .document
                .block(target.block)
                .and_then(|block| match &block.kind {
                    BlockKind::Paragraph(content) => content
                        .text()
                        .strip_prefix("```")
                        .filter(|language| !language.contains(char::is_whitespace))
                        .map(str::to_owned),
                    _ => None,
                });
            if let Some(language) = fence {
                if let Some(block) = state.document_mut().block_mut(target.block) {
                    block.kind = BlockKind::Code {
                        language,
                        code: Inline::default(),
                    };
                }
                state.changed();
                state.request_caret(Selection::caret(target, 0));
                return;
            }
            let caret = state.document_mut().split(target, selection.start);
            state.changed();
            if let Some(caret) = caret {
                state.request_caret(caret.into());
            }
        });
    }

    pub(crate) fn join_backward(&self, target: TextTarget) -> bool {
        self.structural(|document| document.join_backward(target))
    }

    pub(crate) fn join_forward(&self, target: TextTarget) -> bool {
        self.structural(|document| document.join_forward(target))
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_structural"))]
    fn structural(&self, edit: impl FnOnce(&mut Document) -> Option<Caret>) -> bool {
        self.update(|state| {
            let mut document = Document::clone(&state.document);
            let Some(caret) = edit(&mut document) else {
                return false;
            };
            state.record(None);
            state.document = Rc::new(document);
            state.changed();
            state.request_caret(caret.into());
            true
        })
    }

    /// Move the caret to the previous (`forward == false`) or next target.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_step"))]
    pub(crate) fn step(&self, target: TextTarget, forward: bool) -> bool {
        let destination = self.peek(|state| {
            let next = if forward {
                state.document.next_target(target)
            } else {
                state.document.previous_target(target)
            }?;
            let offset = if forward {
                0
            } else {
                state.document.inline(next).map_or(0, Inline::len)
            };
            Some(Selection::caret(next, offset))
        });
        if let Some(selection) = destination {
            self.update(|state| state.request_caret(selection));
        }
        destination.is_some()
    }

    /// Tab inside a table: next cell, appending a row past the last one.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_next_cell"))]
    pub(crate) fn next_cell(&self, target: TextTarget, backwards: bool) {
        let Some(cell) = target.cell else {
            return;
        };
        let shape = self.peek(
            |state| match state.document.block(target.block).map(|b| &b.kind) {
                Some(BlockKind::Table(table)) => Some((
                    table.rows().len(),
                    table.columns().len(),
                    table.has_check_column(),
                )),
                _ => None,
            },
        );
        let Some((rows, columns, checks)) = shape else {
            return;
        };
        // Check marks are not typed into.
        let is_check =
            |index: usize| checks && columns > 1 && index % columns == 0 && index >= columns;
        let mut index = cell.row * columns + cell.column;
        loop {
            let next = if backwards {
                index.checked_sub(1)
            } else {
                Some(index + 1)
            };
            let Some(next) = next else {
                return;
            };
            index = next;
            if !is_check(index) {
                break;
            }
        }
        if index >= rows * columns {
            self.table_insert_row(target.block, rows);
            return;
        }
        let next = CellPos {
            row: index / columns,
            column: index % columns,
        };
        self.focus(
            TextTarget {
                block: target.block,
                cell: Some(next),
            },
            0,
        );
    }

    /// Enter inside a table: next cell, a new row past the last one. In a
    /// last row left empty it leaves the table instead, taking that row away.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_enter_cell"))]
    pub(crate) fn enter_cell(&self, target: TextTarget) {
        let Some(cell) = target.cell else {
            return;
        };
        let rows = self.peek(
            |state| match state.document.block(target.block).map(|b| &b.kind) {
                Some(BlockKind::Table(table)) => {
                    let rows = table.rows().len();
                    (cell.row > 0 && cell.row + 1 == rows && table.row_is_empty(cell.row))
                        .then_some(rows)
                }
                _ => None,
            },
        );
        let Some(rows) = rows else {
            self.next_cell(target, false);
            return;
        };
        self.exit_block(target, false);
        if rows > 2 {
            self.table_remove_row(target.block, cell.row);
        }
    }

    /// Remove the trigger text in `range` and run the picked action.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_commit_suggestion"))]
    pub(crate) fn commit_suggestion(
        &self,
        target: TextTarget,
        range: Range<usize>,
        action: SuggestionAction,
    ) {
        self.update(|state| {
            state.record(None);
            if let Some(inline) = state.document_mut().inline_mut(target) {
                inline.replace(range.clone(), "");
            }
            state.changed();
            state.request_caret(Selection::caret(target, range.start));
        });
        match action {
            SuggestionAction::InsertText(text) => self.insert_text(&text),
            SuggestionAction::InsertInline(inline) => self.insert_inline(inline),
            SuggestionAction::InsertLink { label, url } => self.insert_link(&label, &url),
            SuggestionAction::InsertEmbed { label, url } => self.insert_embed(&label, &url),
            SuggestionAction::SetBlockType(block_type) => self.set_block_type(block_type),
            SuggestionAction::InsertBlock(kind) => self.insert_block(kind),
            SuggestionAction::Run(run) => run.call(*self),
        }
    }

    /// Ctrl+Enter: open an empty paragraph after the block of `target`.
    /// Leave the block of `target` for the paragraph after it, creating
    /// one unless an empty paragraph already follows. With
    /// `trim_newline` a trailing line break typed to get out is removed.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_exit_block"))]
    pub(crate) fn exit_block(&self, target: TextTarget, trim_newline: bool) {
        self.update(|state| {
            state.record(None);
            if trim_newline
                && let Some(inline) = state.document_mut().inline_mut(target)
                && inline.text().ends_with('\n')
            {
                let end = inline.len();
                inline.replace(end - 1..end, "");
            }
            let next = state
                .document
                .index_of(target.block)
                .and_then(|index| state.document.blocks().get(index + 1))
                .filter(|block| {
                    matches!(&block.kind, BlockKind::Paragraph(content) if content.is_empty())
                })
                .map(|block| block.id);
            let id = next.unwrap_or_else(|| {
                state
                    .document_mut()
                    .insert_after(target.block, Block::paragraph(""))
            });
            state.changed();
            state.request_caret(Selection::caret(TextTarget::from(id), 0));
        });
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_remember_copy"))]
    pub(crate) fn remember_copy(&self, target: TextTarget, range: Range<usize>) {
        self.update(|state| {
            state.clipboard = state.document.inline(target).map(|inline| {
                let slice = inline.slice(range);
                (slice.plain_text(), slice)
            });
        });
    }

    /// Rich content for `plain` if it was copied from this editor.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_recall_copy"))]
    pub(crate) fn recall_copy(&self, plain: &str) -> Option<Inline> {
        self.peek(|state| {
            state
                .clipboard
                .as_ref()
                .filter(|(text, _)| text == plain)
                .map(|(_, inline)| inline.clone())
        })
    }
}

#[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_first_target_from"))]
fn first_target_from(document: &Document, id: BlockId) -> Option<TextTarget> {
    let index = document.index_of(id)?;
    document.blocks()[index..]
        .iter()
        .find_map(|block| match &block.kind {
            BlockKind::Table(_) => Some(TextTarget {
                block: block.id,
                cell: Some(CellPos { row: 0, column: 0 }),
            }),
            kind if kind.content().is_some() => Some(TextTarget::from(block.id)),
            _ => None,
        })
}

/// Length of what `old` and `new` share at their start and at their end,
/// in UTF-16 code units, never splitting a surrogate pair. What lies
/// between is the stretch one turned into the other.
fn common_ends(old: &[u16], new: &[u16]) -> (usize, usize) {
    let mut prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    if prefix > 0 && is_high_surrogate(old[prefix - 1]) {
        prefix -= 1;
    }
    let mut suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(old.len().min(new.len()) - prefix)
        .take_while(|(a, b)| a == b)
        .count();
    if suffix > 0 && is_low_surrogate(old[old.len() - suffix]) {
        suffix -= 1;
    }
    (prefix, suffix)
}

const fn is_high_surrogate(unit: u16) -> bool {
    matches!(unit, 0xD800..=0xDBFF)
}

const fn is_low_surrogate(unit: u16) -> bool {
    matches!(unit, 0xDC00..=0xDFFF)
}

/// Where `offset` in `old` lands once it reads `new`: before the changed
/// stretch it stays, after it it moves by what the stretch grew or
/// shrank, and inside it it goes to the end of what replaced it. Offsets
/// in UTF-16 code units.
pub(crate) fn follow_edit(old: &str, new: &str, offset: usize) -> usize {
    let (old, new): (Vec<u16>, Vec<u16>) =
        (old.encode_utf16().collect(), new.encode_utf16().collect());
    let (prefix, suffix) = common_ends(&old, &new);
    if offset <= prefix {
        offset
    } else if offset >= old.len() - suffix {
        (offset + new.len()).saturating_sub(old.len())
    } else {
        new.len() - suffix
    }
}

/// What turned `base` into `typed`, made again on `current`: the text a
/// field that still showed `base` meant once `current` came from
/// elsewhere. Returns that text and `selection` (in `typed`) moved onto it.
pub(crate) fn rebase_edit(
    base: &str,
    typed: &str,
    current: &str,
    selection: Selection,
) -> (String, Selection) {
    let (base_units, typed_units): (Vec<u16>, Vec<u16>) = (
        base.encode_utf16().collect(),
        typed.encode_utf16().collect(),
    );
    let (prefix, suffix) = common_ends(&base_units, &typed_units);
    let inserted = &typed_units[prefix..typed_units.len() - suffix];
    let start = follow_edit(base, current, prefix);
    let end = follow_edit(base, current, base_units.len() - suffix).max(start);
    let current_units: Vec<u16> = current.encode_utf16().collect();
    let mut units = current_units[..start].to_vec();
    units.extend_from_slice(inserted);
    units.extend_from_slice(&current_units[end..]);
    // Into `typed` coordinates: before the edit as in `base`, inside it
    // after where it starts now, after it past what it became.
    let place = |offset: usize| {
        if offset <= prefix {
            follow_edit(base, current, offset)
        } else if offset <= prefix + inserted.len() {
            start + offset - prefix
        } else {
            let in_base = offset + base_units.len() - typed_units.len();
            follow_edit(base, current, in_base) + start + inserted.len() - end
        }
    };
    let selection = Selection {
        anchor: place(selection.anchor),
        head: place(selection.head),
        ..selection
    };
    (String::from_utf16_lossy(&units), selection)
}

/// A caret at the end of the first stretch `new` changed from `old`:
/// in the first block that is not one of `old`'s, else (only blocks
/// removed) where the first one went.
fn changed_caret(old: &Document, new: &Document) -> Option<Selection> {
    let kept: std::collections::HashSet<*const Block> =
        old.blocks().iter().map(Rc::as_ptr).collect();
    let blocks = new.blocks();
    let block = blocks
        .iter()
        .find(|block| !kept.contains(&Rc::as_ptr(block)))
        .or_else(|| {
            let at = old
                .blocks()
                .iter()
                .zip(blocks)
                .position(|(old, new)| old.id != new.id)
                .unwrap_or(blocks.len());
            blocks.get(at).or_else(|| blocks.last())
        })?;
    let target = new
        .targets()
        .into_iter()
        .find(|target| target.block == block.id)?;
    let text = new.inline(target)?.text();
    let offset = old
        .inline(target)
        .map_or_else(|| utf16_len(text), |was| changed_end(was.text(), text));
    Some(Selection::caret(target, offset))
}

/// Where the stretch `old` turned into `new` ends in `new`, in UTF-16
/// code units.
fn changed_end(old: &str, new: &str) -> usize {
    let (old, new): (Vec<u16>, Vec<u16>) =
        (old.encode_utf16().collect(), new.encode_utf16().collect());
    let (_, suffix) = common_ends(&old, &new);
    new.len() - suffix
}

#[cfg_attr(feature = "sismo", sismo::function("markdown::ctl_clamp"))]
fn clamp(document: &Document, selection: Selection) -> Selection {
    let len = document.inline(selection.target).map_or(0, Inline::len);
    Selection {
        target: selection.target,
        anchor: selection.anchor.min(len),
        head: selection.head.min(len),
    }
}

/// Families whose mark ends where a pure deletion of unmarked text starts.
/// Typing there afterwards should not grow the mark back over the text that
/// was just removed.
#[cfg_attr(
    feature = "sismo",
    sismo::function("markdown::ctl_deleted_up_to_mark_end")
)]
fn deleted_up_to_mark_end(current: &Inline, text: &str, hint: usize) -> Vec<MarkFamily> {
    let Some(change) = crate::document::diff(current.text(), text, hint) else {
        return Vec::new();
    };
    if !change.inserted.is_empty() || change.range.is_empty() {
        return Vec::new();
    }
    let at = change.range.start;
    current
        .marks()
        .iter()
        .filter(|mark| mark.kind.is_inclusive() && mark.range.end == at && mark.range.start < at)
        .map(|mark| mark.kind.family())
        .filter(|family| current.mark_at(at, *family).is_none())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caret(offset: usize) -> Selection {
        Selection::caret(TextTarget::from(BlockId::fresh()), offset)
    }

    #[test]
    fn a_caret_moves_with_text_typed_before_it() {
        assert_eq!(follow_edit("hola mundo", "hola, mundo", 7), 8);
        assert_eq!(follow_edit("hola mundo", "hola mundo!", 4), 4);
        assert_eq!(follow_edit("hola mundo", "mundo", 7), 2);
    }

    #[test]
    fn a_caret_inside_replaced_text_goes_to_its_end() {
        assert_eq!(follow_edit("abcdef", "abXYef", 3), 4);
    }

    #[test]
    fn surrogate_pairs_are_never_split() {
        // Two emoji sharing their high surrogate.
        assert_eq!(follow_edit("a\u{1F600}", "a\u{1F601}", 3), 3);
        let (text, _) = rebase_edit("a\u{1F600}", "a\u{1F601}", "a\u{1F600}", caret(3));
        assert_eq!(text, "a\u{1F601}");
    }

    #[test]
    fn typing_is_replayed_over_text_merged_meanwhile() {
        // The field showed "hola", the person typed " mundo" at the end
        // while someone else put "Ana: " at the start.
        let (text, selection) = rebase_edit("hola", "hola mundo", "Ana: hola", caret(10));
        assert_eq!(text, "Ana: hola mundo");
        assert_eq!(selection.head, 15);
    }

    #[test]
    fn a_deletion_here_keeps_what_others_added_after_it() {
        let (text, selection) = rebase_edit("uno dos", "uno", "uno dos tres", caret(3));
        assert_eq!(text, "uno tres");
        assert_eq!(selection.head, 3);
    }
}
