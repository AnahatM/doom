//! Runs the migrations of a program (SPEC.md section 14.12): each once for a database, in their order, before
//! `main`. The record of them is in a table of the runtime, which the authorizer keeps from every program.

use crate::db::Db;
use crate::doom::{doom, Doom, Res, FAULT};
use crate::machine::Machine;
use doom_code::migration::{valid_name, Migration};
use doom_code::{limits, Cap};
use serde_json::json;

/// A migration that ran on a database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    pub name: String,
    pub digest: String,
    /// Milliseconds since 1970.
    pub time: i64,
}

/// Why a migration did not run, and which one it is.
pub(crate) type Stopped = (Doom, String);

fn called(name: &str) -> String {
    // The record is part of a file that another program could have changed.
    if valid_name(name) {
        format!("migration \"{name}\"")
    } else {
        "a migration with a broken name".into()
    }
}

/// How many of the migrations ran already. What ran has to be the beginning of what the program brings.
pub fn done(ran: &[Ran], wanted: &[Migration]) -> Result<usize, (Doom, String)> {
    const CHANGED: Doom =
        doom("R046", "a migration was changed after it ran; undo that, and write a new one");
    const MISSING: Doom = doom("R046", "a migration that ran on this database is not in the program");
    const ORDER: Doom =
        doom("R046", "the migrations stand in another order than they ran; a new one comes last");
    for (at, r) in ran.iter().enumerate() {
        let found = wanted.iter().position(|m| m.name == r.name);
        let why = match found {
            None => MISSING,
            Some(here) if here != at => ORDER,
            Some(_) if wanted.get(at).is_some_and(|m| m.digest() != r.digest) => CHANGED,
            Some(_) => continue,
        };
        return Err((why, called(&r.name)));
    }
    Ok(ran.len())
}

/// Runs what did not run yet, and says for each one that it did.
pub(crate) fn bring_up(
    db: &Db,
    wanted: &[Migration],
    mut told: impl FnMut(&str) -> Res<()>,
) -> Result<(), Stopped> {
    let nowhere = |d: Doom| (d, String::new());
    let ran = done(&db.ran().map_err(nowhere)?, wanted)?;
    for (at, m) in wanted.iter().enumerate().skip(ran) {
        // Another server can have begun at the same time, so the record is read again under the lock.
        db.lock().map_err(nowhere)?;
        let mut work = || -> Result<bool, Stopped> {
            if done(&db.ran().map_err(nowhere)?, wanted)? > at {
                return Ok(false);
            }
            let mut fuel = limits::MIGRATION_FUEL;
            for (nth, sql) in m.statements.iter().enumerate() {
                db.exec(&mut fuel, sql, &[])
                    .map_err(|d| (d, format!("{}, statement {}", called(&m.name), nth + 1)))?;
            }
            db.record(at, m).map_err(|d| (d, called(&m.name)))?;
            told(&m.name).map_err(nowhere)?;
            Ok(true)
        };
        match work() {
            Ok(_) => db.commit().map_err(|d| (d, called(&m.name)))?,
            Err(why) => {
                db.undo().map_err(nowhere)?;
                return Err(why);
            }
        }
    }
    Ok(())
}

impl Machine<'_> {
    /// Brings the tables to the state that the program was written for.
    pub(crate) fn migrate(&mut self) -> Res<()> {
        let program = self.program;
        if program.migrations.is_empty() {
            return Ok(());
        }
        self.module = program.entry;
        if !self.grants.get(program.entry).ok_or(FAULT)?.contains_key(&Cap::Db) {
            return Err(doom("R020", "capability was not granted"));
        }
        self.db()?;
        // Nobody else has it while the tables change: workers and jobs begin after this.
        let db = self.db.take().ok_or(FAULT)?;
        let brought = bring_up(&db, &program.migrations, |name| {
            self.note(json!({ "event": "db.migrated", "migration": name }))
        });
        self.db = Some(db);
        brought.map_err(|(d, about)| {
            self.about = Some(about).filter(|a| !a.is_empty());
            d
        })
    }
}

#[cfg(test)]
#[path = "migrations_tests.rs"]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests;
