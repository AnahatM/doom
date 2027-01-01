//! How much there is to read in a statement once every name in it is replaced by what it stands for.
//!
//! A view that names another view twice, which names a third one twice, is short as a text and very long for the
//! engine, and the engine does not count this work. So it is counted here, before the engine begins. The number is
//! rather too large: a name counts wherever it stands, also where it is the name of a column. Triggers do not
//! multiply like this, because the engine reads each of them once for a statement.

use super::{tokens, Name, Sign, Token};
use std::collections::{HashMap, HashSet};

/// What the tables, views and triggers of a database add to a statement that names them.
#[derive(Debug, Clone, Default)]
pub struct Sizes {
    /// What a table or a view stands for in a query.
    one: HashMap<String, u64>,
    after: HashMap<String, After>,
}

/// What a change to a table sets off: its triggers, and the tables that refer to it.
#[derive(Debug, Clone, Default)]
struct After {
    words: u64,
    names: Vec<String>,
}

/// Something with a text of its own.
#[derive(Default)]
struct Node {
    /// Its words, and the sizes of what it names and nobody defines here.
    own: u64,
    /// What it names, as often as it names it.
    names: Vec<usize>,
}

/// A part of a statement behind `WITH name AS`, by its words.
struct Part {
    name: String,
    from: usize,
    to: usize,
}

/// Where the bracket closes that opens at each word.
fn closing(all: &[Token]) -> HashMap<usize, usize> {
    let (mut open, mut out) = (Vec::new(), HashMap::new());
    for (i, t) in all.iter().enumerate() {
        if *t == Sign("(") {
            open.push(i);
        } else if *t == Sign(")") {
            out.extend(open.pop().map(|from| (from, i)));
        }
    }
    out.extend(open.into_iter().map(|from| (from, all.len())));
    out
}

fn parts(all: &[Token]) -> Vec<Part> {
    if !all.iter().any(|t| t.is(&["with"])) {
        return Vec::new();
    }
    let closing = closing(all);
    let part = |at: usize| {
        let name = all.get(at)?.name()?;
        let before = all.get(at.checked_sub(1)?)?;
        if !(before.is(&["with", "recursive"]) || *before == Sign(",")) {
            return None;
        }
        // `name (columns) AS NOT MATERIALIZED ( ... )`.
        let mut next = at + 1;
        if all.get(next) == Some(&Sign("(")) {
            next = closing.get(&next)? + 1;
        }
        if !all.get(next)?.is(&["as"]) {
            return None;
        }
        next += 1;
        while all.get(next)?.is(&["not", "materialized"]) {
            next += 1;
        }
        let to = (all.get(next) == Some(&Sign("("))).then(|| closing.get(&next)).flatten()?;
        Some(Part { name: name.to_ascii_lowercase(), from: next, to: *to })
    };
    (0..all.len()).filter_map(part).collect()
}

/// Adds the nodes of one text: its parts, and then itself. `known` gives the size of a name from outside, or the
/// nodes that have it.
fn read(
    all: &[Token],
    nodes: &mut Vec<Node>,
    known: impl Fn(&str) -> (u64, Vec<usize>),
    itself: Option<usize>,
) -> usize {
    let parts = parts(all);
    let first = nodes.len();
    let mut here: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, p) in parts.iter().enumerate() {
        here.entry(&p.name).or_default().push(first + i);
    }
    nodes.extend(parts.iter().map(|_| Node::default()));
    let last = itself.unwrap_or_else(|| {
        nodes.push(Node::default());
        nodes.len() - 1
    });
    // The innermost part around a word holds it, and what is around that names the part.
    let mut around: Vec<usize> = Vec::new();
    let mut begins = parts.iter().enumerate().map(|(i, p)| (p.from, i)).collect::<HashMap<_, _>>();
    for (at, t) in all.iter().enumerate() {
        while around.last().and_then(|i| parts.get(*i)).is_some_and(|p| p.to <= at) {
            around.pop();
        }
        around.extend(begins.remove(&at));
        let Some(node) = nodes.get_mut(around.last().map_or(last, |i| first + i)) else { continue };
        node.own += 1;
        // `orders.id` is a column. What stands for a table is `orders` alone, or behind the name of a schema.
        let (Name { text, .. }, false) = (t, all.get(at + 1) == Some(&Sign("."))) else { continue };
        let name = text.to_ascii_lowercase();
        if let Some(own) = here.get(name.as_str()) {
            node.names.extend(own);
        } else {
            let (size, others) = known(&name);
            node.own = node.own.saturating_add(size);
            node.names.extend(others);
        }
    }
    last
}

