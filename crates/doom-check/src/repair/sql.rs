//! Where the text of a statement holds a value. A text in quotes can also be the name of a table or of a
//! column, and what looks like one can stand in a comment.

use std::ops::Range;

/// A word, a sign, or what stands between the quotes of a text.
struct Piece<'a> {
    text: &'a str,
    at: Range<usize>,
    quoted: bool,
}

/// The pieces of a statement as it is written in a source, without comments and quoted names. Nothing after a
/// quote that is never closed.
fn pieces(sql: &str) -> Vec<Piece<'_>> {
    let mut found = Vec::new();
    let mut at = 0;
    let from = |at: usize| sql.get(at..).unwrap_or_default();
    // The position after `end`, looked for from `start` on.
    let after = |start: usize, end: &str| from(start).find(end).map(|n| start + n + end.len());
    while let Some(c) = from(at).chars().next() {
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let next = match c {
            '-' if from(at).starts_with("--") => after(at, "\n"),
            '/' if from(at).starts_with("/*") => after(at + 2, "*/"),
            '"' | '`' => after(at + 1, &c.to_string()),
            '[' => after(at + 1, "]"),
            '\'' => {
                let end = after(at + 1, "'");
                let text = end.map(|end| at + 1..end - 1);
                // A doubled quote stands for one in the text, and this is not the end of it.
                match (end, text) {
                    (Some(end), Some(_)) if from(end).starts_with('\'') => {
                        let mut end = end + 1;
                        loop {
                            match after(end, "'") {
                                Some(next) if from(next).starts_with('\'') => end = next + 1,
                                next => break next,
                            }
                        }
                    }
                    (Some(end), Some(at)) => {
                        let text = sql.get(at.clone()).unwrap_or_default();
                        found.push(Piece { text, at, quoted: true });
                        Some(end)
                    }
                    _ => None,
                }
            }
            c if word(c) => {
                let end = at + from(at).find(|c| !word(c)).unwrap_or(from(at).len());
                found.push(Piece { text: sql.get(at..end).unwrap_or_default(), at: at..end, quoted: false });
                Some(end)
            }
            c => {
                let end = at + c.len_utf8();
                if !c.is_whitespace() {
                    found.push(Piece {
                        text: sql.get(at..end).unwrap_or_default(),
                        at: at..end,
                        quoted: false,
                    });
                }
                Some(end)
            }
        };
        let Some(next) = next else { break };
        at = next;
    }
    found
}

/// The texts in quotes that can be bound as a value, by their places without the quotes.
pub(super) fn values(sql: &str) -> Vec<Range<usize>> {
    let pieces = pieces(sql);
    let is = |p: &Piece, words: &[&str]| !p.quoted && words.iter().any(|w| p.text.eq_ignore_ascii_case(w));
    // Nothing can be bound where a table is made.
    if !pieces.first().is_some_and(|p| is(p, &["select", "insert", "update", "delete", "replace", "with"])) {
        return Vec::new();
    }
    let mut found = Vec::new();
    // Whether the last word of this kind is one that values follow, and not names.
    let mut listed = false;
    for (i, p) in pieces.iter().enumerate() {
        if is(p, &["values", "select", "where", "on", "having"]) {
            listed = true;
        } else if is(p, &["from", "join", "into", "update", "set", "as", "with", "using", "returning"]) {
            listed = false;
        }
        let Some(before) = i.checked_sub(1).and_then(|i| pieces.get(i)).filter(|_| p.quoted) else {
            continue;
        };
        // `x'00'` is no text.
        let apart = before.at.end + 1 < p.at.start || !before.text.ends_with(char::is_alphanumeric);
        let compared =
            is(before, &["=", "<", ">", "|", "like", "glob", "between", "and", "or", "then", "else"]);
        if apart && (compared || listed && is(before, &["(", ",", "select"])) {
            found.push(p.at.clone());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::values;

    #[test]
    fn values_and_nothing_else() {
        for (sql, wanted) in [
            ("SELECT a FROM t WHERE a LIKE '%{w}%' AND b = 'x'", &["%{w}%", "x"][..]),
            ("SELECT 'a', b || 'c', 'd' FROM t WHERE a IN ('e', 'f')", &["a", "c", "d", "e", "f"]),
            ("INSERT INTO t ('n', b) VALUES ('v', 'w')", &["v", "w"]),
            ("INSERT INTO 'n' SELECT 'v' AS 'n' FROM 'n' JOIN 'n' ON a = 'v'", &["v", "v"]),
            ("UPDATE 'n' SET 'n' = 'v', 'n' = 'v' WHERE a > 'v'", &["v"; 3]),
            ("SELECT a FROM t WHERE a = 'it''s' OR b = '''' OR c = 'x'", &["x"]),
            ("SELECT a -- don't = 'no'\n FROM t WHERE a = 'v' /* = 'no' */", &["v"]),
            ("SELECT \"o'c\", `o'c`, [o'c] FROM t WHERE a = 'v'", &["v"]),
            ("SELECT a FROM t WHERE a = x'00' OR a LIKE'v'", &[]),
            ("CREATE TABLE t (a TEXT DEFAULT 'n', CHECK (a = 'n'))", &[]),
            ("SELECT a FROM t WHERE a = 'open", &[]),
            ("", &[]),
        ] {
            let found: Vec<_> = values(sql).into_iter().map(|at| &sql[at]).collect();
            assert_eq!(found, wanted, "{sql}");
        }
    }
}
