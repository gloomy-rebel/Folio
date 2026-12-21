//! The SQLite-backed library.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, Row, params};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::annotations::{Annotation, AnnotationId, MarkColor, MarkKind};
use crate::model::{
    Audio, AudioChapter, AudioTrack, Book, BookId, Collection, CollectionId, Filter, Kind, Sort,
    sort_author, sort_title,
};

/// Errors from library operations.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    /// SQLite failed.
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    /// A book with the same contents is already in the library.
    #[error("this book is already in your library")]
    Duplicate,
    /// The database was written by a newer Folio.
    #[error("the library was created by a newer version of Folio (schema {0})")]
    TooNew(i64),
}

/// Ordered schema migrations; index + 1 is the `user_version` after applying.
const MIGRATIONS: &[&str] = &[
    r"
CREATE TABLE books (
    id              TEXT PRIMARY KEY,
    hash            TEXT NOT NULL UNIQUE,
    kind            TEXT NOT NULL,
    title           TEXT NOT NULL,
    sort_title      TEXT NOT NULL,
    authors         TEXT NOT NULL DEFAULT '',
    sort_author     TEXT NOT NULL DEFAULT '',
    language        TEXT,
    identifier      TEXT,
    publisher       TEXT,
    path            TEXT NOT NULL,
    managed         INTEGER NOT NULL DEFAULT 0,
    cover           TEXT,
    added_at        INTEGER NOT NULL,
    last_opened_at  INTEGER,
    finished_at     INTEGER,
    want_to_read    INTEGER NOT NULL DEFAULT 0,
    progress        REAL
);
CREATE INDEX books_kind ON books(kind);

CREATE TABLE collections (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    created_at  INTEGER NOT NULL
);

CREATE TABLE collection_books (
    collection_id  TEXT NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    book_id        TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    position       INTEGER NOT NULL,
    PRIMARY KEY (collection_id, book_id)
);

CREATE VIRTUAL TABLE books_fts USING fts5(
    title, authors, content='books', content_rowid='rowid',
    tokenize='unicode61 remove_diacritics 2'
);
CREATE TRIGGER books_ai AFTER INSERT ON books BEGIN
    INSERT INTO books_fts(rowid, title, authors) VALUES (new.rowid, new.title, new.authors);
END;
CREATE TRIGGER books_ad AFTER DELETE ON books BEGIN
    INSERT INTO books_fts(books_fts, rowid, title, authors)
    VALUES ('delete', old.rowid, old.title, old.authors);
END;
CREATE TRIGGER books_au AFTER UPDATE OF title, authors ON books BEGIN
    INSERT INTO books_fts(books_fts, rowid, title, authors)
    VALUES ('delete', old.rowid, old.title, old.authors);
    INSERT INTO books_fts(rowid, title, authors) VALUES (new.rowid, new.title, new.authors);
END;
",
    // 0.3.0: reading position.
    r"ALTER TABLE books ADD COLUMN location TEXT;",
    // 0.7.0: annotations and reading time.
    r"
CREATE TABLE annotations (
    id          TEXT PRIMARY KEY,
    book_id     TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL,
    color       TEXT NOT NULL,
    start_at    TEXT NOT NULL,
    end_at      TEXT NOT NULL,
    text        TEXT NOT NULL,
    anchor      TEXT NOT NULL,
    note        TEXT NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
CREATE INDEX annotations_book ON annotations(book_id);

CREATE TABLE reading_sessions (
    id          INTEGER PRIMARY KEY,
    book_id     TEXT REFERENCES books(id) ON DELETE SET NULL,
    started_at  INTEGER NOT NULL,
    ended_at    INTEGER NOT NULL,
    seconds     INTEGER NOT NULL
);
CREATE INDEX reading_sessions_start ON reading_sessions(started_at);

-- Reaching the last page now finishes a book; catch up on those read before.
UPDATE books SET finished_at = last_opened_at WHERE progress >= 1.0 AND finished_at IS NULL;
",
    // 0.9.0: audiobooks.
    r"
CREATE TABLE audio_tracks (
    book_id      TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    position     INTEGER NOT NULL,
    path         TEXT NOT NULL,
    hash         TEXT NOT NULL,
    duration_ms  INTEGER NOT NULL,
    PRIMARY KEY (book_id, position)
);
CREATE INDEX audio_tracks_hash ON audio_tracks(hash);

CREATE TABLE audio_chapters (
    book_id   TEXT NOT NULL REFERENCES books(id) ON DELETE CASCADE,
    position  INTEGER NOT NULL,
    title     TEXT NOT NULL,
    start_ms  INTEGER NOT NULL,
    PRIMARY KEY (book_id, position)
);

ALTER TABLE books ADD COLUMN speed REAL;
",
];

/// Separator for multiple authors in the `authors` column.
const AUTHOR_SEPARATOR: &str = "; ";

const BOOK_COLUMNS: &str = "b.id, b.hash, b.kind, b.title, b.authors, b.language, b.identifier, \
     b.publisher, b.path, b.managed, b.cover, b.added_at, b.last_opened_at, b.finished_at, \
     b.want_to_read, b.progress, b.location";

fn ts(t: OffsetDateTime) -> i64 {
    t.unix_timestamp()
}

fn from_ts(secs: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(secs).unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

fn millis(time: Duration) -> i64 {
    i64::try_from(time.as_millis()).unwrap_or(i64::MAX)
}

fn from_millis(ms: i64) -> Duration {
    Duration::from_millis(u64::try_from(ms).unwrap_or(0))
}

fn uuid_col(row: &Row<'_>, idx: usize) -> rusqlite::Result<Uuid> {
    let text: String = row.get(idx)?;
    Uuid::parse_str(&text).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(idx, rusqlite::types::Type::Text, Box::new(e))
    })
}

