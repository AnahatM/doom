//! The tables with the accounts that the runtime keeps (SPEC.md section 14.14). Everything here runs with the
//! rights of the runtime, and none of it takes text from a program as SQL. Keys are texts, because an operator
//! can forbid tables that number their records.

use super::Db;
use crate::doom::{doom, Doom, Res};
use doom_code::sha256_hex;
use rusqlite::{Connection, OptionalExtension};

const LOST: Doom = doom("R050", "the accounts could not be read or written");

const TABLES: &str = "
    CREATE TABLE IF NOT EXISTS _doom_accounts
        (name TEXT PRIMARY KEY, hash TEXT NOT NULL, made INTEGER NOT NULL, secret TEXT, step INTEGER);
    CREATE TABLE IF NOT EXISTS _doom_codes (digest TEXT PRIMARY KEY, name TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS _doom_links
        (digest TEXT PRIMARY KEY, name TEXT NOT NULL, account TEXT NOT NULL, made INTEGER NOT NULL,
         life INTEGER NOT NULL);";

/// What is stored for a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Kept {
    /// The password hash.
    pub hash: String,
    /// The secret of the second factor, which an app has too.
    pub secret: Option<String>,
    /// The last code that was used, as its step of time.
    pub step: Option<u64>,
}

impl Kept {
    /// Changes with the password and with the second factor. Sessions and links hold on to it, so that they end
    /// with either of them.
    pub fn mark(&self) -> String {
        match &self.secret {
            None => self.hash.clone(),
            Some(secret) => sha256_hex(format!("{}:{secret}", self.hash).as_bytes()),
        }
    }
}

/// A link that somebody got by e-mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Link {
    pub name: String,
    /// The mark of the account when the link was made, or nothing if there was none.
    pub account: String,
}

/// The time in the tables, in seconds.
fn time(seconds: u64) -> i64 {
    i64::try_from(seconds).unwrap_or(i64::MAX)
}

impl Db {
    /// The same as [`Db::ours`], with the only reason that anybody is told.
    fn own<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Res<T> {
        self.ours(work).map_err(|_| LOST)
    }

    /// Runs one statement, and says how many rows it changed.
    fn put(&self, sql: &str, values: impl rusqlite::Params) -> Res<usize> {
        self.own(|conn| conn.prepare_cached(sql)?.execute(values))
    }

    pub fn make_accounts(&self) -> Res<()> {
        self.own(|conn| conn.execute_batch(TABLES))?;
        self.forget();
        Ok(())
    }

    pub fn kept(&self, name: &str) -> Res<Option<Kept>> {
        const FIND: &str = "SELECT hash, secret, step FROM _doom_accounts WHERE name = ?";
        let row = |row: &rusqlite::Row| {
            let step: Option<i64> = row.get(2)?;
            Ok(Kept {
                hash: row.get(0)?,
                secret: row.get(1)?,
                step: step.and_then(|s| u64::try_from(s).ok()),
            })
        };
        self.own(|conn| conn.prepare_cached(FIND)?.query_row([name], row).optional())
    }

    /// Whether there was no such account yet.
    pub fn add_account(&self, name: &str, hash: &str, now: u64) -> Res<bool> {
        const ADD: &str =
            "INSERT INTO _doom_accounts (name, hash, made) VALUES (?, ?, ?) ON CONFLICT DO NOTHING";
        self.put(ADD, (name, hash, time(now))).map(|rows| rows == 1)
    }

    pub fn set_hash(&self, name: &str, hash: &str) -> Res<()> {
        self.put("UPDATE _doom_accounts SET hash = ? WHERE name = ?", (hash, name)).map(drop)
    }

    /// Sets the second factor, with the step of the code that proved it, or ends it.
    pub fn set_factor(&self, name: &str, factor: Option<(&str, u64)>) -> Res<()> {
        let (secret, step) = (factor.map(|f| f.0), factor.map(|f| time(f.1)));
        self.put("UPDATE _doom_accounts SET secret = ?, step = ? WHERE name = ?", (secret, step, name))
            .map(drop)
    }

    pub fn use_step(&self, name: &str, step: u64) -> Res<()> {
        self.put("UPDATE _doom_accounts SET step = ? WHERE name = ?", (time(step), name)).map(drop)
    }

    /// Puts these recovery codes in the place of all that there were.
    pub fn set_codes(&self, name: &str, digests: &[String]) -> Res<()> {
        self.put("DELETE FROM _doom_codes WHERE name = ?", [name])?;
        for digest in digests {
            self.put("INSERT INTO _doom_codes (digest, name) VALUES (?, ?)", (digest, name))?;
        }
        Ok(())
    }

