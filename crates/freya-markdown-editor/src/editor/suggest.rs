//! The `/` suggestion menu and its extension points.
//!
//! Typing `/` at the start of a word opens one menu that aggregates every
//! registered [`SuggestionSource`]: the built in [`BlockSuggestions`] plus
//! whatever the integrator adds (references, mentions, snippets...). Each
//! source becomes a titled section. A source with a [`keyword`] can be
//! targeted directly: `/ref romans` only asks the source keyed `ref`.
//!
//! [`keyword`]: SuggestionSource::keyword

use std::borrow::Cow;
use std::cell::Cell;
use std::fmt;
use std::rc::Rc;

use freya::prelude::*;

use crate::EditorController;
use crate::controller::ImageRequest;
use crate::document::{BlockKind, BlockType, CalloutKind, Document, HeadingLevel, Inline, Table};
use crate::labels::{Label, Labels};
use crate::tap::TapExt;
use crate::theme::EditorTheme;
use freya::icons::lucide;

/// What picking a suggestion does. The `/` and the typed query are removed
/// first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SuggestionAction {
    InsertText(String),
    InsertInline(Inline),
    InsertLink {
        label: String,
        url: String,
    },
    InsertEmbed {
        label: String,
        url: String,
    },
    SetBlockType(BlockType),
    InsertBlock(BlockKind),
    /// Anything else, done through the controller: update data the
    /// suggestion depends on, then insert whatever fits.
    Run(SuggestionRun),
}

/// Custom suggestion action, see [`SuggestionAction::Run`].
#[derive(Clone)]
pub struct SuggestionRun(Rc<dyn Fn(EditorController)>);

impl SuggestionRun {
    pub fn new(run: impl Fn(EditorController) + 'static) -> Self {
        Self(Rc::new(run))
    }

    pub(crate) fn call(&self, controller: EditorController) {
        (self.0)(controller);
    }
}

impl PartialEq for SuggestionRun {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for SuggestionRun {}

impl fmt::Debug for SuggestionRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SuggestionRun")
    }
}

/// The ways one suggestion can go in, see [`Suggestion::ways`].
#[derive(Clone)]
pub struct SuggestionWays(Rc<dyn Fn() -> Vec<Suggestion>>);

impl PartialEq for SuggestionWays {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for SuggestionWays {}

impl fmt::Debug for SuggestionWays {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SuggestionWays")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub label: String,
    pub detail: Option<String>,
    /// Short glyph shown before the label.
    pub icon: Option<String>,
    /// Icon and its colour, in place of the glyph.
    pub picture: Option<(Bytes, Color)>,
    /// Whether it belongs to the entry above it.
    pub nested: bool,
    /// What the menu asks once it is picked.
    pub ways: Option<SuggestionWays>,
    pub action: SuggestionAction,
}

impl Suggestion {
    #[must_use]
    pub fn new(label: impl Into<String>, action: SuggestionAction) -> Self {
        Self {
            label: label.into(),
            detail: None,
            icon: None,
            picture: None,
            nested: false,
            ways: None,
            action,
        }
    }

    #[must_use]
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    #[must_use]
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Show `icon` (an SVG) in `color` before the label.
    #[must_use]
    pub fn picture(mut self, icon: Bytes, color: Color) -> Self {
        self.picture = Some((icon, color));
        self
    }

    /// Show it as part of the entry above it.
    #[must_use]
    pub const fn nested(mut self) -> Self {
        self.nested = true;
        self
    }

    /// Ask how it goes in once it is picked: `ways` is called then, and
    /// what it returns takes the place of the list until one is picked,
    /// or Escape, Backspace or more text bring the list back. With fewer
    /// than two ways there is nothing to ask and its own action runs.
    #[must_use]
    pub fn ways(mut self, ways: impl Fn() -> Vec<Self> + 'static) -> Self {
        self.ways = Some(SuggestionWays(Rc::new(ways)));
        self
    }

