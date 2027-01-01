//! What the text of a SQL statement says about references to records (SPEC.md section 6.6).
//!
//! The text is constant, so the compiler and the runtime can both read it. This is not a SQL parser.
//! It knows words, quotes, comments and brackets, and it finds mistakes, not disguises.

use crate::id::names_record;

#[path = "sql_size.rs"]
mod size;
pub use size::{reach, Reach, Sizes};

#[path = "sql_tables.rs"]
mod tables;
pub use tables::{change, emptied, gives_null, inserts, joined_to, names, rewrites, summed, Change, Insert};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    /// A word, or a name in quotes.
    Name { text: String, quoted: bool },
    /// Text in single quotes. SQLite also accepts it as the name of a new column.
    Text(String),
    /// `?`: the next bound value.
    Mark,
    /// Anything else, such as `<=` or `(`. A number is `0`, whichever it is.
    Sign(&'static str),
}

use Token::{Mark, Name, Sign, Text};

const SIGNS: [&str; 24] = [
    "==", "<=", ">=", "<>", "!=", "||", "->", "=", "<", ">", "(", ")", ",", ".", "*", "+", "-", "/", "%",
    ";", "&", "|", "~", ":",
];

fn tokens(sql: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut rest = sql;
    while let Some(c) = rest.chars().next() {
        let tail = rest.get(c.len_utf8()..).unwrap_or_default();
        let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
        rest = match c {
            '-' if tail.starts_with('-') => tail.split_once('\n').map_or("", |(_, after)| after),
            '/' if tail.starts_with('*') => {
                tail.get(1..).and_then(|t| t.split_once("*/")).map_or("", |(_, after)| after)
            }
            '\'' | '"' | '`' | '[' => {
                let (text, after) = quoted(tail, if c == '[' { ']' } else { c });
                out.push(if c == '\'' { Text(text) } else { Name { text, quoted: true } });
                after
            }
            '?' => {
                out.push(Mark);
                tail
            }
            c if word(c) => {
                let end = rest.find(|c| !word(c)).unwrap_or(rest.len());
                let (text, after) = rest.split_at_checked(end).unwrap_or((rest, ""));
                let number = c.is_ascii_digit();
                out.push(if number { Sign("0") } else { Name { text: text.into(), quoted: false } });
                after
            }
            _ => match SIGNS.iter().find(|s| rest.starts_with(**s)) {
                Some(s) => {
                    out.push(Sign(s));
                    rest.get(s.len()..).unwrap_or_default()
                }
                None => tail,
            },
        };
    }
    out
}

/// The text up to the closing quote, in which a doubled quote stands for one, and what follows.
fn quoted(rest: &str, close: char) -> (String, &str) {
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        if c == close {
            if close == ']' || !chars.as_str().starts_with(close) {
                break;
            }
            chars.next();
        }
        out.push(c);
    }
    (out, chars.as_str())
}

impl Token {
    /// Whether it is one of these keywords.
    fn is(&self, words: &[&str]) -> bool {
        matches!(self, Name { text, quoted: false } if words.iter().any(|w| text.eq_ignore_ascii_case(w)))
    }

    fn name(&self) -> Option<&str> {
        match self {
            Name { text, .. } | Text(text) => Some(text),
            Mark | Sign(_) => None,
        }
    }
}

/// The names of columns in a condition, without those of functions and tables.
fn columns_in(part: &[Token]) -> impl Iterator<Item = &str> {
    part.iter().enumerate().filter_map(|(i, t)| match (t, part.get(i + 1)) {
        (_, Some(Sign("(" | "."))) => None,
        (t, _) if t.is(&COMPARE) || t.is(&["and", "as", "not", "null", "escape", "collate"]) => None,
        (Name { text, .. }, _) => Some(text.as_str()),
        _ => None,
    })
}

/// Splits at commas that are not inside brackets of their own.
fn items(part: &[Token]) -> Vec<&[Token]> {
    let mut depth = 0i64;
    part.split(|t| {
        match t {
            Sign("(") => depth += 1,
            Sign(")") => depth -= 1,
            _ => {}
        }
        depth == 0 && *t == Sign(",")
    })
    .collect()
}

