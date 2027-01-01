//! Where the instructions of a program stand in its source (SPEC.md section 9.1).
//!
//! The table is for messages and decides nothing. A forged one can name a wrong line, and no more: the judge
//! takes only file names without anything that could move the cursor of a terminal.

use crate::Program;
use serde_json::{json, Value};
use std::fmt;

/// Longest name of a file, in bytes.
const LONGEST: usize = 300;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lines {
    /// The file of each module, or nothing at all if the lines are not known.
    pub files: Vec<String>,
    /// For each function, in the order of the program.
    pub functions: Vec<Of>,
}

/// The lines of one function.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Of {
    /// Whether the compiler made this function for a part of the one that calls it.
    pub inner: bool,
    /// The first instruction of each run of instructions on one line, and this line. Empty for a function
    /// that stands nowhere in the source.
    pub runs: Vec<(usize, u32)>,
}

/// A line of a function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub file: String,
    pub line: u32,
    pub function: String,
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}:{} in {}", self.file, self.line, self.function)
    }
}

/// Calls that are shown. In a recursion the first ones say enough.
pub const SHOWN: usize = 6;

/// Where a program was stopped, in lines for people.
pub fn told(calls: &[Place]) -> Vec<String> {
    let line = |(i, place)| format!("    {} {place}", if i == 0 { "at" } else { "called at" });
    let mut out: Vec<String> = calls.iter().take(SHOWN).enumerate().map(line).collect();
    if calls.len() > SHOWN {
        out.push(format!("    and {} calls before that", calls.len() - SHOWN));
    }
    out
}

/// Whether a file can be named like this: a path below the package with letters, digits and a few signs.
pub fn valid_file(name: &str) -> bool {
    let plain = |c: char| c.is_alphanumeric() || " ._-+,()&'@".contains(c);
    name.len() <= LONGEST
        && name.ends_with(".doom")
        && name.split('/').all(|part| !matches!(part, "" | "." | "..") && part.chars().all(plain))
}

impl Of {
    /// Adds the line of the next instruction, which stands at `at`.
    pub fn push(&mut self, at: usize, line: u32) {
        if self.runs.last().is_none_or(|(_, last)| *last != line) {
            self.runs.push((at, line));
        }
    }

    pub fn line(&self, pc: usize) -> Option<u32> {
        let after = self.runs.partition_point(|(start, _)| *start <= pc);
        self.runs.get(after.checked_sub(1)?).map(|(_, line)| *line)
    }

    /// How many instructions stand on a line, and how far this line is from the one before. A 0 at the start
    /// marks an inner function.
    fn json(&self, len: usize) -> Value {
        let mut out: Vec<i64> = if self.inner { vec![0] } else { Vec::new() };
        let ends = self.runs.iter().skip(1).map(|(start, _)| *start).chain([len]);
        let mut last = 0;
        for ((start, line), end) in self.runs.iter().zip(ends) {
            out.push(i64::try_from(end.saturating_sub(*start)).unwrap_or(i64::MAX));
            out.push(i64::from(*line) - last);
            last = i64::from(*line);
        }
        json!(out)
    }

    /// Reads the lines of a function. Whether they are as many as its instructions makes no difference: what is
    /// behind the last one stands on its line.
    fn read(v: &Value) -> Option<Of> {
        let mut rest = v.as_array()?.as_slice();
        let inner = rest.first()?.as_u64() == Some(0);
        if inner {
            rest = rest.get(1..)?;
        }
        if inner && rest.is_empty() {
            return Some(Of { inner, runs: Vec::new() });
        }
        let (mut runs, mut at, mut line) = (Vec::new(), 0usize, 0i64);
        for pair in rest.chunks(2) {
            let [count, step] = pair else { return None };
            let (count, step) = (usize::try_from(count.as_u64()?).ok()?, step.as_i64()?);
            line = line.checked_add(step)?;
            if count == 0 || step == 0 || line < 1 {
                return None;
            }
            runs.push((at, u32::try_from(line).ok()?));
            at = at.checked_add(count)?;
        }
        (!runs.is_empty()).then_some(Of { inner, runs })
    }
}

impl Lines {
    /// The table for an artifact, if the files are known. `lens` says how long each function is.
    pub(crate) fn json(&self, lens: impl Iterator<Item = usize>) -> Option<Value> {
        let functions = || self.functions.iter().zip(lens).map(|(f, len)| f.json(len)).collect::<Vec<_>>();
        (!self.files.is_empty()).then(|| json!({ "files": self.files, "functions": functions() }))
    }

