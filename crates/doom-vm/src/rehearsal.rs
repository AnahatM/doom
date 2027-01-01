//! Tries the statements of a program on tables without any data (SPEC.md sections 6.10 and 13.5), so that a
//! wrong name of a column is found before the first visitor finds it. The database is in memory and is
//! opened as for a program, so what would be refused there is refused here.

use crate::db::{refused, Db};
use doom_code::migration::names_reserved;
use doom_code::sql::names;
use rusqlite::Error;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

/// Tables without data.
pub struct Tables {
    db: Db,
    /// When it is too late to go on.
    until: Option<Instant>,
}

/// A statement of a program.
#[derive(Debug, Clone, Copy)]
pub struct Asked<'s> {
    pub sql: &'s str,
    /// How many values the program gives.
    pub values: usize,
    /// Whether it stands in `db.query`.
    pub reads: bool,
}

/// Why a statement cannot be carried out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wrong {
    /// What the engine says, and the byte of the statement that it is about.
    No(String, Option<usize>),
    /// The engine did not come to an end within the budget, so nothing is known.
    Slow,
}

/// A column of a table or view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub table: String,
    pub name: String,
    /// The type as the table declares it.
    pub kind: String,
    /// Whether the table refuses NULL here, or the column is a key, in which nobody expects NULL.
    pub filled: bool,
    /// Whether it gets a value of its own if a statement gives none.
    pub default: bool,
}

/// A column of a result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    /// The table and column that it comes from, if it is not calculated.
    pub from: Option<(String, String)>,
    /// The type as the table declares it.
    pub kind: String,
    /// Whether the table itself refuses NULL here.
    pub filled: bool,
}

impl Tables {
    /// An empty database. All that is asked of it together costs at most `fuel`, and does not begin after `time`.
    pub fn new(fuel: u64, time: Option<Duration>) -> Result<Tables, String> {
        let db = Db::open(None).map_err(|d| d.msg.to_string())?;
        db.refuel(fuel);
        Ok(Tables { db, until: time.map(|time| Instant::now() + time) })
    }

    /// Makes the table of the runtime that a program with migrations has.
    pub fn recorded(&self) -> Result<(), String> {
        let left = self.db.left();
        let made = self.db.recorder().map_err(|d| d.msg.to_string());
        self.db.refuel(left);
        made
    }

    fn late(&self) -> bool {
        self.db.exhausted() || self.until.is_some_and(|until| Instant::now() > until)
    }

    /// Makes the tables that the database at `path` has. Nothing in that file is changed.
    pub fn copy(&self, path: &Path) -> Result<(), String> {
        let made = Db::read_only(path).and_then(|db| db.schema()).map_err(|d| d.msg.to_string())?;
        // What another version of the engine made may not work here, and then its statements say so.
        self.make_all(made.iter().map(String::as_str));
        Ok(())
    }

    /// Makes tables in any order: an index or a view can stand before its table. Gives what cannot be made, and
    /// why.
    pub fn make_all<'s>(&self, statements: impl Iterator<Item = &'s str>) -> HashMap<&'s str, Wrong> {
        let mut waiting: Vec<&str> = statements.collect();
        loop {
            let (before, mut left) = (waiting.len(), HashMap::new());
            waiting.retain(|sql| self.make(sql).map_err(|why| left.insert(*sql, why)).is_err());
            if waiting.len() == before || self.late() {
                return left;
            }
        }
    }

    /// Carries out a statement without values.
    pub fn make(&self, sql: &str) -> Result<(), Wrong> {
        if self.late() {
            return Err(Wrong::Slow);
        }
        self.db.attempt(sql, |s| s.raw_execute()).map(drop).map_err(|e| self.why(e))
    }

    /// The columns that a statement gives. It is only prepared.
    pub fn look(&self, asked: Asked) -> Result<Vec<Seen>, Wrong> {
        let Asked { sql, values, reads } = asked;
        if self.late() {
            return Err(Wrong::Slow);
        }
        if names(sql).first().is_some_and(|word| word == "vacuum") {
            return Err(Wrong::No(
                "no program may use VACUUM; doom db backup copies a database".into(),
                None,
            ));
        }
        let text = |c: &std::ffi::CStr| c.to_string_lossy().into_owned();
        let looked = self.db.attempt(sql, |s| {
            let refuse = |why: String| Err(refused(&why));
            if s.parameter_count() != values {
                return refuse("a value stands in a hole, as {name}, and not as ? or :name".into());
            }
            if reads && !s.readonly() {
                return refuse("db.query only reads; use db.exec to change data".into());
            }
            let one = |i| {
                Ok(match s.column_metadata(i)? {
                    Some((_, table, name, kind, _, filled, ..)) => Seen {
                        from: Some((text(table), text(name))),
                        kind: kind.map(|k| text(&k)).unwrap_or_default(),
                        filled,
                    },
                    None => Seen { from: None, kind: String::new(), filled: false },
                })
            };
            (0..s.column_count()).map(one).collect()
        });
        looked.map_err(|e| self.why(e))
    }

    fn why(&self, e: Error) -> Wrong {
        match e {
            _ if self.late() => Wrong::Slow,
            Error::SqlInputError { msg, offset, .. } => Wrong::No(msg, usize::try_from(offset).ok()),
            Error::SqliteFailure(_, Some(msg)) => Wrong::No(msg, None),
            e => Wrong::No(e.to_string(), None),
        }
    }

    /// Whether a statement on a virtual table does what no program may do. Only the engine finds that out, while it
    /// carries the statement out.
    pub fn forbidden(&self, sql: &str) -> bool {
        self.db.forbidden(sql)
    }

    /// The virtual tables, and the tables with triggers for them.
    pub fn virtual_tables(&self) -> HashSet<String> {
        self.db.virtual_tables().unwrap_or_default()
    }

    /// Each column of each table and view of the program.
    pub fn all(&self) -> Vec<Column> {
        let mut all = self.db.columns().unwrap_or_default();
        all.retain(|c| !names_reserved(&c.table));
        all
    }

    /// The tables that number their records.
    pub fn numbered(&self) -> Result<Vec<String>, String> {
        self.db.numbered_tables().map_err(|d| d.msg.to_string())
    }
}