    /// The ways to ask about, when there is a choice.
    fn choices(&self) -> Option<Vec<Self>> {
        let ways = (self.ways.as_ref()?.0)();
        (ways.len() > 1).then_some(ways)
    }

    fn matches(&self, query: &str) -> bool {
        let contains = |text: &str| text.to_lowercase().contains(query);
        query.is_empty()
            || contains(&self.label)
            || self.detail.as_deref().is_some_and(contains)
            || self.icon.as_deref().is_some_and(contains)
    }
}

/// An extension of the `/` menu.
pub trait SuggestionSource {
    /// Section title shown above this source's entries.
    fn title(&self) -> &str;

    /// Word that scopes the menu to this source: `/<keyword> query`.
    fn keyword(&self) -> Option<&str> {
        None
    }

    /// Entries for the text typed after `/` (lowercased, keyword removed).
    fn suggestions(&self, query: &str) -> Vec<Suggestion>;

    /// [`Self::suggestions`] for a menu opened in `document`, for sources
    /// that rank by what the document already holds. The default ignores
    /// the document.
    fn suggestions_in(&self, query: &str, _document: &Document) -> Vec<Suggestion> {
        self.suggestions(query)
    }
}

/// Built in block conversions and inserts, captioned with `labels`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockSuggestions {
    labels: Labels,
    images: bool,
}

impl From<Labels> for BlockSuggestions {
    fn from(labels: Labels) -> Self {
        Self {
            labels,
            images: false,
        }
    }
}

impl BlockSuggestions {
    /// Offer adding an image, for editors with an
    /// [`ImagePicker`](crate::ImagePicker).
    #[must_use]
    pub const fn with_images(mut self, images: bool) -> Self {
        self.images = images;
        self
    }
}

impl SuggestionSource for BlockSuggestions {
    fn title(&self) -> &str {
        self.labels.get(Label::Blocks)
    }

    fn keyword(&self) -> Option<&str> {
        Some("block")
    }

    fn suggestions(&self, query: &str) -> Vec<Suggestion> {
        self.entries()
            .into_iter()
            .filter(|entry| entry.matches(query))
            .collect()
    }
}

/// What a [`SuggestionGroup`] asks for its entries.
#[derive(Clone)]
enum Provider {
    Query(Rc<QueryProvider>),
    InDocument(Rc<DocumentProvider>),
}

type QueryProvider = dyn Fn(&str) -> Vec<Suggestion>;
type DocumentProvider = dyn Fn(&str, &Document) -> Vec<Suggestion>;

/// A [`SuggestionSource`] built from a closure.
///
/// ```rust,ignore
/// SuggestionGroup::new("People", |query| people_matching(query)).keyword("at")
/// ```
#[derive(Clone)]
pub struct SuggestionGroup {
    title: Cow<'static, str>,
    keyword: Option<Cow<'static, str>>,
    provider: Provider,
}

impl fmt::Debug for SuggestionGroup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SuggestionGroup")
            .field("title", &self.title)
            .field("keyword", &self.keyword)
            .finish_non_exhaustive()
    }
}

impl SuggestionGroup {
    #[must_use]
    pub fn new(
        title: impl Into<Cow<'static, str>>,
        provider: impl Fn(&str) -> Vec<Suggestion> + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            keyword: None,
            provider: Provider::Query(Rc::new(provider)),
        }
    }

    /// A group whose entries also read the document the menu is open in
    /// (to rank what it already cites first, for instance).
    #[must_use]
    pub fn with_document(
        title: impl Into<Cow<'static, str>>,
        provider: impl Fn(&str, &Document) -> Vec<Suggestion> + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            keyword: None,
            provider: Provider::InDocument(Rc::new(provider)),
        }
    }

    #[must_use]
    pub fn keyword(mut self, keyword: impl Into<Cow<'static, str>>) -> Self {
        self.keyword = Some(keyword.into());
        self
    }
}

impl SuggestionSource for SuggestionGroup {
    fn title(&self) -> &str {
        &self.title
    }

    fn keyword(&self) -> Option<&str> {
        self.keyword.as_deref()
    }

