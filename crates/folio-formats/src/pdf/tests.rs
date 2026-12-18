use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use super::sample::{Page, pdf};
use super::*;

/// Whether to run tests that need PDFium. `cargo xtask pdfium` fetches it; CI sets
/// `FOLIO_REQUIRE_PDFIUM` so that they can never be skipped there unnoticed.
fn ready() -> bool {
    match engine() {
        Ok(_) => true,
        Err(e) => {
            assert!(std::env::var_os("FOLIO_REQUIRE_PDFIUM").is_none(), "{e}");
            eprintln!("skipped: {e} Run `cargo xtask pdfium` first.");
            false
        }
    }
}

fn file(bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.pdf");
    std::fs::write(&path, bytes).unwrap();
    (dir, path)
}

fn viewer(path: &Path, password: Option<&str>) -> (Viewer, Receiver<Event>) {
    let (send, receive) = channel();
    let viewer = Viewer::open(path.into(), password.map(Into::into), move |e| {
        send.send(e).is_ok()
    });
    (viewer, receive)
}

fn next(events: &Receiver<Event>) -> Event {
    events
        .recv_timeout(Duration::from_secs(30))
        .expect("the worker answers")
}

/// Waits for the first event `pick` accepts.
fn wait<T>(events: &Receiver<Event>, pick: impl Fn(Event) -> Option<T>) -> T {
    loop {
        if let Some(found) = pick(next(events)) {
            return found;
        }
    }
}

fn opened(events: &Receiver<Event>) -> Result<Info, OpenError> {
    match next(events) {
        Event::Opened(result) => result,
        other => panic!("{other:?} before the document was open"),
    }
}

#[test]
fn reads_pages_outline_and_text() {
    if !ready() {
        return;
    }
    let mut wide = Page::new(&[(50.0, 100.0, "Second page")]);
    wide.size = (800.0, 400.0);
    let bytes = pdf(
        &[
            Page::new(&[(72.0, 700.0, "Hello PDF"), (72.0, 680.0, "second line")]),
            wide,
        ],
        "A Title",
        "Ann Author; Bo Writer",
        &[
            ("One", 0, 0, 792.0),
            ("One (a)", 1, 0, 680.0),
            ("Two", 0, 1, 300.0),
        ],
    );
    let (_dir, path) = file(&bytes);
    let (_viewer, events) = viewer(&path, None);
    let info = opened(&events).unwrap();
    assert_eq!(info.sizes, [(612.0, 792.0), (800.0, 400.0)]);
    let outline: Vec<_> = info
        .outline
        .iter()
        .map(|e| (e.title.as_str(), e.level, e.page, e.top))
        .collect();
    assert_eq!(
        outline,
        [
            ("One", 0, 0, 0.0),
            ("One (a)", 1, 0, 112.0),
            ("Two", 0, 1, 100.0)
        ]
    );
    // Every page's text comes by itself, in order.
    let texts: Vec<_> = (0..2)
        .map(|_| {
            wait(&events, |e| {
                if let Event::Plain(i, t) = e {
                    Some((i, t))
                } else {
                    None
                }
            })
        })
        .collect();
    assert_eq!(texts[0], (0, "Hello PDF\nsecond line".to_owned()));
    assert_eq!(texts[1], (1, "Second page".to_owned()));

    let metadata = read_metadata(&path).unwrap();
    assert_eq!(metadata.title.as_deref(), Some("A Title"));
    assert_eq!(metadata.authors, ["Ann Author", "Bo Writer"]);
    let cover = image::load_from_memory(&metadata.cover.unwrap()).unwrap();
    assert_eq!(cover.width(), 560);
    assert!(crate::cover::thumbnail(&std::fs::read(&path).unwrap()).is_err());
}

