use comrak::nodes::{AstNode, ListType, NodeList, NodeValue, TableAlignment};
use comrak::{Arena, Options, parse_document};

use super::html::Tag;
use super::{Extensions, ParseOptions};
use crate::document::{
    Abbreviation, Align, Atom, Block, BlockKind, Calculation, CalloutKind, ColumnAlign, Document,
    HeadingLevel, Inline, Link, ListKind, MarkKind, NamedValue, Table, Transclusion,
    valid_transclusion_attr,
};

#[cfg_attr(feature = "sismo", sismo::function("markdown::parse_document"))]
pub(super) fn parse(markdown: &str, options: &ParseOptions) -> Document {
    let extensions = options.extensions;
    #[cfg(feature = "sismo")]
    sismo::counter!("markdown.parse_bytes", markdown.len());
    let (source, abbreviations) = if extensions.abbreviations {
        extract_abbreviations(markdown)
    } else {
        (markdown.to_owned(), Vec::new())
    };

    let arena = Arena::new();
    let root = {
        #[cfg(feature = "sismo")]
        sismo::scope!("markdown::comrak_parse");
        parse_document(&arena, &source, &comrak_options(extensions))
    };
    let mut lowering = Lowering {
        options,
        blocks: Vec::new(),
        align: Vec::new(),
        details: None,
        nesting: 0,
    };
    {
        #[cfg(feature = "sismo")]
        sismo::scope!("markdown::lower");
        for child in root.children() {
            lowering.block(child, 0);
        }
    }

    let mut document = {
        #[cfg(feature = "sismo")]
        sismo::scope!("markdown::document_from_blocks");
        Document::from(lowering.blocks)
    };
    document.abbreviations = abbreviations;
    document
}

fn comrak_options(extensions: Extensions) -> Options<'static> {
    let mut options = Options::default();
    let ext = &mut options.extension;
    ext.table = extensions.tables;
    ext.tasklist = extensions.task_lists;
    ext.strikethrough = extensions.strikethrough;
    ext.autolink = extensions.autolinks;
    ext.footnotes = extensions.footnotes;
    ext.alerts = extensions.alerts;
    ext.math_dollars = extensions.math;
    ext.math_code = extensions.math;
    ext.highlight = extensions.highlight;
    ext.superscript = extensions.superscript;
    ext.subscript = extensions.subscript;
    ext.spoiler = extensions.spoiler;
    ext.description_lists = extensions.description_lists;
    ext.header_attributes = extensions.heading_ids;
    if extensions.front_matter {
        ext.front_matter_delimiter = Some("---".to_owned());
    }
    #[cfg(feature = "emoji")]
    {
        ext.shortcodes = extensions.emoji_shortcodes;
    }
    options
}

/// Pull `*[term]: expansion` lines out of the source (outside code fences).
#[cfg_attr(feature = "sismo", sismo::function("markdown::parse_abbreviations"))]
fn extract_abbreviations(markdown: &str) -> (String, Vec<Abbreviation>) {
    let mut source = String::with_capacity(markdown.len());
    let mut abbreviations = Vec::new();
    let mut fence: Option<&str> = None;
    for line in markdown.split_inclusive('\n') {
        let trimmed = line.trim();
        let fence_marker = ["```", "~~~"]
            .into_iter()
            .find(|marker| trimmed.starts_with(marker));
        match (fence, fence_marker) {
            (None, Some(marker)) => fence = Some(marker),
            (Some(open), Some(marker)) if open == marker => fence = None,
            _ => {}
        }
        if fence.is_none()
            && let Some(rest) = trimmed.strip_prefix("*[")
            && let Some((term, expansion)) = rest.split_once("]:")
            && !term.is_empty()
        {
            abbreviations.push(Abbreviation {
                term: term.to_owned(),
                expansion: expansion.trim().to_owned(),
            });
            continue;
        }
        source.push_str(line);
    }
    (source, abbreviations)
}

struct Lowering<'o> {
    options: &'o ParseOptions,
    blocks: Vec<Block>,
    align: Vec<Align>,
    /// Index of the `<details>` block still waiting for its `</details>`;
    /// the paragraphs met meanwhile become its content.
    details: Option<usize>,
    /// Blocks open around the one being lowered.
    nesting: usize,
}

