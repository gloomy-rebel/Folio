//! A forgiving CSS subset: stylesheets, selectors and declarations.
//!
//! Supported selectors: type, `*`, `.class`, `#id`, attribute presence/equality/word
//! (`[a]`, `[a=v]`, `[a~=v]`), `:first-child`, `:last-child`, descendant and child
//! combinators, and selector lists. Rules with anything else (sibling combinators,
//! pseudo-elements, other pseudo-classes) are skipped. `@media` blocks are honoured
//! unless they target print or Kindle devices; other at-rules are ignored.

use std::sync::Arc;

use crate::dom::Element;

/// A property declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declaration {
    /// Lowercase property name.
    pub property: String,
    /// Raw value, trimmed, without `!important`.
    pub value: String,
    /// Whether the value was marked `!important`.
    pub important: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Attribute {
    Exists(String),
    Equals(String, String),
    Word(String, String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Compound {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
    attributes: Vec<Attribute>,
    first_child: bool,
    last_child: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Combinator {
    Descendant,
    Child,
}

/// A complex selector, stored right to left: the subject compound comes first.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Selector {
    parts: Vec<(Compound, Combinator)>,
}

#[derive(Debug, Clone)]
struct Rule {
    selector: Selector,
    specificity: u32,
    declarations: Arc<Vec<Declaration>>,
}

/// A parsed stylesheet.
#[derive(Debug, Clone, Default)]
pub struct Stylesheet {
    rules: Vec<Rule>,
}

/// An element being matched, with the facts selectors need about its position.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    /// The element.
    pub element: &'a Element,
    /// Whether it is the first element child of its parent.
    pub first_child: bool,
    /// Whether it is the last element child of its parent.
    pub last_child: bool,
}

/// A declaration that applies to an element, with its cascade priority.
#[derive(Debug, Clone, Copy)]
pub struct Matched<'a> {
    /// The declaration.
    pub declaration: &'a Declaration,
    /// Higher wins.
    pub priority: (bool, u8, u32, usize),
}

impl Stylesheet {
    /// Parses stylesheet text. Never fails; unparseable parts are skipped.
    pub fn parse(source: &str) -> Self {
        let source = strip_comments(source);
        let mut sheet = Self::default();
        sheet.parse_rules(&source);
        sheet
    }

    /// Appends the rules of `other`, which then win ties over this sheet's rules.
    pub fn extend(&mut self, other: Self) {
        self.rules.extend(other.rules);
    }

    /// Whether the sheet has no rules.
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    fn parse_rules(&mut self, mut s: &str) {
        loop {
            s = s.trim_start();
            if s.is_empty() {
                return;
            }
            if let Some(rest) = s.strip_prefix('@') {
                let name_end = rest
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                    .unwrap_or(rest.len());
                let name = rest[..name_end].to_ascii_lowercase();
                let brace = rest.find('{');
                let semi = rest.find(';');
                match (brace, semi) {
                    (Some(b), Some(sc)) if sc < b => s = &rest[sc + 1..],
                    (None, Some(sc)) => s = &rest[sc + 1..],
                    (Some(b), _) => {
                        let Some(end) = matching_brace(&rest[b..]) else {
                            return;
                        };
                        let prelude = rest[name_end..b].to_ascii_lowercase();
                        let body = &rest[b + 1..b + end];
                        if (name == "media" && media_applies(&prelude)) || name == "supports" {
                            self.parse_rules(body);
                        }
                        s = &rest[b + end + 1..];
                    }
                    (None, None) => return,
                }
                continue;
            }
            let Some(b) = s.find('{') else { return };
            let Some(end) = matching_brace(&s[b..]) else {
                return;
            };
            let prelude = &s[..b];
            let declarations = Arc::new(parse_declarations(&s[b + 1..b + end]));
            for selector in prelude.split(',') {
                if let Some((selector, specificity)) = parse_selector(selector) {
                    self.rules.push(Rule {
                        selector,
                        specificity,
                        declarations: Arc::clone(&declarations),
                    });
                }
            }
            s = &s[b + end + 1..];
        }
    }

