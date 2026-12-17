//! A tiny namespace-agnostic XML element tree, enough for EPUB package documents.

use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::Error;

/// An XML element with local names (namespace prefixes stripped).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Element {
    /// Local name, e.g. `title` for `<dc:title>`.
    pub name: String,
    /// Attributes keyed by local name.
    pub attributes: HashMap<String, String>,
    /// Child elements in document order.
    pub children: Vec<Element>,
    /// Concatenated text content directly inside this element.
    pub text: String,
    /// All text inside this element, including descendants, in document order.
    pub deep_text: String,
}

impl Element {
    /// An attribute value by local name.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attributes.get(name).map(String::as_str)
    }

    /// The first direct child with the given local name.
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.name == name)
    }

    /// All direct children with the given local name.
    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// All descendants (depth-first, excluding `self`) with the given local name.
    pub fn descendants<'a>(&'a self, name: &'a str) -> Vec<&'a Element> {
        let mut out = Vec::new();
        let mut stack: Vec<&Element> = self.children.iter().rev().collect();
        while let Some(e) = stack.pop() {
            if e.name == name {
                out.push(e);
            }
            stack.extend(e.children.iter().rev());
        }
        out
    }

    /// All descendant text with whitespace collapsed, or `None` if blank.
    pub fn trimmed_deep_text(&self) -> Option<String> {
        let collapsed = self
            .deep_text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        (!collapsed.is_empty()).then_some(collapsed)
    }

    /// Text content with whitespace collapsed, or `None` if blank.
    pub fn trimmed_text(&self) -> Option<String> {
        let collapsed = self.text.split_whitespace().collect::<Vec<_>>().join(" ");
        (!collapsed.is_empty()).then_some(collapsed)
    }
}

fn local(name: &str) -> String {
    name.rsplit_once(':')
        .map_or(name, |(_, local)| local)
        .to_owned()
}

fn element_from(start: &BytesStart<'_>) -> Result<Element, Error> {
    let mut attributes = HashMap::new();
    for attr in start.attributes() {
        let attr = attr.map_err(|e| Error::Xml(e.to_string()))?;
        let value = attr
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map_err(|e| Error::Xml(e.to_string()))?;
        attributes.insert(local(attr.key.as_ref()), value.into_owned());
    }
    Ok(Element {
        name: local(start.name().as_ref()),
        attributes,
        ..Element::default()
    })
}

/// Parses a document and returns its root element.
pub fn parse(xml: &str) -> Result<Element, Error> {
    let mut reader = Reader::from_str(xml);
    let mut stack: Vec<Element> = vec![Element::default()];

    loop {
        match reader.read_event().map_err(|e| Error::Xml(e.to_string()))? {
            Event::Start(start) => stack.push(element_from(&start)?),
            Event::Empty(start) => {
                let element = element_from(&start)?;
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(element);
                }
            }
            Event::End(_) => {
                if stack.len() < 2 {
                    return Err(Error::Xml("unbalanced end tag".into()));
                }
                let Some(done) = stack.pop() else {
                    return Err(Error::Xml("unbalanced end tag".into()));
                };
                if let Some(parent) = stack.last_mut() {
                    parent.deep_text.push_str(&done.deep_text);
                    parent.children.push(done);
                }
            }
            Event::Text(text) => {
                if let Some(current) = stack.last_mut() {
                    let content = text.xml10_content();
                    current.text.push_str(&content);
                    current.deep_text.push_str(&content);
                }
            }
            Event::CData(data) => {
                if let Some(current) = stack.last_mut() {
                    let content = data.xml10_content();
                    current.text.push_str(&content);
                    current.deep_text.push_str(&content);
                }
            }
            Event::GeneralRef(reference) => {
                let resolved = if reference.is_char_ref() {
                    reference
                        .resolve_char_ref()
                        .ok()
                        .flatten()
                        .map(String::from)
                } else {
                    quick_xml::escape::unescape(&format!("&{};", &*reference.xml10_content()))
                        .ok()
                        .map(std::borrow::Cow::into_owned)
                };
                if let (Some(current), Some(resolved)) = (stack.last_mut(), resolved) {
                    current.text.push_str(&resolved);
                    current.deep_text.push_str(&resolved);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }

    let document = stack
        .pop()
        .filter(|_| stack.is_empty())
        .ok_or_else(|| Error::Xml("unclosed element".into()))?;
    document
        .children
        .into_iter()
        .next()
        .ok_or_else(|| Error::Xml("empty document".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_namespaced_elements_and_entities() {
        let root = parse(
            r#"<?xml version="1.0"?>
            <package xmlns:dc="http://purl.org/dc/elements/1.1/" version="3.0">
              <metadata>
                <dc:title> Pride &amp; Prejudice </dc:title>
                <dc:creator opf:role="aut">Jane Austen &#8212; ed.</dc:creator>
                <meta name="cover" content="img"/>
              </metadata>
            </package>"#,
        )
        .unwrap();

        assert_eq!(root.name, "package");
        assert_eq!(root.attr("version"), Some("3.0"));
        let metadata = root.child("metadata").unwrap();
        assert_eq!(
            metadata.child("title").unwrap().trimmed_text().as_deref(),
            Some("Pride & Prejudice")
        );
        let creator = metadata.child("creator").unwrap();
        assert_eq!(creator.attr("role"), Some("aut"));
        assert_eq!(creator.trimmed_text().as_deref(), Some("Jane Austen — ed."));
        assert_eq!(root.descendants("meta").len(), 1);
    }

    #[test]
    fn deep_text_keeps_document_order() {
        let root = parse("<a>Chapter <b>1</b>: Intro</a>").unwrap();
        assert_eq!(
            root.trimmed_deep_text().as_deref(),
            Some("Chapter 1: Intro")
        );
    }

    #[test]
    fn rejects_unbalanced_documents() {
        assert!(parse("<a><b></a>").is_err());
        assert!(parse("").is_err());
    }
}
