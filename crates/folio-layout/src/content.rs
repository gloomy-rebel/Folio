//! Turns a chapter's DOM and CSS into a flat list of styled blocks.
//!
//! Lengths in the output are in *root ems*: multiples of the reader's chosen font
//! size, so a chapter's blocks never change when the reader changes typography.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::css::{self, Context, Length, Matched, Stylesheet};
use crate::dom::{Element, Node};

/// The user agent stylesheet: sensible book defaults that publisher CSS refines.
const USER_AGENT_CSS: &str = "
head, script, style, title, meta, link, noscript, template, rt, rp { display: none }
html, body, div, p, h1, h2, h3, h4, h5, h6, blockquote, pre, ul, ol, dl, dt, dd,
section, article, aside, nav, header, footer, figure, figcaption, address, table,
tr, center, main, hgroup, details, summary, caption, thead, tbody, tfoot, hr { display: block }
li { display: list-item }
td, th { display: table-cell }
p { margin: 0.6em 0 }
h1 { font-size: 1.75em; font-weight: bold; margin: 1em 0 0.6em }
h2 { font-size: 1.45em; font-weight: bold; margin: 1em 0 0.5em }
h3 { font-size: 1.2em; font-weight: bold; margin: 1em 0 0.5em }
h4 { font-size: 1.05em; font-weight: bold; margin: 1em 0 0.4em }
h5, h6 { font-size: 1em; font-weight: bold; margin: 1em 0 0.4em }
blockquote { margin: 0.8em 1.5em }
pre { white-space: pre; font-family: monospace; font-size: 0.9em; margin: 0.8em 0 }
code, kbd, samp, tt { font-family: monospace; font-size: 0.92em }
em, i, cite, var, dfn, address { font-style: italic }
strong, b, th, dt { font-weight: bold }
small { font-size: 0.83em }
big { font-size: 1.2em }
sup { vertical-align: super; font-size: 0.7em }
sub { vertical-align: sub; font-size: 0.7em }
ul, ol { margin: 0.6em 0 0.6em 1.4em }
li ul, li ol { margin-top: 0; margin-bottom: 0 }
ul { list-style-type: disc }
ol { list-style-type: decimal }
dd { margin-left: 1.5em }
center, caption { text-align: center }
figure { margin: 1em 0 }
figcaption { text-align: center; font-size: 0.9em }
hr { margin: 1em 0 }
table { margin: 0.6em 0 }
";

static USER_AGENT: LazyLock<Stylesheet> = LazyLock::new(|| Stylesheet::parse(USER_AGENT_CSS));

/// Assumed content width in root ems, for percentages of the containing block.
const WIDTH_EMS: f32 = 32.0;

/// Horizontal alignment of a text block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    /// Left in left-to-right text.
    #[default]
    Start,
    /// Centered.
    Center,
    /// Right in left-to-right text.
    End,
    /// Justified.
    Justify,
}

/// Vertical position of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Script {
    /// On the baseline.
    #[default]
    Normal,
    /// Superscript.
    Super,
    /// Subscript.
    Sub,
}

/// A link target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// A document inside the book, optionally at a fragment.
    Internal {
        /// Archive path.
        path: String,
        /// Element id without `#`.
        fragment: Option<String>,
    },
    /// Anything else (web, mail).
    External(String),
}

impl Link {
    /// Whether following the link does something: internal links move within the
    /// book, and web and email links open in the system's apps. Other schemes
    /// (`javascript:`, `file:` and the like) are never followed.
    pub fn is_followable(&self) -> bool {
        match self {
            Self::Internal { .. } => true,
            Self::External(url) => {
                let url = url.trim().to_ascii_lowercase();
                url.starts_with("http://")
                    || url.starts_with("https://")
                    || url.starts_with("mailto:")
            }
        }
    }
}

/// The style of a run of text.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunStyle {
    /// Italic.
    pub italic: bool,
    /// Bold.
    pub bold: bool,
    /// Monospaced.
    pub monospace: bool,
    /// Font size in root ems.
    pub size: f32,
    /// Super- or subscript.
    pub script: Script,
    /// Link target.
    pub link: Option<Link>,
}

/// A run of uniformly styled text.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// The text.
    pub text: String,
    /// Its style.
    pub style: RunStyle,
}

/// What a block contains.
#[derive(Debug, Clone, PartialEq)]
pub enum BlockKind {
    /// A paragraph of runs.
    Text {
        /// Runs in order. Their concatenated text is the block's text.
        runs: Vec<Run>,
        /// Alignment.
        align: Align,
        /// First-line indent in root ems.
        indent: f32,
        /// Base font size of the block in root ems (drives line height).
        size: f32,
        /// Whether line breaks and spaces are preserved.
        preformatted: bool,
        /// Whether this is a heading.
        heading: bool,
    },
    /// An image from the archive.
    Image {
        /// Archive path.
        path: String,
        /// Alternative text.
        alt: String,
        /// Where a click leads, for an image inside a link.
        link: Option<Link>,
    },
    /// A horizontal rule.
    Rule,
}