    /// Declarations matching `element` (with `ancestors`, nearest last), tagged with
    /// cascade priority. `origin` ranks sheets: user agent 0, author 1.
    pub fn matching<'a>(
        &'a self,
        origin: u8,
        element: Context<'_>,
        ancestors: &[Context<'_>],
        out: &mut Vec<Matched<'a>>,
    ) {
        for (order, rule) in self.rules.iter().enumerate() {
            if rule.selector.matches(element, ancestors) {
                for declaration in rule.declarations.iter() {
                    out.push(Matched {
                        declaration,
                        priority: (declaration.important, origin, rule.specificity, order),
                    });
                }
            }
        }
    }
}

fn media_applies(query: &str) -> bool {
    !(query.contains("amzn") || query.trim_start().starts_with("print"))
}

fn strip_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        match rest[start + 2..].find("*/") {
            Some(end) => rest = &rest[start + 2 + end + 2..],
            None => return out,
        }
    }
    out.push_str(rest);
    out.replace("<!--", "").replace("-->", "")
}

/// Index of the brace closing the one at `s[0]`.
fn matching_brace(s: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote = None;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '{') => depth += 1,
            (None, '}') => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Parses `a: b; c: d !important` (a rule body or a `style` attribute).
pub fn parse_declarations(body: &str) -> Vec<Declaration> {
    let mut out = Vec::new();
    let mut quote = None;
    let mut start = 0;
    let mut parts = Vec::new();
    for (i, c) in body.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, ';') => {
                parts.push(&body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&body[start..]);
    for part in parts {
        let Some((property, value)) = part.split_once(':') else {
            continue;
        };
        let property = property.trim().to_ascii_lowercase();
        let mut value = value.trim();
        let mut important = false;
        if let Some(bang) = value.rfind('!')
            && value[bang + 1..].trim().eq_ignore_ascii_case("important")
        {
            important = true;
            value = value[..bang].trim();
        }
        if !property.is_empty() && !value.is_empty() {
            out.push(Declaration {
                property,
                value: value.to_owned(),
                important,
            });
        }
    }
    out
}

fn parse_selector(s: &str) -> Option<(Selector, u32)> {
    let s = s.trim();
    if s.is_empty() || s.contains(['+', '~']) && !s.contains("~=") {
        return None;
    }
    let spaced = s.replace('>', " > ");
    let mut parts: Vec<(Compound, Combinator)> = Vec::new();
    let mut pending = Combinator::Descendant;
    let (mut ids, mut classes, mut tags) = (0u32, 0u32, 0u32);
    for token in spaced.split_whitespace() {
        if token == ">" {
            pending = Combinator::Child;
            continue;
        }
        let compound = parse_compound(token)?;
        ids += u32::from(compound.id.is_some());
        classes += u32::try_from(compound.classes.len() + compound.attributes.len()).ok()?
            + u32::from(compound.first_child)
            + u32::from(compound.last_child);
        tags += u32::from(compound.tag.is_some());
        parts.push((compound, pending));
        pending = Combinator::Descendant;
    }
    if parts.is_empty() {
        return None;
    }
    // Each compound carries the combinator linking it to the compound on its left;
    // store right to left so the subject comes first.
    let parts = parts.into_iter().rev().collect();
    Some((Selector { parts }, ids * 10_000 + classes * 100 + tags))
}

