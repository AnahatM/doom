//! Whole numbers with their labels, and what a program does with them. This is the only place that says which label a
//! result has. The instructions and their short cuts both come here, and nobody else can put such a number together, so
//! that no rule can hold for the one and not for the other.

use crate::doom::{doom, Doom, OVERFLOW};
use crate::value::{Data, Label, List, Value};
use doom_code::{Arith, Cmp};

#[derive(Clone, Copy)]
pub(crate) struct Number {
    n: i64,
    label: Label,
}

impl Number {
    /// One that the program itself has.
    #[inline(always)]
    pub fn constant(n: i64) -> Number {
        Number { n, label: Label::NONE }
    }

    /// The number in `v`, if it is one. It can be secret, and then nothing may depend on it.
    #[inline(always)]
    pub fn read(v: &Value) -> Option<Number> {
        match v {
            Value { data: Data::Int(n), label } => Some(Number { n: *n, label: *label }),
            _ => None,
        }
    }

    /// The same if it is not secret.
    #[inline(always)]
    pub fn open(v: &Value) -> Option<Number> {
        Number::read(v).filter(|n| !n.label.secret())
    }

    #[inline(always)]
    pub fn value(self) -> Value {
        Value::int(self.n, self.label)
    }

    /// Puts it in the place of `old`. That is mostly a number too, and then there is nothing to give back.
    #[inline(always)]
    pub fn replace(self, old: &mut Option<Value>) {
        match old {
            Some(Value { data: Data::Int(n), label }) => (*n, *label) = (self.n, self.label),
            _ => *old = Some(self.value()),
        }
    }

    /// `self op other`, or nothing where a program stops.
    #[inline(always)]
    pub fn calculate(self, op: Arith, other: Number) -> Option<Number> {
        let (a, b) = (self.n, other.n);
        let n = match op {
            Arith::Add => a.checked_add(b),
            Arith::Sub => a.checked_sub(b),
            Arith::Mul => a.checked_mul(b),
            Arith::Div => floor_div(a, b),
            Arith::Mod => (b != 0).then(|| floor_mod(a, b)),
        };
        Some(Number { n: n?, label: self.label.join(other.label).derived() })
    }

    /// Why there is no result if this is the right side.
    #[cold]
    pub fn stops(self, op: Arith) -> Doom {
        match op {
            Arith::Div | Arith::Mod if self.n == 0 => doom("R003", "division by zero"),
            _ => OVERFLOW,
        }
    }

    /// Whether `self op other` holds, without a jump for each kind of comparison.
    #[inline(always)]
    pub fn is(self, op: Cmp, other: Number) -> bool {
        // Bits for less, equal and greater.
        let when: u8 = match op {
            Cmp::Eq => 0b010,
            Cmp::Ne => 0b101,
            Cmp::Lt => 0b001,
            Cmp::Le => 0b011,
            Cmp::Gt => 0b100,
            Cmp::Ge => 0b110,
        };
        when >> (u32::from(self.n >= other.n) + u32::from(self.n > other.n)) & 1 != 0
    }

    /// The same as a value. Whether two numbers are the same shows neither of them.
    pub fn compare(self, op: Cmp, other: Number) -> Value {
        let label = self.label.join(other.label).nameless().without(Label::NUMBER);
        Value::bool(self.is(op, other), label)
    }

    /// The item at this place of a list with the label `outer`, if there is one. The item says itself whether it is the
    /// name of a person. Where it was says so of no other item.
    #[inline(always)]
    pub fn item(self, list: &List, outer: Label) -> Option<Value> {
        let mut v = list.items().get(usize::try_from(self.n).ok()?)?.copy();
        v.label = v.label.join(outer.join(self.label).nameless());
        Some(v)
    }
}

/// What is left after `floor_div`, with the sign of `b`. It always fits, although the quotient or its
/// product with `b` may not. `b` is not 0.
#[inline(always)]
fn floor_mod(a: i64, b: i64) -> i64 {
    let r = a.wrapping_rem(b);
    if r != 0 && (r < 0) != (b < 0) {
        r.wrapping_add(b)
    } else {
        r
    }
}

/// Division rounded towards negative infinity. `None` on overflow or a zero divisor.
fn floor_div(a: i64, b: i64) -> Option<i64> {
    let q = a.checked_div(b)?;
    // It fits, because `q` was rounded towards zero.
    let inexact = q * b != a;
    if inexact && (a < 0) != (b < 0) {
        q.checked_sub(1)
    } else {
        Some(q)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{floor_div, floor_mod};

    #[test]
    fn floor_division() {
        for (a, b, q) in [
            (7, 2, 3),
            (-7, 2, -4),
            (7, -2, -4),
            (-7, -2, 3),
            (6, -2, -3),
            (0, -5, 0),
            (i64::MIN, 1, i64::MIN),
        ] {
            assert_eq!(floor_div(a, b).unwrap(), q, "{a} / {b}");
        }
        assert_eq!(floor_div(i64::MIN, -1), None);
    }

    #[test]
    fn what_is_left_always_fits() {
        const ENDS: [i64; 9] = [i64::MIN, i64::MIN + 1, -7, -2, -1, 1, 3, i64::MAX - 1, i64::MAX];
        for (a, b) in ENDS.iter().flat_map(|a| ENDS.map(|b| (*a, b))) {
            let expected = (i128::from(a).rem_euclid(i128::from(b).abs()), i128::from(b));
            let expected = if expected.0 != 0 && b < 0 { expected.0 + expected.1 } else { expected.0 };
            assert_eq!(i128::from(floor_mod(a, b)), expected, "{a} % {b}");
            let q = floor_div(a, b).map(i128::from);
            assert!(q.is_none_or(|q| q * i128::from(b) + expected == i128::from(a)), "{a} / {b}");
        }
    }
}
