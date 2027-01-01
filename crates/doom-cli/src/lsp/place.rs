//! Positions in a text, and the addresses of files.

use serde_json::{json, Value};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// The line with this number, counted from 0, without its end.
pub(crate) fn line(text: &str, at: usize) -> &str {
    text.split('\n').nth(at).unwrap_or_default().trim_end_matches('\r')
}

/// Editors count in units of UTF-16.
fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

/// The byte in `line` at this position. A position beyond the end is the end.
fn byte(line: &str, unit: usize) -> usize {
    let mut left = unit;
    for (at, c) in line.char_indices() {
        if left < c.len_utf16() {
            return at;
        }
        left -= c.len_utf16();
    }
    line.len()
}

/// A part of one line, as bytes.
pub(crate) fn range(line_number: usize, line: &str, from: usize, to: usize) -> Value {
    let at =
        |byte: usize| json!({ "line": line_number, "character": units(line.get(..byte).unwrap_or(line)) });
    json!({ "start": at(from), "end": at(to) })
}

/// A whole line without the blanks around it.
pub(crate) fn whole(text: &str, at: usize) -> Value {
    let line = line(text, at);
    let end = line.trim_end().len();
    range(at, line, (line.len() - line.trim_start().len()).min(end), end)
}

/// Where the cursor is: the number of the line, the line, and the byte in it.
pub(crate) fn cursor<'t>(text: &'t str, position: &Value) -> Option<(usize, &'t str, usize)> {
    let number = |name: &str| usize::try_from(position.get(name)?.as_u64()?).ok();
    let at = number("line")?;
    let line = line(text, at);
    Some((at, line, byte(line, number("character")?)))
}

fn part(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.')
}

/// The name around the cursor, with the module or group before its dot, and where it stands.
pub(crate) fn word(line: &str, at: usize) -> Option<(&str, usize, usize)> {
    let (before, after) = line.split_at_checked(at)?;
    let from = before.len() - before.chars().rev().take_while(|c| part(*c)).count();
    let to = at + after.chars().take_while(|c| part(*c)).count();
    let word = line.get(from..to)?;
    let from = from + (word.len() - word.trim_start_matches('.').len());
    let word = word.trim_matches('.');
    (!word.is_empty()).then_some((word, from, from + word.len()))
}

/// A part of the text, given in bytes, that can go over several lines.
pub(crate) fn span(text: &str, at: &Range<usize>) -> Value {
    let position = |at: usize| {
        let before = text.get(..at).unwrap_or(text);
        let line = before.rsplit('\n').next().unwrap_or_default();
        json!({ "line": before.matches('\n').count(), "character": line.encode_utf16().count() })
    };
    json!({ "start": position(at.start), "end": position(at.end) })
}

/// Where `name` stands in the line as a word of its own.
pub(crate) fn locate(line: &str, name: &str) -> Option<usize> {
    let edge = |c: Option<char>| c.is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
    line.match_indices(name).map(|(at, _)| at).find(|at| {
        let (before, after) =
            (line.get(..*at).unwrap_or_default(), line.get(at + name.len()..).unwrap_or_default());
        edge(before.chars().next_back()) && edge(after.chars().next())
    })
}

/// The path in a `file:` address, or `None` for anything else.
pub(crate) fn path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // Nothing between the slashes means this computer.
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let mut bytes = Vec::new();
    let mut left = rest.bytes();
    while let Some(b) = left.next() {
        bytes.push(match b {
            b'%' => {
                let digit = |b: Option<u8>| char::from(b?).to_digit(16);
                u8::try_from(digit(left.next())? * 16 + digit(left.next())?).ok()?
            }
            b'?' | b'#' => return None,
            b => b,
        });
    }
    let text = String::from_utf8(bytes).ok().filter(|t| !t.contains('\0'))?;
    // `/c:/folder` on Windows.
    let drive = cfg!(windows) && text.as_bytes().get(2) == Some(&b':');
    Some(PathBuf::from(if drive { text.get(1..)?.to_string() } else { text }))
}

pub(crate) fn uri(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from(if text.starts_with('/') { "file://" } else { "file:///" });
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~:".contains(&b) {
            out.push(char::from(b));
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}

/// The same for every spelling of a path that means one file here.
pub(crate) fn key(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.replace('/', "\\").to_lowercase()
    } else {
        text.into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_as_editors_do() {
        let text = "a\r\n\u{1f600} text.split(x)\n";
        let at = |line, character| cursor(text, &json!({ "line": line, "character": character }));
        assert_eq!(at(1, 3), Some((1, "\u{1f600} text.split(x)", 5)));
        assert_eq!(at(0, 99), Some((0, "a", 1)));
        assert_eq!(at(9, 9), Some((9, "", 0)));
        assert_eq!(word(line(text, 1), 8), Some(("text.split", 5, 15)));
        assert_eq!(
            range(1, line(text, 1), 5, 15),
            json!({ "start": { "line": 1, "character": 3 }, "end": { "line": 1, "character": 13 } })
        );
        assert_eq!((word("a (b)", 2), word("..", 1), word("\u{e9}x", 2)), (None, None, Some(("x", 2, 3))));
        assert_eq!((locate("let xy = x", "x"), locate("xx", "x")), (Some(9), None));
    }

    #[test]
    fn addresses_and_paths() {
        let file = if cfg!(windows) { "c:\\a b\\\u{e9}#.doom" } else { "/a b/\u{e9}#.doom" };
        let address = uri(Path::new(file));
        assert!(address.starts_with("file:///") && address.ends_with("a%20b/%C3%A9%23.doom"), "{address}");
        assert_eq!(path(&address).map(|p| key(&p)), Some(key(Path::new(file))));
        for bad in [
            "untitled:a",
            "https://a/b",
            "file://server/share",
            "file:///a%",
            "file:///a%zz",
            "file:///a?b",
            "file:///%00",
            "file:///%ff",
        ] {
            assert_eq!(path(bad), None, "{bad}");
        }
    }
}
