//! Tries the statements of a program on its tables before anybody runs it (SPEC.md section 6.10).
//!
//! The tables are those that its migrations make, or else its other statements, on top of those of a database
//! that somebody names. What is certain to go wrong is a problem that stops the build. What only could go wrong
//! is a remark. If the tables cannot be known, nothing is a problem.

use doom_check::{nearest, Statement};
use doom_code::migration::Migration;
use doom_code::sql::{
    change, emptied, gives_null, inserts, joined_to, names, rewrites, summed, Change, Insert,
};
use doom_code::visible as shown;
use doom_vm::{Asked, Column, Seen, Tables, Wrong};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

/// What all statements of a program together may cost, so that one that was made to be slow holds nobody up.
pub(crate) const BUDGET: Budget = Budget { fuel: 600_000, time: Some(Duration::from_millis(1_500)) };

/// What a check may cost.
#[derive(Clone, Copy)]
pub(crate) struct Budget {
    pub fuel: u64,
    /// For whoever waits for the answer. A server has no such limit, or else its answer would depend on how much
    /// it has to do.
    pub time: Option<Duration>,
}

impl Budget {
    pub fn tables(self) -> Result<Tables, String> {
        Tables::new(self.fuel, self.time)
    }
}

/// How the remark begins that nothing is known. Nobody wants to read it at every keystroke.
pub(crate) const UNCHECKED: &str = "the statements for the database are not checked";

pub(crate) struct Problem {
    /// The position of the statement.
    pub statement: usize,
    pub line: u32,
    pub why: String,
}

#[derive(Default)]
pub(crate) struct Looked {
    pub wrong: Vec<Problem>,
    pub remarks: Vec<Problem>,
}

/// What the words of a statement say about NULL.
struct Words {
    line: u32,
    /// Whether it adds a column while the program runs.
    comes: bool,
    change: Option<Change>,
    /// The rows that it adds, and whether one of their values is NULL.
    inserts: Option<(Insert, bool)>,
    /// The columns that it sets to NULL, and all of its names.
    emptied: (Vec<String>, HashSet<String>),
}

impl Words {
    fn read(s: &Statement) -> Words {
        let emptied = emptied(&s.sql);
        let all = if emptied.is_empty() { HashSet::new() } else { names(&s.sql).into_iter().collect() };
        let change = change(&s.sql);
        Words {
            line: s.line(),
            comes: s.migration.is_none() && matches!(change, Some(Change::Column { .. })),
            change,
            inserts: inserts(&s.sql).map(|i| (i, gives_null(&s.sql))),
            emptied: (emptied, all),
        }
    }

    /// How this statement puts NULL into a column. Both names are in small letters.
    fn empties(&self, table: &str, name: &str, default: bool) -> Option<&'static str> {
        if let Some(Change::Column { table: t, column, empty: true, .. }) = &self.change {
            if t == table && column == name {
                return Some("adds it to rows that are there already");
            }
        }
        if let Some((insert, null)) = self.inserts.as_ref().filter(|(i, _)| i.table == table) {
            if insert.columns.as_ref().is_some_and(|c| !c.iter().any(|c| c == name)) {
                if !default {
                    return Some("leaves it out");
                }
            } else if *null {
                return Some("writes NULL");
            }
        }
        let (emptied, all) = &self.emptied;
        (emptied.iter().any(|c| c == name) && all.contains(table)).then_some("sets it to NULL")
    }
}

/// The program, and what is known about its tables.
struct Look {
    /// Each statement, read once.
    words: Vec<Words>,
    /// How NULL gets into a column, for each that was asked about.
    empty: HashMap<(String, String), Option<String>>,
    tables: Tables,
    columns: Vec<Column>,
    /// Whether the program alone fills its tables.
    own: bool,
    /// Why some statements that make tables cannot be carried out.
    unmade: HashMap<String, Wrong>,
    virtual_tables: HashSet<String>,
    found: Looked,
}

