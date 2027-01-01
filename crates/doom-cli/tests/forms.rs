//! Random programs of loops that end early, `let ... else` and enums, run by the machine and followed here by
//! hand. Both have to do the same things in the same order.

use doom_judge::{judge, Trust};
use std::fmt::Write;

/// Small and fast, and the same numbers for the same seed (SplitMix64).
struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }
}

/// `n` is a number of its own for each statement, and `c` is a variable of the program.
enum Do {
    /// `print("n c")`.
    Say(u64),
    /// `c = c + n`.
    Add(i64),
    /// `if c % n == 0`.
    If(i64, Vec<Do>, Vec<Do>),
    /// `let x = some(c) or none else`, which is none if `c % n == 0`.
    LetElse(u64, i64, Vec<Do>),
    /// `match` on such an Option.
    Match(u64, i64, Vec<Do>, Vec<Do>),
    /// `match` on an enum with the variant `c % 3`.
    Choose(u64, [Vec<Do>; 3]),
    For(u64, i64, Vec<Do>),
    While(u64, i64, Vec<Do>),
    Break,
    Continue,
    Return,
}

/// How a block ends.
#[derive(PartialEq, Clone, Copy)]
enum Way {
    On,
    Break,
    Continue,
    Return,
}

struct Maker {
    dice: Dice,
    n: u64,
}

impl Maker {
    fn number(&mut self) -> u64 {
        self.n += 1;
        self.n
    }

    /// A block that leaves if it `must`.
    fn block(&mut self, deep: u64, inside: bool, must: bool) -> Vec<Do> {
        let mut out = Vec::new();
        for _ in 0..self.dice.roll(4) {
            let (n, by) = (self.number(), 2 + self.dice.roll(4) as i64);
            out.push(match self.dice.roll(if deep == 0 { 4 } else { 10 }) {
                0 | 1 => Do::Say(n),
                2 => Do::Add(1 + self.dice.roll(5) as i64),
                3 => Do::LetElse(n, by, self.block(deep.saturating_sub(1), inside, true)),
                4 | 5 => Do::If(by, self.block(deep - 1, inside, false), self.block(deep - 1, inside, false)),
                6 => {
                    Do::Match(n, by, self.block(deep - 1, inside, false), self.block(deep - 1, inside, false))
                }
                7 => Do::Choose(n, [(); 3].map(|()| self.block(deep - 1, inside, false))),
                8 => Do::For(n, by, self.block(deep - 1, true, false)),
                _ => Do::While(n, by, self.block(deep - 1, true, false)),
            });
        }
        if must || self.dice.roll(3) == 0 {
            out.push(match self.dice.roll(if inside { 5 } else { 1 }) {
                0 => Do::Return,
                1 | 2 => Do::Break,
                _ => Do::Continue,
            });
        }
        out
    }
}

fn written(block: &[Do], out: &mut String) {
    out.push_str("{\n");
    for s in block {
        match s {
            Do::Say(n) => writeln!(out, "print(\"{n} {{c}}\")").unwrap(),
            Do::Add(n) => writeln!(out, "c = c + {n}").unwrap(),
            Do::If(by, a, b) => {
                write!(out, "if c % {by} == 0 ").unwrap();
                written(a, out);
                if !b.is_empty() {
                    out.push_str("else ");
                    written(b, out);
                }
            }
            Do::LetElse(n, by, other) => {
                write!(out, "let x{n} = found(c, {by}) else ").unwrap();
                written(other, out);
                writeln!(out, "print(x{n})").unwrap();
            }
            Do::Match(n, by, some, none) => {
                write!(out, "match found(c, {by}) {{ some(x{n}) => ").unwrap();
                written(some, out);
                out.push_str("none => ");
                written(none, out);
                out.push_str("}\n");
            }
            Do::Choose(n, [a, b, both]) => {
                // The arms may stand in any order.
                write!(out, "match kind(c) {{ Two(x{n}, y{n}) => ").unwrap();
                written(both, out);
                out.push_str("None => ");
                written(a, out);
                write!(out, "One(x{n}) => ").unwrap();
                written(b, out);
                out.push_str("}\n");
            }
            Do::For(n, times, body) => {
                write!(out, "for i{n} in list.range(0, {times}) ").unwrap();
                written(body, out);
            }
            Do::While(n, times, body) => {
                write!(out, "let i{n} = 0\nwhile i{n} < {times} {{\ni{n} = i{n} + 1\nif true ").unwrap();
                written(body, out);
                out.push_str("}\n");
            }
            Do::Break => out.push_str("break\n"),
            Do::Continue => out.push_str("continue\n"),
            Do::Return => out.push_str("return c\n"),
        }
    }
    out.push_str("}\n");
}

