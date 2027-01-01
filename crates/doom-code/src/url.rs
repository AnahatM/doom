//! Filling values into a URL so that they cannot change where it leads.

use std::borrow::Cow;
use std::fmt::Write;
use std::ops::Range;

/// A piece of a URL: text the author wrote, or a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlPart<T, V> {
    Literal(T),
    Value(V),
}

impl<'a, V> UrlPart<&'a str, V> {
    /// The same with this text as the value, if it is one.
    pub fn with(&self, value: &'a str) -> UrlPart<&'a str, &'a str> {
        match self {
            UrlPart::Literal(t) => UrlPart::Literal(t),
            UrlPart::Value(_) => UrlPart::Value(value),
        }
    }
}

fn plain(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~')
}

/// Writes every byte except letters, digits and `-._~` as `%XX`. Most values, such as an id, have none of those.
pub fn percent_encoded(value: &str) -> Cow<'_, str> {
    if value.bytes().all(plain) {
        return Cow::Borrowed(value);
    }
    let mut out = String::with_capacity(value.len() * 3);
    for b in value.bytes() {
        if plain(b) {
            out.push(char::from(b));
        } else {
            // Writing to a String cannot fail.
            let _ = write!(out, "%{b:02X}");
        }
    }
    Cow::Owned(out)
}

/// Undoes percent-encoding; with `form`, `+` is a space. `None` if a `%` does not begin two hex digits
/// or the result is not UTF-8.
pub fn percent_decoded(text: &str, form: bool) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        out.push(match b {
            b'%' => {
                let mut digit = || char::from(bytes.next()?).to_digit(16);
                u8::try_from(digit()? * 16 + digit()?).ok()?
            }
            b'+' if form => b' ',
            b => b,
        });
    }
    String::from_utf8(out).ok()
}

/// The text of each part. A value at the start is a whole URL and stays as it is; any other value is
/// one piece of a URL and is percent-encoded. `None` if the finished URL is not acceptable: it has a
/// scheme other than http, https and mailto, or a piece became part of the host or a `.` or `..`.
pub fn fill<'a>(parts: &[UrlPart<&'a str, &'a str>]) -> Option<Vec<Cow<'a, str>>> {
    let size = |p: &UrlPart<&str, &str>| match p {
        UrlPart::Literal(t) | UrlPart::Value(t) => t.len(),
    };
    let mut url = String::with_capacity(parts.iter().map(size).sum());
    let mut pieces = Vec::new();
    let mut out = Vec::with_capacity(parts.len());
    for (i, part) in parts.iter().enumerate() {
        let text = match *part {
            UrlPart::Value(v) if i > 0 => percent_encoded(v),
            UrlPart::Value(v) | UrlPart::Literal(v) => Cow::Borrowed(v),
        };
        if i > 0 && matches!(part, UrlPart::Value(_)) {
            pieces.push(url.len()..url.len() + text.len());
        }
        url.push_str(&text);
        out.push(text);
    }
    acceptable(&url, &pieces).then_some(out)
}

