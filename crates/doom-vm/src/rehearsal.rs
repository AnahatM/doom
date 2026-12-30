//! Tries the statements of a program against the tables of a database, without changing or reading any
//! of its data (SPEC.md section 13.5). It finds a wrong name of a column before the first visitor does.

use crate::db::Db;
use crate::doom::Res;
use std::path::Path;

/// A statement in the source of a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tried {
    pub sql: String,
    /// The number of fields that each row must fill, if the query is typed.
    pub fields: Option<usize>,
}

/// What a rehearsal found.
#[derive(Debug, Default)]
pub struct Rehearsed {
    /// Statements that do not fit the tables, by their position, and why.
    pub wrong: Vec<(usize, String)>,
    /// Tables that number their records.
    pub numbered: Vec<String>,
}

/// Why statements do not fit the database at `path`, by their position. The work is done in an empty
/// database in memory, which gets the same tables and then those that the program makes itself.
pub fn rehearse(path: Option<&Path>, statements: &[Tried]) -> Result<Rehearsed, String> {
    let copy = || -> Res<(Db, Vec<String>)> {
        let copy = Db::open(None)?;
        // Opening the file would create it.
        let made = match path.filter(|p| p.exists()) {
            Some(path) => Db::read_only(path)?.schema()?,
            None => Vec::new(),
        };
        Ok((copy, made))
    };
    let (db, made) = copy().map_err(|d| d.msg.to_string())?;
    let own = statements.iter().map(|s| s.sql.as_str()).filter(|sql| makes_tables(sql));
    let mut waiting: Vec<&str> = made.iter().map(String::as_str).chain(own).collect();
    // An index or a view can stand before its table. What is there already fails, and that is fine.
    loop {
        let before = waiting.len();
        waiting.retain(|sql| db.make(sql).is_err());
        if waiting.len() == before {
            break;
        }
    }
    let wrong = |(at, s): (usize, &Tried)| {
        // It was carried out above, or it finds its table there already.
        let there = |why: &str| {
            makes_tables(&s.sql) && (why.contains("already exists") || why.contains("duplicate column"))
        };
        db.fits(&s.sql, s.fields).err().filter(|why| !there(why)).map(|why| (at, why))
    };
    let numbered = db.numbered_tables().map_err(|d| d.msg.to_string())?;
    Ok(Rehearsed { wrong: statements.iter().enumerate().filter_map(wrong).collect(), numbered })
}

fn makes_tables(sql: &str) -> bool {
    let word = sql.split_whitespace().next().unwrap_or_default();
    ["create", "alter"].iter().any(|w| word.eq_ignore_ascii_case(w))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn tried(path: Option<&Path>, all: &[(&str, Option<usize>)]) -> Vec<(usize, String)> {
        let all: Vec<_> =
            all.iter().map(|(sql, fields)| Tried { sql: sql.to_string(), fields: *fields }).collect();
        rehearse(path, &all).unwrap().wrong
    }

    #[test]
    fn statements_fit_the_tables_that_are_there_or_will_be() {
        let found = tried(
            None,
            &[
                ("SELECT name FROM people WHERE name = ?", Some(1)),
                ("CREATE INDEX i ON people (name)", None),
                ("CREATE TABLE IF NOT EXISTS people (name TEXT)", None),
                ("ALTER TABLE people ADD COLUMN age INTEGER", None),
                ("SELECT nmae FROM people", Some(1)),
                ("SELECT name, age FROM people", Some(3)),
                ("INSERT INTO peple VALUES (?, ?)", None),
                ("ATTACH 'other.db' AS other", None),
                ("SELEC 1", None),
            ],
        );
        assert_eq!(found.iter().map(|(at, _)| *at).collect::<Vec<_>>(), [4, 5, 6, 7, 8], "{found:?}");
        assert!(found.iter().any(|(_, why)| why.contains("no such column: nmae")), "{found:?}");
    }

    #[test]
    fn tables_that_number_their_records_are_named() {
        let tables = [
            "CREATE TABLE a (id INTEGER PRIMARY KEY)",
            "CREATE TABLE b (x INT, y TEXT, PRIMARY KEY (x))",
            "CREATE TABLE c (id TEXT PRIMARY KEY, n INTEGER)",
            "CREATE TABLE d (x INTEGER, y INTEGER, PRIMARY KEY (x, y))",
            "CREATE TABLE e (n INTEGER)",
            "CREATE VIEW f AS SELECT id FROM a",
        ];
        let all: Vec<_> = tables.iter().map(|sql| Tried { sql: sql.to_string(), fields: None }).collect();
        let found = rehearse(None, &all).unwrap();
        assert_eq!((found.numbered, found.wrong), (vec!["a".to_string(), "b".into()], vec![]));
    }

    #[test]
    fn a_rehearsal_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("doom-rehearsal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.db");
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE t (a TEXT); INSERT INTO t VALUES ('x'); CREATE VIEW v AS SELECT a FROM t;",
        )
        .unwrap();
        drop(conn);
        let before = std::fs::read(&path).unwrap();
        let found = tried(
            Some(&path),
            &[
                ("CREATE TABLE t (b TEXT)", None),
                ("CREATE TABLE u (b TEXT)", None),
                ("SELECT a FROM v", Some(1)),
                ("DELETE FROM t", None),
                ("SELECT b FROM t", Some(1)),
            ],
        );
        assert_eq!(found.iter().map(|(at, _)| *at).collect::<Vec<_>>(), [4], "{found:?}");
        assert_eq!(std::fs::read(&path).unwrap(), before);
        // Not even a mistake here could change it.
        let read_only = Db::read_only(&path).unwrap();
        assert!(read_only.make("CREATE TABLE more (a TEXT)").unwrap_err().contains("readonly"));
        drop(read_only);
        assert!(Db::read_only(&dir.join("other.db")).is_err() && !dir.join("other.db").exists());
        // A database that is not there yet is not made.
        assert!(tried(Some(&dir.join("new.db")), &[("SELECT 1", None)]).is_empty());
        assert!(!dir.join("new.db").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