    fn suggestions(&self, query: &str) -> Vec<Suggestion> {
        self.suggestions_in(query, &Document::default())
    }

    fn suggestions_in(&self, query: &str, document: &Document) -> Vec<Suggestion> {
        match &self.provider {
            Provider::Query(provider) => provider(query),
            Provider::InDocument(provider) => provider(query, document),
        }
    }
}

impl BlockSuggestions {
    #[allow(clippy::too_many_lines, reason = "one entry per block kind")]
    #[cfg_attr(feature = "sismo", sismo::function("markdown::slash_entries"))]
    fn entries(&self) -> Vec<Suggestion> {
        let text = |label| self.labels.get(label);
        let block = |label, icon: &str, detail, block_type| {
            Suggestion::new(text(label), SuggestionAction::SetBlockType(block_type))
                .icon(icon)
                .detail(text(detail))
        };
        let image = self.images.then(|| {
            Suggestion::new(
                text(Label::Image),
                SuggestionAction::Run(SuggestionRun::new(|controller| {
                    controller.request_image(ImageRequest::Insert);
                })),
            )
            .icon("▣")
            .detail(text(Label::AddImage))
        });
        let insert = |label, icon: &str, detail, kind| {
            Suggestion::new(text(label), SuggestionAction::InsertBlock(kind))
                .icon(icon)
                .detail(text(detail))
        };
        let mut entries = vec![
            block(
                Label::Text,
                "¶",
                Label::PlainParagraph,
                BlockType::Paragraph,
            ),
            block(
                Label::Heading1,
                "H1",
                Label::BigHeading,
                BlockType::Heading(HeadingLevel::H1),
            ),
            block(
                Label::Heading2,
                "H2",
                Label::MediumHeading,
                BlockType::Heading(HeadingLevel::H2),
            ),
            block(
                Label::Heading3,
                "H3",
                Label::SmallHeading,
                BlockType::Heading(HeadingLevel::H3),
            ),
            block(
                Label::BulletedList,
                "•",
                Label::SimpleList,
                BlockType::BulletList,
            ),
            block(
                Label::NumberedList,
                "1.",
                Label::OrderedList,
                BlockType::OrderedList,
            ),
            block(Label::TodoList, "☐", Label::Checklist, BlockType::TaskList),
            block(Label::Quote, "❝", Label::Quotation, BlockType::Quote),
            block(
                Label::Note,
                "ℹ",
                Label::Callout,
                BlockType::Callout(CalloutKind::Note),
            ),
            block(
                Label::Tip,
                "✦",
                Label::Callout,
                BlockType::Callout(CalloutKind::Tip),
            ),
            block(
                Label::Warning,
                "⚠",
                Label::Callout,
                BlockType::Callout(CalloutKind::Warning),
            ),
            block(Label::Code, "</>", Label::CodeBlock, BlockType::Code),
            block(Label::Math, "∑", Label::TexFormula, BlockType::Math),
            block(Label::Term, "Dt", Label::TermDetail, BlockType::Term),
            block(
                Label::Definition,
                "Dd",
                Label::DefinitionDetail,
                BlockType::Definition,
            ),
            insert(
                Label::Divider,
                "—",
                Label::HorizontalRule,
                BlockKind::Divider,
            ),
            insert(
                Label::Table,
                "▦",
                Label::SmallTable,
                BlockKind::Table(Table::new(3, 3)),
            ),
            insert(
                Label::Diagram,
                "◇",
                Label::DiagramDetail,
                BlockKind::Code {
                    language: "mermaid".to_owned(),
                    code: Inline::from(text(Label::DiagramTemplate)),
                },
            ),
            insert(
                Label::TableOfContents,
                "≡",
                Label::FromHeadings,
                BlockKind::TableOfContents,
            ),
        ];
        entries.extend(image);
        entries.push(
            Suggestion::new(
                text(Label::Calculation),
                SuggestionAction::Run(SuggestionRun::new(|controller| {
                    controller.start_calculation();
                })),
            )
            .icon("=")
            .detail(text(Label::CalculationDetail)),
        );
        entries
    }
}