/// Reads the URL as a browser does: `\` is `/`, any number of slashes may follow the scheme, and
/// `%2e` is a dot.
fn acceptable(url: &str, pieces: &[Range<usize>]) -> bool {
    const ENDS: [char; 4] = ['/', '\\', '?', '#'];
    let slash = |c: char| c == '/' || c == '\\';
    let end = |from: usize, ends: &[char]| {
        url.get(from..).and_then(|rest| rest.find(ends)).map_or(url.len(), |at| from + at)
    };
    // A browser drops control characters and leading spaces before it reads the rest.
    if url.contains(|c: char| c.is_ascii_control()) || url.starts_with(' ') {
        return false;
    }
    let start = url.get(..end(0, &ENDS)).unwrap_or_default();
    let mut path = 0;
    let mut host = false;
    if let Some(colon) = start.find(':') {
        let scheme = start.get(..colon).unwrap_or_default();
        if scheme.eq_ignore_ascii_case("mailto") {
            return true;
        }
        if !["http", "https"].iter().any(|s| scheme.eq_ignore_ascii_case(s)) {
            return false;
        }
        (path, host) = (colon + 1, true);
    }
    let rest = url.get(path..).unwrap_or_default();
    let slashes = rest.len() - rest.trim_start_matches(slash).len();
    if host || slashes >= 2 {
        path = end(path + slashes, &ENDS);
        // A piece may begin only after the character that ends the host.
        if pieces.iter().any(|p| p.start <= path) {
            return false;
        }
    }
    let last = end(path, &['?', '#']);
    let mut from = path;
    while from < last {
        let to = end(from, &ENDS).min(last);
        if pieces.iter().any(|p| from <= p.start && p.end <= to) {
            let segment = url.get(from..to).unwrap_or_default();
            // `%2e%2e` is the longest way to write one of the two.
            if segment.len() <= 6 && matches!(&*segment.to_ascii_lowercase().replace("%2e", "."), "." | "..")
            {
                return false;
            }
        }
        from = to + 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use UrlPart::{Literal as L, Value as V};

    fn url(parts: &[UrlPart<&str, &str>]) -> Option<String> {
        fill(parts).map(|p| p.concat())
    }

    #[test]
    fn decoding() {
        assert_eq!(percent_decoded("a%20b+c%C3%a9", false).as_deref(), Some("a b+c\u{e9}"));
        assert_eq!(percent_decoded("a%20b+c%2B", true).as_deref(), Some("a b c+"));
        for bad in ["%", "%2", "%2g", "%+1", "%ff", "%c0%af", "a%"] {
            assert_eq!(percent_decoded(bad, true), None, "{bad}");
        }
        let all: String = (0..=0x7f).map(char::from).chain(['\u{e9}', '\u{1f600}']).collect();
        assert_eq!(percent_decoded(&percent_encoded(&all), true), Some(all));
    }

    #[test]
    fn whole_urls_need_a_known_scheme() {
        for ok in
            ["", "/a", "a/b?c=d:e", "https://a.example/x", "HTTP://a", "mailto:a@b.example", "#x", "?a:b"]
        {
            assert_eq!(url(&[V(ok)]).as_deref(), Some(ok));
        }
        // Its `&` is escaped, so this is a path and a fragment.
        assert!(url(&[V("&#106;avascript:x")]).is_some());
        for bad in [
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            " javascript:alert(1)",
            "java\tscript:alert(1)",
            "\u{1}javascript:alert(1)",
            "java script:x",
            "data:text/html,x",
            "vbscript:x",
            "file:///etc/passwd",
            "x\\y:z\n",
            ":",
        ] {
            assert_eq!(url(&[V(bad)]), None, "{bad:?}");
        }
    }

    #[test]
    fn pieces_are_encoded_and_stay_in_their_place() {
        assert_eq!(url(&[L("/u/"), V("a/b?c#d&e=f g\u{e9}")]).unwrap(), "/u/a%2Fb%3Fc%23d%26e%3Df%20g%C3%A9");
        assert_eq!(url(&[L("https://a.example/?q="), V("..")]).unwrap(), "https://a.example/?q=..");
        assert_eq!(url(&[L("x"), V("javascript:y")]).unwrap(), "xjavascript%3Ay");
        assert_eq!(url(&[V("https://a.example/"), V("b")]).unwrap(), "https://a.example/b");
        assert_eq!(url(&[L("/a/"), V("..."), L("/b")]).unwrap(), "/a/.../b");
        assert_eq!(url(&[L("mailto:"), V("a?b")]).unwrap(), "mailto:a%3Fb");
    }

    #[test]
    fn pieces_cannot_reach_the_host_or_climb() {
        for bad in [
            &[L("https://"), V("evil.example"), L("/")][..],
            &[L("https://a.example"), V(".evil.example")],
            &[L("https:"), V("evil.example")],
            &[L("https:/"), V("evil.example")],
            &[L("//"), V("evil.example")],
            &[L("/\\"), V("evil.example")],
            &[L("///"), V("evil.example")],
            // A first value that is empty or a slash moves the next one into the host.
            &[V("/"), L("/"), V("evil.example")],
            &[L("/"), V(""), L("/"), V("evil.example")],
            &[L("/"), V(""), L("/logout")],
            &[V("https://a.example"), V(".evil.example")],
            &[V("javascript"), L(":"), V("alert")],
            &[L("/a/"), V(".."), L("/b")],
            &[L("/a/."), V("."), L("?x")],
            &[L("/a/%2e"), V(".")],
            &[L("/a/%2E%2"), V("e")],
            &[L("/a/"), V("."), V(".")],
            &[L("tel:"), V("1")],
        ] {
            assert_eq!(url(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_url_begins_with_no_space() {
        assert!(!acceptable(" /a", &[]) && !acceptable("/a\n", &[]) && acceptable("/a", &[]));
    }
}