/// Deepest blocks are lowered inside one another.
const MAX_NESTING: usize = 64;

impl Lowering<'_> {
    fn push(&mut self, kind: BlockKind) {
        if let (Some(index), BlockKind::Paragraph(paragraph)) = (self.details, &kind)
            && let Some(content) = self.blocks[index].kind.content_mut()
        {
            if !content.is_empty() {
                content.push_str("\n", &[]);
            }
            content.append(paragraph.clone());
            return;
        }
        let align = self.align.last().copied().unwrap_or_default();
        self.blocks.push(Block::from(kind).with_align(align));
    }

    /// The quote `node` as a [`Transclusion`]: its first paragraph opens
    /// with `[!kind]` (a kind with a colon) and its last names the source
    /// with `— [label](url)`.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::parse_transclusion"))]
    fn transclusion<'a>(&self, node: &'a AstNode<'a>) -> Option<Transclusion> {
        let paragraphs = node
            .children()
            .map(|child| {
                matches!(child.data().value, NodeValue::Paragraph).then(|| self.inline(child))
            })
            .collect::<Option<Vec<_>>>()?;
        let [first, middle @ .., last] = paragraphs.as_slice() else {
            return None;
        };
        let open = first.text().strip_prefix("[!")?;
        let inside = &open[..open.find(']')?];
        let mut words = inside.split(' ');
        let kind = words.next()?;
        if !kind.contains(':') || kind.contains(char::is_whitespace) {
            return None;
        }
        let mut attrs: Vec<(String, String)> = Vec::new();
        for word in words.filter(|word| !word.is_empty()) {
            match word.split_once('=') {
                Some((key, value)) if valid_transclusion_attr(key, value) => {
                    // A key written twice keeps its last value.
                    attrs.retain(|(k, _)| k != key);
                    attrs.push((key.to_owned(), value.to_owned()));
                }
                _ => tracing::warn!("transclusion [!{kind}]: ignoring marker word {word:?}"),
            }
        }
        let (url, label) = source_link(last)?;
        let marker = "[!]".encode_utf16().count() + inside.encode_utf16().count();
        let lead = first.slice(marker..first.len());
        let fallback = std::iter::once(&lead)
            .chain(middle)
            .map(|paragraph| super::inline_source(paragraph).trim().to_owned())
            .filter(|paragraph| !paragraph.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        Some(Transclusion {
            kind: kind.to_owned(),
            url,
            label,
            fallback,
            attrs,
        })
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::parse_inline_node"))]
    fn inline<'a>(&self, node: &'a AstNode<'a>) -> Inline {
        let mut builder = InlineBuilder::new(self.options);
        for child in node.children() {
            builder.node(child);
        }
        builder.finish()
    }

    /// Paragraph children joined with hard breaks.
    #[cfg_attr(feature = "sismo", sismo::function("markdown::parse_paragraphs"))]
    fn paragraphs<'a>(&mut self, node: &'a AstNode<'a>, depth: u8) -> Inline {
        let mut content = Inline::default();
        for child in node.children() {
            if matches!(child.data().value, NodeValue::Paragraph) {
                if !content.is_empty() {
                    content.push_str("\n", &[]);
                }
                content.append(self.inline(child));
            } else {
                self.block(child, depth);
            }
        }
        content
    }

    /// Lower `node`, unless it sits deeper in other blocks than anyone
    /// writes: what lies past that is dropped rather than overflow.
    fn block<'a>(&mut self, node: &'a AstNode<'a>, depth: u8) {
        if self.nesting >= MAX_NESTING {
            return;
        }
        self.nesting += 1;
        self.lower_block(node, depth);
        self.nesting -= 1;
    }

    #[allow(clippy::too_many_lines, reason = "one arm per comrak block node")]
    #[cfg_attr(feature = "sismo", sismo::function("markdown::parse_block"))]
    fn lower_block<'a>(&mut self, node: &'a AstNode<'a>, depth: u8) {
        let value = node.data().value.clone();
        match value {
            NodeValue::Paragraph => self.paragraph(node),
            NodeValue::Heading(heading) => {
                let level = HeadingLevel::try_from(heading.level).unwrap_or(HeadingLevel::H6);
                let anchor = node
                    .data()
                    .attrs
                    .as_ref()
                    .and_then(|attrs| attrs.id.clone());
                let content = self.inline(node);
                self.push(BlockKind::Heading {
                    level,
                    content,
                    anchor,
                });
            }
            NodeValue::BlockQuote | NodeValue::MultilineBlockQuote(_) => {
                if let Some(transclusion) = self.transclusion(node) {
                    self.push(BlockKind::Transclusion(transclusion));
                    return;
                }
                for child in node.children() {
                    if matches!(child.data().value, NodeValue::Paragraph) {
                        let content = self.inline(child);
                        self.push(BlockKind::Quote(content));
                    } else {
                        self.block(child, depth);
                    }
                }
            }
            NodeValue::Alert(alert) => {
                let index = self.blocks.len();
                self.push(BlockKind::Callout {
                    kind: callout_kind(alert.alert_type),
                    title: alert.title.clone(),
                    content: Inline::default(),
                });
                let content = self.paragraphs(node, depth);
                if let Some(slot) = self.blocks[index].kind.content_mut() {
                    *slot = content;
                }
            }
            NodeValue::List(list) => {
                for item in node.children() {
                    self.list_item(item, &list, depth);
                }
            }
            NodeValue::CodeBlock(code) => {
                let language = code
                    .info
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_owned();
                let literal = code.literal.strip_suffix('\n').unwrap_or(&code.literal);
                let block = if language == "math" {
                    BlockKind::Math(Inline::from(literal))
                } else {
                    BlockKind::Code {
                        language,
                        code: Inline::from(literal),
                    }
                };
                self.push(block);
            }
            NodeValue::ThematicBreak => self.push(BlockKind::Divider),
            NodeValue::Table(table) => {
                let columns = table.alignments.iter().map(|a| column_align(*a)).collect();
                let rows = node
                    .children()
                    .map(|row| row.children().map(|cell| self.inline(cell)).collect())
                    .collect();
                let mut table = Table::from_rows(columns, rows);
                table.detect_check_column();
                self.push(BlockKind::Table(table));
            }
            NodeValue::FootnoteDefinition(definition) => {
                let index = self.blocks.len();
                self.push(BlockKind::Footnote {
                    label: definition.name,
                    content: Inline::default(),
                });
                let content = self.paragraphs(node, depth);
                if let Some(slot) = self.blocks[index].kind.content_mut() {
                    *slot = content;
                }
            }
            NodeValue::DescriptionList => {
                for item in node.children() {
                    for part in item.children() {
                        let is_term = matches!(part.data().value, NodeValue::DescriptionTerm);
                        let index = self.blocks.len();
                        self.push(if is_term {
                            BlockKind::Term(Inline::default())
                        } else {
                            BlockKind::Definition(Inline::default())
                        });
                        let content = self.paragraphs(part, depth);
                        if let Some(slot) = self.blocks[index].kind.content_mut() {
                            *slot = content;
                        }
                    }
                }
            }
            NodeValue::FrontMatter(raw) => {
                self.push(BlockKind::FrontMatter(Inline::from(front_matter_body(
                    &raw,
                ))));
            }
            NodeValue::HtmlBlock(html) => self.html_block(&html.literal),
            NodeValue::Document
            | NodeValue::Item(_)
            | NodeValue::TaskItem(_)
            | NodeValue::DescriptionItem(_)
            | NodeValue::DescriptionTerm
            | NodeValue::DescriptionDetails
            | NodeValue::BlockDirective(_) => {
                for child in node.children() {
                    self.block(child, depth);
                }
            }
            _ => {}
        }
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::parse_paragraph"))]
    fn paragraph<'a>(&mut self, node: &'a AstNode<'a>) {
        let mut children = node.children();
        if let (Some(only), None) = (children.next(), children.next())
            && let NodeValue::Math(math) = &only.data().value
            && math.display_math
        {
            let tex = math.literal.trim_matches('\n').to_owned();
            self.push(BlockKind::Math(Inline::from(tex)));
            return;
        }
        let content = self.inline(node);
        let marker = content.text().trim().to_ascii_lowercase();
        if self.options.extensions.table_of_contents
            && content.marks().is_empty()
            && matches!(marker.as_str(), "[toc]" | "[[toc]]" | "[[_toc_]]")
        {
            self.push(BlockKind::TableOfContents);
            return;
        }
        self.push(BlockKind::Paragraph(content));
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::parse_list_item"))]
    fn list_item<'a>(&mut self, item: &'a AstNode<'a>, list: &NodeList, depth: u8) {
        if usize::from(depth) >= MAX_NESTING {
            return;
        }
        let kind = match &item.data().value {
            NodeValue::TaskItem(task) => ListKind::Task {
                checked: task.symbol.is_some_and(|symbol| symbol != ' '),
            },
            _ if list.list_type == ListType::Ordered => ListKind::Ordered {
                start: u32::try_from(list.start).unwrap_or(1),
            },
            _ => ListKind::Bullet,
        };
        let index = self.blocks.len();
        self.push(BlockKind::ListItem {
            kind,
            depth,
            content: Inline::default(),
        });
        let mut first = true;
        for child in item.children() {
            let value = child.data().value.clone();
            match value {
                NodeValue::Paragraph => {
                    let content = self.inline(child);
                    if let Some(slot) = self.blocks[index].kind.content_mut() {
                        if !first {
                            slot.push_str("\n", &[]);
                        }
                        slot.append(content);
                    }
                }
                NodeValue::List(nested) => {
                    for nested_item in child.children() {
                        self.list_item(nested_item, &nested, depth.saturating_add(1));
                    }
                }
                _ => self.block(child, depth),
            }
            first = false;
        }
    }

    #[cfg_attr(feature = "sismo", sismo::function("markdown::parse_html_block"))]
    fn html_block(&mut self, literal: &str) {
        let trimmed = literal.trim();
        let lower = trimmed.to_ascii_lowercase();
        if let Some(note) = trimmed
            .strip_prefix("<!--")
            .and_then(|rest| rest.strip_suffix("-->"))
            .filter(|note| !note.contains("-->"))
        {
            let note = note.trim();
            // The spec of the table right before it, see `Table::apply_spec`.
            if let Some(spec) = note.strip_prefix("notein:table")
                && let Some(BlockKind::Table(table)) =
                    self.blocks.last_mut().map(|block| &mut block.kind)
            {
                table.apply_spec(spec);
                return;
            }
            self.push(BlockKind::Comment(Inline::from(note)));
            return;
        }
        if lower == "</details>" && self.details.is_some() {
            self.details = None;
            return;
        }
        if let Some(details) = Details::parse(trimmed) {
            let closed = details.closed;
            self.push(BlockKind::Details {
                summary: details.summary,
                open: details.open,
                content: Inline::from(details.body.as_str()),
            });
            if !closed {
                self.details = Some(self.blocks.len() - 1);
            }
            return;
        }
        if lower == "</div>" && !self.align.is_empty() {
            self.align.pop();
            return;
        }
        if let Some(align) = lower
            .strip_prefix("<div align=")
            .and_then(|rest| rest.strip_suffix('>'))
            .and_then(|value| Align::from_css(value.trim_matches(['"', '\''])))
        {
            self.align.push(align);
            return;
        }
        self.push(BlockKind::Html(Inline::from(trimmed)));
    }
}

