//! The SQLite-backed library.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, Row, params};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::model::{
    Book, BookId, Collection, CollectionId, Filter, Kind, Sort, sort_author, sort_title,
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

/// The Folio library database.
#[derive(Debug)]
pub struct Library {
    conn: Connection,
}

impl Library {
    /// Opens (creating and migrating if needed) the library at `path`.
    pub fn open(path: &Path) -> Result<Self, DbError> {
        Self::init(Connection::open(path)?)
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

    /// Hashes of every book, for duplicate detection during import.
    pub fn hashes(&self) -> Result<HashSet<String>, DbError> {
        let mut stmt = self.conn.prepare("SELECT hash FROM books")?;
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
            Filter::Books => "b.kind = 'epub'",
            Filter::Audiobooks => "b.kind = 'audiobook'",
            Filter::Pdfs => "b.kind = 'pdf'",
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
    use time::Duration;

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
        emma.added_at += Duration::days(2);
        lib.insert(&emma).unwrap();
        lib.insert(&book("The Hobbit", "J. R. R. Tolkien", Kind::Audiobook))
            .unwrap();
        let mut dune = book("Dune", "Frank Herbert", Kind::Pdf);
        dune.added_at += Duration::days(1);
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
}
