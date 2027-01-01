//! Which parts of a text came from outside, for `print` (SPEC.md section 8). A line break that a visitor sends must not
//! begin a line that looks as if the program had written it.
//!
//! The label of a value says whether it holds something from outside, and not where. So a text that was joined from both
//! remembers the parts from outside that could end its line. All others say by their label alone what they are, which
//! costs nothing.

use doom_code::{moves, on_one_line};
use std::ops::Range;

/// Parts of a text by their bytes, in their order. None touches the next one. Hardly any text has some, so they are
/// one pointer in all others.
pub(crate) type Parts = Option<Box<Places>>;

#[derive(Debug, Clone, Default)]
pub(crate) struct Places(Vec<(u32, u32)>);

pub(crate) fn all(parts: &Parts) -> &[(u32, u32)] {
    parts.as_ref().map_or(&[], |parts| &parts.0)
}

/// The memory that they take.
pub(crate) fn room(parts: &Parts) -> usize {
    parts.as_ref().map_or(0, |parts| parts.0.capacity().saturating_mul(size_of::<(u32, u32)>()))
}

/// Whether there is any such character in a text.
#[inline]
pub(crate) fn any_moves(s: &str) -> bool {
    // Most texts have none of the bytes with which such a character can begin. In a long one this looks at many at once.
    let begins = |b: u8| (b < 0x20) | (b == 0x7f) | (b == 0xc2) | (b == 0xe2);
    let maybe =
        if s.len() < 32 { s.bytes().any(begins) } else { s.bytes().fold(false, |any, b| any | begins(b)) };
    maybe && s.chars().any(moves)
}

fn part(range: Range<usize>) -> (u32, u32) {
    // No text has so many bytes.
    let short = |n| u32::try_from(n).unwrap_or(u32::MAX);
    (short(range.start), short(range.end))
}

/// What a text was made of so far.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Of {
    #[default]
    Nothing,
    Own,
    Outside,
    Both,
}

/// What is known about a text while it is made.
#[derive(Debug, Default)]
pub(crate) struct Made {
    of: Of,
    /// Only with [`Of::Both`]: the parts from outside that hold something that moves.
    parts: Parts,
}

impl Made {
    /// What is known about a text that is there already. `parts` are those of one that was joined.
    pub fn of(joined: bool, parts: Parts, outside: bool, text: &str) -> Made {
        let of = match (joined, outside) {
            (true, _) => Of::Both,
            _ if text.is_empty() => Of::Nothing,
            (_, true) => Of::Outside,
            _ => Of::Own,
        };
        Made { of, parts }
    }

    /// `text` grew from `start` by a piece. If the piece was joined itself, `parts` are its parts, by their place in it.
    #[inline]
    pub fn add(&mut self, text: &str, start: usize, parts: Option<&[(u32, u32)]>, outside: bool) {
        if start == text.len() {
            return;
        }
        let of = if outside { Of::Outside } else { Of::Own };
        match self.of {
            _ if parts.is_some() => {}
            Of::Nothing => return self.of = of,
            Of::Both if !outside => return,
            now if now == of => return,
            _ => {}
        }
        self.join(text, start, parts, outside);
    }

    fn join(&mut self, text: &str, start: usize, parts: Option<&[(u32, u32)]>, outside: bool) {
        if self.of == Of::Outside && text.get(..start).is_some_and(any_moves) {
            self.push(part(0..start));
        }
        self.of = Of::Both;
        match parts {
            Some(parts) => {
                let (by, _) = part(start..start);
                parts
                    .iter()
                    .for_each(|(from, to)| self.push((from.saturating_add(by), to.saturating_add(by))));
            }
            None if outside && text.get(start..).is_some_and(any_moves) => {
                self.push(part(start..text.len()));
            }
            None => {}
        }
    }

    fn push(&mut self, (from, to): (u32, u32)) {
        let all = &mut self.parts.get_or_insert_default().0;
        match all.last_mut() {
            Some((_, end)) if *end == from => *end = to,
            _ => all.push((from, to)),
        }
    }

    /// What the finished text has to remember, if its label says this about all of it: whether it was joined, and its
    /// parts.
    #[inline]
    pub fn known(self, outside: bool) -> (bool, Parts) {
        (self.of == Of::Both || self.of == Of::Own && outside, self.parts)
    }
}

/// The parts that lie in this piece of a text, by their place in the piece.
pub(crate) fn within(parts: &Parts, piece: Range<usize>) -> Parts {
    let parts = &parts.as_ref()?.0;
    let (from, to) = part(piece);
    let first = parts.partition_point(|(_, end)| *end <= from);
    let here = parts.iter().skip(first).take_while(|(start, _)| *start < to);
    let here: Vec<_> = here.map(|(start, end)| (start.max(&from) - from, end.min(&to) - from)).collect();
    (!here.is_empty()).then(|| Box::new(Places(here)))
}

/// The text as `print` writes it, or `None` if nothing changes. A part from outside that shares its line with something
/// else stays on this line: what would move from there is written as an escape. One that stands alone on its lines keeps
/// them.
pub(crate) fn on_their_lines(text: &str, parts: &[(u32, u32)]) -> Option<String> {
    let blank = |s: &str| s.bytes().all(|b| matches!(b, b' ' | b'\t'));
    // Most texts stay as they are, so nothing is copied before something has to change.
    let (mut out, mut written) = (String::new(), 0);
    let mut done = 0;
    // Whether something else stands before this part on its line.
    let mut shared = false;
    for (at, (from, to)) in parts.iter().enumerate() {
        let (from, to) = (*from as usize, *to as usize);
        let next = parts.get(at + 1).map_or(text.len(), |(next, _)| *next as usize);
        let piece = |range: Range<usize>| text.get(range).unwrap_or_default();
        let (before, own, behind) = (piece(done..from), piece(from..to), piece(to..next));
        shared = match before.rfind('\n') {
            Some(end) => !blank(before.get(end + 1..).unwrap_or_default()),
            None => shared || !blank(before),
        };
        let ends = match behind.find('\n') {
            Some(end) => blank(behind.get(..end).unwrap_or_default().trim_end_matches('\r')),
            None => next == text.len() && blank(behind),
        };
        if !ends || shared {
            // Line breaks at the very end only leave lines empty. A CR alone goes back to the start of its line, so
            // nothing may follow it there.
            let mut kept = own;
            if ends && (behind.is_empty() || behind.starts_with(['\n', '\r'])) {
                kept = own.trim_end_matches(['\n', '\r']);
            } else if ends {
                while let Some(line) = kept.strip_suffix('\n') {
                    kept = line.strip_suffix('\r').unwrap_or(line);
                }
            }
            if kept.chars().any(moves) {
                out.push_str(piece(written..from));
                out.push_str(&on_one_line(kept));
                written = from + kept.len();
            }
            shared = true;
        }
        done = to;
    }
    if written == 0 {
        return None;
    }
    out.push_str(text.get(written..).unwrap_or_default());
    Some(out)
}
