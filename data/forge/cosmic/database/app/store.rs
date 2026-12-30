//! Everything the app keeps, in a small database: fast with a hundred
//! thousand entries, where one saved file would be slow.

use rusqlite::{Connection, Result, params};

// <part>
pub struct Store(Connection);

#[derive(Debug, Clone, PartialEq)]
pub struct Book {
    pub id: i64,
    pub title: String,
    pub writer: String,
    pub read: bool,
}

/// One step per version, oldest first. Never change one that was released:
/// add another at the end, so nothing saved is lost.
const STEPS: [&str; 2] = [
    "CREATE TABLE book (id INTEGER PRIMARY KEY, title TEXT NOT NULL, writer TEXT NOT NULL);
     CREATE INDEX by_title ON book (title COLLATE NOCASE);",
    "ALTER TABLE book ADD COLUMN read INTEGER NOT NULL DEFAULT 0;",
];

impl Store {
    pub fn open(file: &std::path::Path) -> Result<Store> {
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let db = Connection::open(file)?;
        let done: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        for (i, step) in STEPS.iter().enumerate().skip(done as usize) {
            db.execute_batch(&format!("BEGIN; {step} PRAGMA user_version = {}; COMMIT;", i + 1))?;
        }
        Ok(Store(db))
    }

    /// At most `most` books with these words in the title or writer.
    pub fn find(&self, words: &str, most: usize) -> Result<Vec<Book>> {
        // % and _ mean something in LIKE; the person means the letters.
        let like = format!("%{}%", words.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let mut q = self.0.prepare_cached("SELECT id, title, writer, read FROM book WHERE title LIKE ?1 ESCAPE '\\' OR writer LIKE ?1 ESCAPE '\\' ORDER BY title COLLATE NOCASE LIMIT ?2")?;
        q.query_map(params![like, most as i64], |r| Ok(Book { id: r.get(0)?, title: r.get(1)?, writer: r.get(2)?, read: r.get(3)? }))?.collect()
    }

    pub fn count(&self) -> Result<i64> {
        self.0.query_row("SELECT count(*) FROM book", [], |r| r.get(0))
    }

    pub fn add(&self, title: &str, writer: &str) -> Result<i64> {
        self.0.execute("INSERT INTO book (title, writer) VALUES (?1, ?2)", params![title, writer])?;
        Ok(self.0.last_insert_rowid())
    }

    /// Many at once: all of them or none, and a hundred times faster.
    #[allow(dead_code)] // for an app that brings in a file
    pub fn add_all(&mut self, books: &[(String, String)]) -> Result<()> {
        let all = self.0.transaction()?;
        for (title, writer) in books {
            all.prepare_cached("INSERT INTO book (title, writer) VALUES (?1, ?2)")?.execute(params![title, writer])?;
        }
        all.commit()
    }

    pub fn set_read(&self, id: i64, read: bool) -> Result<()> {
        self.0.execute("UPDATE book SET read = ?2 WHERE id = ?1", params![id, read]).map(drop)
    }

    pub fn remove(&self, id: i64) -> Result<()> {
        self.0.execute("DELETE FROM book WHERE id = ?1", [id]).map(drop)
    }
}
// </part>

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_was_added() {
        let mut s = Store::open(std::path::Path::new(":memory:")).unwrap();
        let id = s.add("Emma", "Austen").unwrap();
        s.add_all(&[("100% Me".into(), "Bo".into()), ("dune".into(), "Herbert".into())]).unwrap();
        s.set_read(id, true).unwrap();
        assert_eq!(s.find("", 9).unwrap().iter().map(|b| b.title.as_str()).collect::<Vec<_>>(), ["100% Me", "dune", "Emma"]);
        assert_eq!(s.find("%", 9).unwrap().len(), 1);
        assert!(s.find("aust", 9).unwrap()[0].read);
        s.remove(id).unwrap();
        assert_eq!(s.count().unwrap(), 2);
    }
}
