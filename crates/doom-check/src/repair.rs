//! Repairs that have one right answer, as changes to the text of a program.
//!
//! What stands here is only a proposal. Whoever uses it checks the changed program again and drops a
//! proposal that does not remove its finding. No proposal gives a program something that it did not have:
//! none adds a capability, `public`, `shared`, `expect` or a grant.

mod key;
mod sql;

use crate::words::{body, identifier, inner, Source};
use doom_code::Builtin;
use std::ops::Range;

/// Text that takes the place of a part of one module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub module: usize,
    /// In bytes.
    pub at: Range<usize>,
    pub new: String,
}

/// The codes for which there can be a repair.
pub const REPAIRED: [&str; 6] = ["B005", "B013", "B020", "B021", "B040", "B042"];

/// The words of a program, read once for all of its findings.
pub struct Repairs<'a>(Vec<Source<'a>>);

impl<'a> Repairs<'a> {
    /// `texts` are the modules of the program.
    pub fn new(texts: impl IntoIterator<Item = &'a str>) -> Repairs<'a> {
        Repairs(texts.into_iter().map(Source::new).collect())
    }

    /// Proposals for a finding with this code and message in this line, the likeliest first.
    pub fn proposals(&self, module: usize, line: u32, code: &str, msg: &str) -> Vec<Vec<Edit>> {
        let Some(source) = self.0.get(module) else { return Vec::new() };
        let one = |(at, new): (Range<usize>, String)| vec![Edit { module, at, new }];
        let both = |edits: [(Range<usize>, String); 2]| edits.into_iter().flat_map(one).collect();
        match code {
            "B005" => imported_twice(source, line).into_iter().map(one).collect(),
            "B013" => unused(source, line, msg).into_iter().map(|at| one((at, String::new()))).collect(),
            "B020" => joined(source, line).into_iter().map(one).collect(),
            "B021" => quoted(source, line).into_iter().map(both).collect(),
            "B040" => flagged(source, line, msg).into_iter().map(both).collect(),
            "B042" => key::text(&self.0, module, line).into_iter().map(one).collect(),
            _ => Vec::new(),
        }
    }
}

/// The second import of a module changes nothing.
fn imported_twice(s: &Source, line: u32) -> Vec<(Range<usize>, String)> {
    let imports = |i: &usize| s.word(*i) == "import" && identifier(s.word(*i + 1));
    let all: Vec<usize> = (0..s.len()).filter(imports).collect();
    let again = |i: &&usize| {
        (s.line(**i) == line || s.line(**i + 1) == line)
            && all.iter().any(|j| j < *i && s.word(*j + 1) == s.word(**i + 1))
    };
    all.iter().filter(again).filter_map(|i| Some((s.without(*i..*i + 2)?, String::new()))).collect()
}

/// What `needs` lists and nothing uses: the capability or the key that the message names.
fn unused(s: &Source, line: u32, msg: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    for start in (0..s.len()).filter(|i| s.word(*i) == "needs") {
        let mut entries: Vec<Range<usize>> = Vec::new();
        let mut i = start + 1;
        loop {
            let from = i;
            i += if s.word(i + 1) == "." { 3 } else { 1 };
            let open = i;
            if s.word(open) == "(" {
                let Some(end) = s.closed(open) else { return found };
                i = end;
            }
            entries.push(from..i);
            if s.word(i) != "," {
                break;
            }
            i += 1;
        }
        for (nth, entry) in entries.iter().enumerate() {
            if s.line(entry.start) != line && s.line(start) != line {
                continue;
            }
            let open = (entry.start..entry.end).find(|i| s.word(*i) == "(");
            let name: String = (entry.start..open.unwrap_or(entry.end)).map(|i| s.word(i)).collect();
            if !msg.starts_with(&format!("'{name}' is declared")) {
                // One key or header that nothing sends, of several.
                let params = open.and_then(|open| s.arguments(open)).unwrap_or_default();
                let named = |what: &str| msg.strip_prefix(what).and_then(|m| m.split(' ').next());
                let mark = match name.as_str() {
                    "net.key" => named("the key ").map(|key| format!("<{key}>")),
                    "net.header" => named("the header ").map(|header| format!(" {header}: ")),
                    _ => None,
                };
                let sent = |n: &usize| {
                    let text = params.get(*n).map(|p| s.word(p.start)).unwrap_or_default();
                    mark.as_ref().is_some_and(|mark| text.contains(mark.as_str()))
                };
                if params.len() > 1 {
                    found.extend((0..params.len()).filter(sent).filter_map(|n| s.unlisted(&params, n)));
                }
                continue;
            }
            found.extend(match entries.len() {
                1 => s.without(start..entry.end),
                _ => s.unlisted(&entries, nth),
            });
        }
    }
    found
}

/// A text that is put together where one literal is needed. As one literal it says the same if it only has
/// literal parts, if the values stand in a page, or if each stands alone between quotes in SQL. Elsewhere
/// in SQL a value could be meant as the name of a column.
fn joined(s: &Source, line: u32) -> Vec<(Range<usize>, String)> {
    let mut found = Vec::new();
    for (_, b, open) in s.calls(line) {
        for arg in s.arguments(open).unwrap_or_default() {
            found.extend(join(s, b, arg));
        }
    }
    found
}

fn join(s: &Source, b: Builtin, arg: Range<usize>) -> Option<(Range<usize>, String)> {
    if s.commented(arg.clone()) {
        return None;
    }
    let page = b == Builtin::Html;
    let sql = matches!(b, Builtin::DbQuery | Builtin::DbExec);
    let (mut out, mut parts, mut texts, mut value) = (String::new(), 0, 0, false);
    let mut i = arg.start;
    while i < arg.end {
        if let Some(text) = inner(s.word(i)) {
            if value && sql && !text.starts_with('\'') {
                return None;
            }
            out += text;
            (value, texts) = (false, texts + 1);
            i += 1;
        } else {
            // `str(n)` is the text that a page shows for `n` anyway.
            let shown = page && s.word(i) == "str" && s.word(i + 1) == "(";
            let (name, end) = path(s, if shown { i + 2 } else { i })?;
            if (shown && s.word(end) != ")") || !(page || sql && out.ends_with('\'')) {
                return None;
            }
            out += &format!("{{{name}}}");
            value = true;
            i = end + usize::from(shown);
        }
        parts += 1;
        match s.word(i) {
            _ if i == arg.end => {}
            "+" if i + 1 < arg.end => i += 1,
            _ => return None,
        }
    }
    let whole = parts > 1 && texts > 0 && !(value && sql);
    if sql && !hole_places(&out) {
        return None;
    }
    whole.then(|| (s.start(arg.start)..s.end(arg.end - 1), format!("\"{out}\"")))
}

/// Whether each text of a statement that has a hole is only that hole, and stands where a value can.
fn hole_places(out: &str) -> bool {
    let values = sql::values(out);
    out.match_indices("'{").all(|(at, _)| values.iter().any(|v| v.start == at + 1))
}

/// `name` or `name.field` from this token on, and the position after it.
fn path(s: &Source, i: usize) -> Option<(String, usize)> {
    let mut name = s.word(i).to_string();
    let mut end = i + 1;
    while s.word(end) == "." && identifier(s.word(end + 1)) {
        name = format!("{name}.{}", s.word(end + 1));
        end += 2;
    }
    identifier(s.word(i)).then_some((name, end))
}

/// `LIKE '%{word}%'`: the text is joined in a line of its own, and bound as a whole.
fn quoted(s: &Source, line: u32) -> Vec<[(Range<usize>, String); 2]> {
    let mut found = Vec::new();
    for (first, b, open) in s.calls(line) {
        let text = open + 1;
        let Some((quotes, sql)) = body(s.word(text)) else { continue };
        if !matches!(b, Builtin::DbQuery | Builtin::DbExec) || s.word(text + 1) != ")" {
            continue;
        }
        let (Some(piece), Some(before)) = (between_quotes(sql), statement(s, first)) else { continue };
        let value = sql.get(piece.clone()).unwrap_or_default();
        let name = free(s, if value.contains('%') { "pattern" } else { "value" });
        let at = s.start(text) + quotes;
        // With the quotes around it.
        let whole = at + piece.start - 1..at + piece.end + 1;
        found.extend(named(s, before, &name, &format!("\"{value}\""), whole));
    }
    found
}

/// Gives a value a name in a line before a statement that begins its own line, and writes the name where the value
/// stood.
fn named(
    s: &Source,
    statement: usize,
    name: &str,
    value: &str,
    at: Range<usize>,
) -> Option<[(Range<usize>, String); 2]> {
    let start = s.start(statement);
    let indent = s.text.get(..start).and_then(|t| t.rsplit('\n').next()).unwrap_or_default();
    // The end of a long text can stand there.
    let own = indent.trim().is_empty();
    own.then(|| [(start..start, format!("let {name} = {value}\n{indent}")), (at, format!("{{{name}}}"))])
}

/// `required="{text}"`: the attribute is there or not, so the text is compared with an empty one before. That
/// is what a text says elsewhere that is written where yes or no is meant.
fn flagged(s: &Source, line: u32, msg: &str) -> Vec<[(Range<usize>, String); 2]> {
    let attribute = msg.strip_prefix('\'').and_then(|m| m.split_once("' says something by being there"));
    let Some((attribute, _)) = attribute.filter(|(_, rest)| rest.contains("found Str;")) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (first, b, open) in s.calls(line) {
        let text = open + 1;
        let Some((quotes, page)) = body(s.word(text)).filter(|_| b == Builtin::Html) else { continue };
        let Some(before) = statement(s, first) else { continue };
        for hole in values_of(page, attribute) {
            let value = page.get(hole.start + 1..hole.end - 1).unwrap_or_default();
            let name = free(s, &format!("is_{}", attribute.to_ascii_lowercase()));
            let at = s.start(text) + quotes;
            found.extend(named(
                s,
                before,
                &name,
                &format!("{value} != \"\""),
                at + hole.start..at + hole.end,
            ));
        }
    }
    found
}

/// Each `{name}` that is the whole value of this attribute.
fn values_of(page: &str, attribute: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    for (at, _) in page.match_indices(attribute) {
        let after = page.get(at + attribute.len()..).unwrap_or_default();
        let value = after.trim_start().strip_prefix('=').map(|v| v.trim_start().trim_start_matches('\\'));
        let Some(value) = value.and_then(|v| v.strip_prefix(['"', '\''])) else { continue };
        let Some(end) = value.find('}').filter(|_| value.starts_with('{')) else { continue };
        let start = page.len() - value.len();
        let closed =
            value.get(end + 1..).is_some_and(|v| v.trim_start_matches('\\').starts_with(['"', '\'']));
        let apart = page.get(..at).is_some_and(|t| t.ends_with(|c: char| c.is_ascii_whitespace()));
        if closed && apart {
            found.push(start..start + end + 1);
        }
    }
    found
}

/// The first text between quotes in a statement that has one value and something around it.
fn between_quotes(sql: &str) -> Option<Range<usize>> {
    sql::values(sql).into_iter().find(|at| {
        let part = sql.get(at.clone()).unwrap_or_default();
        let hole = part.matches('{').count() == 1 && part.matches('}').count() == 1;
        let around = !(part.starts_with('{') && part.ends_with('}'));
        hole && around && !part.contains(['\\', '\n', '"'])
    })
}

/// The first token of the statement around a call, if a line before it runs right before the call: the
/// statement begins with the line, and the call belongs to it and not to a statement, a branch or a list
/// inside of it. There a name can have another value, or none before.
fn statement(s: &Source, call: usize) -> Option<usize> {
    let line = s.line(call);
    let first = (0..=call).rev().take_while(|i| s.line(*i) == line).last()?;
    // A condition of `while` is asked again each time.
    if !s.begins_statement(first) || s.word(first) == "while" {
        return None;
    }
    let mut open = Vec::new();
    for i in first..call {
        match s.word(i) {
            "{" | "=>" | "&&" | "||" | "??" => return None,
            "(" | "[" => open.push(i),
            ")" | "]" => drop(open.pop()),
            _ if i > first && s.begins_statement(i) => return None,
            _ => {}
        }
    }
    let begins = call == first || !s.begins_statement(call);
    // `[value for name in list]` gives the value a name that stands behind it.
    let each = |open: &usize| {
        s.word(*open) == "[" && s.closed(*open).is_none_or(|end| (*open..end).any(|i| s.word(i) == "for"))
    };
    (begins && !open.iter().any(each)).then_some(first)
}

/// A name that no word of the module has.
fn free(s: &Source, name: &str) -> String {
    let taken = |name: &str| (0..s.len()).any(|i| s.word(i).contains(name));
    let numbered = (2..).map(|n| format!("{name}_{n}"));
    std::iter::once(name.to_string()).chain(numbered).find(|n| !taken(n)).unwrap_or_default()
}
