//! What a statement does to the tables of a database, as far as its words tell.

use super::{items, tokens, Name, Sign, Text, Token};

/// What a statement does that is not about rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Makes a table with this name.
    Table(String),
    /// Adds a column to a table. `empty` says that the rows which are there get no value.
    Column { table: String, column: String, empty: bool, required: bool },
    /// Makes something else, such as an index.
    Other,
    /// Takes something away or gives it another name, so that the tables depend on the order of statements.
    Lost,
}

/// The name at the start, behind `IF NOT EXISTS` and the name of a schema.
fn named(rest: &[Token]) -> Option<(&str, &[Token])> {
    let skip = if rest.first()?.is(&["if"]) { rest.iter().position(|t| t.is(&["exists"]))? + 1 } else { 0 };
    match rest.get(skip..)? {
        [_, Sign("."), name, after @ ..] | [name, after @ ..] => Some((name.name()?, after)),
        [] => None,
    }
}

/// Both of these names in the form in which they can be compared.
fn lower(name: &str) -> String {
    name.to_ascii_lowercase()
}

/// What the statement does to the tables, or `None` if it only works with rows.
pub fn change(sql: &str) -> Option<Change> {
    let tokens = tokens(sql);
    let (first, rest) = tokens.split_first()?;
    if first.is(&["drop"]) {
        return Some(Change::Lost);
    }
    if first.is(&["alter"]) {
        let (table, rest) = named(rest.get(1..)?)?;
        let (word, rest) = rest.split_first()?;
        if !word.is(&["add"]) {
            return Some(Change::Lost);
        }
        let rest = if rest.first()?.is(&["column"]) { rest.get(1..)? } else { rest };
        let (column, definition) = rest.split_first()?;
        let has = |word: &str| definition.iter().any(|t| t.is(&[word]));
        let required = definition.windows(2).any(|w| w[0].is(&["not"]) && w[1].is(&["null"]));
        let empty = !has("default") && !has("generated") && !has("as");
        return Some(Change::Column { table: lower(table), column: lower(column.name()?), empty, required });
    }
    if first.is(&["create"]) {
        let at = rest.iter().position(|t| t.is(&["table"])).filter(|at| *at <= 1);
        return match at {
            Some(at) => Some(Change::Table(lower(named(rest.get(at + 1..)?)?.0))),
            None => Some(Change::Other),
        };
    }
    None
}

/// A word for a statement that takes data away or writes other data in its place, and `None` for one that
/// only adds.
pub fn rewrites(sql: &str) -> Option<&'static str> {
    let tokens = tokens(sql);
    let has = |words: &[&str]| tokens.iter().any(|t| t.is(words));
    let first = tokens.first()?;
    if first.is(&["drop"]) {
        // An index and a view hold nothing of their own.
        return has(&["table"]).then_some("deletes a table");
    }
    if first.is(&["alter"]) {
        return match change(sql) {
            Some(Change::Lost) if has(&["drop"]) => Some("deletes a column"),
            Some(Change::Lost) => Some("gives something another name"),
            _ => None,
        };
    }
    if has(&["delete"]) && !first.is(&["create"]) {
        return Some("deletes rows");
    }
    if (has(&["update"]) || has(&["replace"])) && !first.is(&["create"]) {
        return Some("changes rows");
    }
    None
}

/// The table into which a statement puts new rows, and the columns that get a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Insert {
    pub table: String,
    /// `None` for all of them.
    pub columns: Option<Vec<String>>,
}

pub fn inserts(sql: &str) -> Option<Insert> {
    let tokens = tokens(sql);
    if !tokens.first()?.is(&["insert", "replace", "with"]) {
        return None;
    }
    let into = tokens.iter().position(|t| t.is(&["into"]))?;
    let (table, rest) = named(tokens.get(into + 1..)?)?;
    let columns = match rest.split_first() {
        Some((Sign("("), rest)) => {
            let end = rest.iter().position(|t| *t == Sign(")"))?;
            let names = items(rest.get(..end)?).into_iter().filter_map(|i| i.first()?.name());
            Some(names.map(lower).collect())
        }
        _ => None,
    };
    Some(Insert { table: lower(table), columns })
}

/// The names that are given the value NULL in so many words.
pub fn emptied(sql: &str) -> Vec<String> {
    let tokens = tokens(sql);
    if !tokens.first().is_some_and(|t| t.is(&["update"])) {
        return Vec::new();
    }
    let sets = tokens.windows(3).filter(|w| w[1] == Sign("=") && w[2].is(&["null"]));
    sets.filter_map(|w| w[0].name().map(lower)).collect()
}

/// Whether the statement says NULL among the values of an INSERT.
pub fn gives_null(sql: &str) -> bool {
    tokens(sql).iter().any(|t| t.is(&["null"]))
}

/// The table that a query begins with, if others are joined to it whose columns can be missing.
pub fn joined_to(sql: &str) -> Option<String> {
    let tokens = tokens(sql);
    if !tokens.iter().any(|t| t.is(&["left", "right", "full"])) || !tokens.iter().any(|t| t.is(&["join"])) {
        return None;
    }
    // From a RIGHT or FULL join, the first table can be missing as well.
    if tokens.iter().any(|t| t.is(&["right", "full"])) {
        return Some(String::new());
    }
    let from = tokens.iter().position(|t| t.is(&["from"]))?;
    named(tokens.get(from + 1..)?).map(|(name, _)| lower(name))
}