/// A `<details>` element opened by one HTML block. Blank lines split the
/// element into several blocks, so its body and closing tag may come later.
struct Details {
    summary: String,
    open: bool,
    /// Text after the summary within this same block.
    body: String,
    /// Whether `</details>` was in this same block.
    closed: bool,
}

impl Details {
    #[cfg_attr(feature = "sismo", sismo::function("markdown::parse_html_tag"))]
    fn parse(html: &str) -> Option<Self> {
        // ASCII lowercasing keeps byte offsets, so `lower` indexes `html`.
        let lower = html.to_ascii_lowercase();
        let tag_end = lower.find('>')?;
        let attributes = lower.get(..tag_end)?.strip_prefix("<details")?;
        if !(attributes.is_empty() || attributes.starts_with(char::is_whitespace)) {
            return None;
        }
        let open = attributes
            .split_whitespace()
            .any(|attribute| attribute == "open" || attribute.starts_with("open="));
        let mut rest = tag_end + 1;
        let mut summary = String::new();
        if let Some(start) = lower[rest..].find("<summary") {
            let start = rest + start;
            let inner = start + lower[start..].find('>')? + 1;
            let end = inner + lower[inner..].find("</summary>")?;
            summary = super::html::unescape(html[inner..end].trim());
            rest = end + "</summary>".len();
        }
        let (body, closed) = lower[rest..]
            .find("</details>")
            .map_or((&html[rest..], false), |end| {
                (&html[rest..rest + end], true)
            });
        Some(Self {
            summary,
            open,
            body: body.trim().to_owned(),
            closed,
        })
    }
}

