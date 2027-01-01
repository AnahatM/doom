//! What a rehearsal asks of a database.

use super::price::MOST;
use super::Db;
use crate::doom::{doom, Doom, Res};
use crate::rehearsal::Column;
use doom_code::migration::reserved;
use doom_code::sql::names;
use rusqlite::fallible_iterator::FallibleIterator;
use rusqlite::{ffi, Batch, Error, ErrorCode, Row, Statement};
use std::collections::HashSet;
use std::sync::atomic::Ordering;

const UNREADABLE: Doom = doom("R050", "database could not be read");

/// Why a statement is refused, in the words of the machine and not of the engine.
pub(crate) fn refused(why: &str) -> Error {
    Error::SqliteFailure(ffi::Error::new(ffi::SQLITE_AUTH), Some(why.into()))
}

impl Db {
    /// All that comes after this together may cost `fuel`.
    pub(crate) fn refuel(&self, fuel: u64) {
        self.fuel.store(fuel, Ordering::Relaxed);
    }

    pub(crate) fn left(&self) -> u64 {
        self.fuel.load(Ordering::Relaxed)
    }

    pub(crate) fn exhausted(&self) -> bool {
        self.fuel.load(Ordering::Relaxed) == 0
    }

    /// Prepares the only statement in `sql`, with the rights of a program, and does something with it.
    pub(crate) fn attempt<T>(
        &self,
        sql: &str,
        work: impl FnOnce(&mut Statement) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        if self.exhausted() {
            return Err(Error::QueryReturnedNoRows);
        }
        if !super::works_with_rows(sql) && reserved(sql) {
            return Err(refused("a name that begins with _doom_ belongs to the runtime"));
        }
        let failed = |d: Doom| refused(d.msg);
        let (words, too_many) = self.words(sql).map_err(failed)?;
        if too_many {
            return Err(refused("too many FROM clause terms, once each view is put in its place"));
        }
        self.pay_for(sql, words).map_err(failed)?;
        let mut batch = Batch::new(&self.conn, sql);
        let one = "a template must hold exactly one SQL statement";
        let mut found = batch.next()?.ok_or_else(|| refused(one))?;
        if sql.contains('\0') || !matches!(batch.next(), Ok(None)) {
            return Err(refused(one));
        }
        let done = work(&mut found);
        if !super::works_with_rows(sql) {
            self.sizes.replace(None);
        }
        done
    }

    /// Carries out a statement without values, with a budget of its own.
    #[cfg(test)]
    pub(crate) fn make(&self, sql: &str) -> rusqlite::Result<()> {
        self.forget();
        self.refuel(doom_code::limits::FUEL);
        self.attempt(sql, |s| s.raw_execute()).map(drop)
    }

    /// Does with a statement what the machine would do, on tables without rows and with NULL for each value, and
    /// takes it back. Says whether it does something that no program may do.
    pub(crate) fn forbidden(&self, sql: &str) -> bool {
        if self.begin().is_err() {
            return false;
        }
        let done = self.attempt(sql, |s| {
            let mut rows = s.raw_query();
            while rows.next()?.is_some() {}
            Ok(())
        });
        let _ = self.undo();
        done.is_err_and(|e| e.sqlite_error_code() == Some(ErrorCode::AuthorizationForStatementDenied))
    }

    /// The names of the virtual tables, and of the tables with a trigger that names one of them.
    pub(crate) fn virtual_tables(&self) -> Res<HashSet<String>> {
        const ALL: &str = "SELECT type, tbl_name, sql FROM sqlite_schema WHERE type IN ('table', 'trigger') AND sql IS NOT NULL";
        let left = self.fuel.load(Ordering::Relaxed);
        let read = |row: &Row| Ok((row.get(0)?, row.get(1)?, row.get(2)?));
        let all = self.ours(|conn| conn.prepare(ALL)?.query_map([], read)?.collect());
        self.refuel(left);
        let all: Vec<(String, String, String)> = all.map_err(|_| UNREADABLE)?;
        let (mut found, mut triggers) = (HashSet::new(), Vec::new());
        for (kind, table, sql) in all {
            if kind == "trigger" {
                triggers.push((table.to_ascii_lowercase(), names(&sql)));
            } else if names(&sql).get(1).is_some_and(|word| word == "virtual") {
                found.insert(table.to_ascii_lowercase());
            }
        }
        let more = |found: &HashSet<String>| {
            let hit = |(table, words): &&(String, Vec<String>)| {
                !found.contains(table) && words.iter().any(|w| found.contains(w))
            };
            triggers.iter().filter(hit).map(|(table, _)| table.clone()).collect::<Vec<_>>()
        };
        loop {
            let more = more(&found);
            if more.is_empty() {
                return Ok(found);
            }
            found.extend(more);
        }
    }

    /// Every column of every table and view, without the views that are too large for any statement.
    pub(crate) fn columns(&self) -> Res<Vec<Column>> {
        // `pragma_table_list` would read every view, however large.
        const TABLES: &str = "SELECT name, 'main' FROM sqlite_schema \
                              WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' \
                              UNION ALL SELECT name, 'temp' FROM sqlite_temp_schema \
                              WHERE type IN ('table', 'view') ORDER BY 1";
        const COLUMNS: &str =
            "SELECT name, type, \"notnull\" OR pk > 0, dflt_value IS NOT NULL OR hidden > 0 \
                               FROM pragma_table_xinfo(?, ?) ORDER BY cid";
        // For the columns of a view, the engine reads all that it names.
        let sizes = self.sizes()?;
        self.pay(sizes.every(MOST))?;
        let left = self.fuel.load(Ordering::Relaxed);
        let found = self.ours(|conn| -> rusqlite::Result<Vec<Column>> {
            let name = |row: &Row| Ok((row.get(0)?, row.get(1)?));
            let all: Vec<(String, String)> =
                conn.prepare(TABLES)?.query_map([], name)?.collect::<Result<_, _>>()?;
            let (mut columns, mut out) = (conn.prepare(COLUMNS)?, Vec::new());
            for (table, schema) in all.into_iter().filter(|(table, _)| sizes.named(table) <= MOST) {
                let one = |row: &Row| {
                    let (name, kind) = (row.get(0)?, row.get(1)?);
                    Ok(Column { table: table.clone(), name, kind, filled: row.get(2)?, default: row.get(3)? })
                };
                for column in columns.query_map([&table, &schema], one)? {
                    out.push(column?);
                }
            }
            Ok(out)
        });
        self.refuel(left);
        found.map_err(|_| UNREADABLE)
    }

    pub(crate) fn holds_rows(&self, table: &str) -> Res<bool> {
        let sql = format!("SELECT EXISTS (SELECT 1 FROM \"{}\")", table.replace('"', "\"\""));
        self.conn.query_row(&sql, [], |row| row.get(0)).map_err(|_| UNREADABLE)
    }
}