fn followed(block: &[Do], c: &mut i64, out: &mut String) -> Way {
    for s in block {
        let way = match s {
            Do::Say(n) => {
                writeln!(out, "{n} {c}").unwrap();
                Way::On
            }
            Do::Add(n) => {
                *c += n;
                Way::On
            }
            Do::If(by, a, b) => followed(if *c % by == 0 { a } else { b }, c, out),
            Do::LetElse(_, by, other) => {
                if *c % by == 0 {
                    followed(other, c, out)
                } else {
                    writeln!(out, "{c}").unwrap();
                    Way::On
                }
            }
            Do::Match(_, by, some, none) => followed(if *c % by == 0 { none } else { some }, c, out),
            Do::Choose(_, arms) => followed(&arms[(*c % 3) as usize], c, out),
            Do::For(_, times, body) | Do::While(_, times, body) => {
                let mut end = Way::On;
                for _ in 0..*times {
                    match followed(body, c, out) {
                        Way::Break => break,
                        Way::Return => {
                            end = Way::Return;
                            break;
                        }
                        Way::On | Way::Continue => {}
                    }
                }
                end
            }
            Do::Break => Way::Break,
            Do::Continue => Way::Continue,
            Do::Return => Way::Return,
        };
        if way != Way::On {
            return way;
        }
    }
    Way::On
}

const HELPERS: &str = "module t
enum Kind { None, One(Int), Two(Int, Str) }
fn found(c: Int, by: Int) -> Option[Int] { return if c % by == 0 { none } else { some(c) } }
fn kind(c: Int) -> Kind { return if c % 3 == 0 { Kind.None } else { if c % 3 == 1 { Kind.One(c) } else { Kind.Two(c, \"\") } } }
fn main() { print(run(int(input(\"c\")))) }
fn run(c: Int) -> Int ";

#[test]
fn early_ends_and_choices_run_as_they_are_written() {
    let mut said = 0;
    for seed in 0..3_000 {
        let mut maker = Maker { dice: Dice(seed), n: 0 };
        // Now and then more early ends in one loop than are put into each other.
        let many = if seed % 50 == 0 { 40 } else { 1 };
        let mut block: Vec<Do> = (0..many).flat_map(|_| maker.block(3, true, false)).collect();
        if many > 1 {
            block.retain(|s| !matches!(s, Do::Break | Do::Continue | Do::Return));
        }
        let block = vec![Do::For(0, 4, block), Do::Return];
        let mut source = HELPERS.to_string();
        written(&block, &mut source);
        let module =
            doom_syntax::parse(&source).unwrap_or_else(|e| panic!("{}: {}\n{source}", e.line, e.msg));
        let checked = doom_check::check(&[module]).unwrap_or_else(|e| panic!("{e:?}\n{source}"));
        let body = doom_code::body_of(&doom_code::generate(&checked.package).unwrap(), serde_json::json!({}));
        let artifact = doom_code::seal_artifact(body, None).unwrap();
        let judged = judge(artifact.as_bytes(), Trust::default()).unwrap();
        for start in 0..4 {
            let (mut c, mut want) = (start, String::new());
            followed(&block, &mut c, &mut want);
            writeln!(want, "{c}").unwrap();
            let inputs = [("c".to_string(), start.to_string())].into();
            let config = doom_vm::Config { inputs, isolated: true, ..Default::default() };
            let (mut out, mut log) = (Vec::new(), Vec::new());
            let outcome = doom_vm::run(&judged, config, &mut out, &mut log);
            assert!(outcome.doom.is_none(), "seed {seed}: {:?}\n{source}", outcome.doom);
            assert_eq!(String::from_utf8(out).unwrap(), want, "seed {seed}, c = {start}\n{source}");
            said += want.lines().count();
        }
    }
    assert!(said > 100_000, "{said}");
}
