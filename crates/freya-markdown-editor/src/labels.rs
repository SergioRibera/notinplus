//! Every piece of text the editor and the toolbar show on their own:
//! tooltips, menu entries, block captions and the `/` menu.
//!
//! The text comes from this crate's Fluent catalog (`locales/`) in the
//! active [`notin_i18n::Lang`]. Hosts that need other wording build a
//! [`Labels`] from a function that matches on every [`Label`], so a
//! label added here fails their build until they word it:
//!
//! ```rust,ignore
//! theme.labels = Labels::from_fn(|label| match label {
//!     Label::Undo => "Undo",
//!     // ...
//! });
//! ```

use std::cell::RefCell;
use std::rc::Rc;

use notin_i18n::{Lang, tr};

use crate::document::{
    Aggregate, BlockType, CalloutKind, Function, HeadingLevel, Scope, Summary, Total, ValueName,
};

macro_rules! labels {
    ($($name:ident = $id:literal,)*) => {
        /// One piece of editor text. Each variant documents its Fluent
        /// message id.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Label {
            $(#[doc = concat!("`", $id, "`")] $name,)*
        }

        impl Label {
            /// Every label, in declaration order.
            pub const ALL: [Self; COUNT] = [$(Self::$name,)*];

            /// Fluent message id of the label.
            #[must_use]
            pub const fn id(self) -> &'static str {
                match self {
                    $(Self::$name => $id,)*
                }
            }
        }

        const COUNT: usize = [$(stringify!($name),)*].len();
    };
}