/// Whether the table has any row in the database at `path`.
pub fn holds_rows(path: &Path, table: &str) -> bool {
    Db::read_only(path).and_then(|db| db.holds_rows(table)).unwrap_or(false)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn tables(all: &[&str]) -> Tables {
        let tables = Tables::new(1_000_000, None).unwrap();
        tables.make_all(all.iter().copied());
        tables
    }

    /// Looks at a statement for which the program gives as many values as it asks for.
    fn look(t: &Tables, sql: &str) -> Result<Vec<Seen>, Wrong> {
        t.look(Asked { sql, values: sql.matches('?').count(), reads: false })
    }

    fn no(found: Result<impl std::fmt::Debug, Wrong>) -> String {
        match found {
            Err(Wrong::No(why, _)) => why,
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn statements_fit_the_tables() {
        let t = tables(&[
            "CREATE INDEX i ON people (name)",
            "CREATE TABLE IF NOT EXISTS people (name TEXT)",
            "ALTER TABLE people ADD COLUMN age INTEGER NOT NULL DEFAULT 0",
            "CREATE VIEW grown AS SELECT name FROM people WHERE age > 17",
        ]);
        let from = |table: &str, name: &str| Some((table.to_string(), name.to_string()));
        assert_eq!(
            look(&t, "SELECT p.name, age, age + 1 FROM people p WHERE name = ?").unwrap(),
            [
                Seen { from: from("people", "name"), kind: "TEXT".into(), filled: false },
                Seen { from: from("people", "age"), kind: "INTEGER".into(), filled: true },
                Seen { from: None, kind: String::new(), filled: false },
            ]
        );
        assert_eq!(look(&t, "SELECT name FROM grown").unwrap().len(), 1);
        assert_eq!(look(&t, "INSERT INTO people (name) VALUES (?)").unwrap(), []);
        assert_eq!(
            look(&t, "SELECT nmae FROM people"),
            Err(Wrong::No("no such column: nmae".into(), Some(7)))
        );
        assert!(no(look(&t, "INSERT INTO peple VALUES (?, ?)")).contains("no such table: peple"));
        assert!(no(look(&t, "SELEC 1")).contains("syntax error"));
        for refused in
            ["ATTACH 'other.db' AS other", "BEGIN", "PRAGMA user_version", "SELECT * FROM _doom_migrations"]
        {
            assert!(look(&t, refused).is_err(), "{refused}");
        }
        assert!(no(look(&t, "SELECT 1; SELECT 2")).contains("exactly one"));
        let all: Vec<_> = t.all().into_iter().map(|c| (c.table, c.name, c.filled, c.default)).collect();
        let column = |table: &str, name: &str, sure| (table.to_string(), name.to_string(), sure, sure);
        assert_eq!(
            all,
            [column("grown", "name", false), column("people", "name", false), column("people", "age", true)]
        );
    }

    #[test]
    fn a_slow_statement_ends_soon() {
        let start = std::time::Instant::now();
        let endless =
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT max(i) AS m FROM n";
        let t = Tables::new(200_000, None).unwrap();
        assert_eq!(t.make(&format!("CREATE TABLE t AS {endless}")), Err(Wrong::Slow));
        assert_eq!(look(&t, "SELECT 1"), Err(Wrong::Slow));
        // Views that hold views have a number of parts that doubles with each.
        let t = Tables::new(200_000, None).unwrap();
        t.make("CREATE TABLE v0 (a TEXT)").unwrap();
        for i in 0..40 {
            let _ = t.make(&format!("CREATE VIEW v{} AS SELECT x.a FROM v{i} x, v{i} y", i + 1));
        }
        assert!(look(&t, "SELECT a FROM v40").is_err());
        let t = Tables::new(200_000, None).unwrap();
        t.make("CREATE TABLE t (a TEXT, b TEXT)").unwrap();
        let from: Vec<String> = (0..64).map(|i| format!("t t{i}")).collect();
        let on: Vec<String> = (1..64).map(|i| format!("t{i}.a = t{}.b", i - 1)).collect();
        let _ = look(&t, &format!("SELECT t0.a FROM {} WHERE {}", from.join(", "), on.join(" OR ")));
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }

    #[test]
    fn tables_that_number_their_records_are_named() {
        let t = tables(&[
            "CREATE TABLE a (id INTEGER PRIMARY KEY)",
            "CREATE TABLE b (x INT, y TEXT, PRIMARY KEY (x))",
            "CREATE TABLE c (id TEXT PRIMARY KEY, n INTEGER)",
            "CREATE TABLE d (x INTEGER, y INTEGER, PRIMARY KEY (x, y))",
            "CREATE TABLE e (n INTEGER)",
            "CREATE VIEW f AS SELECT id FROM a",
        ]);
        assert_eq!(t.numbered().unwrap(), ["a", "b"]);
    }

    #[test]
    fn a_rehearsal_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("doom-rehearsal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.db");
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE t (a TEXT); INSERT INTO t VALUES ('x'); CREATE VIEW v AS SELECT a FROM t;
             CREATE TABLE \"empty one\" (a TEXT);",
        )
        .unwrap();
        drop(conn);
        let before = std::fs::read(&path).unwrap();
        let t = Tables::new(1_000_000, None).unwrap();
        t.copy(&path).unwrap();
        assert!(no(t.make("CREATE TABLE t (b TEXT)")).contains("already exists"));
        t.make("CREATE TABLE u (b TEXT)").unwrap();
        assert_eq!(look(&t, "SELECT a FROM v").unwrap().len(), 1);
        look(&t, "DELETE FROM t").unwrap();
        assert!(look(&t, "SELECT b FROM t").is_err());
        assert!(
            holds_rows(&path, "T") && !holds_rows(&path, "empty one") && !holds_rows(&path, "none\"; --")
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
        // Not even a mistake here could change it.
        assert!(Db::read_only(&path)
            .unwrap()
            .attempt("CREATE TABLE more (a TEXT)", |s| s.raw_execute())
            .is_err());
        let other = dir.join("other.db");
        assert!(t.copy(&other).is_err() && !other.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn nothing_is_begun_when_the_time_is_over() {
        let t = Tables::new(1_000_000, Some(Duration::ZERO)).unwrap();
        std::thread::sleep(Duration::from_millis(2));
        assert_eq!(t.make("CREATE TABLE a (b TEXT)"), Err(Wrong::Slow));
        assert_eq!(look(&t, "SELECT 1"), Err(Wrong::Slow));
        assert_eq!(t.make_all(["CREATE TABLE a (b TEXT)"].into_iter()).len(), 1);
        // The same without fuel, before anything is read.
        let t = Tables::new(0, None).unwrap();
        assert_eq!(t.make("CREATE TABLE a (b TEXT)"), Err(Wrong::Slow));
        assert!(t.db.attempt("SELECT 1", |_| Ok(())).is_err());
    }

    #[test]
    fn a_statement_is_paid_and_read_to_its_end() {
        let t = tables(&["CREATE TABLE a (b TEXT)"]);
        let before = t.db.left();
        assert!(look(&t, &format!("SELECT b FROM a WHERE b IN ({})", vec!["1"; 5_000].join(", "))).is_ok());
        assert!(before - t.db.left() > 5_000, "{}", before - t.db.left());
        assert!(no(look(&t, "SELECT 1\0 and more")).contains("exactly one"));
        assert!(no(t.make("CREATE TABLE _doom_a (b TEXT)")).contains("belongs to the runtime"));
    }
}