pub(crate) fn look(
    statements: &[Statement],
    migrations: &[Migration],
    database: Option<&Path>,
    budget: Budget,
) -> Result<Looked, String> {
    let mut found = Looked::default();
    let Some(first) = statements.first() else { return Ok(found) };
    let unknown = |mut found: Looked, at: usize, why: &str| {
        let line = statements.get(at).unwrap_or(first).line();
        let why = format!("{UNCHECKED}: {why}");
        found.remarks.push(Problem { statement: at, line, why });
        Ok(found)
    };
    let tables = budget.tables()?;
    if !migrations.is_empty() {
        tables.recorded()?;
    }
    // Opening the file would create it.
    let there = database.filter(|p| p.exists());
    let mut ran = 0;
    if let Some(path) = there {
        tables.copy(path)?;
        let all = doom_vm::migrated(path)?;
        ran = if migrations.is_empty() { 0 } else { done(&all, migrations)? };
    }
    for (at, s) in statements.iter().enumerate().filter(|(_, s)| s.migration.is_some_and(|m| m >= ran)) {
        // Rows are not there, so a statement about them only has to fit.
        let done =
            if change(&s.sql).is_some() { tables.make(&s.sql) } else { tables.look(asked(s)).map(drop) };
        match done {
            Ok(()) => {}
            Err(Wrong::Slow) => return unknown(found, at, "this migration takes too long to try"),
            Err(Wrong::No(why, byte)) => {
                // The statements after it depend on it.
                found.wrong.push(problem(at, s, byte, &why, &tables.all()));
                return Ok(found);
            }
        }
    }
    let own = || statements.iter().enumerate().filter(|(_, s)| s.migration.is_none());
    if let Some((at, why)) = unfollowed(own(), !migrations.is_empty()).filter(|_| database.is_none()) {
        return unknown(found, at, why);
    }
    let unmade = tables.make_all(own().map(|(_, s)| s.sql.as_str()).filter(|sql| makes(sql)));
    let unmade = unmade.into_iter().map(|(sql, why)| (sql.to_string(), why)).collect();
    let (columns, virtual_tables) = (tables.all(), tables.virtual_tables());
    let words = statements.iter().map(Words::read).collect();
    let (own_tables, empty) = (database.is_none(), HashMap::new());
    let mut look = Look { words, empty, tables, columns, own: own_tables, unmade, virtual_tables, found };
    for (at, s) in own() {
        if look.one(at, s) == Err(Wrong::Slow) {
            return unknown(look.found, at, "this one takes too long to prepare");
        }
    }
    Ok(look.found)
}

fn asked(s: &Statement) -> Asked<'_> {
    Asked { sql: &s.sql, values: s.values(), reads: s.reads }
}

/// Why nobody can say which tables these statements find, and the one that is the reason. `some` says that there
/// are tables before the first of them.
fn unfollowed<'s>(
    own: impl Iterator<Item = (usize, &'s Statement)>,
    mut some: bool,
) -> Option<(usize, &'static str)> {
    let mut made: HashMap<String, &str> = HashMap::new();
    for (at, s) in own {
        match change(&s.sql) {
            Some(Change::Lost) => {
                let why = "this one takes something away, so the tables depend on the moment; do that in a migration";
                return Some((at, why));
            }
            Some(Change::Table(name)) => {
                if *made.entry(name).or_insert(&s.sql) != s.sql {
                    return Some((at, "the program makes this table in two ways"));
                }
                some = true;
            }
            _ => {}
        }
    }
    (!some).then_some((0, "the program makes no tables; name a database that has them with --db"))
}

/// Whether other statements can need what this one does to the tables. What takes a table away is only tried.
fn makes(sql: &str) -> bool {
    change(sql).is_some() && !rewrites(sql).is_some_and(|what| what.starts_with("deletes"))
}

/// How many of the migrations ran.
fn done(ran: &[doom_vm::Ran], wanted: &[Migration]) -> Result<usize, String> {
    doom_vm::done(ran, wanted).map_err(|(d, about)| format!("{}: {about}", d.msg))
}

/// Text of the engine, which can quote a statement, without what a terminal would obey.
fn clean(text: &str) -> String {
    shown(&text.chars().take(300).collect::<String>())
}

fn problem(at: usize, s: &Statement, byte: Option<usize>, why: &str, columns: &[Column]) -> Problem {
    let line = byte.map_or(s.line(), |byte| s.line_of(byte));
    Problem { statement: at, line, why: told(why, &s.sql, columns) }
}

fn meant(name: &str, all: Vec<&str>) -> String {
    nearest(name, all.into_iter()).map(|n| format!("; did you mean '{n}'?")).unwrap_or_default()
}

