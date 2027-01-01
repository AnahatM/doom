//! `id INTEGER PRIMARY KEY` to `id TEXT PRIMARY KEY`, if the rest of the program already uses random ids.

use crate::words::{body, identifier, inner, Source};
use doom_code::Builtin;
use std::ops::Range;

/// The words and signs of a statement, each with its place. A value `{name}` is one word.
fn words(sql: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(c) = sql.get(at..).and_then(|rest| rest.chars().next()) {
        let rest = sql.get(at..).unwrap_or_default();
        let len = match c {
            '{' => rest.find('}').map_or(rest.len(), |n| n + 1),
            c if c.is_alphanumeric() || c == '_' => {
                rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len())
            }
            c => c.len_utf8(),
        };
        // Quotes around a value do not matter: '{name}' is bound like {name}.
        if !c.is_whitespace() && c != '\'' {
            found.push((at, rest.get(..len).unwrap_or_default()));
        }
        at += len;
    }
    found
}

struct Statement<'a>(Vec<(usize, &'a str)>);

impl<'a> Statement<'a> {
    fn word(&self, i: usize) -> &'a str {
        self.0.get(i).map_or("", |w| w.1)
    }

    fn is(&self, i: usize, word: &str) -> bool {
        self.word(i).eq_ignore_ascii_case(word)
    }

    fn find(&self, word: &str) -> Option<usize> {
        (0..self.0.len()).find(|i| self.is(*i, word))
    }

    /// The parts of a list in brackets that begins at `open`, and the position after it. Only lists of single
    /// words are understood.
    fn list(&self, open: usize) -> Option<(Vec<&'a str>, usize)> {
        let mut found = Vec::new();
        let mut i = open;
        while matches!(self.word(i), "(" | ",") && (i == open) == (self.word(i) == "(") {
            found.push(self.word(i + 1));
            i += 2;
        }
        (self.word(i) == ")").then_some((found, i + 1))
    }
}

/// The place of the word `INTEGER`, and `TEXT` for it.
pub(super) fn text(all: &[Source], module: usize, line: u32) -> Option<(Range<usize>, String)> {
    let s = all.get(module)?;
    let (_, _, open) = s.calls(line).into_iter().find(|(_, b, _)| *b == Builtin::DbExec)?;
    let (quotes, sql) = body(s.word(open + 1))?;
    let made = Statement(words(sql));
    let table = made.word((0..made.0.len()).find(|i| made.is(*i, "(")).and_then(|i| i.checked_sub(1))?);
    let is_key = |i: &usize| made.is(*i, "INTEGER") && made.is(i + 1, "PRIMARY") && made.is(i + 2, "KEY");
    let number = (1..made.0.len()).find(is_key)?;
    let column = made.word(number - 1);
    // A table that numbers its rows itself is meant to be used without a key.
    if !made.is(0, "CREATE") || !identifier(column) || made.find("AUTOINCREMENT").is_some() {
        return None;
    }
    if !all.iter().all(|other| fits(other, table, column)) {
        return None;
    }
    let at = s.start(open + 1) + quotes + made.0.get(number)?.0;
    Some((at..at + "INTEGER".len(), "TEXT".into()))
}

/// Whether nothing in this module needs the key to be a number.
fn fits(s: &Source, table: &str, column: &str) -> bool {
    for i in 0..s.len() {
        // A field or parameter of this name that is a number, or a cell without a type.
        let number =
            s.word(i) == column && s.word(i + 1) == ":" && s.word(i + 2) != "Id" && !is_new(s, i + 2);
        let cell = s.word(i) == "[" && inner(s.word(i + 1)) == Some(column);
        if number || cell {
            return false;
        }
        let Some((_, sql)) = body(s.word(i)) else { continue };
        let said = Statement(words(sql));
        // A view or another table can count on the numbers too.
        let made_of = said.is(0, "CREATE") && said.find("SELECT").is_some() && said.find(table).is_some();
        if made_of || said.find("last_insert_rowid").is_some() {
            return false;
        }
        if said.find(table).is_some() && !said.is(0, "CREATE") && !uses(s, &said, table, column) {
            return false;
        }
    }
    true
}

/// Whether a statement fills or compares the key only with random ids.
fn uses(s: &Source, said: &Statement, table: &str, column: &str) -> bool {
    let id =
        |word: &str| word.strip_prefix('{').and_then(|w| w.strip_suffix('}')).is_some_and(|v| random(s, v));
    let mut from = 0;
    if let Some(into) = said.find("INTO") {
        let filled = || {
            let (columns, next) = said.list(into + 2)?;
            let (values, end) = said.list(next + 1).filter(|_| said.is(next, "VALUES"))?;
            let nth = columns.iter().position(|c| c.eq_ignore_ascii_case(column))?;
            values.get(nth).filter(|v| id(v)).map(|_| end)
        };
        match filled().filter(|_| said.is(into + 1, table)) {
            Some(end) => from = end,
            None => return false,
        }
    }
    let everything = said.find("SELECT").is_some_and(|i| said.word(i + 1) == "*");
    !everything
        && (from..said.0.len()).filter(|i| said.is(*i, column)).all(|i| {
            let before = i.checked_sub(1).map_or("", |i| said.word(i));
            let listed = (before == "," || before.eq_ignore_ascii_case("SELECT"))
                && (said.word(i + 1) == "," || said.is(i + 1, "FROM"))
                && said.find("FROM").is_some_and(|from| i < from);
            listed
                || said.word(i + 1) == "=" && id(said.word(i + 2)) && !said.is(0, "UPDATE")
                || said.is(0, "UPDATE")
                    && said.find("WHERE").is_some_and(|w| w < i)
                    && said.word(i + 1) == "="
                    && id(said.word(i + 2))
        })
}

/// Whether every variable and field of this name holds what `id.new()` made, or has the type Id. For
/// `order.id` that is the name of the field.
fn random(s: &Source, path: &str) -> bool {
    let name = path.rsplit('.').next().unwrap_or(path);
    let mut found = false;
    for i in (0..s.len()).filter(|i| s.word(*i) == name) {
        match s.word(i + 1) {
            "=" | ":" if is_new(s, i + 2) => found = true,
            ":" if s.word(i + 2) == "Id" => found = true,
            "=" | ":" => return false,
            // `for name in` and an arm such as `some(name) =>` bind it to something else.
            "in" => return false,
            "," | ")" if named_by_arm(s, i) => return false,
            _ => {}
        }
    }
    found
}

/// Whether `id.new(` stands here.
fn is_new(s: &Source, i: usize) -> bool {
    [i, i + 1, i + 2, i + 3].map(|i| s.word(i)) == ["id", ".", "new", "("]
}

/// Whether this name stands in the brackets of a pattern, as in `Paid(day, id) =>`.
fn named_by_arm(s: &Source, i: usize) -> bool {
    let list = (i..s.len()).take_while(|i| s.word(*i) == "," || identifier(s.word(*i))).last();
    list.is_some_and(|last| s.word(last + 1) == ")" && s.word(last + 2) == "=>")
}