#[allow(clippy::cast_possible_truncation)] // progress is stored from an f32
fn book_from_row(row: &Row<'_>) -> rusqlite::Result<Book> {
    let kind: String = row.get(2)?;
    let authors: String = row.get(4)?;
    Ok(Book {
        id: BookId(uuid_col(row, 0)?),
        hash: row.get(1)?,
        kind: Kind::parse(&kind).unwrap_or(Kind::Epub),
        title: row.get(3)?,
        authors: authors
            .split(AUTHOR_SEPARATOR)
            .filter(|a| !a.is_empty())
            .map(str::to_owned)
            .collect(),
        language: row.get(5)?,
        identifier: row.get(6)?,
        publisher: row.get(7)?,
        path: PathBuf::from(row.get::<_, String>(8)?),
        managed: row.get(9)?,
        cover: row.get::<_, Option<String>>(10)?.map(PathBuf::from),
        added_at: from_ts(row.get(11)?),
        last_opened_at: row.get::<_, Option<i64>>(12)?.map(from_ts),
        finished_at: row.get::<_, Option<i64>>(13)?.map(from_ts),
        want_to_read: row.get(14)?,
        progress: row.get::<_, Option<f64>>(15)?.map(|p| p as f32),
        location: row.get(16)?,
    })
}

/// Turns free text into a safe FTS5 query: every word must prefix-match.
fn fts_query(input: &str) -> Option<String> {
    let terms: Vec<String> = input
        .split_whitespace()
        .map(|w| format!("\"{}\"*", w.replace('"', "\"\"")))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

/// Reading time and goals at a moment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReadingStats {
    /// Seconds read today (local time).
    pub today_seconds: u64,
    /// Days in a row with reading, up to today, or up to yesterday while today
    /// has none yet.
    pub streak: u32,
    /// The longest such run ever.
    pub longest_streak: u32,
    /// Books finished this year (local time).
    pub finished_this_year: u32,
}

/// A day counts towards a streak from this much reading.
const STREAK_SECONDS: i64 = 60;

/// The local calendar day of a Unix timestamp, as a running day number.
const DAY: &str = "CAST(julianday(date(?, 'unixepoch', 'localtime')) + 0.5 AS INTEGER)";

/// Current and longest runs of consecutive days. `days` are ascending.
fn streaks(days: &[i64], today: i64) -> (u32, u32) {
    let (mut run, mut longest, mut previous) = (0, 0, None);
    for &day in days.iter().filter(|d| **d <= today) {
        run = if previous == Some(day - 1) {
            run + 1
        } else {
            1
        };
        longest = longest.max(run);
        previous = Some(day);
    }
    let current = if previous.is_some_and(|day| day >= today - 1) {
        run
    } else {
        0
    };
    (current, longest)
}

/// Copies the library at `path` aside before a newer Folio changes its tables.
/// Does nothing for a new or current library.
fn back_up(conn: &Connection, path: &Path) -> Result<(), DbError> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version < 1 || version >= i64::try_from(MIGRATIONS.len()).unwrap_or(i64::MAX) {
        return Ok(());
    }
    let backup = path.with_extension(format!("backup-{version}.sqlite3"));
    // Left by an upgrade that did not complete: the library is still the original.
    let _ = std::fs::remove_file(&backup);
    conn.execute("VACUUM INTO ?1", [backup.to_string_lossy()])?;
    tracing::info!(backup = %backup.display(), "library backed up before upgrading");
    Ok(())
}

/// The Folio library database.
#[derive(Debug)]
pub struct Library {
    conn: Connection,
}

impl Library {
    /// Opens (creating and migrating if needed) the library at `path`.
    pub fn open(path: &Path) -> Result<Self, DbError> {
        let conn = Connection::open(path)?;
        back_up(&conn, path)?;
        Self::init(conn)
    }

    /// An in-memory library, for tests.
    pub fn open_in_memory() -> Result<Self, DbError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self, DbError> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;

        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let latest = i64::try_from(MIGRATIONS.len()).unwrap_or(i64::MAX);
        if version > latest {
            return Err(DbError::TooNew(version));
        }
        let tx = conn.transaction()?;
        for (i, sql) in MIGRATIONS
            .iter()
            .enumerate()
            .skip(usize::try_from(version).unwrap_or(0))
        {
            tx.execute_batch(sql)?;
            tx.pragma_update(
                None,
                "user_version",
                i64::try_from(i + 1).unwrap_or(i64::MAX),
            )?;
        }
        tx.commit()?;

