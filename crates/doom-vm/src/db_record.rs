//! The table in which the runtime writes down which migrations ran. Everything here runs with the rights of
//! the runtime, and none of it takes text from a program as SQL.

use super::{Db, LONGER, PATIENCE};
use crate::doom::{doom, Doom, Res};
use crate::migrations::Ran;
use doom_code::migration::Migration;
use rusqlite::{Connection, ErrorCode, OpenFlags};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const LOST: Doom = doom("R050", "the record of the migrations could not be read or written");

/// The key is a text, because no version of Doom starts on a database whose tables number their records if its
/// operator forbids that.
const TABLE: &str = "CREATE TABLE IF NOT EXISTS _doom_migrations \
                     (name TEXT PRIMARY KEY, place INTEGER NOT NULL, digest TEXT NOT NULL, time INTEGER NOT NULL)";

/// What ran on a database, in the order in which it ran.
fn read(conn: &Connection) -> rusqlite::Result<Vec<Ran>> {
    const THERE: &str =
        "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name = '_doom_migrations'";
    if conn.query_row(THERE, [], |row| row.get::<_, i64>(0))? == 0 {
        return Ok(Vec::new());
    }
    let mut all = conn.prepare("SELECT name, digest, time FROM _doom_migrations ORDER BY place")?;
    let rows =
        all.query_map([], |row| Ok(Ran { name: row.get(0)?, digest: row.get(1)?, time: row.get(2)? }))?;
    rows.collect()
}

impl Db {
    /// Does something that no program may do.
    pub(super) fn ours<T>(
        &self,
        work: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        self.ours.store(true, Ordering::Relaxed);
        self.fuel.store(u64::MAX, Ordering::Relaxed);
        let done = work(&self.conn);
        self.ours.store(false, Ordering::Relaxed);
        done
    }

    pub(crate) fn ran(&self) -> Res<Vec<Ran>> {
        self.ours(read).map_err(|_| LOST)
    }

    /// Begins a transaction and waits until nobody else can change anything.
    pub(crate) fn lock(&self) -> Res<()> {
        self.before_a_change();
        let locked = self.ours(|conn| {
            conn.busy_timeout(LONGER)?;
            let done = conn.execute_batch("BEGIN IMMEDIATE");
            conn.busy_timeout(self.patience)?;
            done
        });
        locked.map_err(|_| doom("R050", "the database is locked by another program"))
    }

    /// Makes the table for the record, as the first migration does.
    pub(crate) fn recorder(&self) -> Res<()> {
        self.ours(|conn| conn.execute(TABLE, [])).map(drop).map_err(|_| LOST)
    }

    pub(crate) fn record(&self, place: usize, m: &Migration) -> Res<()> {
        let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let (place, time) = (i64::try_from(place).map_err(|_| LOST)?, i64::try_from(time).map_err(|_| LOST)?);
        let written = self.ours(|conn| {
            conn.execute(TABLE, [])?;
            const ROW: &str = "INSERT INTO _doom_migrations (name, place, digest, time) VALUES (?, ?, ?, ?)";
            conn.execute(ROW, (&m.name, place, m.digest(), time))
        });
        // The tables that statements were prepared for have changed.
        self.forget();
        written.map(drop).map_err(|_| LOST)
    }
}

/// Reads a database that is there, without changing anything.
fn reading<T>(path: &Path, work: &impl Fn(&Connection) -> rusqlite::Result<T>) -> rusqlite::Result<T> {
    opened(path, OpenFlags::SQLITE_OPEN_READ_ONLY, PATIENCE, work)
}

fn opened<T>(
    path: &Path,
    rights: OpenFlags,
    patience: Duration,
    work: &impl Fn(&Connection) -> rusqlite::Result<T>,
) -> rusqlite::Result<T> {
    // No URI flag: the operator's path is a path, whatever it looks like.
    let conn = Connection::open_with_flags(path, rights | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    conn.busy_timeout(patience)?;
    work(&conn)
}

/// The same for the owner of the database. If the last program that wrote into it was killed, the engine first
/// takes back what was not finished, for which it has to write.
fn recovered<T>(
    path: &Path,
    patience: Duration,
    work: impl Fn(&Connection) -> rusqlite::Result<T>,
) -> Result<T, String> {
    let done = match opened(path, OpenFlags::SQLITE_OPEN_READ_ONLY, patience, &work) {
        // Somebody writes, so nothing was left behind that has to be taken back.
        Err(e) if e.sqlite_error_code() == Some(ErrorCode::DatabaseBusy) => Err(e),
        Err(_) => opened(path, OpenFlags::SQLITE_OPEN_READ_WRITE, patience, &work),
        done => done,
    };
    done.map_err(|e| e.to_string())
}

/// The migrations that ran on the database at `path`, which stays as it is.
pub fn migrated(path: &Path) -> Result<Vec<Ran>, String> {
    reading(path, &read).map_err(|e| e.to_string())
}

/// The same, also if the last program that used it was killed.
pub fn status(path: &Path) -> Result<Vec<Ran>, String> {
    recovered(path, PATIENCE, read)
}

/// Writes a copy of the database into the empty file `to`, with the changes that still stand beside it. Servers
/// can go on meanwhile: the copy shows the moment at which it was begun.
pub fn backup(from: &Path, to: &Path) -> Result<(), String> {
    let to = to.to_str().ok_or("the name of the copy is not valid Unicode")?;
    recovered(from, LONGER, |conn| conn.execute("VACUUM INTO ?", [to])).map(drop)
}