/// A section of the `/` menu.
#[derive(Clone)]
pub(crate) enum MenuSource {
    /// [`BlockSuggestions`] in the editor's labels, known at query time.
    Blocks,
    Custom(Rc<dyn SuggestionSource>),
}

/// Every registered source, compared by identity.
#[derive(Clone, Default)]
pub(crate) struct SlashMenu(pub(crate) Rc<Vec<MenuSource>>);

impl PartialEq for SlashMenu {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Entries kept per section so a broad query stays responsive.
const SECTION_LIMIT: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(clippy::large_enum_variant, reason = "a menu has a handful of headers")]
pub(crate) enum MenuRow {
    Header(String),
    /// The suggestion whose ways are listed below; it leads back.
    Back(String),
    Item(Suggestion),
}

/// The ways of the suggestion picked, listed in place of the suggestions.
#[derive(Clone, Debug)]
pub(crate) struct Ways {
    /// Text typed when it was picked: with any other the list is back.
    query: String,
    pub(crate) rows: Rc<Vec<MenuRow>>,
}

impl Ways {
    /// The ways of `picked`, when it has to be asked about.
    pub(crate) fn of(picked: &Suggestion, query: &str) -> Option<Self> {
        let rows = std::iter::once(MenuRow::Back(picked.label.clone()))
            .chain(picked.choices()?.into_iter().map(MenuRow::Item))
            .collect();
        Some(Self {
            query: query.to_owned(),
            rows: Rc::new(rows),
        })
    }

    pub(crate) fn asked_for(&self, query: &str) -> bool {
        self.query == query
    }
}

impl SlashMenu {
    pub(crate) fn is_enabled(&self) -> bool {
        !self.0.is_empty()
    }

    /// Rows for `query` (the text typed after `/`).
    #[cfg_attr(feature = "sismo", sismo::function("markdown::suggestion_rows"))]
    pub(crate) fn rows(
        &self,
        query: &str,
        labels: &Labels,
        images: bool,
        document: &Document,
    ) -> Vec<MenuRow> {
        let query = query.trim_start().to_lowercase();
        let blocks = BlockSuggestions::from(labels.clone()).with_images(images);
        let sources: Vec<&dyn SuggestionSource> = self
            .0
            .iter()
            .map(|source| match source {
                MenuSource::Blocks => &blocks as &dyn SuggestionSource,
                MenuSource::Custom(source) => source.as_ref(),
            })
            .collect();
        let scoped = sources.iter().find_map(|source| {
            let keyword = source.keyword()?.to_lowercase();
            let rest = query.strip_prefix(&keyword)?;
            (rest.is_empty() || rest.starts_with(' ')).then(|| (source, rest.trim().to_owned()))
        });
        let sections: Vec<(&str, Vec<Suggestion>)> = match scoped {
            Some((source, rest)) => vec![(source.title(), source.suggestions_in(&rest, document))],
            None => sources
                .iter()
                .map(|source| (source.title(), source.suggestions_in(&query, document)))
                .collect(),
        };
        let non_empty: Vec<_> = sections
            .into_iter()
            .filter(|(_, entries)| !entries.is_empty())
            .collect();
        let headers = non_empty.len() > 1;
        non_empty
            .into_iter()
            .flat_map(|(title, entries)| {
                headers
                    .then(|| MenuRow::Header(title.to_owned()))
                    .into_iter()
                    .chain(entries.into_iter().take(SECTION_LIMIT).map(MenuRow::Item))
            })
            .collect()
    }
}

/// What a menu inside a text block offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuKind {
    /// The `/` menu: blocks and the integrator's suggestions.
    Slash,
    /// The `@` menu: only what can be cited.
    Mention,
    /// The result of the arithmetic the line ends with.
    Calc,
}