    pub fn has_code(&self, name: &str, digest: &str) -> Res<bool> {
        const FIND: &str = "SELECT count(*) FROM _doom_codes WHERE digest = ? AND name = ?";
        let count = |conn: &Connection| {
            conn.prepare_cached(FIND)?.query_row((digest, name), |row| row.get::<_, i64>(0))
        };
        self.own(count).map(|n| n == 1)
    }

    /// Whether this code was there. It is not any more.
    pub fn use_code(&self, name: &str, digest: &str) -> Res<bool> {
        self.put("DELETE FROM _doom_codes WHERE digest = ? AND name = ?", (digest, name))
            .map(|rows| rows == 1)
    }

    pub fn codes_left(&self, name: &str) -> Res<i64> {
        const COUNT: &str = "SELECT count(*) FROM _doom_codes WHERE name = ?";
        self.own(|conn| conn.prepare_cached(COUNT)?.query_row([name], |row| row.get(0)))
    }

    pub fn remove_account(&self, name: &str) -> Res<bool> {
        self.set_codes(name, &[])?;
        self.end_links(name)?;
        self.put("DELETE FROM _doom_accounts WHERE name = ?", [name]).map(|rows| rows == 1)
    }

    /// Stores a link that is good for `life` seconds, and removes all that are over.
    pub fn add_link(&self, digest: &str, link: &Link, now: u64, life: u64) -> Res<()> {
        // One from the future was made before the clock went back, and nobody knows how old it is.
        self.put("DELETE FROM _doom_links WHERE made + life <= ?1 OR made > ?1", [time(now)])?;
        const ADD: &str =
            "INSERT INTO _doom_links (digest, name, account, made, life) VALUES (?, ?, ?, ?, ?)";
        self.put(ADD, (digest, &link.name, &link.account, time(now), time(life))).map(drop)
    }

    pub fn link(&self, digest: &str, now: u64) -> Res<Option<Link>> {
        const FIND: &str =
            "SELECT name, account FROM _doom_links WHERE digest = ?1 AND made <= ?2 AND ?2 < made + life";
        let row = |row: &rusqlite::Row| Ok(Link { name: row.get(0)?, account: row.get(1)? });
        self.own(|conn| conn.prepare_cached(FIND)?.query_row((digest, time(now)), row).optional())
    }

    /// How many links are stored.
    #[cfg(test)]
    pub fn links(&self) -> Res<usize> {
        let count = |conn: &Connection| {
            conn.query_row("SELECT count(*) FROM _doom_links", [], |row| row.get::<_, i64>(0))
        };
        self.own(count).map(|n| usize::try_from(n).unwrap_or(0))
    }