/// URL and label of the link on a `— [label](url)` line, whether the link
/// stayed a link or was claimed as an embed.
#[cfg_attr(feature = "sismo", sismo::function("markdown::parse_source_link"))]
fn source_link(line: &Inline) -> Option<(String, String)> {
    if !line.text().trim_start().starts_with('—') {
        return None;
    }
    line.marks()
        .iter()
        .find_map(|mark| match &mark.kind {
            MarkKind::Link(target) => Some((
                target.url.clone(),
                line.slice(mark.range.clone()).plain_text(),
            )),
            _ => None,
        })
        .or_else(|| {
            line.atoms().iter().find_map(|atom| match atom {
                Atom::Embed { url, label, .. } => Some((url.clone(), label.clone())),
                _ => None,
            })
        })
}

const fn callout_kind(alert: comrak::nodes::AlertType) -> CalloutKind {
    use comrak::nodes::AlertType;
    match alert {
        AlertType::Note => CalloutKind::Note,
        AlertType::Tip => CalloutKind::Tip,
        AlertType::Important => CalloutKind::Important,
        AlertType::Warning => CalloutKind::Warning,
        AlertType::Caution => CalloutKind::Caution,
    }
}

const fn column_align(align: TableAlignment) -> ColumnAlign {
    match align {
        TableAlignment::None => ColumnAlign::None,
        TableAlignment::Left => ColumnAlign::Left,
        TableAlignment::Center => ColumnAlign::Center,
        TableAlignment::Right => ColumnAlign::Right,
    }
}

