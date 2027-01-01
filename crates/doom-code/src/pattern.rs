//! The `expect` pattern language (SPEC.md section 8): literals, bracket classes, `+ * ?`, groups,
//! alternation and anchors. Matching always covers the whole input and runs in linear time.
//!
//! Text that matches is no longer untrusted, so a pattern has to say which characters it allows.
//! `.`, `[^a]` and ranges such as `[ -~]` accept what nobody thought of, and are refused.
//!
//! The subset is checked here, not left to the regex engine, so that a pattern means the same in
//! every implementation. Anything else is refused with a reason.

use regex::{Regex, RegexBuilder};

const MAX_GROUPS: usize = 50;
const META: &str = r"\.^$|()[]{}*+?-";
/// Most characters that the ranges of a pattern may have together.
const MAX_RANGES: u32 = 1 << 20;

/// A compiled pattern.
#[derive(Debug)]
pub struct Pattern(Regex);

impl Pattern {
    /// Checks and compiles a pattern. The error is a short reason for the author.
    pub fn new(p: &str) -> Result<Pattern, &'static str> {
        check(p)?;
        RegexBuilder::new(&format!(r"\A(?:{p})\z"))
            .size_limit(1 << 20)
            .build()
            .map(Pattern)
            .map_err(|_| "pattern is not valid or is too large")
    }

    /// Whether the whole of `s` matches.
    pub fn matches(&self, s: &str) -> bool {
        self.0.is_match(s)
    }
}

fn check(p: &str) -> Result<(), &'static str> {
    let mut chars = p.chars().peekable();
    let mut groups = 0usize;
    let mut repeatable = false; // whether the previous item can take + * ?
    let mut branch_start = true; // at the start of a top-level alternative
    let mut left = MAX_RANGES;
    while let Some(c) = chars.next() {
        let at_start = std::mem::replace(&mut branch_start, false);
        match c {
            '\\' => {
                chars
                    .next()
                    .filter(|e| META.contains(*e))
                    .ok_or("only punctuation can be escaped; write classes in full, for example [0-9]")?;
                repeatable = true;
            }
            '[' => {
                class(&mut chars, &mut left)?;
                repeatable = true;
            }
            '(' => {
                if chars.peek() == Some(&'?') {
                    return Err("only plain groups ( ) are supported");
                }
                groups += 1;
                if groups > MAX_GROUPS {
                    return Err("groups are nested too deeply");
                }
                repeatable = false;
            }
            ')' => {
                groups = groups.checked_sub(1).ok_or("unbalanced )")?;
                repeatable = true;
            }
            '|' => {
                repeatable = false;
                branch_start = groups == 0;
            }
            '+' | '*' | '?' => {
                if !std::mem::replace(&mut repeatable, false) {
                    return Err("nothing to repeat, or a repeated repeat");
                }
            }
            '^' => {
                if !at_start {
                    return Err("^ is only allowed at the start of the pattern");
                }
                repeatable = false;
            }
            '$' => {
                if groups > 0 || !matches!(chars.peek(), None | Some('|')) {
                    return Err("$ is only allowed at the end of the pattern");
                }
                repeatable = false;
            }
            ']' | '{' | '}' => {
                return Err("escape ] { and } with a backslash; counted repeats are not supported")
            }
            '.' => {
                return Err("a pattern must say which characters it allows, and . allows any; \
                            write for example [A-Za-z0-9 ], or \\. for a dot")
            }
            _ => repeatable = true,
        }
    }
    if groups > 0 {
        return Err("unbalanced (");
    }
    Ok(())
}

/// A bracket class, after its `[`.
fn class(chars: &mut std::iter::Peekable<std::str::Chars>, left: &mut u32) -> Result<(), &'static str> {
    if chars.peek() == Some(&'^') {
        return Err("a pattern must say which characters it allows, and [^ says which it does not");
    }
    let mut prev: Option<char> = None; // a character that could start a range
    let mut empty = true;
    loop {
        let c = chars.next().ok_or("unclosed [")?;
        let item = match c {
            ']' if empty => return Err("empty class; escape ] with a backslash"),
            ']' => return Ok(()),
            '[' => return Err("escape [ inside a class with a backslash"),
            '\\' => chars
                .next()
                .filter(|e| META.contains(*e))
                .ok_or("only punctuation can be escaped; write classes in full, for example [0-9]")?,
            '-' if empty || chars.peek() == Some(&']') => '-',
            '-' => {
                // A range: the previous single character up to the next one.
                let low = prev.take().ok_or("misplaced - in class; put it first or last")?;
                let high = match chars.next().ok_or("unclosed [")? {
                    '\\' => chars.next().filter(|e| META.contains(*e)).ok_or("bad escape in class")?,
                    '[' | ']' => return Err("bad range in class"),
                    c => c,
                };
                if low > high {
                    return Err("range is out of order");
                }
                range(low, high, left)?;
                continue;
            }
            // Doubled, these are set operators in some engines.
            '&' | '~' | '|' if chars.peek() == Some(&c) => return Err("doubled & ~ or | in class"),
            c => c,
        };
        prev = Some(item);
        empty = false;
    }
}