/// The size of each node with all that it names. What names itself counts once.
fn solve(nodes: &[Node]) -> Vec<u64> {
    let mut sizes: Vec<Option<u64>> = vec![None; nodes.len()];
    let mut begun = vec![false; nodes.len()];
    for start in 0..nodes.len() {
        let mut waiting = vec![start];
        while let Some(&at) = waiting.last() {
            let (Some(node), Some(None)) = (nodes.get(at), sizes.get(at)) else {
                waiting.pop();
                continue;
            };
            if !std::mem::replace(&mut begun[at], true) {
                let open = |n: &&usize| sizes.get(**n) == Some(&None) && begun.get(**n) == Some(&false);
                waiting.extend(node.names.iter().filter(open));
                continue;
            }
            let of = |n: &usize| sizes.get(*n).copied().flatten().unwrap_or(1);
            sizes[at] = Some(node.names.iter().map(of).fold(node.own, u64::saturating_add));
            waiting.pop();
        }
    }
    sizes.into_iter().map(|s| s.unwrap_or(1)).collect()
}

/// What the engine reads for a statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// Its own words.
    Itself,
    /// These, and what every name in it stands for.
    Names,
    /// Everything in the database, to see whether it still fits.
    All,
}

pub fn reach(sql: &str) -> Reach {
    let tokens = tokens(sql);
    let has = |word: &str| tokens.iter().any(|t| t.is(&[word]));
    match tokens.first() {
        Some(first) if first.is(&["alter"]) => {
            if has("add") {
                Reach::Itself
            } else {
                Reach::All
            }
        }
        // A view and a trigger are read when something uses them.
        Some(first) if first.is(&["create"]) => {
            let kept = tokens.iter().take(4).any(|t| t.is(&["view", "trigger"]));
            if kept || !has("select") {
                Reach::Itself
            } else {
                Reach::Names
            }
        }
        _ => Reach::Names,
    }
}

/// Whether this text makes a view or a trigger, whichever is asked for.
fn makes(all: &[Token], what: &str) -> bool {
    let at = if all.get(1).is_some_and(|t| t.is(&["temp", "temporary"])) { 2 } else { 1 };
    all.first().is_some_and(|t| t.is(&["create"])) && all.get(at).is_some_and(|t| t.is(&[what]))
}

fn names(all: &[Token]) -> impl Iterator<Item = String> + '_ {
    all.iter().filter_map(|t| t.name()).map(str::to_ascii_lowercase)
}