/// A block in a chapter's flow.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// Content.
    pub kind: BlockKind,
    /// Space above, in root ems.
    pub margin_top: f32,
    /// Space below, in root ems.
    pub margin_bottom: f32,
    /// Left inset, in root ems.
    pub margin_left: f32,
    /// Right inset, in root ems.
    pub margin_right: f32,
    /// Whether a new page starts before this block.
    pub page_break_before: bool,
    /// A list marker ("•", "3.") drawn hanging in the left margin, outside the text.
    pub marker: Option<Run>,
    /// Whether the publisher gave the block a background (a code listing, a sidebar).
    pub background: bool,
    /// Padding inside that background (top, right, bottom, left), in root ems.
    pub padding: [f32; 4],
}

impl Block {
    /// The text of a fixed page, with its line breaks.
    pub fn page(text: String) -> Self {
        Self {
            kind: BlockKind::Text {
                runs: vec![Run {
                    text,
                    style: RunStyle::default(),
                }],
                align: Align::Start,
                indent: 0.0,
                size: 1.0,
                preformatted: true,
                heading: false,
            },
            margin_top: 0.0,
            margin_bottom: 0.0,
            margin_left: 0.0,
            margin_right: 0.0,
            page_break_before: false,
            marker: None,
            background: false,
            padding: [0.0; 4],
        }
    }

    /// The block's text (empty for images and rules).
    pub fn text(&self) -> String {
        match &self.kind {
            BlockKind::Text { runs, .. } => runs.iter().map(|r| r.text.as_str()).collect(),
            _ => String::new(),
        }
    }

    /// Length of the block's text in bytes; images and rules count as one.
    pub fn len(&self) -> usize {
        match &self.kind {
            BlockKind::Text { runs, .. } => runs.iter().map(|r| r.text.len()).sum(),
            _ => 1,
        }
    }

