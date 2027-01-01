use super::*;
use std::path::{Path, PathBuf};
use std::sync::Barrier;

fn made(all: &[(&str, &[&str])]) -> Vec<Migration> {
    let one = |(name, statements): &(&str, &[&str])| Migration {
        name: name.to_string(),
        statements: statements.iter().map(|s| s.to_string()).collect(),
    };
    all.iter().map(one).collect()
}

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("doom-migrations-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    fn db(&self) -> PathBuf {
        self.0.join("app.db")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Which migrations ran now, or the code and what it was about.
fn bring(path: &Path, wanted: &[Migration]) -> Result<Vec<String>, (&'static str, String)> {
    let db = Db::open(Some(path)).unwrap();
    let mut ran = Vec::new();
    let done = bring_up(&db, wanted, |name| {
        ran.push(name.to_string());
        Ok(())
    });
    done.map(|()| ran).map_err(|(d, about)| (d.code, about))
}

fn asks(path: &Path, sql: &str) -> String {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.query_row(sql, [], |row| row.get::<_, rusqlite::types::Value>(0))
        .map_or_else(|e| e.to_string(), |v| format!("{v:?}"))
}

const FIRST: (&str, &[&str]) =
    ("001 a", &["CREATE TABLE a (b TEXT NOT NULL)", "INSERT INTO a (b) VALUES ('x')"]);
const SECOND: (&str, &[&str]) = ("002 c", &["ALTER TABLE a ADD COLUMN c INTEGER NOT NULL DEFAULT 7"]);

#[test]
fn each_runs_once_and_in_order() {
    let dir = Dir::new("once");
    let path = dir.db();
    assert_eq!(bring(&path, &made(&[FIRST])).unwrap(), ["001 a"]);
    assert_eq!(bring(&path, &made(&[FIRST])).unwrap(), Vec::<String>::new());
    assert_eq!(bring(&path, &made(&[FIRST, SECOND])).unwrap(), ["002 c"]);
    assert_eq!(asks(&path, "SELECT c FROM a"), "Integer(7)");
    assert_eq!(asks(&path, "SELECT count(*) FROM a"), "Integer(1)");
    let names: Vec<_> = crate::migrated(&path).unwrap().into_iter().map(|r| r.name).collect();
    assert_eq!(names, ["001 a", "002 c"]);
    // No version of Doom takes the record for a table that numbers its records.
    assert!(Db::open(Some(&path)).unwrap().numbered_tables().unwrap().is_empty());
}

#[test]
fn what_ran_stays_as_it_is() {
    let dir = Dir::new("stays");
    let path = dir.db();
    bring(&path, &made(&[FIRST, SECOND])).unwrap();
    let before = std::fs::read(&path).unwrap();
    let other: (&str, &[&str]) = ("001 a", &["CREATE TABLE a (b TEXT)"]);
    let third: (&str, &[&str]) = ("003 d", &["CREATE TABLE d (e TEXT)"]);
    let split: (&str, &[&str]) =
        ("001 a", &["CREATE TABLE a (b TEXT NOT NULL)INSERT INTO a (b) VALUES ('x')"]);
    for (wanted, about) in [
        (vec![other, SECOND, third], "001 a"),
        (vec![split, SECOND], "001 a"),
        (vec![FIRST], "002 c"),
        (vec![SECOND], "001 a"),
        (vec![SECOND, FIRST], "001 a"),
        (vec![third, FIRST, SECOND], "001 a"),
        (vec![FIRST, third, SECOND], "002 c"),
        (vec![FIRST, third], "002 c"),
    ] {
        let stopped = bring(&path, &made(&wanted)).unwrap_err();
        assert_eq!(stopped, ("R046", format!("migration \"{about}\"")), "{wanted:?}");
    }
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn all_of_a_migration_or_nothing() {
    let dir = Dir::new("nothing");
    let path = dir.db();
    let endless =
        "INSERT INTO d WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT max(i) FROM n";
    for (code, last) in [
        ("R050", "INSERT INTO missing VALUES (1)"),
        ("R050", "INSERT INTO d VALUES (1); DROP TABLE a"),
        ("R050", "COMMIT"),
        ("R050", "ROLLBACK"),
        ("R050", "SAVEPOINT s"),
        ("R050", "PRAGMA user_version = 3"),
        ("R050", "ATTACH 'other.db' AS other"),
        ("R050", "VACUUM INTO 'other.db'"),
        ("R050", "SELECT ?"),
        ("R050", "DROP TABLE _doom_migrations"),
        ("R050", "INSERT INTO _doom_migrations VALUES ('x', 9, 'y', 0)"),
        ("R050", "ALTER TABLE d RENAME TO _DOOM_x"),
        ("R041", "CREATE TABLE f (id INTEGER PRIMARY KEY)"),
        ("R010", endless),
    ] {
        let second: (&str, &[&str]) =
            ("002", &["CREATE TABLE d (e INTEGER)", "INSERT INTO d VALUES (1)", last]);
        let stopped = bring(&path, &made(&[FIRST, second])).unwrap_err();
        assert_eq!(stopped, (code, "migration \"002\", statement 3".into()), "{last}");
        assert_eq!(
            asks(&path, "SELECT count(*) FROM sqlite_schema WHERE name = 'd'"),
            "Integer(0)",
            "{last}"
        );
        assert_eq!(crate::migrated(&path).unwrap().len(), 1, "{last}");
        assert!(!std::path::Path::new("other.db").exists());
    }
    // After the mistake is corrected, it runs.
    bring(&path, &made(&[FIRST, SECOND])).unwrap();
}

#[test]
fn servers_that_start_together_do_it_once() {
    let dir = Dir::new("together");
    let path = dir.db();
    let many: Vec<String> = (0..12).map(|i| format!("INSERT INTO a (b) VALUES ('{i}')")).collect();
    let mut wanted = made(&[FIRST]);
    wanted.extend(
        many.iter()
            .enumerate()
            .map(|(i, sql)| Migration { name: format!("more {i}"), statements: vec![sql.clone()] }),
    );
    let all = Barrier::new(8);
    let ran: usize = std::thread::scope(|s| {
        let threads: Vec<_> = (0..8)
            .map(|_| {
                s.spawn(|| {
                    all.wait();
                    bring(&path, &wanted).unwrap().len()
                })
            })
            .collect();
        threads.into_iter().map(|t| t.join().unwrap()).sum()
    });
    assert_eq!(ran, 13);
    assert_eq!(asks(&path, "SELECT count(*) FROM a"), "Integer(13)");
}

#[test]
fn no_program_reaches_the_record() {
    let dir = Dir::new("record");
    let path = dir.db();
    bring(&path, &made(&[FIRST])).unwrap();
    let db = Db::open(Some(&path)).unwrap();
    let mut fuel = limits::FUEL;
    for sql in [
        "SELECT * FROM _doom_migrations",
        "SELECT count(*) FROM \"_DOOM_migrations\"",
        "SELECT (SELECT name FROM _doom_migrations)",
        "DELETE FROM _doom_migrations",
        "UPDATE _doom_migrations SET digest = ''",
        "INSERT INTO a SELECT name FROM main._doom_migrations",
        "DROP TABLE _doom_migrations",
        "ALTER TABLE _doom_migrations RENAME TO b",
        "ALTER TABLE _doom_migrations ADD COLUMN b TEXT",
        "CREATE TABLE _doom_other (a TEXT)",
        "CREATE TEMP TABLE _doom_migrations (name TEXT, digest TEXT, time INTEGER, place INTEGER)",
        "CREATE VIEW _doom_v AS SELECT 1",
        "ALTER TABLE a RENAME TO _doom_other",
        "ALTER TABLE a RENAME TO \"_dOOm_other\"",
        "CREATE INDEX i ON _doom_migrations (name)",
        "CREATE TRIGGER t AFTER INSERT ON _doom_migrations BEGIN SELECT 1; END",
        "CREATE TRIGGER t AFTER INSERT ON a BEGIN DELETE FROM _doom_migrations; END",
        "ANALYZE _doom_migrations",
    ] {
        assert_eq!(db.exec(&mut fuel, sql, &[]).unwrap_err().code, "R050", "{sql}");
    }
    // A view can name the table, and reading the view still reads the table.
    let _ = db.exec(&mut fuel, "CREATE VIEW v AS SELECT name FROM sqlite_schema", &[]);
    assert!(db.exec(&mut fuel, "SELECT count(*) FROM v", &[]).is_ok());
    assert_eq!(bring(&path, &made(&[FIRST])).unwrap(), Vec::<String>::new());
}

/// Another program can write anything into the file.
#[test]
fn a_record_that_somebody_changed_breaks_nothing() {
    let dir = Dir::new("forged");
    let path = dir.db();
    bring(&path, &made(&[FIRST])).unwrap();
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute("UPDATE _doom_migrations SET name = ?", ["\u{1b}[2J\nDOOMED[R001]"]).unwrap();
    assert_eq!(bring(&path, &made(&[FIRST])).unwrap_err(), ("R046", "a migration with a broken name".into()));
    conn.execute("UPDATE _doom_migrations SET name = x'00ff', digest = NULL", []).unwrap_or(0);
    assert!(bring(&path, &made(&[FIRST])).is_err());
    conn.execute_batch("DROP TABLE _doom_migrations; CREATE TABLE _doom_migrations (name TEXT)").unwrap();
    assert_eq!(bring(&path, &made(&[FIRST])).unwrap_err().0, "R050");
}

/// The connection goes on without what a migration had begun.
#[test]
fn nothing_of_a_failed_migration_is_left_open() {
    let dir = Dir::new("open");
    let db = Db::open(Some(&dir.db())).unwrap();
    let wrong = made(&[("001 a", &["CREATE TABLE a (b TEXT)", "INSERT INTO nowhere VALUES (1)"])]);
    assert!(bring_up(&db, &wrong, |_| Ok(())).is_err());
    let mut fuel = limits::FUEL;
    assert!(!db.undo().unwrap());
    assert_eq!(db.exec(&mut fuel, "INSERT INTO a VALUES ('x')", &[]).unwrap_err().code, "R050");
    assert!(db.exec(&mut fuel, "CREATE TABLE a (b TEXT)", &[]).is_ok());
}