    /// Reads the table of an artifact with so many modules and functions.
    pub fn read(v: &Value, modules: usize, functions: usize) -> Option<Lines> {
        let table = v.as_object().filter(|t| t.len() == 2)?;
        let file = |f: &Value| f.as_str().filter(|f| valid_file(f)).map(String::from);
        let files = table.get("files")?.as_array().filter(|f| f.len() == modules)?;
        let all = table.get("functions")?.as_array().filter(|f| f.len() == functions)?;
        Some(Lines {
            files: files.iter().map(file).collect::<Option<_>>()?,
            functions: all.iter().map(Of::read).collect::<Option<_>>()?,
        })
    }
}

impl Program {
    /// The lines of these instructions, the innermost call first. What the compiler made for a part of a
    /// function counts as this function.
    pub fn places(&self, calls: impl Iterator<Item = (usize, usize)>) -> Vec<Place> {
        self.first_places(calls, usize::MAX)
    }

    /// The line of the innermost of these calls.
    pub fn place(&self, calls: impl Iterator<Item = (usize, usize)>) -> Option<Place> {
        self.first_places(calls, 1).pop()
    }

    fn first_places(&self, calls: impl Iterator<Item = (usize, usize)>, most: usize) -> Vec<Place> {
        let mut out = Vec::new();
        // The line inside of a function that the compiler made, until its caller gives it a name.
        let mut inside = None;
        for (function, pc) in calls {
            if out.len() >= most {
                break;
            }
            let (Some(f), Some(lines)) = (self.functions.get(function), self.lines.functions.get(function))
            else {
                continue;
            };
            let here = self.lines.files.get(f.module).zip(lines.line(pc));
            let place = inside.or(here);
            if lines.inner {
                inside = place;
                continue;
            }
            inside = None;
            out.extend(place.map(|(file, line)| Place {
                file: file.clone(),
                line,
                function: f.name.clone(),
            }));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_files() {
        for good in
            ["a.doom", "src/main.doom", "My shop (2)/src/a-b_c.doom", "\u{e9}t\u{e9}/a.doom", "..a/b.doom"]
        {
            assert!(valid_file(good), "{good}");
        }
        for bad in [
            "",
            ".doom/",
            "main",
            "/a.doom",
            "a//b.doom",
            "../a.doom",
            "./a.doom",
            "a/../b.doom",
            "C:/a.doom",
            "a\\b.doom",
            "a\nb.doom",
            "a\u{1b}[2J.doom",
            "a\u{202e}b.doom",
            "a\u{200b}.doom",
            "a.doom\n",
            "a`.doom",
        ] {
            assert!(!valid_file(bad), "{bad:?}");
        }
        assert!(!valid_file(&format!("{}.doom", "a".repeat(LONGEST))));
    }

    #[test]
    fn lines_have_one_form() {
        let of = |inner, runs: &[(usize, u32)]| Of { inner, runs: runs.to_vec() };
        for (lines, len, shown) in [
            (of(false, &[(0, 3)]), 4, json!([4, 3])),
            (of(false, &[(0, 3), (2, 10), (5, 4)]), 9, json!([2, 3, 3, 7, 4, -6])),
            (of(true, &[(0, 7)]), 1, json!([0, 1, 7])),
            (of(true, &[]), 5, json!([0])),
        ] {
            assert_eq!((lines.json(len), Of::read(&shown)), (shown, Some(lines)));
        }
        for bad in [
            json!([]),
            json!([4]),
            json!([4, 3, 1]),
            json!([4, 0]),
            json!([4, -1]),
            json!([2, 3, 2, 0]),
            json!([2, 3, 0, 1, 2, 1]),
            json!([2, 3, 2, -3]),
            json!([4, 4_294_967_296i64]),
            json!([4, "3"]),
            json!([4.0, 3]),
            json!([-4, 3]),
            json!([0, 0]),
            json!([0, 4]),
            json!({}),
            json!(null),
            json!([18_446_744_073_709_551_615u64, 1, 5, 1]),
            json!([2, i64::MAX, 2, i64::MAX]),
        ] {
            assert_eq!(Of::read(&bad), None, "{bad}");
        }
        let lines = of(false, &[(0, 3), (2, 10)]);
        assert_eq!([0, 1, 2, 9].map(|pc| lines.line(pc)), [Some(3), Some(3), Some(10), Some(10)]);
    }
}