/// A range may hold letters and digits only. `[ -~]` is every character of a keyboard, and `[A-z]`
/// and `[+-/]` hold more than they seem to.
fn range(low: char, high: char, left: &mut u32) -> Result<(), &'static str> {
    for c in low..=high {
        *left = left.checked_sub(1).ok_or("the ranges are too large")?;
        if !c.is_alphanumeric() {
            return Err("a range may hold letters and digits only, for example a-z; write other characters one by one");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(p: &str, s: &str) -> bool {
        Pattern::new(p).unwrap_or_else(|e| panic!("{p}: {e}")).matches(s)
    }

    #[test]
    fn the_whole_input_must_match() {
        assert!(matches("[a-z]+", "alice"));
        for s in ["", "Alice", "alice\n", "\nalice", "al ice"] {
            assert!(!matches("[a-z]+", s), "{s:?}");
            assert!(!matches("^[a-z]+$", s), "{s:?}");
        }
        assert!(matches("a|bc", "bc") && !matches("a|bc", "abc"));
        assert!(matches("^a|b$", "b") && !matches("^a|b$", "ab"));
        assert!(matches("(ab)*c?", "ababc") && matches("", "") && !matches("", "x"));
        assert!(matches(r"[+\-0-9.]+\.x", "+1-2.3.x") && matches("[a-]", "-") && matches("[-a]", "-"));
        assert!(matches("[a-cx-z_]+", "abz_") && matches("h\u{e9}", "h\u{e9}"));
    }

    #[test]
    fn everything_outside_the_subset_is_refused() {
        for p in [
            "*a", "a**", "a+?", "a++", "(", ")", "a)(b", "(?:a)", "(?i)a", "(*a)", "[", "[]", "[]a]", "[a",
            "[z-a]", "[a-c-e]", "[a[b]]", "[a&&b]", "[a~~b]", "[a--b]", r"\d", r"\w+", r"\", r"[\d]", r"\<",
            r"\z", "a{2}", "}", "]", "a^", "$a", "(a$)", "(^a)", "^*", "a$*", "|*",
        ] {
            assert!(Pattern::new(p).is_err(), "{p}");
        }
        assert!(Pattern::new(&"(".repeat(10_000)).is_err());
        assert!(Pattern::new(&"a".repeat(900_000)).is_err());
    }

    #[test]
    fn a_pattern_says_which_characters_it_allows() {
        for p in [
            ".",
            ".*",
            "a.c",
            "(.|x)+",
            "[^a]",
            "[^<>]*",
            "[ -~]+",
            "[A-z]",
            "[+-/]",
            "[!-9]",
            "[a-\u{10ffff}]",
            "[0-Z]",
            "[\\--a]",
        ] {
            assert!(Pattern::new(p).is_err(), "{p}");
        }
        for (p, s) in [
            (r"\.", "."),
            ("[.]+", ".."),
            ("[ a-zA-Z0-9.,'!?-]+", "It's me, 7!"),
            ("[\u{430}-\u{44f}]+", "\u{434}\u{430}"),
            ("[a^]+", "^a"),
            ("\u{e9}[\u{e0}-\u{f6}]", "\u{e9}\u{e9}"),
        ] {
            assert!(matches(p, s), "{p}");
        }
        // The largest range of letters: 49 of them fit into the limit, and 50 do not.
        assert!(Pattern::new(&"[\u{4e00}-\u{9fff}]".repeat(49)).is_ok());
        assert!(Pattern::new(&"[\u{4e00}-\u{9fff}]".repeat(50)).is_err());
    }

    #[test]
    fn hostile_patterns_run_in_linear_time() {
        let evil = Pattern::new("(a+)+b").unwrap();
        assert!(!evil.matches(&"a".repeat(4_096)));
    }

    #[test]
    fn a_refusal_names_its_reason() {
        let deep = "(".repeat(MAX_GROUPS + 1) + "a" + &")".repeat(MAX_GROUPS + 1);
        for (pattern, why) in [
            ("(?:a)", "only plain groups"),
            (deep.as_str(), "nested too deeply"),
            ("(a$)", "$ is only"),
            ("(a", "unbalanced ("),
            ("a)", "unbalanced )"),
            ("[]", "empty class"),
            ("[]a]", "empty class"),
            ("[^a]", "[^ says"),
            ("[a-\\d]", "bad escape"),
            ("[a-", "unclosed"),
            ("[a-[]", "bad range"),
        ] {
            let found = Pattern::new(pattern).err().unwrap_or("it was accepted");
            assert!(found.contains(why), "{pattern}: {found}");
        }
        assert!(Pattern::new(&deep[1..deep.len() - 1]).is_ok());
    }

    #[test]
    fn the_end_stands_in_no_group() {
        for pattern in ["(a$)", "(a$|b)c", "(a$|b)"] {
            assert_eq!(
                Pattern::new(pattern).err(),
                Some("$ is only allowed at the end of the pattern"),
                "{pattern}"
            );
        }
        assert!(Pattern::new("a$|(b)$").is_ok());
    }
}
