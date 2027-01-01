//! Reads a form with files (SPEC.md section 14.10): `multipart/form-data`, in the one way in which browsers
//! write it. Whatever else the standards allow is refused, because two readers would not agree on it.

use crate::request::{printable, unread, Fields, Refused, MALFORMED, TOO_LARGE, UNSUPPORTED};
use crate::room::Room;
use crate::wire::Source;
use doom_code::limits;
use std::collections::BTreeSet;
use std::fmt;
use std::io::Read;
use std::ops::Range;
use std::sync::Arc;

type Res<T> = Result<T, Refused>;

/// Bytes of all forms with files that are being read or answered. Many slow visitors could otherwise fill the
/// memory, and those who send no files are not in their way.
pub(crate) const ALL: usize = limits::UPLOAD * 8;
/// Fields and files of one form.
const PARTS: usize = 20;
/// Bytes of the lines before one of them.
const HEAD: usize = 2 * 1024;
/// Memory that a body begins with, and the least that it grows by. It grows only as bytes arrive.
const STEP: usize = 64 * 1024;

const FULL: Refused = Refused(503, "too many uploads at once");

/// The share of one of them, given back at its end.
struct Share {
    bytes: usize,
    of: Room,
}

impl Share {
    fn grow(&mut self, bytes: usize) -> Res<()> {
        if !self.of.take(bytes) {
            return Err(FULL);
        }
        self.bytes += bytes;
        Ok(())
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        self.of.give_back(self.bytes);
    }
}

/// The body of a request. Its files are parts of it and are never copied.
struct Body {
    bytes: Vec<u8>,
    /// `None` for a file that no visitor sent.
    _share: Option<Share>,
}

/// A file as a visitor sent it.
#[derive(Clone)]
pub(crate) struct Sent {
    /// What the visitor calls it. It can be anything.
    pub name: String,
    body: Arc<Body>,
    at: Range<usize>,
}

impl Sent {
    /// A file that no visitor sent.
    pub fn made(name: String, bytes: Vec<u8>) -> Sent {
        Sent { name, at: 0..bytes.len(), body: Arc::new(Body { bytes, _share: None }) }
    }

    pub fn bytes(&self) -> &[u8] {
        self.body.bytes.get(self.at.clone()).unwrap_or_default()
    }
}

impl fmt::Debug for Sent {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:?} with {} bytes", self.name, self.at.len())
    }
}

impl PartialEq for Sent {
    fn eq(&self, other: &Sent) -> bool {
        self.name == other.name && self.bytes() == other.bytes()
    }
}

impl Eq for Sent {}

/// The files of a form by the name of their field, in this order.
pub(crate) type Files = Vec<(String, Sent)>;

/// The line that stands between the parts. The visitor chooses it, so its form is narrow.
pub(crate) fn boundary(headers: &Fields) -> Res<&str> {
    let kind = headers.get("content-type").map_or("", String::as_str);
    let (kind, rest) = kind.split_once(';').unwrap_or((kind, ""));
    if !kind.trim().eq_ignore_ascii_case("multipart/form-data") || headers.contains_key("content-encoding") {
        return Err(UNSUPPORTED);
    }
    // With a second parameter, such as a charset, or with quotes around it, readers differ.
    let boundary = rest.trim_start_matches(' ').strip_prefix("boundary=").ok_or(MALFORMED)?;
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"'+_-.".contains(&b);
    let good = (1..=70).contains(&boundary.len())
        && boundary.bytes().all(plain)
        && boundary.bytes().any(|b| b.is_ascii_alphanumeric());
    if good {
        Ok(boundary)
    } else {
        Err(MALFORMED)
    }
}

/// Reads the body of a request with a form with files.
pub(crate) fn read<R: Read>(
    source: &mut Source<R>,
    length: usize,
    boundary: &str,
    room: &Room,
) -> Res<(Fields, Files)> {
    let mut share = Share { bytes: 0, of: room.clone() };
    let mut bytes = Vec::new();
    while bytes.len() < length {
        if bytes.len() == bytes.capacity() {
            // Never much more than has arrived, and still in few steps.
            let next = (bytes.len() + (bytes.len() / 8).max(STEP)).min(length);
            share.grow(next - bytes.len())?;
            bytes.reserve_exact(next - bytes.len());
        }
        let wanted = bytes.capacity().min(length) - bytes.len();
        source.fill(wanted, &mut bytes).map_err(unread)?;
    }
    split(Body { bytes, _share: Some(share) }, boundary)
}

/// Finds a text in bytes, in a time that no visitor can make longer (Knuth, Morris and Pratt).
struct Finder<'a> {
    wanted: &'a [u8],
    /// How much of the text is there already if a longer part of it turns out not to fit.
    shorter: Vec<usize>,
}

impl<'a> Finder<'a> {
    fn new(wanted: &'a [u8]) -> Self {
        let mut f = Finder { wanted, shorter: vec![0; wanted.len()] };
        let mut found = 0;
        for (at, byte) in wanted.iter().enumerate().skip(1) {
            found = f.next(found, *byte);
            if let Some(shorter) = f.shorter.get_mut(at) {
                *shorter = found;
            }
        }
        f
    }

    /// How much of the text is there after one more byte.
    fn next(&self, mut found: usize, byte: u8) -> usize {
        while self.wanted.get(found) != Some(&byte) {
            match found.checked_sub(1).and_then(|last| self.shorter.get(last)) {
                Some(shorter) => found = *shorter,
                None => return 0,
            }
        }
        found + 1
    }