#[cfg_attr(feature = "sismo", sismo::function("markdown::parse_front_matter"))]
fn front_matter_body(raw: &str) -> String {
    let lines: Vec<&str> = raw.trim().lines().collect();
    match lines.as_slice() {
        [first, body @ .., last] if first.trim() == "---" && last.trim() == "---" => {
            body.join("\n")
        }
        _ => raw.trim().to_owned(),
    }
}

struct InlineBuilder<'o> {
    options: &'o ParseOptions,
    inline: Inline,
    active: Vec<MarkKind>,
    html: Vec<(String, Vec<MarkKind>)>,
}

impl<'o> InlineBuilder<'o> {
    fn new(options: &'o ParseOptions) -> Self {
        Self {
            options,
            inline: Inline::default(),
            active: Vec::new(),
            html: Vec::new(),
        }
    }

    fn finish(self) -> Inline {
        self.inline
    }

    fn marks(&self) -> Vec<MarkKind> {
        self.active
            .iter()
            .chain(self.html.iter().flat_map(|(_, marks)| marks))
            .cloned()
            .collect()
    }

    fn text(&mut self, text: &str) {
        let marks = self.marks();
        self.inline.push_str(text, &marks);
    }

    fn atom(&mut self, atom: Atom) {
        let marks = self.marks();
        self.inline.push_atom(atom, &marks);
    }