labels! {
    Undo = "md-undo",
    Redo = "md-redo",
    DefaultFont = "md-default-font",
    FontSize = "md-font-size",
    DefaultSize = "md-default-size",
    Bold = "md-bold",
    Italic = "md-italic",
    Underline = "md-underline",
    Strikethrough = "md-strikethrough",
    InlineCode = "md-inline-code",
    Highlight = "md-highlight",
    Superscript = "md-superscript",
    Subscript = "md-subscript",
    TextColor = "md-text-color",
    BackgroundColor = "md-background-color",
    DefaultColor = "md-default-color",
    ClearFormatting = "md-clear-formatting",
    Link = "md-link",
    ApplyLink = "md-apply-link",
    RemoveLink = "md-remove-link",
    OpenLink = "md-open-link",
    Reference = "md-reference",
    MoreFormat = "md-more-format",
    Font = "md-font",
    BackgroundShort = "md-background-short",
    ColorShort = "md-color-short",
    Back = "md-back",
    Done = "md-done",
    HideKeyboard = "md-hide-keyboard",
    MoreActions = "md-more-actions",
    TextFormat = "md-text-format",
    Row = "md-row",
    Column = "md-column",
    InsertRow = "md-insert-row",
    InsertColumn = "md-insert-column",
    Above = "md-above",
    Below = "md-below",
    Before = "md-before",
    After = "md-after",
    ToTheLeft = "md-to-the-left",
    ToTheRight = "md-to-the-right",
    MoveBlockUp = "md-move-block-up",
    MoveBlockDown = "md-move-block-down",
    Smaller = "md-smaller",
    Bigger = "md-bigger",
    HighlightColor = "md-highlight-color",
    OtherColor = "md-other-color",
    RemoveHighlight = "md-remove-highlight",
    ColorCode = "md-color-code",
    AlignLeft = "md-align-left",
    AlignCenter = "md-align-center",
    AlignRight = "md-align-right",
    Justify = "md-justify",
    Outdent = "md-outdent",
    Indent = "md-indent",
    Insert = "md-insert",
    ReadingMode = "md-reading-mode",
    EditingMode = "md-editing-mode",
    Text = "md-text",
    Heading = "md-heading",
    Heading1 = "md-heading-1",
    Heading2 = "md-heading-2",
    Heading3 = "md-heading-3",
    Quote = "md-quote",
    Callout = "md-callout",
    BulletedList = "md-bulleted-list",
    NumberedList = "md-numbered-list",
    TodoList = "md-todo-list",
    Code = "md-code",
    Math = "md-math",
    Term = "md-term",
    Definition = "md-definition",
    Table = "md-table",
    Divider = "md-divider",
    CodeBlock = "md-code-block",
    MathBlock = "md-math-block",
    TableOfContents = "md-table-of-contents",
    Note = "md-note",
    Tip = "md-tip",
    Important = "md-important",
    Warning = "md-warning",
    Caution = "md-caution",
    Blocks = "md-blocks",
    NoMatches = "md-no-matches",
    PlainParagraph = "md-plain-paragraph",
    BigHeading = "md-big-heading",
    MediumHeading = "md-medium-heading",
    SmallHeading = "md-small-heading",
    SimpleList = "md-simple-list",
    OrderedList = "md-ordered-list",
    Checklist = "md-checklist",
    Quotation = "md-quotation",
    TexFormula = "md-tex-formula",
    TermDetail = "md-term-detail",
    DefinitionDetail = "md-definition-detail",
    HorizontalRule = "md-horizontal-rule",
    SmallTable = "md-small-table",
    FromHeadings = "md-from-headings",
    FrontMatter = "md-front-matter",
    EmptyContents = "md-empty-contents",
    Block = "md-block",
    PlainText = "md-plain-text",
    SearchLanguage = "md-search-language",
    PlainQuote = "md-plain-quote",
    CopyCode = "md-copy-code",
    Copied = "md-copied",
    EditSource = "md-edit-source",
    DoneEditing = "md-done-editing",
    Rename = "md-rename",
    RenameHint = "md-rename-hint",
    Comment = "md-comment",
    CommentHint = "md-comment-hint",
    Collapsible = "md-collapsible",
    DetailsSummary = "md-details-summary",
    Image = "md-image",
    Properties = "md-properties",
    AddProperty = "md-add-property",
    EditAsText = "md-edit-as-text",
    ShowAsList = "md-show-as-list",
    PropertyName = "md-property-name",
    PropertyValue = "md-property-value",
    RemoveProperty = "md-remove-property",
    Add = "md-add",
    Save = "md-save",
    Formula = "md-formula",
    Fraction = "md-fraction",
    SquareRoot = "md-square-root",
    Power = "md-power",
    MathIndex = "md-math-index",
    Sum = "md-sum",
    Integral = "md-integral",
    Matrix = "md-matrix",
    Diagram = "md-diagram",
    DiagramDetail = "md-diagram-detail",
    DiagramTemplate = "md-diagram-template",
    ReplaceImage = "md-replace-image",
    AltText = "md-alt-text",
    AltTextHint = "md-alt-text-hint",
    RemoveImage = "md-remove-image",
    AddImage = "md-add-image",
    RowAbove = "md-row-above",
    RowBelow = "md-row-below",
    ColumnBefore = "md-column-before",
    ColumnAfter = "md-column-after",
    AddRow = "md-add-row",
    AddColumn = "md-add-column",
    Duplicate = "md-duplicate",
    Move = "md-move",
    MoveUp = "md-move-up",
    MoveDown = "md-move-down",
    MoveLeft = "md-move-left",
    MoveRight = "md-move-right",
    Alignment = "md-alignment",
    Sort = "md-sort",
    SortAscending = "md-sort-ascending",
    SortDescending = "md-sort-descending",
    RemoveRow = "md-remove-row",
    RemoveColumn = "md-remove-column",
    RowOptions = "md-row-options",
    ColumnOptions = "md-column-options",
    TableChecks = "md-table-checks",
    TableComputedColumn = "md-table-computed-column",
    Calculate = "md-calculate",
    NoTotal = "md-no-total",
    CountAll = "md-count-all",
    CountEmpty = "md-count-empty",
    CountFilled = "md-count-filled",
    TotalSum = "md-total-sum",
    Average = "md-average",
    Median = "md-median",
    Minimum = "md-minimum",
    Maximum = "md-maximum",
    Range = "md-range",
    Checked = "md-checked",
    Unchecked = "md-unchecked",
    PercentChecked = "md-percent-checked",
    ScopeAll = "md-scope-all",
    ScopeChecked = "md-scope-checked",
    ScopeUnchecked = "md-scope-unchecked",
    ColumnName = "md-column-name",
    FormulaInvalid = "md-formula-invalid",
    RemoveComputedColumn = "md-remove-computed-column",
    NoNumberIn = "md-no-number-in",
    WithoutNumber = "md-without-number",
    Calculator = "md-calculator",
    CalcReplace = "md-calc-replace",
    CalcAppend = "md-calc-append",
    Contents = "md-contents",
    FormulaComputedColumn = "md-formula-computed-column",
    FormulaResult = "md-formula-result",
    ResultCaption = "md-result-caption",
    ResultName = "md-result-name",
    ValueNameField = "md-value-name-field",
    EditName = "md-edit-name",
    InsertValue = "md-insert-value",
    Functions = "md-functions",
    SearchValues = "md-search-values",
    ThisDocument = "md-this-document",
    OtherDocuments = "md-other-documents",
    ThisTable = "md-this-table",
    InTheText = "md-in-the-text",
    OtherColumnOrCell = "md-other-column-or-cell",
    CellsOfColumn = "md-cells-of-column",
    PickFromPage = "md-pick-from-page",
    PickHint = "md-pick-hint",
    UseValue = "md-use-value",
    Cancel = "md-cancel",
    Close = "md-close",
    NothingFound = "md-nothing-found",
    NoValuesYet = "md-no-values-yet",
    NoOtherValues = "md-no-other-values",
    FormulaUnfinished = "md-formula-unfinished",
    FormulaCircular = "md-formula-circular",
    FormulaNoResult = "md-formula-no-result",
    NameValue = "md-name-value",
    RemoveName = "md-remove-name",
    EditFormula = "md-edit-formula",
    ConvertToText = "md-convert-to-text",
    PickAnother = "md-pick-another",
    TableName = "md-table-name",
    Calculation = "md-calculation",
    CalculationDetail = "md-calculation-detail",
    ExposeAnyway = "md-expose-anyway",
    FunctionSum = "md-function-sum",
    FunctionAverage = "md-function-average",
    FunctionMin = "md-function-min",
    FunctionMax = "md-function-max",
    FunctionCount = "md-function-count",
    FunctionRound = "md-function-round",
    FunctionPercent = "md-function-percent",
    FunctionIf = "md-function-if",
    FunctionSumDetail = "md-function-sum-detail",
    FunctionAverageDetail = "md-function-average-detail",
    FunctionMinDetail = "md-function-min-detail",
    FunctionMaxDetail = "md-function-max-detail",
    FunctionCountDetail = "md-function-count-detail",
    FunctionRoundDetail = "md-function-round-detail",
    FunctionPercentDetail = "md-function-percent-detail",
    FunctionIfDetail = "md-function-if-detail",
}