/// Characters are where they are drawn, also on rotated pages.
#[test]
fn characters_are_where_they_are_drawn() {
    if !ready() {
        return;
    }
    for rotate in [0, 90, 180, 270] {
        let mut page = Page::new(&[(100.0, 600.0, "X")]);
        page.rotate = rotate;
        let (_dir, path) = file(&pdf(&[page], "t", "a", &[]));
        let (viewer, events) = viewer(&path, None);
        let size = opened(&events).unwrap().sizes[0];
        assert_eq!(
            size,
            if rotate % 180 == 0 {
                (612.0, 792.0)
            } else {
                (792.0, 612.0)
            }
        );
        let request = Request {
            page: 0,
            scale: 2.0,
            area: None,
        };
        viewer.want_pictures(vec![request]);
        viewer.want_texts(vec![0]);
        let (mut picture, mut text) = (None, None);
        while picture.is_none() || text.is_none() {
            match next(&events) {
                Event::Picture(r, p) => {
                    assert_eq!(r, request);
                    picture = Some(p);
                }
                Event::Text(0, t) => text = Some(t),
                _ => {}
            }
        }
        let (picture, text) = (picture.unwrap(), text.unwrap());
        assert_eq!(text.text, "X");
        let place = text.places[0].1;
        // The middle of the ink is inside the character's place.
        let (mut x, mut y, mut n) = (0.0, 0.0, 0.0);
        for (i, pixel) in picture.pixels.chunks(4).enumerate() {
            if pixel[0] < 128 {
                let i = u32::try_from(i).unwrap();
                x += f64::from(i % picture.width);
                y += f64::from(i / picture.width);
                n += 1.0;
            }
        }
        assert!(n > 0.0, "something is drawn");
        #[allow(clippy::cast_possible_truncation)]
        let (x, y) = ((x / n) as f32 / 2.0, (y / n) as f32 / 2.0);
        assert!(place.contains(x, y), "{rotate}°: {place:?} {x} {y}");
        assert!(place.width < 20.0 && place.height < 20.0);
    }
}

#[test]
fn parts_of_a_page_match_the_whole() {
    if !ready() {
        return;
    }
    let page = Page::new(&[
        (72.0, 700.0, "Some text to compare"),
        (72.0, 100.0, "far away"),
    ]);
    let (_dir, path) = file(&pdf(&[page], "t", "a", &[]));
    let (viewer, events) = viewer(&path, None);
    opened(&events).unwrap();
    let area = Area {
        x: 70.0,
        y: 75.0,
        width: 100.0,
        height: 25.0,
    };
    viewer.want_pictures(vec![
        Request {
            page: 0,
            scale: 2.0,
            area: None,
        },
        Request {
            page: 0,
            scale: 2.0,
            area: Some(area),
        },
    ]);
    let picture = || {
        wait(&events, |e| {
            if let Event::Picture(_, p) = e {
                Some(p)
            } else {
                None
            }
        })
    };
    let (whole, part) = (picture(), picture());
    assert_eq!((whole.width, whole.height), (1224, 1584));
    assert_eq!((part.width, part.height), (200, 50));
    assert_eq!(part.area, area);
    let mut ink = 0;
    for y in 0..part.height {
        for x in 0..part.width {
            let at = ((y * part.width + x) * 4) as usize;
            let there = (((y + 150) * whole.width + x + 140) * 4) as usize;
            assert_eq!(
                part.pixels[at..at + 4],
                whole.pixels[there..there + 4],
                "{x},{y}"
            );
            ink += usize::from(part.pixels[at] < 128);
        }
    }
    assert!(ink > 100, "the part shows text");
}

