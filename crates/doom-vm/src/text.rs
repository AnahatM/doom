//! The functions on texts and lists (SPEC.md section 14.8). They have no effect, take no secret, and pay
//! for their work before they do it.

use crate::builtins::{undecided, INVALID};
use crate::doom::{doom, Doom, Res, FAULT, LIST_LIMIT, TEXT_LIMIT};
use crate::joints::any_moves;
use crate::machine::Machine;
use crate::value::{equal, Data, Label, Text, TextBuf, Value};
use doom_code::{limits, Builtin};

const NOT_TEXT: Doom = doom("R004", "this function needs strings");
const NOT_LIST: Doom = doom("R004", "this function needs a list");
const NOT_NUMBER: Doom = doom("R004", "this function needs integers");
const OUTSIDE: Doom = doom("R002", "index out of bounds");
/// What handling one item costs, in bytes. The same on every platform, so that a program needs the same
/// fuel everywhere.
pub(crate) const ITEM: usize = 24;

/// Most decimal places, because 10 to the 18th is the largest power of ten that is an Int.
const MOST_PLACES: i64 = 18;

/// Only a Str: markup and JSON would stop being whole.
pub(crate) fn text(v: &Value) -> Res<&Text> {
    match &v.data {
        Data::Str(t) => Ok(t),
        _ => Err(NOT_TEXT),
    }
}

pub(crate) fn items(v: &Value) -> Res<&[Value]> {
    v.as_list().map(|l| l.items()).ok_or(NOT_LIST)
}

pub(crate) fn number(v: &Value) -> Res<i64> {
    match v.data {
        Data::Int(n) => Ok(n),
        _ => Err(NOT_NUMBER),
    }
}

/// `from` and `to` as positions in something with `len` parts.
fn span(from: &Value, to: &Value, len: usize) -> Res<(usize, usize)> {
    let at = |v: &Value| Ok(usize::try_from(number(v)?).ok());
    match (at(from)?, at(to)?) {
        (Some(from), Some(to)) if from <= to && to <= len => Ok((from, to)),
        _ => Err(OUTSIDE),
    }
}

/// The byte at which the character with this number begins.
fn byte(t: &Text, at: usize) -> usize {
    if t.chars() == t.as_str().len() {
        at
    } else {
        t.as_str().char_indices().nth(at).map_or(t.as_str().len(), |(byte, _)| byte)
    }
}

pub(crate) fn size(v: &Value) -> usize {
    v.as_text().map_or(0, |t| t.as_str().len())
}

/// The character that is all of `part`. It is found in a text with less work than a longer part.
fn only(part: &str) -> Option<char> {
    let mut all = part.chars();
    all.next().filter(|_| all.as_str().is_empty())
}

/// How often `part` stands in `s`.
pub(crate) fn count(s: &str, part: &str) -> usize {
    match only(part) {
        Some(c) => s.matches(c).count(),
        None => s.matches(part).count(),
    }
}

pub(crate) fn sum(sizes: impl Iterator<Item = usize>) -> usize {
    sizes.fold(0, usize::saturating_add)
}

/// What it costs to compare each item with `wanted`. Only texts of the same length are looked at further.
pub(crate) fn search(all: &[Value], wanted: &Value) -> usize {
    sum(all.iter().map(|v| ITEM + if size(v) == size(wanted) { size(v) } else { 0 }))
}

/// A number such as `-12.50` or `1.2e3` in units of 10 to the power of minus `places`, rounded half away from
/// zero. `None` for anything else, and if it is out of range.
fn decimal(s: &str, places: i64) -> Option<i64> {
    let whole = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let (negative, s) = s.strip_prefix('-').map_or((false, s), |rest| (true, rest));
    let (number, power) = match s.split_once(['e', 'E']) {
        Some((number, power)) => (number, Some(power)),
        None => (s, None),
    };
    let (before, after) = match number.split_once('.') {
        Some((before, after)) if whole(after) => (before, after),
        Some(_) => return None,
        None => (number, ""),
    };
    let power = match power {
        None => 0,
        Some(power) => {
            let digits = power.strip_prefix(['+', '-']).unwrap_or(power);
            if !whole(digits) {
                return None;
            }
            // No text is long enough to make up for a power beyond this.
            let size = match digits.trim_start_matches('0') {
                "" => 0,
                digits => digits.parse::<i32>().unwrap_or(i32::MAX).into(),
            };
            if power.starts_with('-') {
                -size
            } else {
                size
            }
        }
    };
    if !whole(before) {
        return None;
    }
    let digits = [before, after].concat();
    let digits = digits.trim_start_matches('0');
    if digits.is_empty() {
        return Some(0);
    }
    // How many digits stand before the point once it has moved to the smallest unit.
    let point = i64::try_from(digits.len()).ok()? - i64::try_from(after.len()).ok()? + power + places;
    if point > 19 {
        return None;
    }
    // Less than a tenth of a unit.
    let Ok(point) = usize::try_from(point) else { return Some(0) };
    let (kept, rest) = digits.split_at_checked(point).unwrap_or((digits, ""));
    let up = rest.bytes().next().is_some_and(|b| b >= b'5');
    let mut size: i128 = if kept.is_empty() { 0 } else { kept.parse().ok()? };
    for _ in kept.len()..point {
        size *= 10;
    }
    size += i128::from(up);
    i64::try_from(if negative { -size } else { size }).ok()
}