    /// Whether the block has no text.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A chapter's content.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Content {
    /// Blocks in reading order.
    pub blocks: Vec<Block>,
    /// Element ids and the index of the block where each one starts.
    pub anchors: HashMap<String, usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Display {
    Block,
    Inline,
    ListItem,
    TableCell,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListStyle {
    None,
    Disc,
    Circle,
    Square,
    Decimal,
    LowerAlpha,
    UpperAlpha,
    LowerRoman,
    UpperRoman,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Transform {
    None,
    Upper,
    Lower,
}

/// Computed style. Inherited properties first.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)] // mirrors independent CSS properties
struct Style {
    italic: bool,
    bold: bool,
    monospace: bool,
    small_caps: bool,
    transform: Transform,
    size: f32,
    align: Align,
    indent: Length,
    preformatted: bool,
    hidden: bool,
    list: ListStyle,
    link: Option<Link>,
    // Not inherited.
    display: Display,
    margin: [Length; 4],
    padding: [Length; 4],
    break_before: bool,
    break_after: bool,
    script: Script,
    background: bool,
}

impl Style {
    fn root() -> Self {
        Self {
            italic: false,
            bold: false,
            monospace: false,
            small_caps: false,
            transform: Transform::None,
            size: 1.0,
            align: Align::Start,
            indent: Length::Px(0.0),
            preformatted: false,
            hidden: false,
            list: ListStyle::Disc,
            link: None,
            display: Display::Inline,
            margin: [Length::Px(0.0); 4],
            padding: [Length::Px(0.0); 4],
            break_before: false,
            break_after: false,
            script: Script::Normal,
            background: false,
        }
    }

    fn inherit(&self) -> Self {
        Self {
            display: Display::Inline,
            margin: [Length::Px(0.0); 4],
            padding: [Length::Px(0.0); 4],
            break_before: false,
            break_after: false,
            script: Script::Normal,
            background: false,
            ..self.clone()
        }
    }

    /// Resolves a box length to root ems.
    fn ems(&self, length: Length) -> f32 {
        match length {
            Length::Em(v) => v * self.size,
            Length::Rem(v) => v,
            Length::Percent(v) => v / 100.0 * WIDTH_EMS,
            Length::Px(v) => v / 16.0,
            Length::Auto => 0.0,
        }
    }

    #[allow(clippy::too_many_lines)] // one arm per supported CSS property
    fn apply(&mut self, property: &str, value: &str, parent_size: f32) {
        let v = value.to_ascii_lowercase();
        let v = v.as_str();
        match property {
            "display" => {
                self.display = match v {
                    "none" => Display::None,
                    "inline" | "inline-block" | "inline-flex" | "contents" => Display::Inline,
                    "list-item" => Display::ListItem,
                    "table-cell" => Display::TableCell,
                    _ => Display::Block,
                };
            }
            "visibility" => self.hidden = v == "hidden" || v == "collapse",
            "font-style" => self.italic = v.starts_with("italic") || v.starts_with("oblique"),
            "font-weight" => {
                self.bold = match v {
                    "bold" | "bolder" => true,
                    "normal" | "lighter" => false,
                    n => n.parse::<u16>().map_or(self.bold, |w| w >= 600),
                };
            }
            "font-family" => {
                self.monospace = v.contains("mono") || v.contains("courier");
            }
            "font-variant" | "font-variant-caps" => self.small_caps = v.contains("small-caps"),
            "font-size" => self.size = font_size(v, parent_size).unwrap_or(self.size),
            "font" => {
                for token in v.split([' ', ',']) {
                    match token {
                        "italic" | "oblique" => self.italic = true,
                        "bold" | "bolder" | "600" | "700" | "800" | "900" => self.bold = true,
                        "small-caps" => self.small_caps = true,
                        t => {
                            let size = t.split('/').next().unwrap_or_default();
                            if let Some(size) = font_size(size, parent_size) {
                                self.size = size;
                            }
                        }
                    }
                }
                self.monospace = v.contains("mono") || v.contains("courier");
            }
            "text-transform" => {
                self.transform = match v {
                    "uppercase" => Transform::Upper,
                    "lowercase" => Transform::Lower,
                    _ => Transform::None,
                };
            }
            "text-align" => {
                self.align = match v {
                    "center" | "-webkit-center" => Align::Center,
                    "right" | "end" => Align::End,
                    "justify" => Align::Justify,
                    _ => Align::Start,
                };
            }
            "text-indent" => self.indent = css::length(v).unwrap_or(self.indent),
            "background-color" | "background" => self.background = css::visible_background(v),
            "margin" => self.margin = css::box_sides(v).unwrap_or(self.margin),
            "padding" => self.padding = css::box_sides(v).unwrap_or(self.padding),
            "white-space" => self.preformatted = v.starts_with("pre"),
            "list-style-type" | "list-style" => {
                for token in v.split_whitespace() {
                    if let Some(style) = list_style(token) {
                        self.list = style;
                    }
                }
            }
            "page-break-before" | "break-before" => {
                self.break_before =
                    matches!(v, "always" | "page" | "left" | "right" | "recto" | "verso");
            }
            "page-break-after" | "break-after" => {
                self.break_after =
                    matches!(v, "always" | "page" | "left" | "right" | "recto" | "verso");
            }
            "vertical-align" => {
                self.script = match v {
                    "super" | "text-top" | "top" => Script::Super,
                    "sub" | "text-bottom" => Script::Sub,
                    _ => Script::Normal,
                };
            }
            p => {
                let side = |name: &str| match name {
                    "top" => Some(0),
                    "right" => Some(1),
                    "bottom" => Some(2),
                    "left" => Some(3),
                    _ => None,
                };
                if let Some(s) = p.strip_prefix("margin-").and_then(side)
                    && let Some(l) = css::length(v)
                {
                    self.margin[s] = l;
                } else if let Some(s) = p.strip_prefix("padding-").and_then(side)
                    && let Some(l) = css::length(v)
                {
                    self.padding[s] = l;
                }
            }
        }
    }
}

fn font_size(v: &str, parent: f32) -> Option<f32> {
    let size = match v {
        "xx-small" => 0.6,
        "x-small" => 0.75,
        "small" => 0.89,
        "medium" | "initial" => 1.0,
        "large" => 1.2,
        "x-large" => 1.5,
        "xx-large" => 2.0,
        "smaller" => parent * 0.83,
        "larger" => parent * 1.2,
        "inherit" => parent,
        v => match css::length(v)? {
            Length::Em(e) => parent * e,
            Length::Percent(p) => parent * p / 100.0,
            Length::Rem(r) => r,
            Length::Px(px) => px / 16.0,
            Length::Auto => return None,
        },
    };
    Some(size.clamp(0.5, 3.5))
}

fn list_style(token: &str) -> Option<ListStyle> {
    Some(match token {
        "none" => ListStyle::None,
        "disc" => ListStyle::Disc,
        "circle" => ListStyle::Circle,
        "square" => ListStyle::Square,
        "decimal" | "decimal-leading-zero" => ListStyle::Decimal,
        "lower-alpha" | "lower-latin" => ListStyle::LowerAlpha,
        "upper-alpha" | "upper-latin" => ListStyle::UpperAlpha,
        "lower-roman" => ListStyle::LowerRoman,
        "upper-roman" => ListStyle::UpperRoman,
        _ => return None,
    })
}

fn roman(mut n: usize) -> String {
    const NUMERALS: [(usize, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut out = String::new();
    for (value, numeral) in NUMERALS {
        while n >= value {
            out.push_str(numeral);
            n -= value;
        }
    }
    out
}

fn alpha(n: usize) -> String {
    let mut n = n;
    let mut out = Vec::new();
    while n > 0 {
        n -= 1;
        out.push(b'a' + u8::try_from(n % 26).unwrap_or(0));
        n /= 26;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

fn marker(style: ListStyle, n: usize) -> Option<String> {
    Some(match style {
        ListStyle::None => return None,
        ListStyle::Disc => "•".into(),
        ListStyle::Circle => "◦".into(),
        ListStyle::Square => "▪".into(),
        ListStyle::Decimal => format!("{n}."),
        ListStyle::LowerAlpha => format!("{}.", alpha(n)),
        ListStyle::UpperAlpha => format!("{}.", alpha(n).to_uppercase()),
        ListStyle::LowerRoman => format!("{}.", roman(n)),
        ListStyle::UpperRoman => format!("{}.", roman(n).to_uppercase()),
    })
}

/// The least room between a background box's edge and its text, in root ems.
const MIN_BOX_INSET: f32 = 0.6;

/// Style of the innermost block container, applied to its anonymous text.
#[derive(Debug, Clone, Copy)]
#[allow(clippy::struct_excessive_bools)] // mirrors independent CSS properties
struct Container {
    align: Align,
    indent: f32,
    /// A negative `text-indent`: a leading marker hangs in the margin.
    hang: bool,
    background: bool,
    padding: [f32; 4],
    size: f32,
    preformatted: bool,
    heading: bool,
    left: f32,
    right: f32,
}

struct Builder<'a> {
    sheet: &'a Stylesheet,
    resolve: &'a dyn Fn(&str) -> (String, Option<String>),
    content: Content,
    runs: Vec<Run>,
    at_line_start: bool,
    container: Container,
    pending_top: f32,
    pending_break: bool,
    pending_anchors: Vec<String>,
    marker: Option<(String, RunStyle)>,
    /// The marker of the list item whose first block is being collected.
    block_marker: Option<Run>,
    pending_marker: Option<Run>,
    counters: Vec<usize>,
}

/// Builds a chapter's blocks from its root element and author stylesheet.
/// `resolve` turns an `href`/`src` into an archive path and fragment.
pub fn build(
    root: &Element,
    sheet: &Stylesheet,
    resolve: &dyn Fn(&str) -> (String, Option<String>),
) -> Content {
    let mut builder = Builder {
        sheet,
        resolve,
        content: Content::default(),
        runs: Vec::new(),
        at_line_start: true,
        container: Container {
            align: Align::Start,
            indent: 0.0,
            hang: false,
            background: false,
            padding: [0.0; 4],
            size: 1.0,
            preformatted: false,
            heading: false,
            left: 0.0,
            right: 0.0,
        },
        pending_top: 0.0,
        pending_break: false,
        pending_anchors: Vec::new(),
        marker: None,
        block_marker: None,
        pending_marker: None,
        counters: Vec::new(),
    };
    let mut ancestors = Vec::new();
    builder.walk(
        Context {
            element: root,
            first_child: true,
            last_child: true,
        },
        &Style::root(),
        &mut ancestors,
    );
    builder.flush();
    mark_styled_headings(&mut builder.content.blocks);
    let last = builder.content.blocks.len().saturating_sub(1);
    for id in std::mem::take(&mut builder.pending_anchors) {
        builder.content.anchors.entry(id).or_insert(last);
    }
    builder.content
}

impl Builder<'_> {
    fn style(&self, cx: Context<'_>, parent: &Style, ancestors: &[Context<'_>]) -> Style {
        let mut matched: Vec<Matched<'_>> = Vec::new();
        USER_AGENT.matching(0, cx, ancestors, &mut matched);
        self.sheet.matching(1, cx, ancestors, &mut matched);
        let inline = cx.element.attr("style").map(css::parse_declarations);
        if let Some(inline) = &inline {
            for declaration in inline {
                matched.push(Matched {
                    declaration,
                    priority: (declaration.important, 2, u32::MAX, 0),
                });
            }
        }
        matched.sort_by_key(|m| m.priority);
        let mut style = parent.inherit();
        let root_like = matches!(cx.element.name.as_str(), "html" | "body");
        for m in &matched {
            let property = m.declaration.property.as_str();
            // The reader controls the base font size and page margins.
            if root_like
                && (property.starts_with("font")
                    || property.starts_with("margin")
                    || property.starts_with("padding"))
            {
                continue;
            }
            style.apply(property, &m.declaration.value, parent.size);
        }
        if cx.element.name == "a"
            && let Some(href) = cx.element.attr("href")
        {
            let href = href.trim();
            style.link = if href.contains("://") || href.starts_with("mailto:") {
                Some(Link::External(href.to_owned()))
            } else if href.is_empty() {
                None
            } else {
                let (path, fragment) = (self.resolve)(href);
                Some(Link::Internal { path, fragment })
            };
        }
        style
    }

    #[allow(clippy::too_many_lines)] // the element dispatch reads best in one place
    fn walk<'e>(&mut self, cx: Context<'e>, parent: &Style, ancestors: &mut Vec<Context<'e>>) {
        let e = cx.element;
        let style = self.style(cx, parent, ancestors);
        if style.display == Display::None {
            return;
        }
        let is_block = matches!(style.display, Display::Block | Display::ListItem);
        // Content before a block or image belongs to the previous block, not this anchor.
        if is_block || matches!(e.name.as_str(), "img" | "image" | "svg" | "hr") {
            self.flush();
        }
        for id in [e.id(), (e.name == "a").then(|| e.attr("name")).flatten()]
            .into_iter()
            .flatten()
        {
            self.pending_anchors.push(id.to_owned());
        }
        match e.name.as_str() {
            "br" => {
                self.push_text("\n", &style, true);
                return;
            }
            "img" => {
                if let Some(src) = e.attr("src") {
                    self.image(src, e.attr("alt").unwrap_or_default(), &style);
                }
                return;
            }
            "image" => {
                if let Some(src) = e.attr("href") {
                    self.image(src, "", &style);
                }
                return;
            }
            "svg" => {
                let mut images = Vec::new();
                e.find_all("image", &mut images);
                for image in images {
                    if let Some(src) = image.attr("href") {
                        self.image(src, "", &style);
                    }
                }
                return;
            }
            "hr" => {
                self.flush();
                self.open_box(&style);
                self.emit(BlockKind::Rule);
                self.close_box(&style);
                return;
            }
            _ => {}
        }

        let saved = self.container;
        if is_block {
            self.flush();
            self.open_box(&style);
            let indent = style.ems(style.indent);
            // A box with its own background draws its padding inside it. Boxes
            // inside it inherit that padding: the layout joins their rectangles
            // into one, so the padding frames the whole box once.
            let mut padding = if style.background {
                [0, 1, 2, 3].map(|i| style.ems(style.padding[i]).clamp(0.0, 8.0))
            } else {
                saved.padding
            };
            // Text never touches the edge of its box: boxes get a little room at
            // the sides even when the publisher gave them none.
            let (mut inset_left, mut inset_right) = (0.0, 0.0);
            if style.background {
                inset_right = (MIN_BOX_INSET - padding[1]).max(0.0);
                inset_left = (MIN_BOX_INSET - padding[3]).max(0.0);
                padding[1] += inset_right;
                padding[3] += inset_left;
            }
            self.container = Container {
                align: style.align,
                indent: indent.clamp(0.0, 4.0),
                hang: indent < -0.2,
                background: style.background || saved.background,
                padding,
                size: style.size,
                preformatted: style.preformatted,
                heading: matches!(e.name.as_str(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6"),
                left: saved.left
                    + (style.ems(style.margin[3]) + style.ems(style.padding[3])).clamp(0.0, 6.0)
                    + inset_left,
                right: saved.right
                    + (style.ems(style.margin[1]) + style.ems(style.padding[1])).clamp(0.0, 6.0)
                    + inset_right,
            };
            if style.display == Display::ListItem {
                if let Some(counter) = self.counters.last_mut() {
                    *counter += 1;
                }
                let n = self.counters.last().copied().unwrap_or(1);
                self.marker = marker(style.list, n).map(|m| (m, run_style(&style)));
            }
        }
        let is_list = matches!(e.name.as_str(), "ol" | "ul");
        if is_list {
            let start = e
                .attr("start")
                .and_then(|s| s.trim().parse::<usize>().ok())
                .unwrap_or(1);
            self.counters.push(start.saturating_sub(1));
        }

        ancestors.push(cx);
        let elements: Vec<usize> = e
            .children
            .iter()
            .enumerate()
            .filter(|(_, c)| matches!(c, Node::Element(_)))
            .map(|(i, _)| i)
            .collect();
        for (i, child) in e.children.iter().enumerate() {
            match child {
                Node::Text(text) => {
                    if !style.hidden {
                        self.push_text(text, &style, false);
                    }
                }
                Node::Element(child) => self.walk(
                    Context {
                        element: child,
                        first_child: elements.first() == Some(&i),
                        last_child: elements.last() == Some(&i),
                    },
                    &style,
                    ancestors,
                ),
            }
        }
        ancestors.pop();

        if is_list {
            self.counters.pop();
        }
        if style.display == Display::TableCell {
            self.push_text("\u{2003}", &style, true);
        }
        if is_block {
            self.flush();
            self.marker = None;
            self.block_marker = None;
            self.close_box(&style);
            self.container = saved;
        }
    }

    fn open_box(&mut self, style: &Style) {
        let top = style.ems(style.margin[0]) + style.ems(style.padding[0]);
        self.pending_top = self.pending_top.max(top.clamp(0.0, 8.0));
        self.pending_break |= style.break_before;
    }

    fn close_box(&mut self, style: &Style) {
        let bottom = (style.ems(style.margin[2]) + style.ems(style.padding[2])).clamp(0.0, 8.0);
        // A box that produced no blocks since opening passes its margin on.
        match self.content.blocks.last_mut() {
            Some(last) if self.pending_top == 0.0 => {
                last.margin_bottom = last.margin_bottom.max(bottom);
            }
            _ => self.pending_top = self.pending_top.max(bottom),
        }
        self.pending_break |= style.break_after;
    }

    fn image(&mut self, src: &str, alt: &str, style: &Style) {
        self.flush();
        let (path, _) = (self.resolve)(src);
        self.open_box(style);
        self.emit(BlockKind::Image {
            path,
            alt: alt.to_owned(),
            link: style.link.clone(),
        });
        self.close_box(style);
    }

    fn push_text(&mut self, text: &str, style: &Style, literal: bool) {
        let mut out = String::with_capacity(text.len());
        if literal || self.container.preformatted || style.preformatted {
            out.push_str(&text.replace('\t', "    "));
            self.at_line_start = out.ends_with('\n');
        } else {
            for c in text.chars() {
                if c.is_whitespace() && c != '\u{a0}' {
                    if !self.at_line_start {
                        out.push(' ');
                        self.at_line_start = true;
                    }
                } else {
                    out.push(c);
                    self.at_line_start = false;
                }
            }
        }
        if out.is_empty() {
            return;
        }
        let out = match style.transform {
            Transform::Upper => out.to_uppercase(),
            Transform::Lower => out.to_lowercase(),
            Transform::None => out,
        };
        let mut run = run_style(style);
        let out = if style.small_caps {
            run.size *= 0.85;
            out.to_uppercase()
        } else {
            out
        };
        if let Some((marker, marker_style)) = self.marker.take() {
            self.block_marker = Some(Run {
                text: marker,
                style: marker_style,
            });
        }
        self.append(out, run);
    }

    fn append(&mut self, text: String, style: RunStyle) {
        match self.runs.last_mut() {
            Some(last) if last.style == style => last.text.push_str(&text),
            _ => self.runs.push(Run { text, style }),
        }
    }

    /// Emits accumulated inline content as a text block.
    fn flush(&mut self) {
        self.at_line_start = true;
        let mut runs = std::mem::take(&mut self.runs);
        if let Some(last) = runs.last_mut() {
            let trimmed = last.text.trim_end_matches([' ', '\n']).len();
            last.text.truncate(trimmed);
        }
        while let Some(first) = runs.first_mut() {
            let trimmed = first.text.trim_start_matches('\n');
            if trimmed.len() != first.text.len() {
                first.text = trimmed.to_owned();
            }
            if first.text.is_empty() {
                runs.remove(0);
            } else {
                break;
            }
        }
        runs.retain(|r| !r.text.is_empty());
        let mut marker = self.block_marker.take();
        if marker.is_none() && self.container.hang {
            marker = split_marker(&mut runs);
        }
        let visible = runs
            .iter()
            .any(|r| r.text.chars().any(|c| !c.is_whitespace() || c == '\u{a0}'));
        if !visible {
            return;
        }
        let c = self.container;
        self.pending_marker = marker;
        self.emit(BlockKind::Text {
            runs,
            align: c.align,
            indent: c.indent,
            size: c.size,
            preformatted: c.preformatted,
            heading: c.heading,
        });
    }

    fn emit(&mut self, kind: BlockKind) {
        let index = self.content.blocks.len();
        for id in self.pending_anchors.drain(..) {
            self.content.anchors.entry(id).or_insert(index);
        }
        self.content.blocks.push(Block {
            kind,
            margin_top: std::mem::take(&mut self.pending_top),
            margin_bottom: 0.0,
            margin_left: self.container.left,
            margin_right: self.container.right,
            page_break_before: std::mem::take(&mut self.pending_break) && index > 0,
            marker: self.pending_marker.take(),
            background: self.container.background,
            padding: self.container.padding,
        });
    }
}

/// Splits a hanging marker ("●", "•", "1.", "a)") and the spaces after it off the
/// start of `runs`. Used for paragraphs with a negative `text-indent`, which is how
/// many converters (Kindle Create among them) lay out bullets.
fn split_marker(runs: &mut Vec<Run>) -> Option<Run> {
    let text: String = runs.iter().map(|r| r.text.as_str()).collect();
    let token_end = text.find(|c: char| c.is_whitespace())?;
    let token = &text[..token_end];
    let is_marker = match token.chars().count() {
        1 => !token.chars().all(char::is_alphanumeric),
        2..=4 => {
            let (body, last) = token.split_at(token.len() - 1);
            matches!(last, "." | ")") && body.chars().all(char::is_alphanumeric)
        }
        _ => false,
    };
    let rest = text[token_end..].trim_start();
    if !is_marker || rest.is_empty() {
        return None;
    }
    let style = runs.first()?.style.clone();
    // Drop the marker and the spaces after it from the runs, which may span several.
    let mut skip = text.len() - rest.len();
    while skip > 0 {
        let first = runs.first_mut()?;
        if first.text.len() <= skip {
            skip -= first.text.len();
            runs.remove(0);
        } else {
            first.text.drain(..skip);
            skip = 0;
        }
    }
    Some(Run {
        text: token.to_owned(),
        style,
    })
}

/// Marks short, prominent one-line blocks as headings, so they stay with the text
/// after them. Converters such as Kindle Create write headings as styled `div`s.
fn mark_styled_headings(blocks: &mut [Block]) {
    for block in blocks {
        if block.marker.is_some() || block.background {
            continue;
        }
        let BlockKind::Text {
            runs,
            size,
            preformatted: false,
            heading,
            ..
        } = &mut block.kind
        else {
            continue;
        };
        if *heading {
            continue;
        }
        let text: String = runs.iter().map(|r| r.text.as_str()).collect();
        let text = text.trim();
        let prominent = runs
            .iter()
            .filter(|r| !r.text.trim().is_empty())
            .all(|r| r.style.bold || r.style.size >= 1.15)
            || *size >= 1.15;
        let short = !text.is_empty() && text.chars().count() <= 100 && !text.contains('\n');
        let sentence = text.ends_with(['.', ',', ';', ':']);
        if prominent && short && !sentence {
            *heading = true;
        }
    }
}

fn run_style(style: &Style) -> RunStyle {
    RunStyle {
        italic: style.italic,
        bold: style.bold,
        monospace: style.monospace,
        size: style.size,
        script: style.script,
        link: style.link.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dom::parse;

    fn content(html: &str, css: &str) -> Content {
        let root = parse(html);
        let sheet = Stylesheet::parse(css);
        build(&root, &sheet, &|href: &str| {
            let (path, fragment) = href
                .split_once('#')
                .map_or((href, None), |(p, f)| (p, Some(f)));
            (format!("OEBPS/{path}"), fragment.map(str::to_owned))
        })
    }

    fn texts(c: &Content) -> Vec<String> {
        c.blocks.iter().map(Block::text).collect()
    }

    #[test]
    fn collapses_whitespace_and_splits_blocks() {
        let c = content(
            "<html><head><title>No</title><style>x{}</style></head><body>
               <h1 id='c1'>  Chapter\n One </h1>
               <p>Hello   <em>brave</em>\n new <b>world</b> .</p>
               <div>Loose text<p>inner</p>tail</div>
             </body></html>",
            "",
        );
        assert_eq!(
            texts(&c),
            [
                "Chapter One",
                "Hello brave new world .",
                "Loose text",
                "inner",
                "tail"
            ]
        );
        assert_eq!(c.anchors["c1"], 0);
        let BlockKind::Text {
            runs,
            heading,
            size,
            ..
        } = &c.blocks[0].kind
        else {
            panic!()
        };
        assert!(*heading);
        assert!(runs[0].style.bold);
        assert!((size - 1.75).abs() < 1e-4);
        let BlockKind::Text { runs, .. } = &c.blocks[1].kind else {
            panic!()
        };
        assert_eq!(runs.len(), 5);
        assert!(runs[1].style.italic);
        assert!(runs[3].style.bold);
    }

    #[test]
    fn author_css_and_margins() {
        let c = content(
            r#"<html><body><p class="first">A</p><p style="text-indent: 2em; text-align: center">B</p>
               <blockquote><p>Q</p></blockquote><h2 class="pb">Next</h2></body></html>"#,
            "p { margin: 0; text-indent: 1.5em } p.first { text-indent: 0 } .pb { page-break-before: always }",
        );
        let indent = |i: usize| match &c.blocks[i].kind {
            BlockKind::Text { indent, align, .. } => (*indent, *align),
            _ => panic!(),
        };
        assert_eq!(indent(0), (0.0, Align::Start));
        assert_eq!(indent(1), (2.0, Align::Center));
        assert_eq!(c.blocks[1].margin_top, 0.0);
        // The blockquote's top margin reaches its first paragraph.
        assert!((c.blocks[2].margin_top - 0.8).abs() < 1e-4);
        assert!((c.blocks[2].margin_left - 1.5).abs() < 1e-4);
        assert!(c.blocks[3].page_break_before);
        assert!(!c.blocks[0].page_break_before);
    }

    /// Markup as Kindle Create writes it: styled `div`s, bullets made of a "●" and
    /// non-breaking spaces with a negative indent, and code lines in grey boxes.
    const KINDLE: &str = "<html><body>\
        <div class='h'>Function Contracts</div>\
        <div class='p'>A function contract describes obligations.</div>\
        <div class='b'><span>\u{25CF}</span><span>\u{a0}\u{a0}\u{a0} </span><span>Preconditions of what must be true.</span></div>\
        <div class='code'><div><span>def f():</span></div></div>\
        <div class='code'><div><span>\u{a0} return 1</span></div></div>\
        <div class='p'>Why it matters?</div>\
        <div class='p'><b>Output:</b></div>\
        <div class='p'><b>A bold lead-in</b></div>\
        </body></html>";
    const KINDLE_CSS: &str = ".h { font-size: 1.5rem } .p { font-size: 1rem } \
        .b { margin-left: 7%; text-indent: -4.7% } \
        .code { background-color: #f2f2f2; padding-bottom: 0.5em; padding-top: 0.25em }";

    #[test]
    fn negative_indents_hang_their_bullets() {
        let c = content(KINDLE, KINDLE_CSS);
        let bullet = &c.blocks[2];
        assert_eq!(bullet.text(), "Preconditions of what must be true.");
        assert_eq!(
            bullet.marker.as_ref().map(|m| m.text.as_str()),
            Some("\u{25CF}")
        );
        // An ordinary paragraph keeps its text.
        assert!(c.blocks[1].marker.is_none());
        // Numbers count, words do not.
        let mut runs = vec![Run {
            text: "12. Twelve".into(),
            style: RunStyle::default(),
        }];
        assert_eq!(split_marker(&mut runs).map(|m| m.text), Some("12.".into()));
        assert_eq!(runs[0].text, "Twelve");
        let mut runs = vec![Run {
            text: "Hello world".into(),
            style: RunStyle::default(),
        }];
        assert!(split_marker(&mut runs).is_none());
    }

    #[test]
    fn styled_divs_can_be_headings() {
        let c = content(KINDLE, KINDLE_CSS);
        let heading = |i: usize| matches!(c.blocks[i].kind, BlockKind::Text { heading: true, .. });
        assert!(heading(0), "a large one-line div");
        assert!(!heading(1), "body text");
        assert!(!heading(2), "a bullet");
        assert!(!heading(3), "a code line");
        assert!(!heading(5), "a short line of body text");
        assert!(!heading(6), "a bold label ending in a colon");
        assert!(heading(7), "a bold line on its own");
    }

    #[test]
    fn backgrounds_keep_their_padding() {
        let c = content(KINDLE, KINDLE_CSS);
        let code = &c.blocks[3];
        assert!(code.background);
        // The publisher's top and bottom padding, and a little room at the sides.
        assert_eq!(code.padding, [0.25, MIN_BOX_INSET, 0.5, MIN_BOX_INSET]);
        assert!((code.margin_left - MIN_BOX_INSET).abs() < 1e-6);
        assert!(!c.blocks[1].background);
        // White and transparent backgrounds are not drawn.
        let c = content(
            "<html><body><p style='background: white'>a</p><p style='background-color: transparent'>b</p><p style='background:#eee'>c</p></body></html>",
            "",
        );
        let drawn: Vec<bool> = c.blocks.iter().map(|b| b.background).collect();
        assert_eq!(drawn, [false, false, true]);
    }

    #[test]
    fn lists_links_images_and_breaks() {
        let c = content(
            r#"<html><body><ol start="3"><li>three</li><li>four</li></ol>
               <ul style="list-style: none"><li>plain</li></ul>
               <p>See <a href="notes.xhtml#n1">note<sup>1</sup></a>.<br/>Line two</p>
               <div class="cover"><svg><image xlink:href="images/c.jpg"/></svg></div>
               <p><img src="images/a.png" alt="A"/></p><hr/></body></html>"#,
            "",
        );
        // Markers hang outside the text, so wrapped lines align with it.
        assert_eq!(texts(&c)[..3], ["three", "four", "plain"]);
        let markers: Vec<_> = c.blocks[..3]
            .iter()
            .map(|b| b.marker.as_ref().map(|m| m.text.as_str()))
            .collect();
        assert_eq!(markers, [Some("3."), Some("4."), None]);
        assert_eq!(texts(&c)[3], "See note1.\nLine two");
        let BlockKind::Text { runs, .. } = &c.blocks[3].kind else {
            panic!()
        };
        let link = Some(Link::Internal {
            path: "OEBPS/notes.xhtml".into(),
            fragment: Some("n1".into()),
        });
        assert_eq!(runs[1].style.link, link);
        assert_eq!(runs[2].style.script, Script::Super);
        assert_eq!(runs[2].style.link, link);
        assert_eq!(
            c.blocks[4].kind,
            BlockKind::Image {
                path: "OEBPS/images/c.jpg".into(),
                alt: String::new(),
                link: None,
            }
        );
        assert!(matches!(&c.blocks[5].kind, BlockKind::Image { alt, .. } if alt == "A"));
        assert_eq!(c.blocks[6].kind, BlockKind::Rule);
    }

    #[test]
    fn numbering_helpers() {
        assert_eq!(roman(1994), "mcmxciv");
        assert_eq!(alpha(1), "a");
        assert_eq!(alpha(27), "aa");
    }
}
