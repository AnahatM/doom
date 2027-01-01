//! What a program does to the tables of its database: its migrations, and the tables that are there after them.

use super::changes::Found;
use super::facts::{Facts, Place};
use crate::tables;
use doom_check::Statement;
use doom_code::migration::Migration;
use std::collections::BTreeMap;

/// A migration, and what it takes away or writes anew.
pub(crate) struct Change {
    pub migration: Migration,
    pub takes: Vec<&'static str>,
    pub place: Place,
}

/// Each table with its columns, as the program makes them.
pub(crate) type Tables = BTreeMap<String, Vec<String>>;

pub(super) fn changes(migrations: &[Migration], place: impl Fn(&str) -> Place) -> Vec<Change> {
    let one = |m: &Migration| Change { migration: m.clone(), takes: tables::takes(m), place: place(&m.name) };
    migrations.iter().map(one).collect()
}

pub(super) fn tables(statements: &[Statement], migrations: &[Migration]) -> Tables {
    let mut out = Tables::new();
    for c in tables::known(statements, migrations) {
        let filled = if c.filled { " NOT NULL" } else { "" };
        out.entry(c.table).or_default().push(format!("{} {}{filled}", c.name, c.kind).trim().to_string());
    }
    out
}

/// What a person has to know about this migration: its name, and what it takes away.
pub(super) fn told(c: &Change) -> String {
    let takes = if c.takes.is_empty() { String::new() } else { format!(", which {}", c.takes.join(" and ")) };
    format!("migration \"{}\"{takes}", c.migration.name)
}

pub(super) fn between(old: &Facts, new: &Facts, found: &mut Found) {
    const KIND: &str = "migration";
    for (at, was) in old.migrations.iter().enumerate() {
        let name = &was.migration.name;
        let now = new.migrations.iter().position(|c| c.migration.name == *name);
        let place = |at: usize| new.migrations.get(at).map_or(&None, |c| &c.place);
        const STOPS: &str = "a database on which it ran stops the new version with R046";
        match now {
            None => found.wider(KIND, &None, format!("migration \"{name}\" is gone; {STOPS}")),
            Some(here) if here != at => {
                found.wider(
                    KIND,
                    place(here),
                    format!("migration \"{name}\" stands at another place; {STOPS}"),
                );
            }
            Some(here) if new.migrations.get(here).is_some_and(|c| c.migration != was.migration) => {
                found.wider(
                    KIND,
                    place(here),
                    format!("migration \"{name}\" says something else now; {STOPS}"),
                );
            }
            Some(_) => {}
        }
    }
    let known = |c: &&Change| old.migrations.iter().any(|o| o.migration.name == c.migration.name);
    for c in new.migrations.iter().filter(|c| !known(c)) {
        let what = format!("new {}", told(c));
        if c.takes.is_empty() {
            found.other(KIND, &c.place, what);
        } else {
            found.wider(KIND, &c.place, what);
        }
    }
    for (table, columns) in &new.tables {
        let Some(before) = old.tables.get(table) else {
            found.other("table", &None, format!("table {table} is new: {}", columns.join(", ")));
            continue;
        };
        let only = |a: &[String], b: &[String]| {
            a.iter().filter(|c| !b.contains(c)).cloned().collect::<Vec<_>>().join(", ")
        };
        let (more, less) = (only(columns, before), only(before, columns));
        if !more.is_empty() {
            found.other("table", &None, format!("table {table} has now {more}"));
        }
        if !less.is_empty() {
            found.other("table", &None, format!("table {table} no longer has {less}"));
        }
    }
    // Without any table, nothing is known about them.
    for table in old.tables.keys().filter(|t| !new.tables.is_empty() && !new.tables.contains_key(*t)) {
        found.other("table", &None, format!("table {table} is gone"));
    }
}
