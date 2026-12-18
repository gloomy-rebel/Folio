//! Exporting a book's highlights and notes.

use std::fmt::Write as _;

use serde::Serialize;
use time::format_description::well_known::Rfc3339;

use crate::annotations::{Annotation, MarkKind};
use crate::model::Book;

/// Export file formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Markdown,
    Json,
}

impl Format {
    /// The format for a file name; Markdown unless it ends in `.json`.
    pub fn for_path(path: &std::path::Path) -> Self {
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        {
            Self::Json
        } else {
            Self::Markdown
        }
    }
}

#[derive(Serialize)]
struct Document<'a> {
    title: &'a str,
    authors: &'a [String],
    annotations: Vec<Entry<'a>>,
}

#[derive(Serialize)]
struct Entry<'a> {
    chapter: &'a str,
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<&'static str>,
    text: &'a str,
    note: &'a str,
    created: String,
}

/// Writes `entries` (chapter title and annotation, in reading order) as a document.
pub fn export(book: &Book, entries: &[(String, &Annotation)], format: Format) -> String {
    match format {
        Format::Markdown => markdown(book, entries),
        Format::Json => {
            let document = Document {
                title: &book.title,
                authors: &book.authors,
                annotations: entries
                    .iter()
                    .map(|(chapter, a)| Entry {
                        chapter,
                        kind: a.kind.as_str(),
                        color: (a.kind != MarkKind::Bookmark).then(|| a.color.as_str()),
                        text: &a.text,
                        note: &a.note,
                        created: a.created_at.format(&Rfc3339).unwrap_or_default(),
                    })
                    .collect(),
            };
            let mut json = serde_json::to_string_pretty(&document).unwrap_or_default();
            json.push('\n');
            json
        }
    }
}

fn markdown(book: &Book, entries: &[(String, &Annotation)]) -> String {
    let mut out = format!("# {}\n", escape(&book.title));
    if !book.authors.is_empty() {
        let _ = writeln!(out, "\n*{}*", escape(&book.authors.join(", ")));
    }
    let mut chapter = None;
    for (title, a) in entries {
        if chapter != Some(title) {
            chapter = Some(title);
            if !title.is_empty() {
                let _ = writeln!(out, "\n## {}", escape(title));
            }
        }
        if a.kind == MarkKind::Bookmark {
            let _ = writeln!(out, "\n🔖 {}", escape(&a.text));
            if !a.note.trim().is_empty() {
                let _ = writeln!(out, "\n{}", a.note.trim());
            }
            continue;
        }
        out.push('\n');
        for line in a.text.lines() {
            let _ = writeln!(out, "> {}", escape(line));
        }
        if !a.note.trim().is_empty() {
            let _ = writeln!(out, "\n{}", a.note.trim());
        }
    }
    out
}

/// Keeps book text from turning into Markdown formatting.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        let at_start = text[..i].trim().is_empty();
        if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '<')
            || (at_start && matches!(c, '#' | '>' | '+' | '-'))
        {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::{AnnotationId, MarkColor};
    use crate::model::{BookId, Kind};
    use time::OffsetDateTime;

    fn book() -> Book {
        Book {
            id: BookId::new(),
            hash: String::new(),
            kind: Kind::Epub,
            title: "On_Reading".into(),
            authors: vec!["Ann Author".into(), "Bo Writer".into()],
            language: None,
            identifier: None,
            publisher: None,
            path: "/x.epub".into(),
            managed: false,
            cover: None,
            added_at: OffsetDateTime::UNIX_EPOCH,
            last_opened_at: None,
            finished_at: None,
            want_to_read: false,
            progress: None,
            location: None,
        }
    }

    fn note(kind: MarkKind, text: &str, note: &str) -> Annotation {
        Annotation {
            id: AnnotationId::new(),
            kind,
            color: MarkColor::Blue,
            start: String::new(),
            end: String::new(),
            text: text.into(),
            anchor: String::new(),
            note: note.into(),
            created_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn markdown_groups_by_chapter() {
        let (a, b, c) = (
            note(MarkKind::Highlight, "x = *y\n\n# not a title", " Mine "),
            note(MarkKind::Underline, "Second", ""),
            note(MarkKind::Bookmark, "Page start", ""),
        );
        let entries = [("One".into(), &a), ("One".into(), &b), ("Two".into(), &c)];
        assert_eq!(
            export(&book(), &entries, Format::Markdown),
            "# On\\_Reading\n\n*Ann Author, Bo Writer*\n\n## One\n\n> x = \\*y\n> \n> \\# not a title\n\nMine\n\n> Second\n\n## Two\n\n🔖 Page start\n"
        );
    }

    #[test]
    fn json_is_complete_and_valid() {
        let a = note(MarkKind::Highlight, "“Quoted” \"text\"", "line 1\nline 2");
        let b = note(MarkKind::Bookmark, "Here", "");
        let entries = [("One".into(), &a), (String::new(), &b)];
        let json = export(&book(), &entries, Format::Json);
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["title"], "On_Reading");
        assert_eq!(value["authors"][1], "Bo Writer");
        let first = &value["annotations"][0];
        assert_eq!(first["text"], "“Quoted” \"text\"");
        assert_eq!(first["note"], "line 1\nline 2");
        assert_eq!(first["color"], "blue");
        assert_eq!(first["created"], "1970-01-01T00:00:00Z");
        assert!(value["annotations"][1].get("color").is_none());
    }

    #[test]
    fn format_follows_the_file_name() {
        assert_eq!(Format::for_path("a/Notes.JSON".as_ref()), Format::Json);
        assert_eq!(Format::for_path("a/Notes.md".as_ref()), Format::Markdown);
        assert_eq!(Format::for_path("Notes".as_ref()), Format::Markdown);
    }
}