#[test]
fn links_lead_to_pages_and_addresses() {
    if !ready() {
        return;
    }
    let mut first = Page::new(&[(72.0, 700.0, "links")]);
    first.links = vec![
        ([70.0, 690.0, 120.0, 715.0], Ok((1, 500.0))),
        ([200.0, 690.0, 260.0, 715.0], Err("https://example.com/a")),
    ];
    let (_dir, path) = file(&pdf(&[first, Page::new(&[])], "t", "a", &[]));
    let (viewer, events) = viewer(&path, None);
    opened(&events).unwrap();
    viewer.want_texts(vec![0]);
    let text = wait(&events, |e| {
        if let Event::Text(0, t) = e {
            Some(t)
        } else {
            None
        }
    });
    assert_eq!(text.link_at(90.0, 90.0), Some(&Target::Page(1, 292.0)));
    assert_eq!(
        text.link_at(230.0, 90.0),
        Some(&Target::Uri("https://example.com/a".into()))
    );
    assert_eq!(text.link_at(90.0, 300.0), None);
}

#[test]
fn new_requests_replace_old_ones() {
    if !ready() {
        return;
    }
    let pages = vec![Page::new(&[(72.0, 700.0, "page")]); 40];
    let (_dir, path) = file(&pdf(&pages, "t", "a", &[]));
    let (viewer, events) = viewer(&path, None);
    opened(&events).unwrap();
    let request = |page| Request {
        page,
        scale: 3.0,
        area: None,
    };
    viewer.want_pictures((0..40).map(request).collect());
    viewer.want_pictures(vec![request(39)]);
    let mut drawn = Vec::new();
    while drawn.last() != Some(&39) {
        if let Event::Picture(r, _) = next(&events) {
            drawn.push(r.page);
        }
    }
    assert!(drawn.len() <= 3, "{drawn:?}");
    // Closing the document ends its worker.
    drop(viewer);
    while events.recv_timeout(Duration::from_secs(30)).is_ok() {}
}

#[test]
fn damaged_and_locked_files_are_told_apart() {
    if !ready() {
        return;
    }
    for bytes in [&b""[..], b"not a pdf", b"%PDF-1.4\n1 0 obj\n<< /Type"] {
        let (_dir, path) = file(bytes);
        let (_viewer, events) = viewer(&path, None);
        assert!(matches!(opened(&events), Err(OpenError::Damaged(_))));
    }
    let locked = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/locked.pdf");
    for password in [None, Some("wrong")] {
        let (_viewer, events) = viewer(&locked, password);
        assert_eq!(opened(&events), Err(OpenError::Password));
    }
    let (_viewer, events) = viewer(&locked, Some("folio"));
    assert_eq!(opened(&events).unwrap().sizes.len(), 1);
    let text = wait(&events, |e| {
        if let Event::Plain(0, t) = e {
            Some(t)
        } else {
            None
        }
    });
    assert_eq!(text, "Locked text");
    assert!(read_metadata(&locked).is_err());
}

/// A truncated file either opens or fails, but never brings Folio down.
#[test]
fn truncated_files_never_crash() {
    if !ready() {
        return;
    }
    let bytes = pdf(
        &vec![Page::new(&[(72.0, 700.0, "page")]); 3],
        "t",
        "a",
        &[("One", 0, 0, 0.0), ("Two", 0, 2, 0.0)],
    );
    for cut in (0..bytes.len()).step_by(97) {
        let (_dir, path) = file(&bytes[..cut]);
        let (viewer, events) = viewer(&path, None);
        if let Ok(info) = opened(&events) {
            viewer.want_texts((0..info.sizes.len()).collect());
            for _ in 0..info.sizes.len() {
                next(&events);
            }
        }
    }
}

#[test]
fn placeholder_titles_are_ignored() {
    for title in [
        "Microsoft Word - thesis.doc",
        "report.docx",
        "untitled",
        "12345",
        "main.dvi",
    ] {
        assert!(!is_title(title), "{title}");
    }
    for title in ["Thesis", "The Microsoft Files", "R for Data Science"] {
        assert!(is_title(title), "{title}");
    }
    assert_eq!(
        split_authors("Author, Ann and Bo Writer"),
        ["Author, Ann", "Bo Writer"]
    );
    assert_eq!(split_authors("A & B; C"), ["A", "B", "C"]);
}
