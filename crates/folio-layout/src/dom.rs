//! A small document tree for chapter (X)HTML.
//!
//! Chapters are parsed as XML first, which honours self-closing tags such as
//! `<a id="x"/>` exactly as EPUB authors intend. Documents that are not
//! well-formed fall back to the html5ever HTML parser, like a browser would.

use html5ever::tendril::TendrilSink;
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

/// A node of the document tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    /// An element.
    Element(Element),
    /// A run of text.
    Text(String),
}

/// An element with a lowercase local name and lowercase attribute names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Element {
    /// Local name, e.g. `p`.
    pub name: String,
    /// Attributes in document order, keyed by local name.
    pub attributes: Vec<(String, String)>,
    /// Child nodes in document order.
    pub children: Vec<Node>,
}

impl Element {
    /// An attribute value by local name.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// The element's `id`, if any.
    pub fn id(&self) -> Option<&str> {
        self.attr("id").filter(|id| !id.is_empty())
    }

    /// The element's classes.
    pub fn classes(&self) -> impl Iterator<Item = &str> {
        self.attr("class").unwrap_or_default().split_whitespace()
    }

    /// Child elements in document order.
    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|c| match c {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    /// The first descendant element (depth-first, including `self`) with the given name.
    pub fn find(&self, name: &str) -> Option<&Element> {
        if self.name == name {
            return Some(self);
        }
        self.elements().find_map(|e| e.find(name))
    }

    /// All descendant elements (depth-first, including `self`) with the given name.
    pub fn find_all<'a>(&'a self, name: &str, out: &mut Vec<&'a Element>) {
        if self.name == name {
            out.push(self);
        }
        for e in self.elements() {
            e.find_all(name, out);
        }
    }

    /// All text inside this element, in document order.
    pub fn text(&self) -> String {
        let mut out = String::new();
        self.collect_text(&mut out);
        out
    }

    fn collect_text(&self, out: &mut String) {
        for child in &self.children {
            match child {
                Node::Text(t) => out.push_str(t),
                Node::Element(e) => e.collect_text(out),
            }
        }
    }
}

/// Parses a chapter and returns its root (`html`) element. Never fails: hopeless input
/// yields an empty document.
pub fn parse(source: &str) -> Element {
    let source = source.trim_start_matches('\u{feff}');
    parse_xml(source).unwrap_or_else(|| parse_html(source))
}

fn local(name: &str) -> String {
    name.rsplit_once(':')
        .map_or(name, |(_, local)| local)
        .to_ascii_lowercase()
}

fn element_from(start: &BytesStart<'_>) -> Option<Element> {
    let mut attributes = Vec::new();
    for attr in start.attributes().with_checks(false) {
        let attr = attr.ok()?;
        let key = attr.key.as_ref();
        if key.starts_with("xmlns") {
            continue;
        }
        attributes.push((local(key), decode_entities(&attr.value)));
    }
    Some(Element {
        name: local(start.name().as_ref()),
        attributes,
        children: Vec::new(),
    })
}

fn push_text(parent: &mut Element, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(Node::Text(last)) = parent.children.last_mut() {
        last.push_str(text);
    } else {
        parent.children.push(Node::Text(text.to_owned()));
    }
}

