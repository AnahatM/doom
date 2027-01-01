//! Whether one pattern of `expect` allows nothing that another one refuses.

use doom_code::Pattern;
use std::collections::{BTreeSet, HashSet};

/// How many states are looked at before the answer is that nobody knows.
const MOST: usize = 20_000;
/// Longest pattern that is looked at, in bytes.
const LONGEST: usize = 500;

type Range = (char, char);

/// A machine that reads a text and says whether it matches. State 0 is where it begins.
#[derive(Default)]
struct Machine {
    /// Steps that read one character of these ranges.
    reads: Vec<(usize, Vec<Range>, usize)>,
    /// Steps that read nothing.
    free: Vec<(usize, usize)>,
    states: usize,
    end: usize,
}

struct Reader<'p> {
    rest: std::iter::Peekable<std::str::Chars<'p>>,
    made: Machine,
}

/// Whether every text that matches `new` also matches `old`. `None` if that is not known.
pub(super) fn within(new: &str, old: &str) -> Option<bool> {
    if new == old {
        return Some(true);
    }
    if new.len().max(old.len()) > LONGEST {
        return None;
    }
    // What the runtime would refuse is not understood here either.
    Pattern::new(new).ok()?;
    Pattern::new(old).ok()?;
    let (new, old) = (Machine::read(new)?, Machine::read(old)?);
    // Characters between two borders are the same for both.
    let mut borders = BTreeSet::new();
    for (_, ranges, _) in new.reads.iter().chain(&old.reads) {
        for (low, high) in ranges {
            borders.insert(*low);
            // Behind the last character before the surrogates comes the first one after them.
            borders.extend(if *high == '\u{D7FF}' {
                Some('\u{E000}')
            } else {
                char::from_u32(*high as u32 + 1)
            });
        }
    }
    let first = (new.settled(BTreeSet::from([0])), old.settled(BTreeSet::from([0])));
    let mut seen = HashSet::from([first.clone()]);
    let mut next = vec![first];
    while let Some((here, there)) = next.pop() {
        if here.contains(&new.end) && !there.contains(&old.end) {
            return Some(false);
        }
        for c in &borders {
            let step = (new.step(&here, *c), old.step(&there, *c));
            if !step.0.is_empty() && !seen.contains(&step) {
                if seen.len() >= MOST {
                    return None;
                }
                seen.insert(step.clone());
                next.push(step);
            }
        }
    }
    Some(true)
}

impl Machine {
    fn read(pattern: &str) -> Option<Machine> {
        let made = Machine { states: 1, ..Machine::default() };
        let mut reader = Reader { rest: pattern.chars().peekable(), made };
        let end = reader.either(0)?;
        reader.made.end = end;
        reader.rest.next().is_none().then_some(reader.made)
    }

    fn state(&mut self) -> usize {
        self.states += 1;
        self.states - 1
    }

    fn settled(&self, mut states: BTreeSet<usize>) -> BTreeSet<usize> {
        let mut next: Vec<usize> = states.iter().copied().collect();
        while let Some(at) = next.pop() {
            let to = self.free.iter().filter(|(from, _)| *from == at).map(|(_, to)| *to);
            next.extend(to.filter(|to| states.insert(*to)));
        }
        states
    }

    fn step(&self, states: &BTreeSet<usize>, c: char) -> BTreeSet<usize> {
        let reads = self.reads.iter().filter(|(from, ranges, _)| {
            states.contains(from) && ranges.iter().any(|(low, high)| (*low..=*high).contains(&c))
        });
        self.settled(reads.map(|(_, _, to)| *to).collect())
    }
}

impl Reader<'_> {
    /// `a|b`, from this state. Gives the state behind it.
    fn either(&mut self, from: usize) -> Option<usize> {
        let end = self.made.state();
        loop {
            let last = self.sequence(from)?;
            self.made.free.push((last, end));
            if self.rest.next_if_eq(&'|').is_none() {
                return Some(end);
            }
        }
    }

    fn sequence(&mut self, from: usize) -> Option<usize> {
        let mut at = self.made.state();
        self.made.free.push((from, at));
        while let Some(c) = self.rest.next_if(|c| !matches!(c, '|' | ')')) {
            if matches!(c, '^' | '$') {
                continue;
            }
            // An item stands between two states of its own, so that a repeat does not touch the others.
            let start = self.made.state();
            self.made.free.push((at, start));
            let end = if c == '(' {
                let end = self.either(start)?;
                self.rest.next_if_eq(&')')?;
                end
            } else {
                let ranges = match c {
                    '[' => self.class()?,
                    '\\' => vec![self.rest.next().map(|c| (c, c))?],
                    c => vec![(c, c)],
                };
                let end = self.made.state();
                self.made.reads.push((start, ranges, end));
                end
            };
            at = self.made.state();
            self.made.free.push((end, at));
            let repeat = self.rest.next_if(|c| matches!(c, '+' | '*' | '?'));
            if matches!(repeat, Some('+' | '*')) {
                self.made.free.push((end, start));
            }
            if matches!(repeat, Some('?' | '*')) {
                self.made.free.push((start, at));
            }
        }
        Some(at)
    }

    /// `[a-z_]`, after the first bracket.
    fn class(&mut self) -> Option<Vec<Range>> {
        let mut found: Vec<Range> = Vec::new();
        loop {
            let c = match self.rest.next()? {
                ']' => return Some(found),
                '\\' => self.rest.next()?,
                '-' if !found.is_empty() && self.rest.peek() != Some(&']') => {
                    let high = match self.rest.next()? {
                        '\\' => self.rest.next()?,
                        c => c,
                    };
                    found.last_mut()?.1 = high;
                    continue;
                }
                c => c,
            };
            found.push((c, c));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_within_another_one() {
        for (new, old, answer) in [
            ("[a-z]+", "[a-z]+", true),
            ("[a-f]+", "[a-z]+", true),
            ("[a-z]+", "[a-f]+", false),
            ("[a-z]+", "[a-z]*", true),
            ("[a-z]*", "[a-z]+", false),
            ("a|b", "[ab]", true),
            ("[ab]", "a|b", true),
            ("[ab]", "a|c", false),
            ("(ab)+", "[ab]+", true),
            ("[ab]+", "(ab)+", false),
            ("^x-[0-9]$", "x-[0-9]+", true),
            ("x-[0-9]+", "^x-[0-9]$", false),
            ("a\\.b", "a[.]b", true),
            ("[a\\-z]", "[a-z]", false),
            ("[-a]", "[a-]", true),
            ("a?b", "b|ab", true),
            ("(a|b)*c", "[a-c]+", true),
            ("\u{e9}", "[a-z]", false),
        ] {
            assert_eq!(within(new, old), Some(answer), "{new} in {old}");
        }
        assert_eq!(within(".*", "a"), None);
    }

    #[test]
    fn a_pattern_that_is_too_large_has_no_answer() {
        let many = format!("[ab]*a{}", "[ab]".repeat(40));
        assert!(within(&many, &format!("{many}|c")).unwrap_or(true));
        assert!(!within("[ab]+", &many).unwrap_or(false));
    }
}