/// What the engine says, in the words of the other messages and with what was meant.
fn told(why: &str, sql: &str, columns: &[Column]) -> String {
    let words: HashSet<String> = names(sql).into_iter().collect();
    let used = |c: &&Column| words.contains(&c.table.to_ascii_lowercase());
    let tables = |here: bool| {
        let mut all: Vec<&str> =
            columns.iter().filter(|c| !here || used(c)).map(|c| c.table.as_str()).collect();
        all.dedup();
        all
    };
    if let Some(name) = why.strip_prefix("no such column: ") {
        let last = name.rsplit('.').next().unwrap_or(name);
        let place = tables(true).join(" or ");
        let place = if place.is_empty() { String::new() } else { format!(" in {place}") };
        let near = meant(last, columns.iter().filter(used).map(|c| c.name.as_str()).collect());
        return clean(&format!("no column '{last}'{place}{near}"));
    }
    if let Some((table, name)) =
        why.strip_prefix("table ").and_then(|w| w.split_once(" has no column named "))
    {
        let here = columns.iter().filter(|c| c.table.eq_ignore_ascii_case(table));
        let near = meant(name, here.map(|c| c.name.as_str()).collect());
        return clean(&format!("no column '{name}' in {table}{near}"));
    }
    if let Some(name) = why.strip_prefix("no such table: ") {
        let near = meant(name, tables(false));
        let near = if near.is_empty() {
            "; if another program makes it, name its database with --db"
        } else {
            &near
        };
        return clean(&format!("there is no table '{name}'{near}"));
    }
    if let Some(near) = why.strip_prefix("near ").and_then(|w| w.strip_suffix(": syntax error")) {
        return clean(&format!("this is no SQL, near {near}"));
    }
    clean(&format!("the database would refuse this: {why}"))
}

/// Which values a column keeps as they are, by the rules of SQLite for the word of its type.
#[derive(PartialEq, Clone, Copy)]
enum Keeps {
    Whole,
    Text,
    Fractions,
    Any,
}

fn keeps(kind: &str) -> Keeps {
    let kind = kind.to_ascii_uppercase();
    let has = |words: &[&str]| words.iter().any(|w| kind.contains(w));
    if has(&["INT"]) {
        Keeps::Whole
    } else if has(&["CHAR", "CLOB", "TEXT"]) {
        Keeps::Text
    } else if has(&["REAL", "FLOA", "DOUB"]) {
        Keeps::Fractions
    } else {
        Keeps::Any
    }
}

impl Look {
    fn wrong(&mut self, at: usize, line: u32, why: String) {
        self.found.wrong.push(Problem { statement: at, line, why: clean(&why) });
    }

    fn remark(&mut self, at: usize, line: u32, why: String) {
        self.found.remarks.push(Problem { statement: at, line, why: clean(&why) });
    }

    fn one(&mut self, at: usize, s: &Statement) -> Result<(), Wrong> {
        // It fits, and still does not work: the engine only finds that out by doing it.
        let seen = self.tables.look(asked(s)).and_then(|seen| match self.unmade.get(&s.sql) {
            Some(why) => Err(why.clone()),
            None => Ok(seen),
        });
        let seen = match seen {
            Ok(_) if self.virtual_refuses(s) => {
                self.wrong(
                    at,
                    s.line(),
                    "a virtual table such as this one needs a PRAGMA, which no program may use".into(),
                );
                return Ok(());
            }
            Ok(seen) => seen,
            Err(Wrong::Slow) => return Err(Wrong::Slow),
            Err(Wrong::No(why, byte)) => {
                // This statement made the table or column itself, or it finds it there already.
                let there = why.contains("already exists") || why.contains("duplicate column");
                if !(there && change(&s.sql).is_some()) {
                    self.found.wrong.push(problem(at, s, byte, &why, &self.columns));
                }
                return Ok(());
            }
        };
        let Some(fields) = &s.fields else { return Ok(()) };
        if fields.len() != seen.len() {
            // A column that is added while the program runs is not there before.
            let grows = names(&s.sql).len() < seen.len() && self.words.iter().any(|w| w.comes);
            if !grows {
                let many = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
                let why = format!(
                    "this query gives {}, and the struct has {}",
                    many(seen.len(), "column"),
                    many(fields.len(), "field")
                );
                self.wrong(at, s.line(), why);
            }
            return Ok(());
        }
        self.fits(at, s, fields, &seen);
        Ok(())
    }