    /// Where the text first stands at `from` or later.
    fn find(&self, bytes: &[u8], from: usize) -> Option<usize> {
        let mut found = 0;
        for (at, byte) in bytes.iter().enumerate().skip(from) {
            found = self.next(found, *byte);
            if found == self.wanted.len() {
                return Some(at + 1 - found);
            }
        }
        None
    }
}

/// The parts of a body: ordinary fields, and files.
fn split(body: Body, boundary: &str) -> Res<(Fields, Files)> {
    let body = Arc::new(body);
    let line = format!("--{boundary}");
    let finder = Finder::new(line.as_bytes());
    let (mut fields, mut files) = (Fields::new(), Files::new());
    let mut names = BTreeSet::new();
    let mut text = 0;
    let mut at = finder.find(&body.bytes, 0).filter(|at| *at == 0).ok_or(MALFORMED)?;
    loop {
        let rest = body.bytes.get(at + line.len()..).ok_or(MALFORMED)?;
        if let Some(end) = rest.strip_prefix(b"--") {
            // Nothing else may follow, because some readers would go on.
            return if matches!(end, b"" | b"\r\n") { Ok((fields, files)) } else { Err(MALFORMED) };
        }
        if !rest.starts_with(b"\r\n") {
            return Err(MALFORMED);
        }
        if names.len() >= PARTS {
            return Err(TOO_LARGE);
        }
        let start = at + line.len() + 2;
        // The text of the line stands nowhere else, or some reader would take it for one.
        at = finder.find(&body.bytes, start).ok_or(MALFORMED)?;
        let part = body.bytes.get(start..at).and_then(|part| part.strip_suffix(b"\r\n")).ok_or(MALFORMED)?;
        let head = part.windows(4).take(HEAD).position(|w| w == b"\r\n\r\n").ok_or(MALFORMED)?;
        let (head, content) = part.split_at_checked(head).ok_or(MALFORMED)?;
        let content = content.get(4..).ok_or(MALFORMED)?;
        let Head { name, file, typed } = Head::read(head).ok_or(MALFORMED)?;
        if !names.insert(name.clone()) {
            return Err(MALFORMED);
        }
        let Some(file) = file else {
            // A field that says what kind of text it is means more to some readers than to others.
            if typed {
                return Err(MALFORMED);
            }
            text += content.len();
            let value = std::str::from_utf8(content).ok().filter(|v| printable(v)).ok_or(MALFORMED)?;
            if text > limits::TEXT * 4 || value.chars().count() > limits::TEXT {
                return Err(TOO_LARGE);
            }
            fields.insert(name, value.into());
            continue;
        };
        if file.is_empty() {
            // Nobody chose a file.
            if content.is_empty() {
                continue;
            }
            return Err(MALFORMED);
        }
        let end = at - 2;
        files.push((name, Sent { name: file, body: body.clone(), at: end - content.len()..end }));
    }
}

/// What stands before the content of a part.
struct Head {
    name: String,
    /// The name of the file, if it is one. It is empty if nobody chose a file.
    file: Option<String>,
    /// Whether it says what kind of content it has.
    typed: bool,
}

impl Head {
    fn read(head: &[u8]) -> Option<Head> {
        let head = std::str::from_utf8(head).ok()?;
        let (mut named, mut typed) = (None, false);
        for line in head.split("\r\n") {
            let (name, value) = line.split_once(':')?;
            let value = value.trim_matches(' ');
            // Also a line feed alone, which some readers take for the end of a line.
            if value.contains(char::is_control) {
                return None;
            }
            if name.eq_ignore_ascii_case("content-disposition") && named.is_none() {
                named = Some(disposition(value)?);
            } else if name.eq_ignore_ascii_case("content-type") && !typed && plain_type(value) {
                typed = true;
            } else {
                // Such as an encoding of the content, which would have to be undone.
                return None;
            }
        }
        let (name, file) = named?;
        Some(Head { name, file, typed })
    }
}

/// Whether the type that a visitor gives a file changes nothing about how it is read. It is not used.
fn plain_type(value: &str) -> bool {
    let value = value.to_ascii_lowercase();
    !value.starts_with("multipart/") && !value.starts_with("message/") && !value.contains("charset")
}

/// Reads `form-data; name="photo"; filename="a.png"`: the name of the field, and that of the file.
fn disposition(value: &str) -> Option<(String, Option<String>)> {
    let mut rest = value.strip_prefix("form-data")?;
    let (mut name, mut file) = (None, None);
    while !rest.is_empty() {
        let (key, after) = rest.strip_prefix(';')?.trim_start_matches(' ').split_once("=\"")?;
        let (text, after) = after.split_once('"')?;
        // For some readers a backslash is a part of the name, and for others it hides what is next.
        if text.contains('\\') {
            return None;
        }
        let place = match key {
            "name" => &mut name,
            "filename" => &mut file,
            _ => return None,
        };
        if place.replace(text.to_string()).is_some() {
            return None;
        }
        rest = after;
    }
    // A browser would let a field with this name say how all the others are written.
    let name = name.filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case("_charset_"))?;
    Some((name, file))
}

#[cfg(test)]
#[path = "multipart_tests.rs"]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests;
