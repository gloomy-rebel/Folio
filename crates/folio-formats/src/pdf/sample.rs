//! Writes small PDFs for tests.

use std::fmt::Write as _;

/// Where a link leads: a page and a height on it, or an address.
pub type LinkTarget = Result<(usize, f32), &'static str>;

/// A page: size, rotation, PDF drawing commands and link annotations.
#[derive(Debug, Clone)]
pub struct Page {
    pub size: (f32, f32),
    pub rotate: i32,
    pub content: String,
    /// `[left bottom right top]` and either a page or an address.
    pub links: Vec<([f32; 4], LinkTarget)>,
}

impl Page {
    /// A letter-size page with lines of text at (x, baseline).
    pub fn new(lines: &[(f32, f32, &str)]) -> Self {
        let mut content = String::new();
        for (x, y, text) in lines {
            let text = text
                .replace('\\', "\\\\")
                .replace('(', "\\(")
                .replace(')', "\\)");
            let _ = writeln!(content, "BT /F1 12 Tf {x} {y} Td ({text}) Tj ET");
        }
        Self {
            size: (612.0, 792.0),
            rotate: 0,
            content,
            links: Vec::new(),
        }
    }
}

#[allow(clippy::too_many_lines)] // the parts of a file, in order
/// A document with a title, an author and an outline of (title, level, page, y).
pub fn pdf(
    pages: &[Page],
    title: &str,
    author: &str,
    outline: &[(&str, usize, usize, f32)],
) -> Vec<u8> {
    let mut objects: Vec<String> = Vec::new();
    let page_id = |i: usize| 5 + 2 * i;
    let outline_id = |i: usize| 5 + 2 * pages.len() + i;
    let kids: Vec<String> = (0..pages.len())
        .map(|i| format!("{} 0 R", page_id(i)))
        .collect();
    let top: Vec<usize> = (0..outline.len()).filter(|i| outline[*i].1 == 0).collect();
    objects.push("<< /Type /Catalog /Pages 2 0 R /Outlines 4 0 R >>".into());
    objects.push(format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        kids.join(" "),
        pages.len()
    ));
    objects.push(
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
    );
    objects.push(match (top.first(), top.last()) {
        (Some(first), Some(last)) => format!(
            "<< /Type /Outlines /First {} 0 R /Last {} 0 R /Count {} >>",
            outline_id(*first),
            outline_id(*last),
            top.len()
        ),
        _ => "<< /Type /Outlines >>".into(),
    });
    for (i, page) in pages.iter().enumerate() {
        let links: Vec<String> = page
            .links
            .iter()
            .map(|([l, b, r, t], target)| {
                let target = match target {
                    Ok((page, y)) => format!("/Dest [{} 0 R /XYZ 0 {y} null]", page_id(*page)),
                    Err(uri) => format!("/A << /S /URI /URI ({uri}) >>"),
                };
                format!("<< /Type /Annot /Subtype /Link /Rect [{l} {b} {r} {t}] {target} >>")
            })
            .collect();
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Rotate {} /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> /Annots [{}] >>",
            page.size.0, page.size.1, page.rotate, page_id(i) + 1, links.join(" ")
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{}\nendstream",
            page.content.len() + 1,
            page.content
        ));
    }
    for (i, (title, level, page, y)) in outline.iter().enumerate() {
        let same = |j: &usize| outline[*j].1 == *level;
        let within = |j: &usize| outline[*j].1 >= *level;
        let next = (i + 1..outline.len()).take_while(within).find(same);
        let previous = (0..i).rev().take_while(within).find(same);
        let parent = (0..i)
            .rev()
            .find(|j| outline[*j].1 < *level)
            .map_or(4, outline_id);
        let children: Vec<usize> = (i + 1..outline.len())
            .take_while(|j| outline[*j].1 > *level)
            .filter(|j| outline[*j].1 == level + 1)
            .collect();
        let mut entry = format!(
            "<< /Title ({title}) /Parent {parent} 0 R /Dest [{} 0 R /XYZ 0 {y} null]",
            page_id(*page)
        );
        if let Some(j) = next {
            let _ = write!(entry, " /Next {} 0 R", outline_id(j));
        }
        if let Some(j) = previous {
            let _ = write!(entry, " /Prev {} 0 R", outline_id(j));
        }
        if let (Some(a), Some(b)) = (children.first(), children.last()) {
            let _ = write!(
                entry,
                " /First {} 0 R /Last {} 0 R /Count {}",
                outline_id(*a),
                outline_id(*b),
                children.len()
            );
        }
        entry.push_str(" >>");
        objects.push(entry);
    }
    objects.push(format!("<< /Title ({title}) /Author ({author}) >>"));

    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        let _ = write!(out, "{} 0 obj\n{object}\nendobj\n", i + 1);
    }
    let xref = out.len();
    let _ = write!(out, "xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for offset in offsets {
        let _ = writeln!(out, "{offset:010} 00000 n ");
    }
    let _ = write!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R /Info {} 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1,
        objects.len()
    );
    out.into_bytes()
}