fn parse_compound(token: &str) -> Option<Compound> {
    let mut compound = Compound::default();
    let mut rest = token;
    let name_len = rest.find(['.', '#', '[', ':']).unwrap_or(rest.len());
    let tag = &rest[..name_len];
    if !tag.is_empty() && tag != "*" {
        if !tag
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '|')
        {
            return None;
        }
        let tag = tag.rsplit('|').next().unwrap_or(tag);
        compound.tag = Some(tag.to_ascii_lowercase());
    }
    rest = &rest[name_len..];
    while let Some(c) = rest.chars().next() {
        match c {
            '.' | '#' => {
                let end = rest[1..]
                    .find(['.', '#', '[', ':'])
                    .map_or(rest.len(), |e| e + 1);
                let name = rest[1..end].to_owned();
                if name.is_empty() {
                    return None;
                }
                if c == '.' {
                    compound.classes.push(name);
                } else {
                    compound.id = Some(name);
                }
                rest = &rest[end..];
            }
            '[' => {
                let end = rest.find(']')?;
                let inner = &rest[1..end];
                let attribute = if let Some((k, v)) = inner.split_once("~=") {
                    Attribute::Word(attr_name(k), unquote(v))
                } else if let Some((k, v)) = inner.split_once('=') {
                    if k.ends_with(['^', '$', '*', '|']) {
                        return None;
                    }
                    Attribute::Equals(attr_name(k), unquote(v))
                } else {
                    Attribute::Exists(attr_name(inner))
                };
                compound.attributes.push(attribute);
                rest = &rest[end + 1..];
            }
            ':' => {
                let end = rest[1..]
                    .find(['.', '#', '[', ':'])
                    .map_or(rest.len(), |e| e + 1);
                match rest[1..end].to_ascii_lowercase().as_str() {
                    "first-child" => compound.first_child = true,
                    "last-child" => compound.last_child = true,
                    _ => return None,
                }
                rest = &rest[end..];
            }
            _ => return None,
        }
    }
    Some(compound)
}

fn attr_name(s: &str) -> String {
    let s = s.trim();
    s.rsplit('|').next().unwrap_or(s).to_ascii_lowercase()
}

fn unquote(s: &str) -> String {
    s.trim().trim_matches(['"', '\'']).to_owned()
}

impl Compound {
    fn matches(&self, cx: Context<'_>) -> bool {
        let e = cx.element;
        if self.tag.as_ref().is_some_and(|t| *t != e.name)
            || self.id.as_ref().is_some_and(|id| e.id() != Some(id))
            || (self.first_child && !cx.first_child)
            || (self.last_child && !cx.last_child)
        {
            return false;
        }
        if !self.classes.iter().all(|c| e.classes().any(|ec| ec == c)) {
            return false;
        }
        self.attributes.iter().all(|a| match a {
            Attribute::Exists(k) => e.attr(k).is_some(),
            Attribute::Equals(k, v) => e.attr(k) == Some(v.as_str()),
            Attribute::Word(k, v) => e
                .attr(k)
                .is_some_and(|value| value.split_whitespace().any(|w| w == v)),
        })
    }
}

impl Selector {
    fn matches(&self, element: Context<'_>, ancestors: &[Context<'_>]) -> bool {
        let Some(((subject, combinator), rest)) = self.parts.split_first() else {
            return false;
        };
        subject.matches(element) && Self::match_rest(rest, *combinator, ancestors)
    }

    fn match_rest(
        parts: &[(Compound, Combinator)],
        combinator: Combinator,
        ancestors: &[Context<'_>],
    ) -> bool {
        let Some(((compound, next), rest)) = parts.split_first() else {
            return true;
        };
        match combinator {
            Combinator::Child => {
                let Some((parent, above)) = ancestors.split_last() else {
                    return false;
                };
                compound.matches(*parent) && Self::match_rest(rest, *next, above)
            }
            Combinator::Descendant => (0..ancestors.len()).rev().any(|i| {
                compound.matches(ancestors[i]) && Self::match_rest(rest, *next, &ancestors[..i])
            }),
        }
    }
}

/// A CSS length.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Length {
    /// Relative to the element's font size.
    Em(f32),
    /// Relative to the root font size.
    Rem(f32),
    /// Percentage (of font size or containing width, depending on the property).
    Percent(f32),
    /// CSS pixels (1/16 of the default font size).
    Px(f32),
    /// `auto` or `normal`.
    Auto,
}

