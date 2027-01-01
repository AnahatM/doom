//! Days and times, and the later functions on texts and lists (SPEC.md sections 14.8 and 14.9). Like those in
//! [`crate::text`] they have no effect, take no secret, and pay for their work before they do it.

use crate::builtins::{code, INVALID};
use crate::doom::{doom, Doom, Res, FAULT, LIST_LIMIT, OVERFLOW, TEXT_LIMIT};
use crate::machine::Machine;
use crate::text::{count, items, number, search, size, sum, text, ITEM};
use crate::value::{equal, Data, Label, TextBuf, Value};
use doom_code::calendar::{self, Form};
use doom_code::{limits, Builtin};
use std::collections::HashSet;

const UNDATED: Doom = doom("R040", "this moment is not in the years 1 to 9999");

const NOT_SINGLE: Doom =
    doom("R004", "only integers, booleans, strings, ids and variants that hold nothing can be looked for");

/// An item that can be compared as a whole.
#[derive(PartialEq, Eq, Hash)]
enum Single<'v> {
    Int(i64),
    Bool(bool),
    Text(&'v str),
    /// A variant of an enum that holds nothing.
    Variant(i64),
}

impl<'v> Single<'v> {
    fn of(v: &'v Value) -> Res<Self> {
        match &v.data {
            Data::Int(n) => Ok(Single::Int(*n)),
            Data::Bool(b) => Ok(Single::Bool(*b)),
            Data::Str(t) => Ok(Single::Text(t.as_str())),
            Data::List(l) => match l.items() {
                [Value { data: Data::Int(tag), .. }] => Ok(Single::Variant(*tag)),
                _ => Err(NOT_SINGLE),
            },
            _ => Err(NOT_SINGLE),
        }
    }
}

/// Refuses what cannot be looked for in a list.
pub(crate) fn single(wanted: &Value) -> Res<()> {
    Single::of(wanted).map(|_| ())
}

/// How often to do something.
fn times(v: &Value) -> Res<usize> {
    let n = number(v)?;
    if n < 0 {
        return Err(INVALID);
    }
    // No text or list is so large that this makes a difference.
    Ok(usize::try_from(n).unwrap_or(usize::MAX))
}