    /// Compares each column of a typed query with its field.
    fn fits(&mut self, at: usize, s: &Statement, fields: &[(String, String)], seen: &[Seen]) {
        let (sums, first) = (summed(&s.sql), joined_to(&s.sql));
        for (nth, ((field, ty), column)) in fields.iter().zip(seen).enumerate() {
            let (plain, optional) = ty.strip_suffix('?').map_or((ty.as_str(), false), |plain| (plain, true));
            let Some((table, name)) = &column.from else {
                if let (Some(Some(sum)), false) = (sums.get(nth), optional) {
                    let why = format!("{sum}() gives NULL if there are no rows, and '{field}' cannot hold that; write coalesce({sum}(...), 0) or make it an Option");
                    self.remark(at, s.line(), why);
                }
                continue;
            };
            let declared = || {
                format!(
                    "'{name}' of {table} is {}",
                    if column.kind.is_empty() { "of no type" } else { &column.kind }
                )
            };
            match (keeps(&column.kind), plain) {
                (Keeps::Text, "Int" | "Bool") | (Keeps::Fractions, "Int" | "Bool" | "Id") => {
                    let why =
                        format!("{}, so it never fits the field '{field}', which is {plain}", declared());
                    self.wrong(at, s.line(), why);
                    continue;
                }
                (Keeps::Whole | Keeps::Fractions, "Str" | "Id") => {
                    let why = format!(
                        "{}, and a number in it does not fit the field '{field}', which is {plain}",
                        declared()
                    );
                    self.remark(at, s.line(), why);
                }
                _ => {}
            }
            if optional {
                continue;
            }
            let missing = first.as_ref().is_some_and(|first| !first.eq_ignore_ascii_case(table));
            let why = if missing {
                Some("the join gives NULL where nothing fits".to_string())
            } else {
                self.empty(table, name)
            };
            if let Some(why) = why {
                let why = format!("'{name}' of {table} can be NULL, and '{field}' cannot hold that: {why}; make the field an Option, or the column NOT NULL");
                self.remark(at, s.line(), why);
            }
        }
    }

    /// Whether the machine would refuse a statement for a virtual table, however right it is.
    fn virtual_refuses(&self, s: &Statement) -> bool {
        change(&s.sql).is_none()
            && names(&s.sql).iter().any(|n| self.virtual_tables.contains(n) || n.starts_with("pragma_"))
            && self.tables.forbidden(&s.sql)
    }

    /// How NULL gets into a column of a table that only this program fills.
    fn empty(&mut self, table: &str, name: &str) -> Option<String> {
        if !self.own {
            return None;
        }
        let key = (table.to_ascii_lowercase(), name.to_ascii_lowercase());
        if let Some(known) = self.empty.get(&key) {
            return known.clone();
        }
        let same = |c: &&Column| c.table.eq_ignore_ascii_case(table) && c.name.eq_ignore_ascii_case(name);
        let column = self.columns.iter().find(same).filter(|c| !c.filled);
        let how =
            |w: &Words, default| Some(format!("line {} {}", w.line, w.empties(&key.0, &key.1, default)?));
        let why = column.and_then(|c| self.words.iter().find_map(|w| how(w, c.default)));
        self.empty.insert(key, why.clone());
        why
    }
}

/// Every column of the tables that the program makes, as far as they can be known without a database.
pub(crate) fn known(statements: &[Statement], migrations: &[Migration]) -> Vec<Column> {
    let Ok(tables) = BUDGET.tables() else { return Vec::new() };
    let stopped = migrations
        .iter()
        .flat_map(|m| &m.statements)
        .any(|sql| change(sql).is_some() && tables.make(sql).is_err());
    let own = || statements.iter().filter(|s| s.migration.is_none()).map(|s| s.sql.as_str());
    if stopped || own().any(|sql| change(sql) == Some(Change::Lost)) {
        return Vec::new();
    }
    tables.make_all(own().filter(|sql| makes(sql)));
    tables.all()
}

/// Migrations that did not run yet and add a column which rows that are there cannot have.
pub(crate) fn unfilled(
    statements: &[Statement],
    ran: usize,
    database: Option<&Path>,
) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (at, s) in statements.iter().enumerate().filter(|(_, s)| s.migration.is_some_and(|m| m >= ran)) {
        let Some(Change::Column { table, column, empty: true, required: true }) = change(&s.sql) else {
            continue;
        };
        if database.is_none_or(|path| doom_vm::holds_rows(path, &table)) {
            let why = format!(
                "'{column}' is NOT NULL and has no DEFAULT, so this stops as soon as {table} has a row"
            );
            out.push((at, why));
        }
    }
    out
}

/// What a migration takes away or changes, for a person who has to agree.
pub(crate) fn takes(m: &Migration) -> Vec<&'static str> {
    let mut all: Vec<_> = m.statements.iter().filter_map(|sql| rewrites(sql)).collect();
    all.dedup();
    all
}