/// Whether a `background-color` (or `background`) value paints something the
/// reader should show: any colour that is neither transparent nor nearly white.
/// The reader draws its own theme-aware tint, so only presence matters.
pub fn visible_background(value: &str) -> bool {
    value
        .split_whitespace()
        .find_map(color)
        .is_some_and(|[r, g, b, a]| a > 0.1 && (0.2126 * r + 0.7152 * g + 0.0722 * b) < 0.985)
}

/// Parses a CSS colour (`#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()` or a
/// few names) into RGBA components between 0 and 1.
fn color(token: &str) -> Option<[f32; 4]> {
    let token = token.trim().trim_end_matches(';').to_ascii_lowercase();
    let hex = |s: &str| u8::from_str_radix(s, 16).ok().map(|v| f32::from(v) / 255.0);
    if let Some(h) = token.strip_prefix('#') {
        let digits: Vec<char> = h.chars().collect();
        return match digits.len() {
            3 | 4 => {
                let c: Option<Vec<f32>> = digits.iter().map(|d| hex(&format!("{d}{d}"))).collect();
                let c = c?;
                Some([c[0], c[1], c[2], c.get(3).copied().unwrap_or(1.0)])
            }
            6 | 8 => Some([
                hex(&h[0..2])?,
                hex(&h[2..4])?,
                hex(&h[4..6])?,
                if h.len() == 8 { hex(&h[6..8])? } else { 1.0 },
            ]),
            _ => None,
        };
    }
    if let Some(args) = token
        .strip_prefix("rgba(")
        .or_else(|| token.strip_prefix("rgb("))
        .and_then(|t| t.strip_suffix(')'))
    {
        let parts: Vec<f32> = args
            .split([',', ' ', '/'])
            .filter(|p| !p.is_empty())
            .filter_map(|p| {
                p.strip_suffix('%').map_or_else(
                    || p.parse().ok(),
                    |v| v.parse::<f32>().ok().map(|v| v * 2.55),
                )
            })
            .collect();
        if parts.len() < 3 {
            return None;
        }
        let alpha = parts.get(3).copied().unwrap_or(1.0);
        return Some([
            parts[0] / 255.0,
            parts[1] / 255.0,
            parts[2] / 255.0,
            alpha.min(1.0),
        ]);
    }
    match token.as_str() {
        "transparent" => Some([0.0, 0.0, 0.0, 0.0]),
        "white" => Some([1.0, 1.0, 1.0, 1.0]),
        "black" => Some([0.0, 0.0, 0.0, 1.0]),
        "silver" => Some([0.75, 0.75, 0.75, 1.0]),
        "gray" | "grey" => Some([0.5, 0.5, 0.5, 1.0]),
        "lightgray" | "lightgrey" => Some([0.83, 0.83, 0.83, 1.0]),
        "whitesmoke" => Some([0.96, 0.96, 0.96, 1.0]),
        "gainsboro" => Some([0.86, 0.86, 0.86, 1.0]),
        _ => None,
    }
}

/// Parses a single length token.
pub fn length(value: &str) -> Option<Length> {
    let v = value.trim().to_ascii_lowercase();
    if v == "auto" || v == "normal" {
        return Some(Length::Auto);
    }
    let split = v
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+'))
        .unwrap_or(v.len());
    let number: f32 = v[..split].parse().ok()?;
    if !number.is_finite() {
        return None;
    }
    Some(match &v[split..] {
        "em" => Length::Em(number),
        "ex" | "ch" => Length::Em(number * 0.5),
        "rem" => Length::Rem(number),
        "%" | "vw" | "vh" => Length::Percent(number),
        "px" | "" => Length::Px(number),
        "pt" => Length::Px(number * 4.0 / 3.0),
        "pc" => Length::Px(number * 16.0),
        "in" => Length::Px(number * 96.0),
        "cm" => Length::Px(number * 96.0 / 2.54),
        "mm" => Length::Px(number * 96.0 / 25.4),
        _ => return None,
    })
}