        Ok(Self { conn })
    }

    /// Adds a book. Fails with [`DbError::Duplicate`] if its hash is already present.
    pub fn insert(&self, book: &Book) -> Result<(), DbError> {
        let result = self.conn.execute(
            "INSERT INTO books (id, hash, kind, title, sort_title, authors, sort_author, language,
                identifier, publisher, path, managed, cover, added_at, last_opened_at, finished_at,
                want_to_read, progress, location)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
            params![
                book.id.0.to_string(),
                book.hash,
                book.kind.as_str(),
                book.title,
                sort_title(&book.title),
                book.authors.join(AUTHOR_SEPARATOR),
                sort_author(&book.authors),
                book.language,
                book.identifier,
                book.publisher,
                book.path.to_string_lossy(),
                book.managed,
                book.cover.as_ref().map(|c| c.to_string_lossy().into_owned()),
                ts(book.added_at),
                book.last_opened_at.map(ts),
                book.finished_at.map(ts),
                book.want_to_read,
                book.progress.map(f64::from),
                book.location,
            ],
        );
        match result {
            Ok(_) => Ok(()),
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                Err(DbError::Duplicate)
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Adds an audiobook with its files and chapters.
    pub fn insert_audiobook(&self, book: &Book, audio: &Audio) -> Result<(), DbError> {
        let tx = self.conn.unchecked_transaction()?;
        self.insert(book)?;
        self.store_audio(book.id, audio)?;
        tx.commit()?;
        Ok(())
    }

    /// Stores the files and chapters of an audiobook, replacing earlier ones.
    pub fn set_audio(&self, id: BookId, audio: &Audio) -> Result<(), DbError> {
        let tx = self.conn.unchecked_transaction()?;
        self.store_audio(id, audio)?;
        tx.commit()?;
        Ok(())
    }

    fn store_audio(&self, id: BookId, audio: &Audio) -> Result<(), DbError> {
        let id = id.0.to_string();
        self.conn
            .execute("DELETE FROM audio_tracks WHERE book_id = ?1", [&id])?;
        self.conn
            .execute("DELETE FROM audio_chapters WHERE book_id = ?1", [&id])?;
        let mut stmt = self.conn.prepare(
            "INSERT INTO audio_tracks (book_id, position, path, hash, duration_ms)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for (i, track) in (0_i64..).zip(&audio.tracks) {
            stmt.execute(params![
                id,
                i,
                track.path.to_string_lossy(),
                track.hash,
                millis(track.duration)
            ])?;
        }
        let mut stmt = self.conn.prepare(
            "INSERT INTO audio_chapters (book_id, position, title, start_ms)
             VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (i, chapter) in (0_i64..).zip(&audio.chapters) {
            stmt.execute(params![id, i, chapter.title, millis(chapter.start)])?;
        }
        Ok(())
    }

    /// The files and chapters of an audiobook; `None` if it was added before Folio
    /// could play it.
    pub fn audio(&self, id: BookId) -> Result<Option<Audio>, DbError> {
        let id = id.0.to_string();
        let mut stmt = self.conn.prepare(
            "SELECT path, hash, duration_ms FROM audio_tracks WHERE book_id = ?1 ORDER BY position",
        )?;
        let tracks: Vec<AudioTrack> = stmt
            .query_map([&id], |r| {
                Ok(AudioTrack {
                    path: PathBuf::from(r.get::<_, String>(0)?),
                    hash: r.get(1)?,
                    duration: from_millis(r.get(2)?),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        if tracks.is_empty() {
            return Ok(None);
        }
        let mut stmt = self.conn.prepare(
            "SELECT title, start_ms FROM audio_chapters WHERE book_id = ?1 ORDER BY position",
        )?;
        let chapters = stmt
            .query_map([&id], |r| {
                Ok(AudioChapter {
                    title: r.get(0)?,
                    start: from_millis(r.get(1)?),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Some(Audio { tracks, chapters }))
    }

    /// How fast an audiobook plays; 1 is normal.
    #[allow(clippy::cast_possible_truncation)] // stored from an f32
    pub fn speed(&self, id: BookId) -> Result<f32, DbError> {
        let speed: Option<f64> = self.conn.query_row(
            "SELECT speed FROM books WHERE id = ?1",
            [id.0.to_string()],
            |r| r.get(0),
        )?;
        Ok(speed.map_or(1.0, |s| s as f32))
    }

    /// Remembers how fast an audiobook plays.
    pub fn set_speed(&self, id: BookId, speed: f32) -> Result<(), DbError> {
        self.conn.execute(
            "UPDATE books SET speed = ?2 WHERE id = ?1",
            params![id.0.to_string(), f64::from(speed)],
        )?;
        Ok(())
    }

    /// Hashes of every book, for duplicate detection during import. Files that are only
    /// a part of an audiobook have [`PART`] in front of theirs.
    ///
    /// [`PART`]: crate::import::PART
    pub fn hashes(&self) -> Result<HashSet<String>, DbError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT hash FROM books UNION SELECT '{}' || t.hash FROM audio_tracks t
             JOIN books b ON b.id = t.book_id WHERE b.hash <> t.hash",
            crate::import::PART
        ))?;
        let hashes = stmt
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(hashes)
    }

    /// One book by id.
    pub fn book(&self, id: BookId) -> Result<Option<Book>, DbError> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {BOOK_COLUMNS} FROM books b WHERE b.id = ?1"),
                [id.0.to_string()],
                book_from_row,
            )
            .optional()?)
    }

    /// Books matching `filter` and the free-text `search`, in `sort` order.
    pub fn books(&self, filter: Filter, sort: Sort, search: &str) -> Result<Vec<Book>, DbError> {
        let mut sql = format!("SELECT {BOOK_COLUMNS} FROM books b");
        let mut args: Vec<String> = Vec::new();

        let condition = match filter {
            Filter::All => "1",
            Filter::WantToRead => "b.want_to_read = 1",
            Filter::Finished => "b.finished_at IS NOT NULL",
            Filter::Books => "b.kind IN ('epub', 'text')",
            Filter::Audiobooks => "b.kind = 'audiobook'",
            Filter::Pdfs => "b.kind = 'pdf'",
            Filter::Comics => "b.kind = 'comic'",
            Filter::Unread => "b.last_opened_at IS NULL AND b.finished_at IS NULL",
            Filter::Collection(id) => {
                sql.push_str(" JOIN collection_books cb ON cb.book_id = b.id");
                args.push(id.0.to_string());
                "cb.collection_id = ?1"
            }
        };
        sql.push_str(" WHERE ");
        sql.push_str(condition);

        if let Some(query) = fts_query(search) {
            args.push(query);
            let _ = write!(
                sql,
                " AND b.rowid IN (SELECT rowid FROM books_fts WHERE books_fts MATCH ?{})",
                args.len()
            );
        }

        sql.push_str(match sort {
            Sort::Recent => " ORDER BY COALESCE(b.last_opened_at, b.added_at) DESC, b.sort_title",
            Sort::Title => " ORDER BY b.sort_title, b.sort_author",
            Sort::Author => " ORDER BY b.sort_author = '', b.sort_author, b.sort_title",
        });

        let mut stmt = self.conn.prepare(&sql)?;
        let books = stmt
            .query_map(rusqlite::params_from_iter(args), book_from_row)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(books)
    }

    /// PDFs without a cover: added before Folio could read them, or locked.
    pub fn undescribed_pdfs(&self) -> Result<Vec<Book>, DbError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {BOOK_COLUMNS} FROM books b WHERE b.kind = 'pdf' AND b.cover IS NULL"
        ))?;
        let books = stmt
            .query_map([], book_from_row)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(books)
    }

    /// Stores a book's title, authors and cover.
    pub fn set_description(&self, book: &Book) -> Result<(), DbError> {
        self.conn.execute(
            "UPDATE books SET title = ?2, sort_title = ?3, authors = ?4, sort_author = ?5, cover = ?6
             WHERE id = ?1",
            params![
                book.id.0.to_string(),
                book.title,
                sort_title(&book.title),
                book.authors.join(AUTHOR_SEPARATOR),
                sort_author(&book.authors),
                book.cover.as_ref().map(|c| c.to_string_lossy().into_owned()),
            ],
        )?;
        Ok(())
    }

    /// Marks or unmarks a book as "Want to Read".
    pub fn set_want_to_read(&self, id: BookId, value: bool) -> Result<(), DbError> {
        self.conn.execute(
            "UPDATE books SET want_to_read = ?2 WHERE id = ?1",
            params![id.0.to_string(), value],
        )?;
        Ok(())
    }

    /// Marks a book finished (now) or unfinished.
    pub fn set_finished(&self, id: BookId, finished: bool) -> Result<(), DbError> {
        let at = finished.then(|| ts(OffsetDateTime::now_utc()));
        self.conn.execute(
            "UPDATE books SET finished_at = ?2, want_to_read = CASE WHEN ?2 IS NULL THEN want_to_read ELSE 0 END
             WHERE id = ?1",
            params![id.0.to_string(), at],
        )?;
        Ok(())
    }

    /// Records that a book was opened now.
    pub fn mark_opened(&self, id: BookId) -> Result<(), DbError> {
        self.conn.execute(
            "UPDATE books SET last_opened_at = ?2 WHERE id = ?1",
            params![id.0.to_string(), ts(OffsetDateTime::now_utc())],
        )?;
        Ok(())
    }

    /// Saves the reading position (an opaque locator) and progress (`0.0..=1.0`).
    pub fn set_position(&self, id: BookId, location: &str, progress: f32) -> Result<(), DbError> {
        self.conn.execute(
            "UPDATE books SET location = ?2, progress = ?3 WHERE id = ?1",
            params![
                id.0.to_string(),
                location,
                f64::from(progress.clamp(0.0, 1.0))
            ],
        )?;
        Ok(())
    }

    /// A book's annotations, oldest first.
    pub fn annotations(&self, book: BookId) -> Result<Vec<Annotation>, DbError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, color, start_at, end_at, text, anchor, note, created_at
             FROM annotations WHERE book_id = ?1 ORDER BY created_at, rowid",
        )?;
        let found = stmt
            .query_map([book.0.to_string()], |row| {
                Ok(Annotation {
                    id: AnnotationId(uuid_col(row, 0)?),
                    kind: MarkKind::parse(&row.get::<_, String>(1)?),
                    color: MarkColor::parse(&row.get::<_, String>(2)?),
                    start: row.get(3)?,
                    end: row.get(4)?,
                    text: row.get(5)?,
                    anchor: row.get(6)?,
                    note: row.get(7)?,
                    created_at: from_ts(row.get(8)?),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(found)
    }

    /// Adds an annotation, or replaces the one with the same id.
    pub fn save_annotation(&self, book: BookId, a: &Annotation) -> Result<(), DbError> {
        self.conn.execute(
            "INSERT INTO annotations
                (id, book_id, kind, color, start_at, end_at, text, anchor, note, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET kind = ?3, color = ?4, start_at = ?5, end_at = ?6,
                text = ?7, anchor = ?8, note = ?9, updated_at = ?11",
            params![
                a.id.0.to_string(),
                book.0.to_string(),
                a.kind.as_str(),
                a.color.as_str(),
                a.start,
                a.end,
                a.text,
                a.anchor,
                a.note,
                ts(a.created_at),
                ts(OffsetDateTime::now_utc()),
            ],
        )?;
        Ok(())
    }

    /// Deletes an annotation.
    pub fn delete_annotation(&self, id: AnnotationId) -> Result<(), DbError> {
        self.conn
            .execute("DELETE FROM annotations WHERE id = ?1", [id.0.to_string()])?;
        Ok(())
    }

    /// Records `seconds` of reading that ended at `now`. It continues the book's
    /// latest session when there was no break and the day has not changed.
    pub fn add_reading(
        &self,
        book: BookId,
        now: OffsetDateTime,
        seconds: u32,
    ) -> Result<(), DbError> {
        let (now, seconds) = (ts(now), i64::from(seconds));
        let continued = self.conn.execute(
            &format!(
                "UPDATE reading_sessions SET ended_at = ?2, seconds = seconds + ?3
                 WHERE id = (SELECT max(id) FROM reading_sessions)
                   AND book_id = ?1 AND ended_at BETWEEN ?2 - ?3 - 5 AND ?2
                   AND {} = {}",
                DAY.replace('?', "started_at"),
                DAY.replace('?', "?2"),
            ),
            params![book.0.to_string(), now, seconds],
        )?;
        if continued == 0 {
            self.conn.execute(
                "INSERT INTO reading_sessions (book_id, started_at, ended_at, seconds)
                 VALUES (?1, ?2 - ?3, ?2, ?3)",
                params![book.0.to_string(), now, seconds],
            )?;
        }
        Ok(())
    }

    /// Reading time today, streaks and books finished this year, as of `now`.
    pub fn reading_stats(&self, now: OffsetDateTime) -> Result<ReadingStats, DbError> {
        let now = ts(now);
        let today: i64 =
            self.conn
                .query_row(&format!("SELECT {}", DAY.replace('?', "?1")), [now], |r| {
                    r.get(0)
                })?;
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {} AS day, sum(seconds) FROM reading_sessions GROUP BY day ORDER BY day",
            DAY.replace('?', "ended_at")
        ))?;
        let days: Vec<(i64, i64)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let read: Vec<i64> = days
            .iter()
            .filter(|(_, seconds)| *seconds >= STREAK_SECONDS)
            .map(|(day, _)| *day)
            .collect();
        let (streak, longest_streak) = streaks(&read, today);
        let finished_this_year = self.conn.query_row(
            "SELECT count(*) FROM books WHERE finished_at IS NOT NULL
             AND strftime('%Y', finished_at, 'unixepoch', 'localtime')
                 = strftime('%Y', ?1, 'unixepoch', 'localtime')",
            [now],
            |r| r.get(0),
        )?;
        Ok(ReadingStats {
            today_seconds: days
                .iter()
                .find(|(day, _)| *day == today)
                .map_or(0, |(_, s)| u64::try_from(*s).unwrap_or(0)),
            streak,
            longest_streak,
            finished_this_year,
        })
    }

    /// Books opened before and not finished, most recent first.
    pub fn continue_reading(&self, limit: usize) -> Result<Vec<Book>, DbError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {BOOK_COLUMNS} FROM books b
             WHERE b.last_opened_at IS NOT NULL AND b.finished_at IS NULL
             ORDER BY b.last_opened_at DESC LIMIT ?1"
        ))?;
        let books = stmt
            .query_map([i64::try_from(limit).unwrap_or(i64::MAX)], book_from_row)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(books)
    }

    /// Removes a book from the library and returns it, so the caller can delete its files.
    pub fn remove(&self, id: BookId) -> Result<Option<Book>, DbError> {
        let book = self.book(id)?;
        self.conn
            .execute("DELETE FROM books WHERE id = ?1", [id.0.to_string()])?;
        Ok(book)
    }

    /// Every collection, oldest first.
    pub fn collections(&self) -> Result<Vec<Collection>, DbError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name, created_at FROM collections ORDER BY created_at, name")?;
        let collections = stmt
            .query_map([], |r| {
                Ok(Collection {
                    id: CollectionId(uuid_col(r, 0)?),
                    name: r.get(1)?,
                    created_at: from_ts(r.get(2)?),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(collections)
    }

    /// Creates a collection.
    pub fn create_collection(&self, name: &str) -> Result<Collection, DbError> {
        let collection = Collection {
            id: CollectionId::new(),
            name: name.trim().to_owned(),
            created_at: OffsetDateTime::now_utc(),
        };
        self.conn.execute(
            "INSERT INTO collections (id, name, created_at) VALUES (?1, ?2, ?3)",
            params![
                collection.id.0.to_string(),
                collection.name,
                ts(collection.created_at)
            ],
        )?;
        Ok(collection)
    }

    /// Renames a collection.
    pub fn rename_collection(&self, id: CollectionId, name: &str) -> Result<(), DbError> {
        self.conn.execute(
            "UPDATE collections SET name = ?2 WHERE id = ?1",
            params![id.0.to_string(), name.trim()],
        )?;
        Ok(())
    }

    /// Deletes a collection (its books stay in the library).
    pub fn delete_collection(&self, id: CollectionId) -> Result<(), DbError> {
        self.conn
            .execute("DELETE FROM collections WHERE id = ?1", [id.0.to_string()])?;
        Ok(())
    }

    /// Adds a book to the end of a collection; adding twice is a no-op.
    pub fn add_to_collection(&self, collection: CollectionId, book: BookId) -> Result<(), DbError> {
        self.conn.execute(
            "INSERT OR IGNORE INTO collection_books (collection_id, book_id, position)
             VALUES (?1, ?2, (SELECT COALESCE(MAX(position), -1) + 1 FROM collection_books WHERE collection_id = ?1))",
            params![collection.0.to_string(), book.0.to_string()],
        )?;
        Ok(())
    }

    /// Removes a book from a collection.
    pub fn remove_from_collection(
        &self,
        collection: CollectionId,
        book: BookId,
    ) -> Result<(), DbError> {
        self.conn.execute(
            "DELETE FROM collection_books WHERE collection_id = ?1 AND book_id = ?2",
            params![collection.0.to_string(), book.0.to_string()],
        )?;
        Ok(())
    }

    /// The collections a book belongs to.
    pub fn collections_of(&self, book: BookId) -> Result<HashSet<CollectionId>, DbError> {
        let mut stmt = self
            .conn
            .prepare("SELECT collection_id FROM collection_books WHERE book_id = ?1")?;
        let ids = stmt
            .query_map([book.0.to_string()], |r| Ok(CollectionId(uuid_col(r, 0)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Duration as Span;

    fn book(title: &str, author: &str, kind: Kind) -> Book {
        Book {
            id: BookId::new(),
            hash: format!("hash-{title}"),
            kind,
            title: title.into(),
            authors: if author.is_empty() {
                vec![]
            } else {
                vec![author.into()]
            },
            language: Some("en".into()),
            identifier: None,
            publisher: None,
            path: format!("/books/{title}").into(),
            managed: true,
            cover: None,
            added_at: OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap(),
            last_opened_at: None,
            finished_at: None,
            want_to_read: false,
            progress: None,
            location: None,
        }
    }

    fn titles(books: &[Book]) -> Vec<&str> {
        books.iter().map(|b| b.title.as_str()).collect()
    }

    fn sample() -> Library {
        let lib = Library::open_in_memory().unwrap();
        let mut emma = book("Emma", "Jane Austen", Kind::Epub);
        emma.added_at += Span::days(2);
        lib.insert(&emma).unwrap();
        lib.insert(&book("The Hobbit", "J. R. R. Tolkien", Kind::Audiobook))
            .unwrap();
        let mut dune = book("Dune", "Frank Herbert", Kind::Pdf);
        dune.added_at += Span::days(1);
        lib.insert(&dune).unwrap();
        lib
    }

    #[test]
    fn migrations_are_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lib.sqlite3");
        Library::open(&path)
            .unwrap()
            .insert(&book("A", "B", Kind::Epub))
            .unwrap();
        let reopened = Library::open(&path).unwrap();
        assert_eq!(
            reopened.books(Filter::All, Sort::Title, "").unwrap().len(),
            1
        );
    }

    #[test]
    fn upgrades_a_0_2_library() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lib.sqlite3");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(MIGRATIONS[0]).unwrap();
            conn.pragma_update(None, "user_version", 1).unwrap();
        }
        let lib = Library::open(&path).unwrap();
        let b = book("Old", "A", Kind::Epub);
        lib.insert(&b).unwrap();
        lib.set_position(b.id, "epub:1/2/3", 0.25).unwrap();
        let read = lib.book(b.id).unwrap().unwrap();
        assert_eq!(read.location.as_deref(), Some("epub:1/2/3"));
        assert_eq!(read.progress, Some(0.25));
    }

    #[test]
    fn upgrading_backs_the_library_up_first() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(MIGRATIONS[0]).unwrap();
            conn.execute_batch(MIGRATIONS[1]).unwrap();
            conn.pragma_update(None, "user_version", 2).unwrap();
            let old = Library { conn };
            old.insert(&book("Kept", "A", Kind::Epub)).unwrap();
        }
        let backup = dir.path().join("library.backup-2.sqlite3");
        // A leftover from an interrupted upgrade does not stop this one.
        std::fs::write(&backup, "partial").unwrap();
        let lib = Library::open(&path).unwrap();
        assert_eq!(
            titles(&lib.books(Filter::All, Sort::Title, "").unwrap()),
            ["Kept"]
        );
        assert!(lib.annotations(BookId::new()).unwrap().is_empty());
        let copy = Connection::open(&backup).unwrap();
        let version: i64 = copy
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        let title: String = copy
            .query_row("SELECT title FROM books", [], |r| r.get(0))
            .unwrap();
        assert_eq!((version, title.as_str()), (2, "Kept"));
        // Opening the current version again makes no more backups.
        drop((lib, copy));
        std::fs::remove_file(&backup).unwrap();
        Library::open(&path).unwrap();
        assert!(!backup.exists());
    }

    #[test]
    fn annotations_round_trip_and_leave_with_their_book() {
        let lib = sample();
        let id = lib.books(Filter::All, Sort::Title, "").unwrap()[0].id;
        let mut a = Annotation {
            id: AnnotationId::new(),
            kind: MarkKind::Highlight,
            color: MarkColor::Green,
            start: "epub:1/2/3".into(),
            end: "epub:1/4/5".into(),
            text: "Some text".into(),
            anchor: "Sometext".into(),
            note: String::new(),
            created_at: from_ts(1_000),
        };
        lib.save_annotation(id, &a).unwrap();
        a.note = "A thought".into();
        a.kind = MarkKind::Underline;
        lib.save_annotation(id, &a).unwrap();
        assert_eq!(lib.annotations(id).unwrap(), [a.clone()]);
        lib.delete_annotation(a.id).unwrap();
        assert!(lib.annotations(id).unwrap().is_empty());
        lib.save_annotation(id, &a).unwrap();
        lib.remove(id).unwrap();
        assert!(lib.annotations(id).unwrap().is_empty());
    }

    /// The Unix time of a local date and time, in whatever zone the test runs.
    fn local(lib: &Library, at: &str) -> OffsetDateTime {
        let secs: i64 = lib
            .conn
            .query_row("SELECT unixepoch(?1, 'utc')", [at], |r| r.get(0))
            .unwrap();
        from_ts(secs)
    }

    #[test]
    fn reading_time_follows_local_days() {
        let lib = sample();
        let books = lib.books(Filter::All, Sort::Title, "").unwrap();
        let (a, b) = (books[0].id, books[1].id);
        let sessions = || -> i64 {
            lib.conn
                .query_row("SELECT count(*) FROM reading_sessions", [], |r| r.get(0))
                .unwrap()
        };
        // Steady reading is one session, and midnight starts another.
        for at in [
            "2026-03-01 23:59:00",
            "2026-03-01 23:59:30",
            "2026-03-02 00:00:00",
        ] {
            lib.add_reading(a, local(&lib, at), 30).unwrap();
        }
        assert_eq!(sessions(), 2);
        // So do another book and a break.
        lib.add_reading(b, local(&lib, "2026-03-02 00:00:30"), 30)
            .unwrap();
        lib.add_reading(b, local(&lib, "2026-03-02 09:00:00"), 300)
            .unwrap();
        assert_eq!(sessions(), 4);

        let stats = lib
            .reading_stats(local(&lib, "2026-03-02 12:00:00"))
            .unwrap();
        assert_eq!(stats.today_seconds, 360);
        assert_eq!((stats.streak, stats.longest_streak), (2, 2));
        // Not read yet today: the streak still stands; a day later it is gone.
        let stats = lib
            .reading_stats(local(&lib, "2026-03-03 08:00:00"))
            .unwrap();
        assert_eq!((stats.today_seconds, stats.streak), (0, 2));
        let stats = lib
            .reading_stats(local(&lib, "2026-03-04 08:00:00"))
            .unwrap();
        assert_eq!((stats.streak, stats.longest_streak), (0, 2));
        // Time read stays when its book leaves the library.
        lib.remove(b).unwrap();
        let stats = lib
            .reading_stats(local(&lib, "2026-03-02 12:00:00"))
            .unwrap();
        assert_eq!(stats.today_seconds, 360);
    }

    #[test]
    fn days_survive_clock_changes() {
        // Days with a daylight-saving change are 23 or 25 hours long.
        let lib = sample();
        let id = lib.books(Filter::All, Sort::Title, "").unwrap()[0].id;
        for day in 24..=31 {
            let at = local(&lib, &format!("2026-03-{day} 12:00:00"));
            lib.add_reading(id, at, 120).unwrap();
        }
        let stats = lib
            .reading_stats(local(&lib, "2026-03-31 23:00:00"))
            .unwrap();
        assert_eq!((stats.streak, stats.longest_streak), (8, 8));
    }

    #[test]
    fn pdfs_are_described_later() {
        let lib = sample();
        let mut pdf = book("scan0042", "", Kind::Pdf);
        pdf.authors.clear();
        lib.insert(&pdf).unwrap();
        let waiting = lib.undescribed_pdfs().unwrap();
        assert!(waiting.iter().any(|b| b.id == pdf.id));
        assert!(waiting.iter().all(|b| b.kind == Kind::Pdf));
        pdf.title = "The Annual Report".into();
        pdf.authors = vec!["Ann Author".into()];
        pdf.cover = Some("/covers/r.jpg".into());
        lib.set_description(&pdf).unwrap();
        assert!(
            !lib.undescribed_pdfs()
                .unwrap()
                .iter()
                .any(|b| b.id == pdf.id)
        );
        assert_eq!(lib.book(pdf.id).unwrap().unwrap(), pdf);
        // Search finds the new title.
        let found = lib.books(Filter::All, Sort::Title, "annual").unwrap();
        assert_eq!(titles(&found), ["The Annual Report"]);
    }

    #[test]
    fn streaks_count_consecutive_days() {
        assert_eq!(streaks(&[], 10), (0, 0));
        assert_eq!(streaks(&[10], 10), (1, 1));
        assert_eq!(streaks(&[1, 2, 3, 7, 8], 9), (2, 3));
        assert_eq!(streaks(&[1, 2, 3, 7], 9), (0, 3));
        // A clock set back never counts days that have not come yet.
        assert_eq!(streaks(&[9, 10, 11], 10), (2, 2));
    }

    #[test]
    fn counts_books_finished_this_year() {
        let lib = sample();
        let id = lib.books(Filter::All, Sort::Title, "").unwrap()[0].id;
        lib.set_finished(id, true).unwrap();
        let now = OffsetDateTime::now_utc();
        assert_eq!(lib.reading_stats(now).unwrap().finished_this_year, 1);
        let later = now + time::Duration::days(400);
        assert_eq!(lib.reading_stats(later).unwrap().finished_this_year, 0);
    }

    #[test]
    fn continue_reading_lists_opened_unfinished_books() {
        let lib = sample();
        let all = lib.books(Filter::All, Sort::Title, "").unwrap();
        let (dune, emma) = (all[0].id, all[1].id);
        assert!(lib.continue_reading(5).unwrap().is_empty());
        lib.mark_opened(dune).unwrap();
        lib.mark_opened(emma).unwrap();
        assert_eq!(lib.continue_reading(5).unwrap().len(), 2);
        lib.set_finished(dune, true).unwrap();
        assert_eq!(titles(&lib.continue_reading(5).unwrap()), ["Emma"]);
        assert!(lib.book(emma).unwrap().unwrap().last_opened_at.is_some());
    }

    #[test]
    fn round_trips_a_book() {
        let lib = Library::open_in_memory().unwrap();
        let mut b = book("Middlemarch", "George Eliot", Kind::Epub);
        b.authors.push("Editor Person".into());
        b.cover = Some("/covers/x.jpg".into());
        b.location = Some("epub:0/0/0".into());
        b.progress = Some(0.5);
        lib.insert(&b).unwrap();
        assert_eq!(lib.book(b.id).unwrap().unwrap(), b);
    }

    #[test]
    fn rejects_duplicates() {
        let lib = Library::open_in_memory().unwrap();
        let a = book("Same", "X", Kind::Epub);
        lib.insert(&a).unwrap();
        let mut b = book("Same", "Y", Kind::Epub);
        b.hash.clone_from(&a.hash);
        assert!(matches!(lib.insert(&b), Err(DbError::Duplicate)));
        assert!(lib.hashes().unwrap().contains(&a.hash));
    }

    #[test]
    fn sorts() {
        let lib = sample();
        assert_eq!(
            titles(&lib.books(Filter::All, Sort::Recent, "").unwrap()),
            ["Emma", "Dune", "The Hobbit"]
        );
        assert_eq!(
            titles(&lib.books(Filter::All, Sort::Title, "").unwrap()),
            ["Dune", "Emma", "The Hobbit"]
        );
        assert_eq!(
            titles(&lib.books(Filter::All, Sort::Author, "").unwrap()),
            ["Emma", "Dune", "The Hobbit"]
        );
    }

    #[test]
    fn filters_by_kind_and_state() {
        let lib = sample();
        assert_eq!(
            titles(&lib.books(Filter::Books, Sort::Title, "").unwrap()),
            ["Emma"]
        );
        assert_eq!(
            titles(&lib.books(Filter::Audiobooks, Sort::Title, "").unwrap()),
            ["The Hobbit"]
        );
        assert_eq!(
            titles(&lib.books(Filter::Pdfs, Sort::Title, "").unwrap()),
            ["Dune"]
        );

        let emma = lib.books(Filter::Books, Sort::Title, "").unwrap()[0].id;
        lib.set_want_to_read(emma, true).unwrap();
        assert_eq!(
            titles(&lib.books(Filter::WantToRead, Sort::Title, "").unwrap()),
            ["Emma"]
        );

        lib.set_finished(emma, true).unwrap();
        assert_eq!(
            titles(&lib.books(Filter::Finished, Sort::Title, "").unwrap()),
            ["Emma"]
        );
        assert!(
            lib.books(Filter::WantToRead, Sort::Title, "")
                .unwrap()
                .is_empty()
        );
        assert_eq!(lib.books(Filter::Unread, Sort::Title, "").unwrap().len(), 2);

        lib.set_finished(emma, false).unwrap();
        assert!(
            lib.books(Filter::Finished, Sort::Title, "")
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn searches_titles_and_authors_by_prefix() {
        let lib = sample();
        assert_eq!(
            titles(&lib.books(Filter::All, Sort::Title, "hob").unwrap()),
            ["The Hobbit"]
        );
        assert_eq!(
            titles(&lib.books(Filter::All, Sort::Title, "austen").unwrap()),
            ["Emma"]
        );
        assert_eq!(
            titles(&lib.books(Filter::All, Sort::Title, "frank dune").unwrap()),
            ["Dune"]
        );
        assert!(
            lib.books(Filter::All, Sort::Title, "zzz")
                .unwrap()
                .is_empty()
        );
        // FTS syntax characters are treated literally.
        assert!(
            lib.books(Filter::All, Sort::Title, "\"(*")
                .unwrap()
                .is_empty()
        );
        assert!(
            lib.books(Filter::Pdfs, Sort::Title, "emma")
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn removal_updates_search_index() {
        let lib = sample();
        let dune = lib.books(Filter::Pdfs, Sort::Title, "").unwrap()[0].clone();
        assert_eq!(lib.remove(dune.id).unwrap(), Some(dune));
        assert!(
            lib.books(Filter::All, Sort::Title, "dune")
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn collections_lifecycle() {
        let lib = sample();
        let shelf = lib.create_collection("  Classics ").unwrap();
        assert_eq!(shelf.name, "Classics");

        let all = lib.books(Filter::All, Sort::Title, "").unwrap();
        lib.add_to_collection(shelf.id, all[1].id).unwrap();
        lib.add_to_collection(shelf.id, all[1].id).unwrap();
        lib.add_to_collection(shelf.id, all[0].id).unwrap();
        assert_eq!(
            titles(
                &lib.books(Filter::Collection(shelf.id), Sort::Title, "")
                    .unwrap()
            ),
            ["Dune", "Emma"]
        );
        assert!(lib.collections_of(all[1].id).unwrap().contains(&shelf.id));

        lib.remove_from_collection(shelf.id, all[0].id).unwrap();
        lib.rename_collection(shelf.id, "Favourites").unwrap();
        assert_eq!(lib.collections().unwrap()[0].name, "Favourites");

        lib.remove(all[1].id).unwrap();
        assert!(
            lib.books(Filter::Collection(shelf.id), Sort::Title, "")
                .unwrap()
                .is_empty()
        );

        lib.delete_collection(shelf.id).unwrap();
        assert!(lib.collections().unwrap().is_empty());
        assert_eq!(lib.books(Filter::All, Sort::Title, "").unwrap().len(), 2);
    }

    #[test]
    fn audiobooks_keep_files_chapters_and_speed() {
        let lib = Library::open_in_memory().unwrap();
        let book = book("Long Walk", "Ann", Kind::Audiobook);
        let track = |n: u64| AudioTrack {
            path: format!("/books/{n}.mp3").into(),
            hash: format!("part{n}"),
            duration: Duration::from_millis(60_000 + n),
        };
        let chapter = |title: &str, start| AudioChapter {
            title: title.into(),
            start: Duration::from_millis(start),
        };
        let audio = Audio {
            tracks: vec![track(1), track(2)],
            chapters: vec![chapter("One", 0), chapter("Two", 60_001)],
        };
        lib.insert_audiobook(&book, &audio).unwrap();
        assert_eq!(lib.audio(book.id).unwrap().as_ref(), Some(&audio));
        assert_eq!(audio.duration(), Duration::from_millis(120_003));
        assert_eq!(audio.chapter_at(Duration::from_secs(60)), 0);
        assert_eq!(audio.chapter_at(Duration::from_millis(60_001)), 1);
        assert_eq!(audio.chapter_end(0), Duration::from_millis(60_001));
        assert_eq!(audio.chapter_end(1), audio.duration());
        assert!(matches!(
            lib.insert_audiobook(&book, &audio),
            Err(DbError::Duplicate)
        ));

        assert!((lib.speed(book.id).unwrap() - 1.0).abs() < 1e-6);
        lib.set_speed(book.id, 1.75).unwrap();
        assert!((lib.speed(book.id).unwrap() - 1.75).abs() < 1e-6);
        assert!(lib.hashes().unwrap().contains("part:part2"));

        lib.remove(book.id).unwrap();
        assert_eq!(lib.audio(book.id).unwrap(), None);
        assert!(lib.hashes().unwrap().is_empty());
    }
}