impl Label {
    /// The catalog text of the label in the active language.
    #[must_use]
    pub fn text(self) -> String {
        crate::LOCALES.text(self.id())
    }
}

/// The text shown for every [`Label`]; the catalog's text in the active
/// language by default, formatted once per language and thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Labels(Rc<[String; COUNT]>);

impl Default for Labels {
    #[cfg_attr(feature = "sismo", sismo::function("markdown::labels_default"))]
    fn default() -> Self {
        thread_local! {
            static CATALOG: RefCell<Option<(Lang, Labels)>> = const { RefCell::new(None) };
        }
        let lang = Lang::current();
        CATALOG.with_borrow_mut(|cached| match cached {
            Some((cached_lang, labels)) if *cached_lang == lang => labels.clone(),
            _ => cached.insert((lang, Self::from_fn(Label::text))).1.clone(),
        })
    }
}

impl Labels {
    /// Labels whose text comes from `text`.
    #[must_use]
    pub fn from_fn<S: Into<String>>(text: impl Fn(Label) -> S) -> Self {
        Self(Rc::new(Label::ALL.map(|label| text(label).into())))
    }

    /// The text of `label`.
    #[must_use]
    pub fn get(&self, label: Label) -> &str {
        &self.0[label as usize]
    }

    /// The text of `label` without the keys that do the same.
    #[must_use]
    pub fn short(&self, label: Label) -> &str {
        let text = self.get(label);
        text.split_once(" (").map_or(text, |(name, _)| name)
    }

    /// Caption of a block type, `Text` when there is none.
    #[must_use]
    pub fn block(&self, block_type: Option<BlockType>) -> &str {
        self.get(match block_type {
            Some(BlockType::Heading(HeadingLevel::H1)) => Label::Heading1,
            Some(BlockType::Heading(HeadingLevel::H2)) => Label::Heading2,
            Some(BlockType::Heading(HeadingLevel::H3)) => Label::Heading3,
            Some(BlockType::Heading(_)) => Label::Heading,
            Some(BlockType::Quote) => Label::Quote,
            Some(BlockType::Callout(_)) => Label::Callout,
            Some(BlockType::BulletList) => Label::BulletedList,
            Some(BlockType::OrderedList) => Label::NumberedList,
            Some(BlockType::TaskList) => Label::TodoList,
            Some(BlockType::Code) => Label::Code,
            Some(BlockType::Math) => Label::Math,
            Some(BlockType::Term) => Label::Term,
            Some(BlockType::Definition) => Label::Definition,
            Some(BlockType::Paragraph) | None => Label::Text,
        })
    }