/// Expands a 1–4 value box shorthand (`margin`, `padding`) to (top, right, bottom, left).
pub fn box_sides(value: &str) -> Option<[Length; 4]> {
    let values: Option<Vec<Length>> = value.split_whitespace().map(length).collect();
    let values = values?;
    Some(match values.as_slice() {
        [a] => [*a, *a, *a, *a],
        [a, b] => [*a, *b, *a, *b],
        [a, b, c] => [*a, *b, *c, *b],
        [a, b, c, d, ..] => [*a, *b, *c, *d],
        [] => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dom::parse;

    fn element<'a>(root: &'a Element, name: &str) -> &'a Element {
        root.find(name).unwrap()
    }

    fn cx(element: &Element) -> Context<'_> {
        Context {
            element,
            first_child: true,
            last_child: false,
        }
    }

    fn values(sheet: &Stylesheet, element: Context<'_>, ancestors: &[Context<'_>]) -> Vec<String> {
        let mut out = Vec::new();
        sheet.matching(1, element, ancestors, &mut out);
        out.sort_by(|a, b| a.priority.partial_cmp(&b.priority).unwrap());
        out.iter()
            .map(|m| format!("{}:{}", m.declaration.property, m.declaration.value))
            .collect()
    }

    #[test]
    fn selectors_and_specificity() {
        let root = parse(
            r#"<html><body><div class="chapter"><p id="first" class="noindent">x</p></div></body></html>"#,
        );
        let sheet = Stylesheet::parse(
            "/* c */ p { text-indent: 1em } \
             .chapter p { color: a } \
             div > p.noindent { text-indent: 0 } \
             #first { color: b } \
             p:first-child { margin: 0 } \
             h1 + p { color: never } \
             p::first-letter { color: never } \
             body p { font-weight: bold !important } \
             @media amzn-kf8 { p { color: kindle } } \
             @media screen { p { font-style: italic } } \
             @font-face { font-family: x; src: url(a.ttf) }",
        );
        let (body, div, p) = (
            element(&root, "body"),
            element(&root, "div"),
            element(&root, "p"),
        );
        let ancestors = [cx(&root), cx(body), cx(div)];
        assert_eq!(
            values(&sheet, cx(p), &ancestors),
            [
                "text-indent:1em",
                "font-style:italic",
                "color:a",
                "margin:0",
                "text-indent:0",
                "color:b",
                "font-weight:bold"
            ]
        );
    }

    #[test]
    fn child_combinator_needs_direct_parent() {
        let root = parse("<html><body><blockquote><div><p>x</p></div></blockquote></body></html>");
        let sheet = Stylesheet::parse("blockquote > p { a: 1 } blockquote p { b: 2 }");
        let chain: Vec<Context<'_>> = ["html", "body", "blockquote", "div"]
            .iter()
            .map(|n| cx(element(&root, n)))
            .collect();
        assert_eq!(values(&sheet, cx(element(&root, "p")), &chain), ["b:2"]);
    }

    #[test]
    fn declarations_and_lengths() {
        let d = parse_declarations("font-family: \"a;b\", serif; margin: 1em 2px !important;; x");
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].value, "\"a;b\", serif");
        assert!(d[1].important);
        assert_eq!(length("1.5em"), Some(Length::Em(1.5)));
        assert_eq!(length("12pt"), Some(Length::Px(16.0)));
        assert_eq!(length("0"), Some(Length::Px(0.0)));
        assert_eq!(length("wat"), None);
        assert_eq!(
            box_sides("1em 0"),
            Some([
                Length::Em(1.0),
                Length::Px(0.0),
                Length::Em(1.0),
                Length::Px(0.0)
            ])
        );
    }
}