/// The menu open inside one text block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct OpenMenu {
    pub(crate) kind: MenuKind,
    /// Whether Enter and Tab pick the selected entry. A calculation menu
    /// waits for the arrows first: Enter keeps breaking the line.
    pub(crate) armed: bool,
    /// UTF-16 offset of the `/`, or where the calculation starts.
    pub(crate) at: usize,
    /// Index among selectable items (headers excluded).
    pub(crate) selected: usize,
    /// Index among the ways of the suggestion picked, while they are asked.
    pub(crate) way: Option<usize>,
    /// The line it opened from, relative to the paragraph and as wide as
    /// a caret, fixed then so the menu does not move while typing.
    pub(crate) line: Area,
}

pub(crate) const MENU_WIDTH: f32 = 280.0;
const MENU_MAX_HEIGHT: f32 = 300.0;
const ROW_HEIGHT: f32 = 40.0;

/// Height of a menu of `rows` where there is room for it.
#[allow(
    clippy::cast_precision_loss,
    reason = "row count is capped per section"
)]
pub(crate) fn menu_height(rows: &[MenuRow]) -> f32 {
    (rows.len().max(1) as f32)
        .mul_add(ROW_HEIGHT, 8.)
        .min(MENU_MAX_HEIGHT)
}

impl MenuKind {
    /// Whether it filters a list with what is typed.
    pub(crate) const fn filters(self) -> bool {
        matches!(self, Self::Slash | Self::Mention)
    }

    /// Height the menu may grow to while it is open.
    pub(crate) fn reach(self, rows: &[MenuRow]) -> f32 {
        match self {
            Self::Slash | Self::Mention => MENU_MAX_HEIGHT,
            Self::Calc => menu_height(rows),
        }
    }
}

pub(crate) fn item_count(rows: &[MenuRow]) -> usize {
    rows.iter()
        .filter(|row| matches!(row, MenuRow::Item(_)))
        .count()
}

pub(crate) fn item(rows: &[MenuRow], index: usize) -> Option<&Suggestion> {
    rows.iter()
        .filter_map(|row| match row {
            MenuRow::Item(item) => Some(item),
            MenuRow::Header(_) | MenuRow::Back(_) => None,
        })
        .nth(index)
}

fn row_of_item(rows: &[MenuRow], index: usize) -> usize {
    rows.iter()
        .enumerate()
        .filter(|(_, row)| matches!(row, MenuRow::Item(_)))
        .nth(index)
        .map_or(0, |(row, _)| row)
}

/// Floating list of suggestions. Picks happen on press (not pointer down)
/// and are ignored when the list scrolled in between, so touch users can
/// drag through it.
#[derive(Clone, PartialEq)]
pub(crate) struct SuggestionMenu {
    pub(crate) rows: Rc<Vec<MenuRow>>,
    pub(crate) selected: usize,
    pub(crate) height: f32,
    /// Width of the menu stuck to a bar under it, the first row last.
    pub(crate) docked: Option<f32>,
    pub(crate) theme: Rc<EditorTheme>,
    pub(crate) on_pick: EventHandler<usize>,
    /// Leave the ways of a suggestion for the list.
    pub(crate) on_back: EventHandler<()>,
}