/// What a query shows in one column of its result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    /// `*` or something that cannot be told apart.
    Unknown,
    /// A column as it is stored.
    Column(String),
    /// The result of a calculation with these words, some of which are columns.
    Computed(Vec<String>),
}

impl Shown {
    /// Whether it holds the reference to a record, as far as names tell.
    pub fn record(&self) -> bool {
        match self {
            Shown::Unknown => false,
            Shown::Column(name) => names_record(name),
            Shown::Computed(words) => words.iter().any(|w| names_record(w)),
        }
    }
}

/// What the columns of a query show, in order. The list ends early at a `*`.
pub fn shown(sql: &str) -> Vec<Shown> {
    let tokens = tokens(sql);
    let mut depth = 0i64;
    let mut from = None;
    let mut to = tokens.len();
    for (i, t) in tokens.iter().enumerate() {
        match t {
            Sign("(") => depth += 1,
            Sign(")") => depth -= 1,
            _ if depth != 0 => {}
            t if from.is_none() => from = t.is(&["select"]).then_some(i + 1),
            t if t.is(&["from", "where", "union", "intersect", "except", "order", "limit"]) => {
                to = i;
                break;
            }
            _ => {}
        }
    }
    let mut list = from.and_then(|from| tokens.get(from..to)).unwrap_or_default();
    while let Some((first, rest)) = list.split_first().filter(|(first, _)| first.is(&["distinct", "all"])) {
        let _ = first;
        list = rest;
    }
    let mut out = Vec::new();
    for item in items(list).into_iter().filter(|item| !item.is_empty()) {
        if item.last() == Some(&Sign("*")) {
            out.push(Shown::Unknown);
            break;
        }
        out.push(column(item));
    }
    out
}

fn column(item: &[Token]) -> Shown {
    // `table.column AS other`, where `AS` may be missing.
    let mut plain = item;
    if let [before @ .., last, Name { .. } | Text(_)] = item {
        if last.is(&["as"]) {
            plain = before;
        } else if matches!(last, Name { .. }) {
            plain = item.get(..item.len() - 1).unwrap_or_default();
        }
    }
    let path = plain.iter().enumerate().all(|(i, t)| match t {
        Name { .. } => i % 2 == 0,
        t => i % 2 == 1 && *t == Sign("."),
    });
    match plain.last() {
        Some(Name { text, .. }) if path && plain.len() % 2 == 1 => return Shown::Column(text.clone()),
        _ => {}
    }
    Shown::Computed(calculated(plain))
}

/// The columns whose value a calculation can show.
fn calculated(item: &[Token]) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i64;
    // The rest of the brackets at this depth decides which rows count, and is not shown.
    let mut skip = None;
    for (i, t) in item.iter().enumerate() {
        depth += i64::from(*t == Sign("(")) - i64::from(*t == Sign(")"));
        if skip.is_some_and(|from| depth >= from) {
            continue;
        }
        skip = None;
        let next = item.get(i + 1);
        if t.is(&["from"]) && depth > 0 {
            skip = Some(depth);
        } else if t.is(&["count", "exists"]) && next == Some(&Sign("(")) {
            // How many there are says nothing about which.
            skip = Some(depth + 1);
        } else if let (Name { text, .. }, false) = (t, next == Some(&Sign("."))) {
            out.push(text.clone());
        }
    }
    out
}

/// A bound value, by position, and the columns it is compared with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compared {
    pub value: usize,
    pub columns: Vec<String>,
}

const COMPARE: [&str; 7] = ["is", "in", "like", "glob", "between", "match", "regexp"];
/// Words that end one condition or value and begin another.
const SPLIT: [&str; 25] = [
    "and",
    "or",
    "where",
    "on",
    "having",
    "set",
    "select",
    "from",
    "values",
    "join",
    "using",
    "when",
    "then",
    "else",
    "case",
    "end",
    "group",
    "order",
    "by",
    "limit",
    "offset",
    "union",
    "intersect",
    "except",
    "returning",
];

