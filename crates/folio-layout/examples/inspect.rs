//! Prints how Folio sees an EPUB: chapters, contents and page counts.
//!
//! ```sh
//! cargo run -p folio-layout --example inspect -- book.epub [font-size]
//! ```

use folio_layout::{Book, Typography, layout};
use iced::Size;

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next() else {
        eprintln!("usage: inspect <book.epub> [font-size]");
        std::process::exit(2);
    };
    let size = args.next().and_then(|s| s.parse().ok()).unwrap_or(19.0);
    let book = match Book::open(path.as_ref()) {
        Ok(book) => book,
        Err(error) => {
            eprintln!("cannot open {path}: {error}");
            std::process::exit(1);
        }
    };
    println!(
        "title: {:?}, {} chapters, {} images",
        book.title,
        book.chapters.len(),
        book.pictures.len()
    );
    for entry in &book.contents {
        println!(
            "{}- {} → {}",
            "  ".repeat(entry.level),
            entry.title,
            entry.locator
        );
    }
    let typography = Typography {
        size,
        ..Typography::default()
    };
    let started = std::time::Instant::now();
    let mut total = 0;
    for (i, chapter) in book.chapters.iter().enumerate() {
        let laid = layout(&book, i, &typography, Size::new(520.0, 640.0));
        total += laid.pages.len();
        println!(
            "chapter {i:>3} {:<32} {:>4} blocks {:>3} pages  {}",
            chapter.path,
            chapter.content.blocks.len(),
            laid.pages.len(),
            chapter.heading.as_deref().unwrap_or("")
        );
    }
    println!("{total} pages in {:?}", started.elapsed());
}