impl Sizes {
    /// From the statements that made the tables, views and triggers, each with the name under which it takes
    /// effect. A trigger does so with its table.
    pub fn new(made: &[(String, String)]) -> Sizes {
        let made: Vec<_> = made.iter().map(|(name, sql)| (name.to_ascii_lowercase(), tokens(sql))).collect();
        let mut nodes: Vec<Node> = made.iter().map(|_| Node::default()).collect();
        let mut all: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, (name, text)) in made.iter().enumerate() {
            if !makes(text, "trigger") {
                all.entry(name).or_default().push(i);
            }
        }
        for (i, (_, text)) in made.iter().enumerate() {
            let known = |name: &str| (0, all.get(name).cloned().unwrap_or_default());
            if makes(text, "trigger") || makes(text, "view") {
                read(text, &mut nodes, known, Some(i));
            } else if let Some(node) = nodes.get_mut(i) {
                // Whoever names a table reads its columns, and not the tables that these refer to.
                node.own = text.len() as u64;
            }
        }
        let sizes = solve(&nodes);
        let size = |i: usize| sizes.get(i).copied().unwrap_or(0);
        let sum = |of: &Vec<usize>| of.iter().fold(0, |sum: u64, i| sum.saturating_add(size(*i)));
        let one: HashMap<String, u64> = all.iter().map(|(name, of)| (name.to_string(), sum(of))).collect();
        let mut after: HashMap<String, After> = HashMap::new();
        for (i, (name, text)) in made.iter().enumerate() {
            if makes(text, "trigger") {
                let own = after.entry(name.clone()).or_default();
                own.words = own.words.saturating_add(size(i));
                own.names.extend(names(text).filter(|n| one.contains_key(n)));
                continue;
            }
            // A row that goes can take the rows with it that refer to it, and one that comes looks for its own.
            for pair in text.windows(2) {
                let [word, to] = pair else { continue };
                let Some(to) = to.name().filter(|_| word.is(&["references"])).map(str::to_ascii_lowercase)
                else {
                    continue;
                };
                let there = one.get(&to).copied().unwrap_or(0);
                let own = after.entry(name.clone()).or_default();
                own.words = own.words.saturating_add(there);
                let other = after.entry(to).or_default();
                other.words = other.words.saturating_add(size(i));
                other.names.push(name.clone());
            }
        }
        Sizes { one, after }
    }

    /// All of them together, which is what it took to read them.
    pub fn whole(made: &[(String, String)]) -> u64 {
        made.iter().map(|(_, sql)| sql.len() as u64 / 8).sum()
    }

    /// All tables and views, each with what it names, without what is larger than `most`.
    pub fn every(&self, most: u64) -> u64 {
        self.one.values().filter(|size| **size <= most).fold(0, |sum, size| sum.saturating_add(*size))
    }

    /// Everything that there is, with the triggers.
    pub fn all(&self) -> u64 {
        self.after.values().fold(self.every(u64::MAX), |sum, a| sum.saturating_add(a.words))
    }

    /// What one name stands for.
    pub fn named(&self, name: &str) -> u64 {
        self.one.get(&name.to_ascii_lowercase()).copied().unwrap_or(0)
    }

    /// The words of a statement with those of everything that it names.
    pub fn of(&self, sql: &str) -> u64 {
        let mut nodes = Vec::new();
        let known = |name: &str| (self.one.get(name).copied().unwrap_or(0), Vec::new());
        let last = read(&tokens(sql), &mut nodes, known, None);
        solve(&nodes).get(last).copied().unwrap_or(u64::MAX)
    }

    /// The words of what a statement sets off if it changes something, one thing after the other. The engine reads
    /// each trigger once for a statement, however often it is reached.
    pub fn set_off(&self, sql: &str) -> u64 {
        let all = tokens(sql);
        let writes = |t: &Token| t.is(&["insert", "replace", "update", "delete", "drop"]);
        if all.first().is_some_and(|t| t.is(&["select"])) || !all.iter().any(writes) {
            return 0;
        }
        let mut waiting: Vec<String> = names(&all).collect();
        let (mut seen, mut sum) = (HashSet::new(), 0u64);
        while let Some(name) = waiting.pop() {
            let Some((name, after)) = self.after.get_key_value(&name) else { continue };
            if seen.insert(name) {
                sum = sum.saturating_add(after.words);
                waiting.extend(after.names.iter().filter(|n| !seen.contains(n)).cloned());
            }
        }
        sum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sizes(all: &[(&str, &str)]) -> Sizes {
        Sizes::new(&all.iter().map(|(name, sql)| (name.to_string(), sql.to_string())).collect::<Vec<_>>())
    }

    #[test]
    fn names_count_as_what_they_stand_for() {
        let none = sizes(&[]);
        assert_eq!(none.of("SELECT a FROM t"), 4);
        assert_eq!(none.of(""), 0);
        // The part has 5 words with its bracket, and is named three times, the first time by itself.
        assert_eq!(none.of("WITH c AS (SELECT a FROM t) SELECT a FROM c, c"), 10 + 3 * 5);
        assert_eq!(none.of("WITH c(x) AS NOT MATERIALIZED (SELECT a FROM t) SELECT 1"), 11 + 5);
        let some = sizes(&[
            ("v2", "CREATE VIEW v2 AS SELECT x.a FROM v1 x, v1 y"),
            ("V1", "CREATE VIEW v1 AS SELECT a FROM t"),
            ("t", "CREATE TABLE t (a TEXT)"),
            ("t", "CREATE TRIGGER r AFTER INSERT ON t BEGIN DELETE FROM u; END"),
        ]);
        let (t, v1) = (some.of("t"), some.of("V1"));
        assert!(t == 8 && v1 > t && some.of("v2") > 2 * v1, "{some:?}");
        // Only a change needs the trigger, which has 13 words and names its table.
        assert_eq!((some.of("DELETE FROM t"), some.set_off("DELETE FROM t")), (3 + 7, 13 + 7));
        assert_eq!((some.set_off("SELECT a FROM t"), some.set_off("DELETE FROM u")), (0, 0));
        assert_eq!(some.of("SELECT a FROM u"), 4);
        assert_eq!(some.of("SELECT v2.a, v2 . b"), 8);
        assert_eq!((some.named("V2"), some.named("u"), some.every(10)), (some.of("v2") - 1, 0, 7));
    }

    /// Tables that belong together are usual, and no reason to refuse anything.
    #[test]
    fn what_a_change_sets_off_counts_once() {
        let mut made: Vec<(String, String)> = Vec::new();
        for i in 0..200 {
            let to = [i / 2, i / 3, i / 5].map(|n| format!("x{n} TEXT REFERENCES t{n} ON DELETE CASCADE"));
            made.push((
                format!("t{i}"),
                format!("CREATE TABLE t{i} (id TEXT PRIMARY KEY, {})", to.join(", ")),
            ));
            let step = |n: usize| format!("INSERT INTO t{n} (id) VALUES (1); DELETE FROM t{n};");
            let text =
                format!("CREATE TRIGGER r{i} AFTER INSERT ON t{i} BEGIN {} {} END", step(i + 1), step(i + 2));
            made.push((format!("t{i}"), text));
        }
        let some = Sizes::new(&made);
        assert!(some.of("SELECT * FROM t0, t1") < 100);
        let all = some.set_off("DELETE FROM t0");
        assert!((50_000..100_000).contains(&all), "{all}");
        assert!(some.all() < 100_000, "{}", some.all());
    }

    #[test]
    fn some_statements_read_only_themselves() {
        for (sql, wanted) in [
            ("SELECT 1", Reach::Names),
            ("DELETE FROM v", Reach::Names),
            ("CREATE TABLE t (a TEXT)", Reach::Itself),
            ("CREATE TABLE t AS SELECT * FROM v", Reach::Names),
            ("CREATE TEMP VIEW v AS SELECT * FROM w", Reach::Itself),
            ("CREATE TRIGGER r AFTER INSERT ON t BEGIN SELECT 1; END", Reach::Itself),
            ("CREATE INDEX i ON t (a)", Reach::Itself),
            ("ALTER TABLE t ADD COLUMN b TEXT", Reach::Itself),
            ("ALTER TABLE t RENAME TO u", Reach::All),
            ("ALTER TABLE t DROP COLUMN b", Reach::All),
        ] {
            assert_eq!(reach(sql), wanted, "{sql}");
        }
        assert!(sizes(&[("a", "CREATE TABLE a (b)"), ("c", "CREATE VIEW c AS SELECT b FROM a")]).all() > 14);
    }

    #[test]
    fn what_doubles_is_large_and_soon_counted() {
        let start = std::time::Instant::now();
        let views: Vec<(String, String)> = (1..5_000)
            .rev()
            .map(|i| (format!("v{i}"), format!("CREATE VIEW v{i} AS SELECT x.a FROM v{0} x, v{0} y", i - 1)))
            .collect();
        let some = Sizes::new(&views);
        assert_eq!(some.of("SELECT a FROM v4999"), u64::MAX);
        assert!(some.of("SELECT a FROM v20") > 1 << 20);
        let more: String =
            (1..5_000).map(|i| format!(", c{i} AS (SELECT x.a FROM c{0} x, c{0} y)", i - 1)).collect();
        let with = |last: usize| {
            Sizes::default().of(&format!("WITH c0 AS (SELECT a FROM t){more} SELECT a FROM c{last}"))
        };
        assert_eq!(with(4_999), u64::MAX);
        assert!(with(20) > 1 << 20);
        // Parts inside of parts, names twice, circles and broken text.
        for sql in [
            "WITH a AS (WITH b AS (SELECT 1) SELECT * FROM b, b) SELECT * FROM a, a",
            "WITH RECURSIVE a AS (SELECT 1 UNION SELECT * FROM a) SELECT * FROM a",
            "WITH a AS (SELECT * FROM b), b AS (SELECT * FROM a) SELECT * FROM a",
            "WITH a AS (SELECT 1), a AS (SELECT 2) SELECT * FROM a",
            "WITH a AS (((((SELECT",
            "WITH a AS",
            "WITH",
            "))) , a AS (",
        ] {
            assert!(Sizes::default().of(sql) < 200, "{sql}");
        }
        let circle = sizes(&[
            ("a", "CREATE VIEW a AS SELECT * FROM b, b"),
            ("b", "CREATE VIEW b AS SELECT * FROM a, a"),
        ]);
        assert!(circle.of("SELECT * FROM a") < 200);
        assert!(start.elapsed().as_secs() < 2, "{:?}", start.elapsed());
    }

    /// Only what stands behind `WITH` is a part, and not everything that looks a little like it.
    #[test]
    fn other_brackets_are_no_parts() {
        let count = |sql: &str| parts(&tokens(sql)).len();
        assert_eq!(count("WITH a AS (SELECT 1), b(x) AS NOT MATERIALIZED (SELECT 2) SELECT 1"), 2);
        assert_eq!(count("WITH a AS (SELECT f(1), g(2)) SELECT d AS (1), e"), 1);
    }
}