impl Machine<'_> {
    /// The label of the result covers everything that was given, because each part of it, and also how
    /// many parts there are, says something about all of it.
    pub(crate) fn apart(&mut self, b: Builtin, args: &[Value]) -> Res<Value> {
        args.iter().try_for_each(undecided)?;
        let label = args.iter().fold(Label::NONE, |l, v| l.join(v.deep())).derived();
        let (x, y, z) = (args.first().ok_or(FAULT)?, args.get(1), args.get(2));
        let second = || y.ok_or(FAULT);
        let third = || z.ok_or(FAULT);
        match b {
            Builtin::TextTrim | Builtin::TextLower | Builtin::TextUpper => {
                let t = text(x)?;
                let s = t.as_str();
                self.spend(s.len())?;
                // Only ASCII, so that the answer is the same with every version of Unicode, and no other
                // letter turns into one that a check before did not see.
                if b == Builtin::TextTrim {
                    let blank = [' ', '\t', '\n', '\r', '\x0c'];
                    let from = s.len() - s.trim_start_matches(blank).len();
                    return self.heap.piece(
                        (t, x.label),
                        from..s.trim_end_matches(blank).len().max(from),
                        label,
                    );
                }
                let lower = b == Builtin::TextLower;
                let made = if lower { s.to_ascii_lowercase() } else { s.to_ascii_uppercase() };
                self.heap.as_before(made, (t, x.label), label)
            }
            Builtin::TextContains | Builtin::TextStartsWith | Builtin::TextEndsWith | Builtin::TextFind => {
                let (s, part) = (text(x)?.as_str(), text(second()?)?.as_str());
                self.spend(s.len().saturating_add(part.len()))?;
                let found = match b {
                    Builtin::TextContains => s.contains(part),
                    Builtin::TextStartsWith => s.starts_with(part),
                    Builtin::TextEndsWith => s.ends_with(part),
                    _ => {
                        let at = s.find(part).and_then(|at| s.get(..at)).map(|before| before.chars().count());
                        let at = at.map(|n| i64::try_from(n).map_err(|_| FAULT)).transpose()?;
                        return self.heap.list(at.map(|n| Value::int(n, label)).into_iter().collect(), label);
                    }
                };
                Ok(Value::bool(found, label))
            }
            Builtin::TextDecimal => {
                let (s, places) = (text(x)?.as_str(), number(second()?)?);
                if !(0..=MOST_PLACES).contains(&places) {
                    return Err(INVALID);
                }
                self.spend(s.len())?;
                let made = decimal(s, places).map(|n| Value::int(n, label));
                self.heap.list(made.into_iter().collect(), label)
            }
            Builtin::TextSplit => {
                let (t, by) = (text(x)?, text(second()?)?.as_str());
                let s = t.as_str();
                if by.is_empty() {
                    return Err(INVALID);
                }
                self.spend(s.len().saturating_add(by.len()))?;
                let parts = count(s, by).saturating_add(1);
                if parts > limits::LIST {
                    return Err(LIST_LIMIT);
                }
                self.spend(s.len().saturating_add(parts.saturating_mul(ITEM)))?;
                let mut from = 0;
                let part = |p: &str| {
                    let piece = from..from + p.len();
                    from = piece.end + by.len();
                    self.heap.piece((t, x.label), piece, label)
                };
                let parts = match only(by) {
                    Some(c) => s.split(c).map(part).collect::<Res<_>>()?,
                    None => s.split(by).map(part).collect::<Res<_>>()?,
                };
                self.heap.list(parts, label)
            }
            Builtin::TextJoin => {
                let parts = items(x)?;
                let between = text(second()?)?;
                self.spend(parts.len().saturating_mul(ITEM))?;
                let texts = parts.iter().map(text).collect::<Res<Vec<_>>>()?;
                let gaps = texts.len().saturating_sub(1);
                let whole = |of: fn(&Text) -> usize| {
                    sum(texts.iter().map(|t| of(t))).saturating_add(of(between).saturating_mul(gaps))
                };
                if whole(Text::chars) > limits::TEXT {
                    return Err(TEXT_LIMIT);
                }
                let bytes = whole(|t| t.as_str().len());
                self.spend(bytes)?;
                let of = second()?.label;
                let kinds = texts.iter().zip(parts).map(|(t, item)| (*t, x.label.join(item.label)));
                let (mut still, mut whole) = (between.still(of), between.whole(of));
                for (t, label) in kinds.clone() {
                    (still, whole) = (still && t.still(label), whole && t.whole(label));
                }
                if still {
                    let mut made = String::with_capacity(bytes);
                    for (i, t) in texts.iter().enumerate() {
                        if i > 0 {
                            made.push_str(between.as_str());
                        }
                        made.push_str(t.as_str());
                    }
                    return self.heap.still(made, whole, label);
                }
                let mut made = TextBuf::with_room(bytes);
                for (i, (t, label)) in kinds.enumerate() {
                    if i > 0 {
                        made.whole(between, of)?;
                    }
                    made.whole(t, label)?;
                }
                self.heap.joined(made, None, label)
            }
            Builtin::TextReplace => {
                let (t, old, new) = (text(x)?, text(second()?)?, text(third()?)?);
                if old.chars() == 0 {
                    return Err(INVALID);
                }
                let s = t.as_str();
                self.spend(s.len().saturating_add(old.as_str().len()))?;
                let found = count(s, old.as_str());
                let after = |of: fn(&Text) -> usize| {
                    of(t)
                        .saturating_sub(found.saturating_mul(of(old)))
                        .saturating_add(found.saturating_mul(of(new)))
                };
                if after(Text::chars) > limits::TEXT {
                    return Err(TEXT_LIMIT);
                }
                let bytes = after(|t| t.as_str().len());
                self.spend(bytes)?;
                let (of, with) = (x.label, third()?.label);
                if new.still(with) {
                    let made = match only(old.as_str()) {
                        Some(c) => s.replace(c, new.as_str()),
                        None => s.replace(old.as_str(), new.as_str()),
                    };
                    // Often it is the line breaks that are replaced.
                    if t.still(of) || !any_moves(&made) {
                        return self.heap.still(made, t.whole(of) && new.whole(with), label);
                    }
                }
                let (mut made, mut done) = (TextBuf::with_room(bytes), 0);
                for (at, _) in s.match_indices(old.as_str()) {
                    made.part(t, done..at, of)?;
                    made.whole(new, with)?;
                    done = at + old.as_str().len();
                }
                made.part(t, done..s.len(), of)?;
                self.heap.joined(made, None, label)
            }
            Builtin::TextSlice => {
                let t = text(x)?;
                let (from, to) = span(second()?, third()?, t.chars())?;
                self.spend(t.as_str().len())?;
                self.heap.piece((t, x.label), byte(t, from)..byte(t, to), label)
            }
            Builtin::ListSlice => {
                let all = items(x)?;
                let (from, to) = span(second()?, third()?, all.len())?;
                self.spend((to - from).saturating_mul(ITEM))?;
                self.heap.list(all.get(from..to).ok_or(FAULT)?.to_vec(), label)
            }
            Builtin::ListReverse => {
                let all = items(x)?;
                self.spend(all.len().saturating_mul(ITEM))?;
                self.heap.list(all.iter().rev().cloned().collect(), label)
            }
            Builtin::ListSort => {
                let all = items(x)?;
                let numbers = all.iter().all(|v| matches!(v.data, Data::Int(_)));
                if !numbers && !all.iter().all(|v| matches!(v.data, Data::Str(_))) {
                    return Err(doom("R004", "only a list of integers or of strings can be sorted"));
                }
                // Each item is compared about as often as the length of the list can be halved.
                let rounds = usize::try_from(all.len().checked_ilog2().unwrap_or(0)).unwrap_or(0) + 1;
                self.spend(sum(all.iter().map(|v| ITEM.saturating_add(size(v)))).saturating_mul(rounds))?;
                let mut sorted = all.to_vec();
                sorted.sort_by(|a, b| match (&a.data, &b.data) {
                    (Data::Int(a), Data::Int(b)) => a.cmp(b),
                    _ => a.as_text().map(Text::as_str).cmp(&b.as_text().map(Text::as_str)),
                });
                self.heap.list(sorted, label)
            }
            Builtin::ListContains => {
                let (all, wanted) = (items(x)?, second()?);
                if matches!(wanted.data, Data::List(_) | Data::Map(_)) {
                    crate::library::single(wanted)?;
                }
                self.spend(search(all, wanted))?;
                let mut found = false;
                for v in all {
                    found = found || equal(v, wanted)?;
                }
                // Whether two numbers are the same shows neither of them.
                Ok(Value::bool(found, label.without(Label::NUMBER)))
            }
            Builtin::ListRange => {
                let (from, to) = (number(x)?, number(second()?)?);
                let count =
                    usize::try_from(i128::from(to.max(from)) - i128::from(from)).unwrap_or(usize::MAX);
                if count > limits::LIST {
                    return Err(LIST_LIMIT);
                }
                self.spend(count.saturating_mul(ITEM))?;
                self.heap.list((from..to).map(|n| Value::int(n, label)).collect(), label)
            }
            _ => self.library(b, args, label),
        }
    }
}