impl Machine<'_> {
    /// An Option that holds an integer or nothing.
    fn perhaps(&self, n: Option<i64>, label: Label) -> Res<Value> {
        self.heap.list(n.map(|n| Value::int(n, label)).into_iter().collect(), label)
    }

    /// `label` covers all arguments, of which none is secret.
    pub(crate) fn library(&mut self, b: Builtin, args: &[Value], label: Label) -> Res<Value> {
        let arg = |n: usize| args.get(n).ok_or(FAULT);
        let x = arg(0)?;
        match b {
            Builtin::TimeText | Builtin::TimeDay => {
                self.spend(ITEM)?;
                let write = if b == Builtin::TimeDay { calendar::day } else { calendar::text };
                self.heap.str(write(number(x)?).ok_or(UNDATED)?, label)
            }
            Builtin::TimeParse => {
                let s = text(x)?.as_str();
                self.spend(s.len())?;
                self.perhaps(calendar::parse(s), label)
            }
            Builtin::TimeParts => {
                let p = calendar::parts(number(x)?).ok_or(UNDATED)?;
                self.spend(ITEM * 7)?;
                let parts = [p.year, p.month, p.day, p.hour, p.minute, p.second, p.weekday];
                self.heap.list(parts.map(|n| Value::int(n, label)).into(), label)
            }
            Builtin::TimeOf => {
                self.spend(ITEM)?;
                self.perhaps(calendar::of(number(x)?, number(arg(1)?)?, number(arg(2)?)?), label)
            }
            Builtin::TimeAddMonths => {
                self.spend(ITEM)?;
                let moment = calendar::add_months(number(x)?, number(arg(1)?)?);
                Ok(Value::int(moment.ok_or(UNDATED)?, label))
            }
            Builtin::TimeFormat => {
                let (moment, form) = (number(x)?, arg(1)?);
                code(form)?;
                let form = text(form)?.as_str();
                self.spend(form.len())?;
                let form = Form::new(form).map_err(|_| INVALID)?;
                self.heap.str(form.write(moment).ok_or(UNDATED)?, label)
            }
            Builtin::TextRepeat => {
                let (t, n) = (text(x)?, times(arg(1)?)?);
                if t.chars().saturating_mul(n) > limits::TEXT {
                    return Err(TEXT_LIMIT);
                }
                let n = if t.chars() == 0 { 0 } else { n };
                self.spend(t.as_str().len().saturating_mul(n))?;
                // A text of one kind stays one, however often it stands there.
                if t.still(x.label) {
                    return self.heap.still(t.as_str().repeat(n), t.whole(x.label), label);
                }
                let mut made = TextBuf::with_room(t.as_str().len().saturating_mul(n));
                (0..n).try_for_each(|_| made.whole(t, x.label))?;
                self.heap.joined(made, None, label)
            }
            Builtin::TextPad | Builtin::TextPadEnd => {
                let (t, width, with) = (text(x)?, times(arg(1)?)?, text(arg(2)?)?);
                if with.chars() != 1 {
                    return Err(INVALID);
                }
                if width > limits::TEXT {
                    return Err(TEXT_LIMIT);
                }
                let (s, with) = (t.as_str(), with.as_str());
                let missing = width.saturating_sub(t.chars());
                let bytes = missing * with.len() + s.len();
                self.spend(bytes)?;
                let mut made = TextBuf::with_room(bytes);
                if b == Builtin::TextPadEnd {
                    made.whole(t, x.label)?;
                }
                made.many(with, missing, arg(2)?.label)?;
                if b == Builtin::TextPad {
                    made.whole(t, x.label)?;
                }
                self.heap.joined(made, None, label)
            }
            Builtin::TextCount => {
                let (s, part) = (text(x)?.as_str(), text(arg(1)?)?.as_str());
                if part.is_empty() {
                    return Err(INVALID);
                }
                self.spend(s.len().saturating_add(part.len()))?;
                let found = i64::try_from(count(s, part)).map_err(|_| FAULT)?;
                Ok(Value::int(found, label))
            }
            Builtin::TextLine => {
                let s = text(x)?.as_str();
                self.spend(s.len())?;
                self.heap.still(doom_code::on_one_line(s), false, label)
            }
            Builtin::TextLines => {
                let t = text(x)?;
                let s = t.as_str();
                self.spend(s.len())?;
                let count = s.lines().count();
                if count > limits::LIST {
                    return Err(LIST_LIMIT);
                }
                self.spend(s.len().saturating_add(count.saturating_mul(ITEM)))?;
                let mut from = 0;
                let ends = s.split_inclusive('\n').map(|whole| {
                    let line = whole.strip_suffix('\n').map_or(whole, |l| l.strip_suffix('\r').unwrap_or(l));
                    let piece = from..from + line.len();
                    from += whole.len();
                    self.heap.piece((t, x.label), piece, label)
                });
                let lines = ends.collect::<Res<_>>()?;
                self.heap.list(lines, label)
            }
            Builtin::ListSum => {
                let all = items(x)?;
                self.spend(all.len().saturating_mul(ITEM))?;
                // What counts is whether the sum fits, and not what was added first.
                let sum = all.iter().map(number).try_fold(0, |sum, n| Ok(sum + i128::from(n?)))?;
                Ok(Value::int(i64::try_from(sum).map_err(|_| OVERFLOW)?, label))
            }
            Builtin::ListMin | Builtin::ListMax => {
                let all = items(x)?;
                self.spend(all.len().saturating_mul(ITEM))?;
                let mut found = None;
                for n in all.iter().map(number) {
                    let n = n?;
                    let best = found.unwrap_or(n);
                    found = Some(if b == Builtin::ListMin { best.min(n) } else { best.max(n) });
                }
                self.perhaps(found, label)
            }
            Builtin::ListUnique => {
                let all = items(x)?;
                self.spend(sum(all.iter().map(|v| ITEM.saturating_add(size(v)))))?;
                let mut seen = HashSet::with_capacity(all.len());
                let mut kept = Vec::new();
                for v in all {
                    if seen.insert(Single::of(v)?) {
                        kept.push(v.clone());
                    }
                }
                self.heap.list(kept, label)
            }
            Builtin::ListJoin => {
                let (all, more) = (items(x)?, items(arg(1)?)?);
                let count = all.len().saturating_add(more.len());
                if count > limits::LIST {
                    return Err(LIST_LIMIT);
                }
                self.spend(count.saturating_mul(ITEM))?;
                self.heap.list(all.iter().chain(more).cloned().collect(), label)
            }
            Builtin::ListIndex => {
                let (all, wanted) = (items(x)?, arg(1)?);
                single(wanted)?;
                self.spend(search(all, wanted))?;
                let mut at = None;
                for (i, v) in all.iter().enumerate() {
                    if equal(v, wanted)? {
                        at = Some(i64::try_from(i).map_err(|_| FAULT)?);
                        break;
                    }
                }
                self.perhaps(at, label)
            }
            _ => Err(FAULT),
        }
    }
}