impl Component for SuggestionMenu {
    #[cfg_attr(feature = "sismo", sismo::function("markdown::suggestion_menu"))]
    fn render(&self) -> impl IntoElement {
        let mut scroll = use_scroll_controller(ScrollConfig::default);
        let pressed_at = use_hook(|| Rc::new(Cell::new(i32::MIN)));
        let shown_selected = use_hook(|| Rc::new(Cell::new((false, usize::MAX, 0_f32))));
        let colors = self.theme.colors.on_popup();
        let rows = self.rows.clone();

        let height = self.height;
        let docked = self.docked;
        let last = rows.len().saturating_sub(1);
        let place = move |row: usize| if docked.is_some() { last - row } else { row };
        let width = docked.unwrap_or(MENU_WIDTH);

        let asking = matches!(rows.first(), Some(MenuRow::Back(_)));
        if shown_selected.get() != (asking, self.selected, height) {
            shown_selected.set((asking, self.selected, height));
            keep_visible(
                &mut scroll,
                place(row_of_item(&rows, self.selected).min(last)),
                height,
            );
        }

        if rows.is_empty() {
            return frame(&colors, width, 44.)
                .child(
                    rect().padding((10., 12.)).child(
                        label()
                            .color(colors.muted)
                            .font_size(13.)
                            .text(self.theme.labels.get(Label::NoMatches).to_owned()),
                    ),
                )
                .into_element();
        }

        let selected_row = row_of_item(&rows, self.selected);
        let on_pick = self.on_pick.clone();
        let on_back = self.on_back.clone();
        let item_indices: Rc<Vec<Option<usize>>> = Rc::new({
            let mut next = 0;
            rows.iter()
                .map(|row| match row {
                    MenuRow::Item(_) => {
                        next += 1;
                        Some(next - 1)
                    }
                    MenuRow::Header(_) | MenuRow::Back(_) => None,
                })
                .collect()
        });
        let length = rows.len();
        let row_colors = colors.clone();
        let list = VirtualScrollView::new_controlled(
            move |virtual_item, ()| {
                let index = place(virtual_item.index);
                match &rows[index] {
                    MenuRow::Header(title) => rect()
                        .key(index)
                        .height(Size::px(ROW_HEIGHT))
                        .width(Size::fill())
                        .padding((16., 12., 4., 12.))
                        .child(
                            label()
                                .color(row_colors.muted)
                                .font_size(11.)
                                .font_weight(FontWeight::BOLD)
                                .text(title.to_uppercase()),
                        )
                        .into_element(),
                    MenuRow::Back(title) => {
                        let on_back = on_back.clone();
                        back_row(title, &row_colors)
                            .key(index)
                            .on_tap(move |event: Event<PressEventData>| {
                                event.stop_propagation();
                                on_back.call(());
                            })
                            .into_element()
                    }
                    MenuRow::Item(entry) => {
                        let item = item_indices[index].unwrap_or_default();
                        let on_pick = on_pick.clone();
                        let down_at = pressed_at.clone();
                        let press_at = pressed_at.clone();
                        menu_row(entry, index == selected_row, &row_colors)
                            .key(index)
                            .on_pointer_down(move |_| {
                                let (_, y): (i32, i32) = scroll.into();
                                down_at.set(y);
                            })
                            .on_tap(move |event: Event<PressEventData>| {
                                event.stop_propagation();
                                let (_, y): (i32, i32) = scroll.into();
                                if press_at.get() == y {
                                    on_pick.call(item);
                                }
                            })
                            .into_element()
                    }
                }
            },
            scroll,
        )
        .length(length)
        .item_size(ROW_HEIGHT)
        .show_scrollbar(false)
        .width(Size::fill())
        .height(Size::fill());

        frame(&colors, width, height).child(list).into_element()
    }
}

/// Scroll so `row` is inside a list of the given `height`.
#[cfg_attr(
    feature = "sismo",
    sismo::function("markdown::suggestion_keep_visible")
)]
fn keep_visible(scroll: &mut ScrollController, row: usize, height: f32) {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "pixel offsets of a short list"
    )]
    let (top, bottom, visible) = (
        (row as f32 * ROW_HEIGHT) as i32,
        ((row + 1) as f32 * ROW_HEIGHT) as i32,
        (height - 8.) as i32,
    );
    let (_, current): (i32, i32) = (*scroll).into();
    let offset = -current;
    if top < offset {
        scroll.scroll_to_y(-top);
    } else if bottom > offset + visible {
        scroll.scroll_to_y(-(bottom - visible));
    }
}

fn frame(colors: &crate::EditorColors, width: f32, height: f32) -> Rect {
    rect()
        .width(Size::px(width))
        .height(Size::px(height))
        .overflow(Overflow::Clip)
        .padding(4.)
        .background(colors.popup_background)
        .corner_radius(10.)
        .border(
            Border::new()
                .width(1.)
                .alignment(BorderAlignment::Inner)
                .fill(colors.border),
        )
        .shadow(
            Shadow::new()
                .y(6.)
                .blur(18.)
                .color(Color::from_argb(70, 0, 0, 0)),
        )
}