/// Which columns each bound value of a statement is compared with, or replaces in an `UPDATE`.
pub fn compared(sql: &str) -> Vec<Compared> {
    let tokens = tokens(sql);
    let mut out = Vec::new();
    let (mut start, mut depth, mut marks) = (0, 0i64, 0);
    let mut between = false;
    for i in 0..=tokens.len() {
        let token = tokens.get(i);
        let ends = match token {
            None => true,
            Some(Sign("(")) => {
                depth += 1;
                false
            }
            Some(Sign(")")) => {
                depth -= 1;
                false
            }
            Some(Sign(",")) => depth <= 0,
            Some(t) if t.is(&["between"]) => {
                between = true;
                false
            }
            // The second bound of BETWEEN belongs to the same condition.
            Some(t) if between && t.is(&["and"]) => {
                between = false;
                false
            }
            Some(t) => t.is(&SPLIT),
        };
        if !ends {
            continue;
        }
        let part = tokens.get(start..i).unwrap_or_default();
        (start, depth, between) = (i + 1, 0, false);
        let compares = |t: &Token| {
            matches!(t, Sign("=" | "==" | "<" | ">" | "<=" | ">=" | "<>" | "!=")) || t.is(&COMPARE)
        };
        let values = part.iter().filter(|t| **t == Mark).count();
        if values > 0 && part.iter().any(compares) {
            let columns: Vec<String> = columns_in(part).map(String::from).collect();
            out.extend((marks..marks + values).map(|value| Compared { value, columns: columns.clone() }));
        }
        marks += values;
    }
    out
}

/// The column of a new table, or the new column of a table, that would number the records.
pub fn numbers_records(sql: &str) -> Option<String> {
    let tokens = tokens(sql);
    let mut rest = tokens.as_slice();
    let mut take = |words: &[&str]| {
        let (first, after) = rest.split_first()?;
        first.is(words).then(|| rest = after)
    };
    if take(&["alter"]).is_some() {
        take(&["table"])?;
        let add = rest.iter().position(|t| t.is(&["add"]))?;
        let mut definition = rest.get(add + 1..)?;
        if let Some((first, after)) = definition.split_first().filter(|(first, _)| first.is(&["column"])) {
            let _ = first;
            definition = after;
        }
        return numbering(definition, false);
    }
    take(&["create"])?;
    let _ = take(&["temp", "temporary"]);
    take(&["table"])?;
    let open = rest.iter().position(|t| *t == Sign("("))?;
    // `CREATE TABLE t AS SELECT ... ( ... )` defines no columns.
    if rest.get(..open)?.iter().any(|t| t.is(&["as"])) {
        return None;
    }
    let mut depth = 0i64;
    let close = rest.iter().skip(open).position(|t| {
        depth += i64::from(*t == Sign("(")) - i64::from(*t == Sign(")"));
        depth == 0
    });
    let body = rest.get(open + 1..close.map_or(rest.len(), |close| open + close))?;
    let definitions = items(body);
    let mut keys = Vec::new();
    for d in &definitions {
        if d.first()?.is(&["constraint", "primary", "unique", "check", "foreign"]) {
            let key = d.windows(2).position(|w| matches!(w, [a, b] if a.is(&["primary"]) && b.is(&["key"])));
            keys.extend(key.and_then(|at| d.get(at + 2..)).into_iter().flat_map(items_of_brackets));
        }
    }
    let alone = if let [key] = keys.as_slice() { Some(*key) } else { None };
    definitions.iter().find_map(|d| {
        let name = d.first()?.name()?;
        numbering(d, alone.is_some_and(|key| key.eq_ignore_ascii_case(name)))
    })
}

/// The names in `(a, b DESC)`.
fn items_of_brackets(part: &[Token]) -> Vec<&str> {
    let end = part.iter().position(|t| *t == Sign(")")).unwrap_or(part.len());
    let inside = part.get(1..end).unwrap_or_default();
    items(inside).into_iter().filter_map(|i| i.first()?.name()).collect()
}