    /// Ends every link of a person.
    pub fn end_links(&self, name: &str) -> Res<()> {
        self.put("DELETE FROM _doom_links WHERE name = ?", [name]).map(drop)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::value::{Heap, Value};

    fn with_accounts() -> Db {
        let db = Db::open(None).unwrap();
        db.make_accounts().unwrap();
        assert!(db.add_account("ann", "hash", 1).unwrap());
        db
    }

    #[test]
    fn an_account() {
        let db = with_accounts();
        db.make_accounts().unwrap();
        assert!(!db.add_account("ann", "other", 2).unwrap());
        let first = db.kept("ann").unwrap().unwrap();
        assert_eq!((first.mark().as_str(), db.kept("bob").unwrap()), ("hash", None));
        db.set_factor("ann", Some(("SECRET", 7))).unwrap();
        db.use_step("ann", 9).unwrap();
        let second = db.kept("ann").unwrap().unwrap();
        assert_eq!((second.secret.as_deref(), second.step), (Some("SECRET"), Some(9)));
        assert_ne!(first.mark(), second.mark());
        db.set_codes("ann", &["a".into(), "b".into()]).unwrap();
        assert!(db.has_code("ann", "a").unwrap() && !db.has_code("bob", "a").unwrap());
        assert!(!db.use_code("bob", "a").unwrap() && db.use_code("ann", "a").unwrap());
        assert!(!db.use_code("ann", "a").unwrap());
        assert_eq!(db.codes_left("ann").unwrap(), 1);
        assert!(db.remove_account("ann").unwrap() && !db.remove_account("ann").unwrap());
        assert_eq!((db.kept("ann").unwrap(), db.codes_left("ann").unwrap()), (None, 0));
    }

    #[test]
    fn a_link_has_an_end() {
        let db = with_accounts();
        let link = Link { name: "ann".into(), account: "hash".into() };
        db.add_link("d", &link, 1_000, 60).unwrap();
        assert_eq!(db.link("d", 1_059).unwrap(), Some(link.clone()));
        // Over, from the future because the clock went back, and another one.
        for (digest, now) in [("d", 1_060), ("d", 999), ("e", 1_000)] {
            assert_eq!(db.link(digest, now).unwrap(), None);
        }
        // Making a new one removes those.
        db.add_link("e", &link, 500, 60).unwrap();
        assert_eq!(db.link("d", 1_001).unwrap(), None);
        db.end_links("ann").unwrap();
        assert_eq!(db.link("e", 501).unwrap(), None);
    }

    /// Whatever a statement of a program says, these tables stay as they are.
    #[test]
    fn no_program_reaches_the_tables() {
        let db = with_accounts();
        let (heap, mut fuel) = (Heap::new(), 1_000_000);
        for sql in ["CREATE TABLE notes (a TEXT)", "INSERT INTO notes VALUES ('x')"] {
            db.exec(&mut fuel, sql, &[]).unwrap();
        }
        for sql in [
            "SELECT hash FROM _doom_accounts",
            "SELECT hash FROM _DOOM_ACCOUNTS",
            "SELECT hash FROM \"_doom_accounts\"",
            "SELECT hash FROM [_doom_accounts]",
            "SELECT hash FROM main._doom_accounts",
            "SELECT count(*) FROM _doom_accounts",
            "SELECT 1 FROM notes WHERE EXISTS (SELECT 1 FROM _doom_accounts)",
            "SELECT a FROM notes UNION SELECT hash FROM _doom_accounts",
            "WITH x AS (SELECT * FROM _doom_accounts) SELECT hash FROM x",
            "SELECT a, (SELECT max(secret) FROM _doom_accounts) FROM notes",
        ] {
            assert!(db.query(&heap, &mut fuel, sql, &[], None).is_err(), "{sql}");
        }
        for sql in [
            "UPDATE _doom_accounts SET hash = 'x'",
            "DELETE FROM _doom_accounts",
            "INSERT INTO _doom_accounts (name, hash, made) VALUES ('eve', 'x', 1)",
            "INSERT INTO notes SELECT hash FROM _doom_accounts",
            "DROP TABLE _doom_accounts",
            "ALTER TABLE _doom_accounts RENAME TO mine",
            "ALTER TABLE _doom_accounts ADD COLUMN x TEXT",
            "ALTER TABLE notes RENAME TO _doom_notes",
            "CREATE TABLE _doom_more (a TEXT)",
            "CREATE TABLE copy AS SELECT * FROM _doom_accounts",
            "CREATE INDEX i ON _doom_accounts (hash)",
            "CREATE VIEW v AS SELECT hash FROM _doom_accounts",
            "CREATE TRIGGER t AFTER INSERT ON _doom_accounts BEGIN INSERT INTO notes VALUES (new.hash); END",
            "CREATE TRIGGER t AFTER INSERT ON notes BEGIN DELETE FROM _doom_accounts; END",
            "CREATE VIRTUAL TABLE f USING fts5(hash, content='_doom_accounts')",
            "ANALYZE",
            "REINDEX _doom_accounts",
        ] {
            assert!(db.exec(&mut fuel, sql, &[]).is_err(), "{sql}");
        }
        assert_eq!(db.kept("ann").unwrap().unwrap().hash, "hash");
        // What the runtime prepared does not open a way: the text of a statement is read again for a program.
        const SAME: &str = "SELECT hash, secret, step FROM _doom_accounts WHERE name = ?";
        let name = Value::none();
        assert!(db.query(&heap, &mut fuel, SAME, &[&name], None).is_err());
        assert!(db.query(&heap, &mut fuel, "SELECT a FROM notes", &[], None).is_ok());
    }

    /// Whoever makes an account with the same name later gets nothing of the old one.
    #[test]
    fn a_removed_account_leaves_no_link() {
        let db = with_accounts();
        for (digest, name) in [("d", "ann"), ("e", "bob")] {
            db.add_link(digest, &Link { name: name.into(), account: "hash".into() }, 1_000, 60).unwrap();
        }
        assert!(db.remove_account("ann").unwrap());
        assert_eq!(db.link("d", 1_001).unwrap(), None);
        assert!(db.link("e", 1_001).unwrap().is_some());
    }
}