    fn with_mark<'a>(&mut self, mark: MarkKind, node: &'a AstNode<'a>) {
        self.active.push(mark);
        for child in node.children() {
            self.node(child);
        }
        self.active.pop();
    }

    fn node<'a>(&mut self, node: &'a AstNode<'a>) {
        let value = node.data().value.clone();
        match value {
            NodeValue::Text(text) => self.text(&text),
            NodeValue::SoftBreak => self.text(" "),
            NodeValue::LineBreak => self.text("\n"),
            NodeValue::Code(code) => {
                self.active.push(MarkKind::Code);
                self.text(&code.literal);
                self.active.pop();
            }
            NodeValue::Emph => self.with_mark(MarkKind::Emphasis, node),
            NodeValue::Strong => self.with_mark(MarkKind::Strong, node),
            NodeValue::Strikethrough => self.with_mark(MarkKind::Strikethrough, node),
            NodeValue::Highlight => self.with_mark(MarkKind::Highlight, node),
            NodeValue::Superscript => self.with_mark(MarkKind::Superscript, node),
            NodeValue::Subscript => self.with_mark(MarkKind::Subscript, node),
            NodeValue::Underline | NodeValue::Insert => {
                self.with_mark(MarkKind::Underline, node);
            }
            NodeValue::SpoileredText => self.with_mark(MarkKind::Spoiler, node),
            NodeValue::Link(link) => {
                let title = (!link.title.is_empty()).then(|| link.title.clone());
                if let Some(named) = NamedValue::from_link(&link.url, &link.title) {
                    self.with_mark(MarkKind::Value(named), node);
                } else if let Some(result) = Calculation::from_link(&link.url, plain_text(node)) {
                    self.atom(Atom::Result(Box::new(result)));
                } else if self
                    .options
                    .embed
                    .as_ref()
                    .is_some_and(|embed| embed(&link.url))
                {
                    self.atom(Atom::Embed {
                        url: link.url.clone(),
                        label: plain_text(node),
                        title,
                    });
                } else {
                    self.with_mark(
                        MarkKind::Link(Link {
                            url: link.url.clone(),
                            title,
                        }),
                        node,
                    );
                }
            }
            NodeValue::Image(link) => self.atom(Atom::Image {
                url: link.url.clone(),
                alt: plain_text(node),
                title: (!link.title.is_empty()).then(|| link.title.clone()),
            }),
            NodeValue::FootnoteReference(reference) => self.atom(Atom::FootnoteRef {
                label: reference.name.clone(),
            }),
            NodeValue::Math(math) => self.atom(Atom::Math { tex: math.literal }),
            NodeValue::HtmlInline(raw) => self.html(&raw),
            NodeValue::Raw(raw) => self.text(&raw),
            NodeValue::EscapedTag(tag) => self.text(tag),
            #[cfg(feature = "emoji")]
            NodeValue::ShortCode(code) => self.text(&code.emoji),
            _ => {
                for child in node.children() {
                    self.node(child);
                }
            }
        }
    }

    fn html(&mut self, raw: &str) {
        match Tag::classify(raw) {
            Tag::Open { name, marks } => self.html.push((name, marks)),
            Tag::Close { name } => {
                if let Some(index) = self.html.iter().rposition(|(open, _)| *open == name) {
                    self.html.remove(index);
                }
            }
            Tag::LineBreak => self.text("\n"),
            Tag::Unknown => self.atom(Atom::Html {
                raw: raw.to_owned(),
            }),
        }
    }
}

fn plain_text<'a>(node: &'a AstNode<'a>) -> String {
    node.descendants()
        .filter_map(|descendant| match &descendant.data().value {
            NodeValue::Text(text) => Some(text.to_string()),
            NodeValue::Code(code) => Some(code.literal.clone()),
            NodeValue::SoftBreak | NodeValue::LineBreak => Some(" ".to_owned()),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::document::Document;

    #[test]
    fn markdown_nested_without_end_parses_on_a_small_stack() {
        let deep = 50_000;
        let quotes = format!("{}text", "> ".repeat(deep));
        let lists: String = (0..deep)
            .map(|i| format!("{}- a\n", "  ".repeat(i)))
            .take(2_000)
            .collect();
        let links = format!("{}x{}", "[".repeat(deep), "](u)".repeat(deep));
        let marks = format!("{}x{}", "*_".repeat(deep), "_*".repeat(deep));
        for source in [quotes, lists, links, marks] {
            let parsed = std::thread::Builder::new()
                .stack_size(1 << 21)
                .spawn(move || {
                    Document::parse(&source).to_markdown(crate::markdown::Dialect::default())
                })
                .unwrap()
                .join();
            assert!(parsed.is_ok());
        }
    }
}