/// The name of the column that this defines, if it numbers the records.
fn numbering(definition: &[Token], mut key: bool) -> Option<String> {
    let (name, rest) = definition.split_first()?;
    let name = name.name()?;
    if name.is_empty() || definition.first()?.is(&["constraint", "primary", "unique", "check", "foreign"]) {
        return None;
    }
    let ends = [
        "constraint",
        "primary",
        "not",
        "null",
        "unique",
        "check",
        "default",
        "collate",
        "references",
        "generated",
        "as",
    ];
    let end = rest.iter().position(|t| t.is(&ends)).unwrap_or(rest.len());
    let kind: Vec<String> =
        rest.get(..end).unwrap_or_default().iter().filter_map(Token::name).map(str::to_uppercase).collect();
    let kind = kind.join(" ");
    key |= rest.iter().any(|t| t.is(&["primary"]));
    // These are the types in which SQLite keeps a number as a number.
    let number = ["INT", "NUM", "DEC", "REAL", "FLOA", "DOUB", "SERIAL"].iter().any(|t| kind.contains(t));
    let numbers = if names_record(name) { number || kind.is_empty() } else { key && kind.contains("INT") };
    numbers.then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_query_shows() {
        // A column by its name, a calculation as + with the number of a record in it and as - without.
        let form = |s: &Shown| match s {
            Shown::Unknown => "*".to_string(),
            Shown::Column(name) => name.clone(),
            Shown::Computed(_) => if s.record() { "+" } else { "-" }.to_string(),
        };
        for (sql, wanted) in [
            ("SELECT id, text FROM notes", &["id", "text"][..]),
            ("select distinct n.id as x, \"order_id\" y, [a b] FROM notes n", &["id", "order_id", "a b"]),
            ("SELECT count(id), COUNT(DISTINCT n.id) + 1, count(*) FROM n", &["-", "-", "-"]),
            ("SELECT max(id), CAST(id AS TEXT), id || '', id + 1, last_insert_rowid()", &["+"; 5]),
            ("SELECT count(id) + id, coalesce(a, 'id'), id.a || 'x' FROM id", &["+", "-", "-"]),
            ("SELECT a, * FROM t", &["a", "*"]),
            ("SELECT n.* FROM n", &["*"]),
            ("WITH x AS (SELECT id FROM n) SELECT a, (SELECT max(b) FROM c) FROM x", &["a", "-"]),
            ("SELECT /* id, */ a -- , id\n, b FROM t", &["a", "b"]),
            ("SELECT id", &["id"]),
            ("SELECT 1, 'id', ?", &["-", "-", "-"]),
            // Which rows a query inside brackets counts is not shown, but what it selects is.
            ("SELECT (SELECT count(*) FROM c WHERE c.note_id = n.id) AS comments, a FROM n", &["-", "a"]),
            ("SELECT EXISTS (SELECT id FROM c WHERE id = 1), (SELECT id FROM c), a FROM n", &["-", "+", "a"]),
            ("SELECT (SELECT a FROM c WHERE id = 1) || id FROM n", &["+"]),
            ("SELECT (SELECT (SELECT id FROM c) FROM d) FROM n", &["+"]),
            ("DELETE FROM t", &[]),
            ("", &[]),
        ] {
            assert_eq!(shown(sql).iter().map(form).collect::<Vec<_>>(), wanted, "{sql}");
        }
        let nr = Shown::Computed(vec!["nr".into()]);
        assert_eq!(shown("SELECT t.nr + 0 FROM t"), [nr]);
    }

    /// The columns each value is compared with.
    fn pairs(sql: &str) -> Vec<(usize, String)> {
        compared(sql).into_iter().map(|c| (c.value, c.columns.join(" "))).collect()
    }

    #[test]
    fn what_values_are_compared_with() {
        for (sql, wanted) in [
            ("SELECT a FROM t WHERE id = ? AND owner = ?", &[(0, "id"), (1, "owner")][..]),
            ("SELECT a FROM t WHERE owner = ? OR ? == t.\"id\"", &[(0, "owner"), (1, "id")]),
            ("SELECT ? FROM t WHERE id > ? ORDER BY id LIMIT ?", &[(1, "id")]),
            ("SELECT a FROM t WHERE id IN (?, ?) AND b = ?", &[(0, "id"), (1, "id"), (2, "b")]),
            ("SELECT a FROM t WHERE id BETWEEN 1 AND ? AND b = ?", &[(0, "id"), (1, "b")]),
            // INTEGER is not a column, but no column that matters has the name of a type.
            ("SELECT a FROM t WHERE id = CAST(? AS INTEGER)", &[(0, "id INTEGER")]),
            ("SELECT a FROM t WHERE (id, owner) = (?, ?)", &[(0, "id owner"), (1, "id owner")]),
            ("SELECT a FROM t WHERE owner || id = ?", &[(0, "owner id")]),
            ("SELECT a FROM t WHERE id IN (SELECT note_id FROM s WHERE person = ?)", &[(0, "person")]),
            ("SELECT CASE WHEN id = ? THEN ? ELSE b END FROM t", &[(0, "id")]),
            ("SELECT a FROM t JOIN s ON t.id = s.note_id WHERE s.name IS ?", &[(0, "name")]),
            ("UPDATE t SET text = ?, note_id = ? WHERE id = ?", &[(0, "text"), (1, "note_id"), (2, "id")]),
            ("INSERT INTO t (id, a) VALUES (?, ?)", &[]),
            ("DELETE FROM t WHERE lower(id) LIKE ?", &[(0, "id")]),
            ("SELECT a FROM t WHERE b = '? id' AND c = ? -- id = ?", &[(0, "c")]),
        ] {
            let wanted: Vec<(usize, String)> = wanted.iter().map(|(i, c)| (*i, c.to_string())).collect();
            assert_eq!(pairs(sql), wanted, "{sql}");
        }
    }

    #[test]
    fn tables_that_number_their_records() {
        for (sql, column) in [
            ("CREATE TABLE notes (id INTEGER PRIMARY KEY, text TEXT)", "id"),
            ("create temp table if not exists main.notes(\"id\" integer primary key autoincrement)", "id"),
            ("CREATE TABLE notes ('id' INTEGER, text TEXT)", "id"),
            ("CREATE TABLE notes (text TEXT, n INTEGER NOT NULL PRIMARY KEY)", "n"),
            ("CREATE TABLE notes (n BIGINT, text TEXT, PRIMARY KEY (n))", "n"),
            ("CREATE TABLE notes (n INT, CONSTRAINT k PRIMARY KEY (n DESC))", "n"),
            ("CREATE TABLE s (id TEXT PRIMARY KEY, note_id INTEGER)", "note_id"),
            ("CREATE TABLE s (id PRIMARY KEY)", "id"),
            ("CREATE TABLE s (id NUMERIC(8, 0) UNIQUE)", "id"),
            ("CREATE TABLE s (a TEXT, /* , */ orderId -- TEXT\n INT)", "orderId"),
            ("ALTER TABLE s ADD COLUMN note_id INTEGER", "note_id"),
            ("ALTER TABLE s ADD order_id INT DEFAULT 0", "order_id"),
        ] {
            assert_eq!(numbers_records(sql).as_deref(), Some(column), "{sql}");
        }
        for fine in [
            "CREATE TABLE notes (id TEXT PRIMARY KEY, owner TEXT, year INTEGER)",
            "CREATE TABLE notes (id UUID PRIMARY KEY, note_id CHAR(36))",
            "CREATE TABLE days (year INTEGER, month INTEGER, PRIMARY KEY (year, month))",
            "CREATE TABLE notes (a INTEGER, UNIQUE (a), CHECK (a > 0), FOREIGN KEY (a) REFERENCES b(id))",
            "CREATE TABLE notes (a TEXT DEFAULT 'id INTEGER PRIMARY KEY')",
            "CREATE TABLE notes AS SELECT (id) FROM old",
            "CREATE VIEW v (id) AS SELECT 1",
            "CREATE INDEX i ON notes (id)",
            "ALTER TABLE s ADD COLUMN public_id TEXT",
            "ALTER TABLE s RENAME TO id",
            "ALTER TABLE s DROP COLUMN id",
            "INSERT INTO notes (id) VALUES (1)",
            "CREATE TABLE",
            "CREATE TABLE t (",
            "",
        ] {
            assert_eq!(numbers_records(fine), None, "{fine}");
        }
    }

    #[test]
    fn broken_text_ends() {
        for sql in ["'", "\"a", "[", "/*", "--", "(((", ")))", "SELECT", "SELECT ,", "é = ?", "a = ? \u{0} b"]
        {
            let _ = (shown(sql), compared(sql), numbers_records(sql));
        }
    }
}