    /// Name of a table total.
    #[must_use]
    pub fn aggregate(&self, op: Aggregate) -> &str {
        self.get(match op {
            Aggregate::CountAll => Label::CountAll,
            Aggregate::CountEmpty => Label::CountEmpty,
            Aggregate::CountFilled => Label::CountFilled,
            Aggregate::Sum => Label::TotalSum,
            Aggregate::Average => Label::Average,
            Aggregate::Median => Label::Median,
            Aggregate::Min => Label::Minimum,
            Aggregate::Max => Label::Maximum,
            Aggregate::Range => Label::Range,
            Aggregate::Checked => Label::Checked,
            Aggregate::Unchecked => Label::Unchecked,
            Aggregate::PercentChecked => Label::PercentChecked,
        })
    }

    /// What a total says over its value: its name, and how many cells it
    /// left out because their text is not a number.
    #[must_use]
    pub fn total_caption(&self, total: &Total) -> String {
        let name = self.aggregate(total.summary.op);
        if total.skipped == 0 {
            name.to_owned()
        } else {
            format!(
                "{name}, {} {}",
                total.skipped,
                self.get(Label::WithoutNumber)
            )
        }
    }

    /// Name of a function of formulas.
    #[must_use]
    pub fn function(&self, function: Function) -> &str {
        self.get(match function {
            Function::Sum => Label::FunctionSum,
            Function::Average => Label::FunctionAverage,
            Function::Min => Label::FunctionMin,
            Function::Max => Label::FunctionMax,
            Function::Count => Label::FunctionCount,
            Function::Round => Label::FunctionRound,
            Function::Percent => Label::FunctionPercent,
            Function::If => Label::FunctionIf,
        })
    }

    /// What a function of formulas does.
    #[must_use]
    pub fn function_detail(&self, function: Function) -> &str {
        self.get(match function {
            Function::Sum => Label::FunctionSumDetail,
            Function::Average => Label::FunctionAverageDetail,
            Function::Min => Label::FunctionMinDetail,
            Function::Max => Label::FunctionMaxDetail,
            Function::Count => Label::FunctionCountDetail,
            Function::Round => Label::FunctionRoundDetail,
            Function::Percent => Label::FunctionPercentDetail,
            Function::If => Label::FunctionIfDetail,
        })
    }

    /// Name of a summary of a column, with the rows it looks at when they
    /// are not all.
    #[must_use]
    pub fn summary(&self, summary: Summary) -> String {
        let name = self.aggregate(summary.op);
        if summary.scope == Scope::All {
            name.to_owned()
        } else {
            format!("{name}, {}", self.scope(summary.scope).to_lowercase())
        }
    }

    /// What people call a value formulas use.
    #[must_use]
    pub fn value_name(&self, name: &ValueName) -> String {
        match name {
            ValueName::Text(name) => name.clone(),
            ValueName::Total {
                table,
                column,
                summary,
            } => {
                tr!("md-value-total", "table" => table.clone(), "summary" => self.summary(*summary), "column" => column.clone())
            }
            ValueName::Cell { table, column, row } => {
                tr!("md-value-cell", "table" => table.clone(), "column" => column.clone(), "row" => row.clone())
            }
        }
    }

    /// Name of the rows a table total looks at.
    #[must_use]
    pub fn scope(&self, scope: Scope) -> &str {
        self.get(match scope {
            Scope::All => Label::ScopeAll,
            Scope::Checked => Label::ScopeChecked,
            Scope::Unchecked => Label::ScopeUnchecked,
        })
    }

    /// Default title of a callout.
    #[must_use]
    pub fn callout(&self, kind: CalloutKind) -> &str {
        self.get(match kind {
            CalloutKind::Note => Label::Note,
            CalloutKind::Tip => Label::Tip,
            CalloutKind::Important => Label::Important,
            CalloutKind::Warning => Label::Warning,
            CalloutKind::Caution => Label::Caution,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_label_has_catalog_text() {
        let labels = Labels::default();
        let missing: Vec<_> = Label::ALL
            .into_iter()
            .filter(|label| labels.get(*label) == label.id())
            .collect();
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn diagram_template_keeps_mermaid_braces_and_indent() {
        let template = Label::DiagramTemplate.text();
        assert!(
            template.starts_with("flowchart TD\n    ")
                && template.contains('{')
                && template.contains('}'),
            "{template:?}"
        );
    }

    #[test]
    fn from_fn_overrides_every_label() {
        let labels = Labels::from_fn(|_| "x");
        assert!(Label::ALL.iter().all(|label| labels.get(*label) == "x"));
    }
}
