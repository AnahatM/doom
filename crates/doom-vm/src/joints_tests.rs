//! Attacks on what `print` promises (SPEC.md section 8): nothing from outside leaves a line that it shares with
//! something of the program.

use super::person::{with, Dice};
use super::Dir;
use crate::joints::on_their_lines;
use crate::machine::Machine;
use crate::value::{Data, Label, Value};
use doom_code::{Arith, Builtin, Instr};

/// The program writes capital letters and ends lines with `\n`. A visitor writes the letters v to z and ends lines with
/// `\r` or U+2028. So it can be seen in every text who wrote what.
const OWN: [&str; 5] = ["A", "BC", " ", "\n", "D\n E"];
const OUTSIDE: [&str; 5] = ["x", "y\rz", "\r", "\u{2028}v", "w\r\u{2028}"];

fn step(m: &mut Machine, dice: &mut Dice, mut args: Vec<Value>) -> crate::doom::Res<Value> {
    use Builtin::*;
    let several = |m: &mut Machine, args: &[Value]| m.apply(Instr::MkList(args.len()), args.to_vec());
    let place = |dice: &mut Dice| Value::int(dice.below(4) as i64, Label::NONE);
    let b = match dice.below(20) {
        0..=2 => return m.apply(Instr::Concat(3), args),
        3..=5 => return m.apply(Instr::Arith(Arith::Add), args.split_off(1)),
        6 | 7 => {
            let list = several(m, &args[..2])?;
            return m.builtin(TextJoin, vec![list, args.remove(2)]);
        }
        8 => {
            let list = several(m, &args)?;
            return m.builtin(Str, vec![list]);
        }
        9 | 10 => {
            let (from, to) = (place(dice), args[0].clone());
            let end = m.builtin(Len, vec![to])?;
            return m.builtin(TextSlice, vec![args.remove(0), from, end]);
        }
        11 | 12 => {
            let list = m.builtin([TextLines, TextSplit][dice.below(2)], args[..2].to_vec());
            let list = match list {
                Ok(list) => list,
                Err(_) => m.builtin(TextLines, args[..1].to_vec())?,
            };
            let at = place(dice);
            return m.apply(Instr::Index, vec![list, at]);
        }
        13 => {
            args[1] = place(dice);
            args.truncate(2);
            TextRepeat
        }
        14 => {
            let map = m.builtin(Map, Vec::new())?;
            let map = m.builtin(Put, vec![map, args[0].clone(), args[1].clone()])?;
            let map = m.builtin(Put, vec![map, args[1].clone(), args[1].clone()])?;
            let keys = m.builtin(Keys, vec![map])?;
            let at = Value::int(dice.below(2) as i64, Label::NONE);
            return m.apply(Instr::Index, vec![keys, at]);
        }
        15 => {
            args[1] = place(dice);
            [TextPad, TextPadEnd][dice.below(2)]
        }
        16 => TextTrim,
        17 | 18 => TextReplace,
        _ => TextLine,
    };
    args.truncate(b.runtime_arity());
    m.builtin(b, args)
}

#[test]
fn nothing_from_outside_leaves_a_line_that_it_shares() {
    let dir = Dir::new("joints");
    let (mut kept, mut free) = (0, 0);
    with(&dir, |m| {
        let mut dice = Dice(0x9e37_79b9_7f4a_7c15);
        for _ in 0..20_000 {
            m.fuel = 1_000_000;
            let label = [Label::U, Label::CHECKED][dice.below(2)];
            let mut pool: Vec<Value> = Vec::new();
            pool.extend(OWN.iter().map(|s| m.heap.str((*s).into(), Label::NONE).unwrap()));
            pool.extend(OUTSIDE.iter().map(|s| m.heap.str((*s).into(), label).unwrap()));
            for _ in 0..8 {
                let args = (0..3).map(|_| pool[dice.below(pool.len())].clone()).collect();
                let Ok(made) = step(m, &mut dice, args) else { continue };
                let Data::Str(t) = &made.data else { panic!("{made:?}") };
                let from_outside = t.as_str().contains(|c: char| "vwxyz\r\u{2028}".contains(c));
                assert!(made.label.outside() || !from_outside, "{made:?}");
                let (shown, changed) = made.printed().unwrap();
                assert_eq!(shown != t.as_str(), changed, "{made:?}");
                for line in shown.split('\n') {
                    let line = line.trim_end_matches('\r');
                    let moves = line.contains(['\r', '\u{2028}']);
                    assert!(
                        !moves || !line.contains(|c: char| c.is_ascii_uppercase()),
                        "{shown:?} of {made:?}"
                    );
                    free += usize::from(moves);
                }
                kept += usize::from(changed);
                pool.push(made);
            }
        }
    });
    assert!(kept > 5_000 && free > 5_000, "{kept} {free}");
}

#[test]
fn a_part_that_stands_alone_keeps_its_lines() {
    let shown = |text: &str, from: &str| {
        let at = text.find(from).unwrap() as u32;
        on_their_lines(text, &[(at, at + from.len() as u32)])
    };
    for (same, from) in [
        ("a\nb", "a\nb"),
        ("A\na\nb", "a\nb"),
        ("a\nb\nA", "a\nb"),
        ("A\n\ta\nb \r\nB", "a\nb"),
        ("A a\n", "a\n"),
        ("A\n  a\nb\n", "a\nb\n"),
    ] {
        assert_eq!(shown(same, from), None, "{same:?}");
    }
    for (text, from, new) in [
        ("A: a\nb", "a\nb", "A: a\\nb"),
        ("A: a\nb\n", "a\nb\n", "A: a\\nb\n"),
        ("a\nb B", "a\nb", "a\\nb B"),
        ("A: a\r\n\r \nB", "a\r\n\r", "A: a\\r\\n\\r \nB"),
        ("A: a\rb\r\n ", "a\rb\r\n", "A: a\\rb\r\n "),
        ("A\na\r\n\u{1b}[2J\u{85}b.", "a\r\n\u{1b}[2J\u{85}b", "A\na\\r\\n\\u{1b}[2J\\u{85}b."),
    ] {
        assert_eq!(shown(text, from).as_deref(), Some(new));
    }
    // Places that no text has do nothing worse than change nothing.
    assert_eq!(on_their_lines("\u{e9}\n", &[(1, 2), (9, 7)]), None);
}