/// What is being asked about, leading back to the list.
fn back_row(title: &str, colors: &crate::EditorColors) -> Rect {
    rect()
        .width(Size::fill())
        .height(Size::px(ROW_HEIGHT))
        .padding((4., 10.))
        .horizontal()
        .content(Content::flex())
        .cross_align(Alignment::center())
        .spacing(10.)
        .cursor(CursorIcon::Pointer)
        .a11y_role(AccessibilityRole::Button)
        .a11y_alt(title.to_owned())
        .child(
            rect().width(Size::px(26.)).center().child(
                SvgViewer::new(lucide::chevron_left())
                    .color(colors.muted)
                    .width(Size::px(16.))
                    .height(Size::px(16.)),
            ),
        )
        .child(
            label()
                .width(Size::flex(1.))
                .color(colors.muted)
                .font_size(12.5)
                .font_weight(FontWeight::BOLD)
                .max_lines(1)
                .text_overflow(TextOverflow::Ellipsis)
                .text(title.to_owned()),
        )
}

fn menu_row(entry: &Suggestion, selected: bool, colors: &crate::EditorColors) -> Rect {
    rect()
        .width(Size::fill())
        .height(Size::px(ROW_HEIGHT))
        .padding((4., 10., 4., if entry.nested { 34. } else { 10. }))
        .corner_radius(6.)
        .background(if selected {
            colors.popup_selected
        } else {
            Color::TRANSPARENT
        })
        .direction(Direction::Horizontal)
        .content(Content::flex())
        .cross_align(Alignment::center())
        .spacing(10.)
        .cursor(CursorIcon::Pointer)
        .maybe_child(entry.picture.clone().map(|(icon, color)| {
            rect().width(Size::px(26.)).center().child(
                SvgViewer::new(icon)
                    .color(color)
                    .width(Size::px(16.))
                    .height(Size::px(16.)),
            )
        }))
        .maybe_child(entry.icon.clone().map(|icon| {
            rect()
                .width(Size::px(26.))
                .center()
                .child(label().color(colors.muted).font_size(13.).text(icon))
        }))
        .child(
            rect()
                .width(Size::flex(1.))
                .child(
                    label()
                        .color(colors.text)
                        .font_size(13.5)
                        .max_lines(1)
                        .text_overflow(TextOverflow::Ellipsis)
                        .text(entry.label.clone()),
                )
                .maybe_child(entry.detail.clone().map(|detail| {
                    label()
                        .color(colors.muted)
                        .font_size(11.5)
                        .max_lines(1)
                        .text_overflow(TextOverflow::Ellipsis)
                        .text(detail)
                })),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu() -> SlashMenu {
        let people = SuggestionGroup::new("People", |query| {
            ["Ada", "Alan"]
                .into_iter()
                .filter(|name| name.to_lowercase().contains(query))
                .map(|name| Suggestion::new(name, SuggestionAction::InsertText(name.into())))
                .collect()
        })
        .keyword("at");
        SlashMenu(Rc::new(vec![
            MenuSource::Blocks,
            MenuSource::Custom(Rc::new(people)),
        ]))
    }

    #[test]
    fn sections_get_headers_when_several_match() {
        let rows = menu().rows("a", &Labels::default(), false, &Document::default());
        assert!(rows.contains(&MenuRow::Header("People".into())));
        assert!(rows.contains(&MenuRow::Header("Blocks".into())));
    }

    #[test]
    fn single_section_has_no_header() {
        let rows = menu().rows("heading 2", &Labels::default(), false, &Document::default());
        assert_eq!(item_count(&rows), 1);
        assert!(!rows.iter().any(|row| matches!(row, MenuRow::Header(_))));
    }

    #[test]
    fn keyword_scopes_to_one_source() {
        let rows = menu().rows("at al", &Labels::default(), false, &Document::default());
        assert_eq!(item_count(&rows), 1);
        assert_eq!(item(&rows, 0).map(|item| item.label.as_str()), Some("Alan"));
    }
}