fn parse_xml(source: &str) -> Option<Element> {
    let mut reader = Reader::from_str(source);
    let mut stack: Vec<Element> = vec![Element::default()];
    loop {
        match reader.read_event().ok()? {
            Event::Start(start) => stack.push(element_from(&start)?),
            Event::Empty(start) => {
                let element = element_from(&start)?;
                stack.last_mut()?.children.push(Node::Element(element));
            }
            Event::End(_) => {
                if stack.len() < 2 {
                    return None;
                }
                let done = stack.pop()?;
                stack.last_mut()?.children.push(Node::Element(done));
            }
            Event::Text(text) => {
                push_text(stack.last_mut()?, &text.xml10_content());
            }
            Event::CData(data) => {
                push_text(stack.last_mut()?, &data.xml10_content());
            }
            Event::GeneralRef(reference) => {
                let resolved = decode_entities(&format!("&{};", &*reference.xml10_content()));
                push_text(stack.last_mut()?, &resolved);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if stack.len() != 1 {
        return None;
    }
    let document = stack.pop()?;
    document.children.into_iter().find_map(|n| match n {
        Node::Element(e) => Some(e),
        Node::Text(_) => None,
    })
}

fn parse_html(source: &str) -> Element {
    let dom =
        html5ever::parse_document(RcDom::default(), html5ever::ParseOpts::default()).one(source);
    let mut root = Element::default();
    convert(&dom.document, &mut root);
    root.children
        .into_iter()
        .find_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
        .unwrap_or_else(|| Element {
            name: "html".into(),
            ..Element::default()
        })
}

fn convert(handle: &Handle, parent: &mut Element) {
    for child in handle.children.borrow().iter() {
        match &child.data {
            NodeData::Element { name, attrs, .. } => {
                let mut element = Element {
                    name: name.local.to_string().to_ascii_lowercase(),
                    attributes: attrs
                        .borrow()
                        .iter()
                        .map(|a| {
                            (
                                a.name.local.to_string().to_ascii_lowercase(),
                                a.value.to_string(),
                            )
                        })
                        .collect(),
                    children: Vec::new(),
                };
                convert(child, &mut element);
                parent.children.push(Node::Element(element));
            }
            NodeData::Text { contents } => push_text(parent, &contents.borrow()),
            NodeData::Document => convert(child, parent),
            _ => {}
        }
    }
}

/// Replaces character and entity references (XML and common HTML ones) in `s`.
/// Unknown references are kept verbatim.
pub fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let end = rest[1..].find(|c: char| c == ';' || c == '&' || c.is_whitespace());
        let resolved = match end {
            Some(end) if rest.as_bytes()[end + 1] == b';' => {
                let name = &rest[1..=end];
                entity(name).map(|c| (c, end + 2))
            }
            _ => None,
        };
        if let Some((text, consumed)) = resolved {
            out.push_str(&text);
            rest = &rest[consumed..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<String> {
    if let Some(num) = name.strip_prefix('#') {
        let code = match num.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => num.parse().ok()?,
        };
        return char::from_u32(code).map(String::from);
    }
    let c = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "ensp" => '\u{2002}',
        "emsp" => '\u{2003}',
        "thinsp" => '\u{2009}',
        "shy" => '\u{ad}',
        "zwnj" => '\u{200c}',
        "zwj" => '\u{200d}',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "lsquo" => '‘',
        "rsquo" => '’',
        "sbquo" => '‚',
        "ldquo" => '“',
        "rdquo" => '”',
        "bdquo" => '„',
        "laquo" => '«',
        "raquo" => '»',
        "lsaquo" => '‹',
        "rsaquo" => '›',
        "bull" => '•',
        "middot" => '·',
        "dagger" => '†',
        "Dagger" => '‡',
        "sect" => '§',
        "para" => '¶',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "deg" => '°',
        "times" => '×',
        "divide" => '÷',
        "frac12" => '½',
        "frac14" => '¼',
        "frac34" => '¾',
        "pound" => '£',
        "euro" => '€',
        "yen" => '¥',
        "cent" => '¢',
        "iexcl" => '¡',
        "iquest" => '¿',
        "prime" => '′',
        "Prime" => '″',
        "aacute" => 'á',
        "eacute" => 'é',
        "iacute" => 'í',
        "oacute" => 'ó',
        "uacute" => 'ú',
        "agrave" => 'à',
        "egrave" => 'è',
        "ograve" => 'ò',
        "acirc" => 'â',
        "ecirc" => 'ê',
        "icirc" => 'î',
        "ocirc" => 'ô',
        "ucirc" => 'û',
        "auml" => 'ä',
        "euml" => 'ë',
        "iuml" => 'ï',
        "ouml" => 'ö',
        "uuml" => 'ü',
        "Auml" => 'Ä',
        "Ouml" => 'Ö',
        "Uuml" => 'Ü',
        "Eacute" => 'É',
        "szlig" => 'ß',
        "ccedil" => 'ç',
        "Ccedil" => 'Ç',
        "ntilde" => 'ñ',
        "aelig" => 'æ',
        "oelig" => 'œ',
        "oslash" => 'ø',
        "aring" => 'å',
        _ => return None,
    };
    Some(c.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(e: &Element) -> Vec<String> {
        e.children
            .iter()
            .map(|c| match c {
                Node::Text(t) => t.clone(),
                Node::Element(e) => format!("<{}>", e.name),
            })
            .collect()
    }

    #[test]
    fn xml_keeps_mixed_content_and_self_closing_anchors() {
        let root = parse(
            r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
<body><p class="a b" epub:type="x">One <a id="n"/>two&nbsp;<em>three</em> &amp; four&#x2014;</p></body></html>"#,
        );
        assert_eq!(root.name, "html");
        let p = root.find("p").unwrap();
        assert_eq!(p.classes().collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(p.attr("type"), Some("x"));
        assert_eq!(texts(p), ["One ", "<a>", "two\u{a0}", "<em>", " & four—"]);
        assert_eq!(p.text(), "One two\u{a0}three & four—");
    }

    #[test]
    fn broken_markup_falls_back_to_html() {
        let root = parse("<html><body><p>Unclosed <b>bold<p>Next</body>");
        let mut ps = Vec::new();
        root.find_all("p", &mut ps);
        assert_eq!(ps.len(), 2);
        assert_eq!(ps[1].text(), "Next");
    }

    #[test]
    fn entities() {
        assert_eq!(
            decode_entities("a &mdash; b &bogus; & c &#65;"),
            "a — b &bogus; & c A"
        );
    }
}