/// For each column of a query, the function that gives NULL if there is no row.
pub fn summed(sql: &str) -> Vec<Option<String>> {
    let tokens = tokens(sql);
    let (Some(from), false) =
        (tokens.iter().position(|t| t.is(&["from"])), tokens.iter().any(|t| t.is(&["group"])))
    else {
        return Vec::new();
    };
    let list = if tokens.first().is_some_and(|t| t.is(&["select"])) { tokens.get(1..from) } else { None };
    let one = |item: &[Token]| match item {
        [Name { text, quoted: false }, Sign("("), rest @ ..] => {
            let rest = match rest {
                [before @ .., word, Name { .. } | Text(_)] if word.is(&["as"]) => before,
                [before @ .., Name { .. }] => before,
                all => all,
            };
            let count = |sign| rest.iter().filter(|t| **t == Sign(sign)).count();
            let alone = rest.last() == Some(&Sign(")")) && count("(") + 1 == count(")");
            let sums = ["sum", "max", "min", "avg"].iter().any(|f| text.eq_ignore_ascii_case(f));
            // max(a, b) of two values is another function.
            (alone && sums && !rest.contains(&Sign(","))).then(|| lower(text))
        }
        _ => None,
    };
    items(list.unwrap_or_default()).into_iter().map(one).collect()
}

/// Whether the word stands in the statement as a name.
pub fn names(sql: &str) -> Vec<String> {
    tokens(sql)
        .iter()
        .filter_map(|t| if let Name { text, .. } = t { Some(lower(text)) } else { None })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_statement_does_to_the_tables() {
        let table = |name: &str| Some(Change::Table(name.into()));
        let column =
            |empty, required| Some(Change::Column { table: "t".into(), column: "c".into(), empty, required });
        for (sql, wanted) in [
            ("CREATE TABLE t (a)", table("t")),
            ("create temp table if not exists main.\"My T\" (a)", table("my t")),
            ("CREATE UNIQUE INDEX i ON t (a)", Some(Change::Other)),
            ("CREATE VIEW table_1 AS SELECT 1", Some(Change::Other)),
            ("ALTER TABLE T ADD COLUMN c TEXT", column(true, false)),
            ("ALTER TABLE t ADD c TEXT NOT NULL", column(true, true)),
            ("ALTER TABLE t ADD c TEXT NOT NULL DEFAULT ''", column(false, true)),
            ("ALTER TABLE t DROP COLUMN c", Some(Change::Lost)),
            ("ALTER TABLE t RENAME c TO d", Some(Change::Lost)),
            ("DROP TABLE t", Some(Change::Lost)),
            ("-- CREATE\nSELECT 1", None),
            ("DELETE FROM t", None),
            ("ALTER TABLE", None),
            ("", None),
        ] {
            assert_eq!(change(sql), wanted, "{sql}");
        }
    }

    #[test]
    fn what_takes_data_away() {
        for (sql, takes) in [
            ("DROP TABLE t", true),
            ("DROP INDEX i", false),
            ("ALTER TABLE t DROP COLUMN c", true),
            ("ALTER TABLE t RENAME TO u", true),
            ("ALTER TABLE t ADD COLUMN c TEXT DEFAULT 'drop'", false),
            ("UPDATE t SET a = 1", true),
            ("DELETE FROM t", true),
            ("WITH x AS (SELECT 1) DELETE FROM t", true),
            ("INSERT OR REPLACE INTO t VALUES (1)", true),
            ("INSERT INTO t VALUES ('delete')", false),
            ("CREATE TABLE t (a TEXT REFERENCES u ON DELETE CASCADE)", false),
        ] {
            assert_eq!(rewrites(sql).is_some(), takes, "{sql}");
        }
    }

    #[test]
    fn where_a_value_can_be_missing() {
        let some = |table: &str, columns: Option<&[&str]>| {
            let columns = columns.map(|all| all.iter().map(|c| c.to_string()).collect());
            Some(Insert { table: table.into(), columns })
        };
        for (sql, wanted) in [
            ("INSERT INTO T (a, \"B\") VALUES (?, ?)", some("t", Some(&["a", "b"]))),
            ("insert or ignore into main.t values (?)", some("t", None)),
            ("INSERT INTO t SELECT * FROM u", some("t", None)),
            ("UPDATE t SET a = NULL", None),
            ("INSERT", None),
        ] {
            assert_eq!(inserts(sql), wanted, "{sql}");
        }
        assert_eq!(emptied("UPDATE t SET a = NULL, b = ? WHERE c IS NULL"), ["a"]);
        assert_eq!(joined_to("SELECT a FROM t JOIN u ON 1"), None);
        assert_eq!(joined_to("SELECT a FROM T x LEFT JOIN u ON 1").as_deref(), Some("t"));
        let sum = |f: &str| Some(f.to_string());
        assert_eq!(
            summed("SELECT sum(a), Max(b) AS m, max(a, b), count(*), coalesce(sum(a), 0), sum(a) + 1, max(b) IS NULL FROM t"),
            [sum("sum"), sum("max"), None, None, None, None, None]
        );
        assert_eq!(summed("SELECT sum(a) FROM t GROUP BY b"), []);
        assert_eq!(summed("SELECT"), []);
    }

    #[test]
    fn words_in_another_place_mean_nothing() {
        assert_eq!(change("CREATE VIEW v AS SELECT 1 AS table"), Some(Change::Other));
        assert_eq!(change("CREATE TEMP TABLE t (a)"), Some(Change::Table("t".into())));
        assert!(inserts("CREATE TRIGGER g AFTER DELETE ON a BEGIN INSERT INTO b VALUES (1); END").is_none());
        assert_eq!(joined_to("SELECT left FROM t"), None);
        assert_eq!(joined_to("SELECT a FROM t LEFT JOIN u"), Some("t".into()));
    }
}
