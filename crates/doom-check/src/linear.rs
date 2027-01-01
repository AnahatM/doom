//! Decides, where it can, that conditions on whole numbers never hold together.
//!
//! The conditions are made of sums such as `2*a - b + 3 <= 0` and of boolean variables, joined with and, or
//! and not. [`Solver::never`] answers `true` only if there is no solution. `false` means that there is one or
//! that nobody found out: every step may lose something in this direction, and none in the other.
//!
//! The method is the elimination of one variable after the other (Fourier and Motzkin), sharpened for whole
//! numbers, with a separate look at each way to satisfy an `or`. Before that, what can be read off from the
//! conditions that are known decides as many ways as possible. All of it is bounded, and counts its steps
//! instead of the time, so that the same program always gets the same answer.

use std::collections::BTreeMap;
use std::rc::Rc;

pub(crate) type Var = usize;

/// Terms of one sum. A longer one becomes a variable of which only the range is known.
const MAX_TERMS: usize = 40;
/// Larger factors are given up, long before they could overflow.
const MAX_FACTOR: i128 = 1 << 100;
/// Parts of one condition. Conditions share parts, so they could otherwise grow without end.
const MAX_SIZE: usize = 300;
/// Conditions at a time while variables are eliminated.
const MAX_ROWS: usize = 400;
/// How many decisions between alternatives lie above each other.
const MAX_SPLITS: usize = 24;
/// Steps for one question.
const MAX_STEPS: u64 = 200_000;

/// A sum of whole variables with factors, and a constant.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Default)]
pub(crate) struct Sum {
    /// Sorted by the variable. No factor is 0.
    terms: Terms,
    rest: i128,
}

type Terms = Vec<(Var, i128)>;

impl Sum {
    pub fn constant(n: i128) -> Sum {
        Sum { terms: Vec::new(), rest: n }
    }

    pub fn var(v: Var) -> Sum {
        Sum { terms: vec![(v, 1)], rest: 0 }
    }

    pub fn known(&self) -> Option<i128> {
        self.terms.is_empty().then_some(self.rest)
    }

    pub fn times(&self, n: i128) -> Option<Sum> {
        Sum::default().and(self, n)
    }

    pub fn plus(&self, other: &Sum) -> Option<Sum> {
        self.and(other, 1)
    }

    pub fn minus(&self, other: &Sum) -> Option<Sum> {
        self.and(other, -1)
    }

    /// This sum and `n` times the other.
    fn and(&self, other: &Sum, n: i128) -> Option<Sum> {
        let times = |a: i128| a.checked_mul(n);
        let rest = self.rest.checked_add(times(other.rest)?).filter(usable)?;
        let mut terms = Vec::with_capacity(self.terms.len() + other.terms.len());
        let (mut one, mut two) = (self.terms.iter().peekable(), other.terms.iter().peekable());
        loop {
            let (v, a) = match (one.peek(), two.peek()) {
                (None, None) => break,
                (Some((v, a)), Some((w, b))) if v == w => {
                    let sum = a.checked_add(times(*b)?)?;
                    one.next();
                    two.next();
                    (*v, sum)
                }
                (Some((v, a)), other) if other.is_none_or(|(w, _)| v < w) => {
                    one.next();
                    (*v, *a)
                }
                (_, Some((w, b))) => {
                    two.next();
                    (*w, times(*b)?)
                }
                (Some(_), None) => break,
            };
            if a != 0 {
                terms.push((v, Some(a).filter(usable)?));
            }
        }
        (terms.len() <= MAX_TERMS).then_some(Sum { terms, rest })
    }

    pub fn vars(&self) -> impl Iterator<Item = Var> + '_ {
        self.terms.iter().map(|(v, _)| *v)
    }

    pub fn terms(&self) -> impl Iterator<Item = (Var, i128)> + '_ {
        self.terms.iter().copied()
    }

    /// The part without variables.
    pub fn rest(&self) -> i128 {
        self.rest
    }

    fn factor(&self, v: Var) -> i128 {
        let at = self.terms.binary_search_by_key(&v, |(v, _)| *v);
        at.ok().and_then(|at| self.terms.get(at)).map_or(0, |(_, a)| *a)
    }

    fn divisor(&self) -> i128 {
        let mut g = 0;
        for (_, a) in &self.terms {
            g = gcd(g, a.abs());
            if g == 1 {
                break;
            }
        }
        g
    }
}

/// Without `abs`, which the smallest number of all does not have.
fn usable(n: &i128) -> bool {
    (-MAX_FACTOR < *n) && (*n < MAX_FACTOR)
}

fn gcd(mut a: i128, mut b: i128) -> i128 {
    while b != 0 {
        // Most numbers are small, and those are divided several times as fast.
        if let (Ok(mut x), Ok(mut y)) = (u64::try_from(a), u64::try_from(b)) {
            while y != 0 {
                (x, y) = (y, x % y);
            }
            return x.into();
        }
        (a, b) = (b, a % b);
    }
    a
}

/// A condition. Parts are shared, so a copy costs little.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Cond {
    Is(bool),
    Var(Var),
    /// The sum is at most 0.
    Le(Rc<Sum>),
    /// The sum is 0.
    Zero(Rc<Sum>),
    Not(Rc<Cond>),
    All(Rc<[Cond]>),
}

impl Cond {
    /// `None` if the numbers become too large to say it.
    pub fn at_most(a: &Sum, b: &Sum) -> Option<Cond> {
        let d = a.minus(b)?;
        Some(d.known().map_or_else(|| Cond::Le(Rc::new(d.clone())), |n| Cond::Is(n <= 0)))
    }

    pub fn below(a: &Sum, b: &Sum) -> Option<Cond> {
        Cond::at_most(&a.plus(&Sum::constant(1))?, b)
    }

    pub fn equal(a: &Sum, b: &Sum) -> Option<Cond> {
        let d = a.minus(b)?;
        Some(d.known().map_or_else(|| Cond::Zero(Rc::new(d.clone())), |n| Cond::Is(n == 0)))
    }

    pub fn not(&self) -> Cond {
        match self {
            Cond::Is(b) => Cond::Is(!b),
            Cond::Not(c) => (**c).clone(),
            c => Cond::Not(Rc::new(c.clone())),
        }
    }

    pub fn all(parts: impl IntoIterator<Item = Cond>) -> Cond {
        let mut kept = Vec::new();
        for p in parts {
            match p {
                Cond::Is(true) => {}
                Cond::Is(false) => return Cond::Is(false),
                p => kept.push(p),
            }
        }
        match kept.as_slice() {
            [] => Cond::Is(true),
            [only] => only.clone(),
            _ => Cond::All(kept.into()),
        }
    }

    pub fn any(parts: impl IntoIterator<Item = Cond>) -> Cond {
        Cond::all(parts.into_iter().map(|p| p.not())).not()
    }

    /// Whether the condition is small enough to be used again and again.
    pub fn handy(&self) -> bool {
        self.count(MAX_SIZE).is_some()
    }

    /// What is left of `room` after every part took one.
    fn count(&self, room: usize) -> Option<usize> {
        let room = room.checked_sub(1)?;
        match self {
            Cond::Is(_) | Cond::Var(_) => Some(room),
            Cond::Le(s) | Cond::Zero(s) => room.checked_sub(s.terms.len()),
            Cond::Not(c) => c.count(room),
            Cond::All(cs) => cs.iter().try_fold(room, |room, c| c.count(room)),
        }
    }

    pub fn vars(&self, out: &mut Vec<Var>) {
        match self {
            Cond::Is(_) => {}
            Cond::Var(v) => out.push(*v),
            Cond::Le(s) | Cond::Zero(s) => out.extend(s.vars()),
            Cond::Not(c) => c.vars(out),
            Cond::All(cs) => cs.iter().for_each(|c| c.vars(out)),
        }
    }
}

/// What has to hold together at one point of the search.
#[derive(Clone, Default)]
struct Known {
    zero: Vec<Rc<Sum>>,
    le: Vec<Rc<Sum>>,
    bools: BTreeMap<Var, bool>,
    /// Conditions that do not hold, each of which can fail in several ways.
    open: Vec<Cond>,
}

pub(crate) struct Solver<'a> {
    /// The smallest and largest value of each variable.
    pub ranges: &'a [(i128, i128)],
    /// Steps that are left for all questions together.
    pub left: &'a mut u64,
}

impl Solver<'_> {
    /// Whether the conditions can never hold together, as far as this can be found out.
    pub fn never(&mut self, conds: Vec<Cond>) -> bool {
        let share = MAX_STEPS.min(*self.left);
        let mut steps = share;
        let before = std::mem::replace(self.left, 0);
        let found = Search { ranges: self.ranges, steps: &mut steps }.never(
            conds.into_iter().map(|c| (c, true)).collect(),
            Known::default(),
            0,
        );
        *self.left = before - (share - steps);
        found
    }

    /// The smallest and largest value of a sum while the conditions hold, where they can be found. What an
    /// `or` says is left out. `None` if the conditions never hold together.
    pub fn bounds(&mut self, conds: Vec<Cond>, sum: &Sum) -> Option<(Option<i128>, Option<i128>)> {
        let share = MAX_STEPS.min(*self.left);
        let mut steps = share;
        // A variable of its own stands for the sum.
        let name = self.ranges.len();
        let mut known = Known::default();
        let mut search = Search { ranges: self.ranges, steps: &mut steps };
        let mut found = None;
        if search.take(conds.into_iter().map(|c| (c, true)).collect(), &mut known) {
            found = Some((None, None));
            if let Some(same) = sum.minus(&Sum::var(name)) {
                known.zero.push(Rc::new(same));
                found = search.rest(&known, Some(name)).map(|rows| ends(&rows, name));
            }
        }
        *self.left -= share - steps;
        found
    }
}

/// What rows say about a variable that stands in them alone.
fn ends(rows: &Rows, v: Var) -> (Option<i128>, Option<i128>) {
    let alone = |a: i128| rows.get(&vec![(v, a)]).copied();
    // v + rest <= 0, and -v + rest <= 0.
    (alone(-1), alone(1).map(|rest| -rest))
}

/// Conditions `terms + rest <= 0`, of which only the sharpest counts for the same terms.
type Rows = BTreeMap<Terms, i128>;

/// What can be read off from the sums that are known, without a calculation with several of them.
struct Seen<'a> {
    bools: &'a BTreeMap<Var, bool>,
    /// The largest `rest` for which the terms and it are at most 0.
    most: BTreeMap<Terms, i128>,
    ranges: BTreeMap<Var, (i128, i128)>,
    wide: &'a [(i128, i128)],
}

impl<'a> Seen<'a> {
    fn new(wide: &'a [(i128, i128)], known: &'a Known) -> Self {
        let mut seen = Seen { bools: &known.bools, most: BTreeMap::new(), ranges: BTreeMap::new(), wide };
        for s in &known.le {
            seen.add(&s.terms, s.rest);
        }
        for s in &known.zero {
            seen.add(&s.terms, s.rest);
            if let Some(s) = s.times(-1) {
                seen.add(&s.terms, s.rest);
            }
        }
        seen
    }

    fn add(&mut self, terms: &Terms, rest: i128) {
        if let [(v, a @ (1 | -1))] = terms.as_slice() {
            let (low, high) = self.range(*v);
            let range = if *a == 1 { (low, high.min(-rest)) } else { (low.max(rest), high) };
            self.ranges.insert(*v, range);
        }
        let most = self.most.entry(terms.clone()).or_insert(rest);
        *most = rest.max(*most);
    }

    fn range(&self, v: Var) -> (i128, i128) {
        let wide = || self.wide.get(v).copied().unwrap_or((i128::MIN, i128::MAX));
        self.ranges.get(&v).copied().unwrap_or_else(wide)
    }

    /// The largest value that the terms can have.
    fn largest(&self, terms: &Terms) -> Option<i128> {
        let known = self.most.get(terms).map(|rest| -rest);
        let each = terms.iter().try_fold(0i128, |sum, (v, a)| {
            let (low, high) = self.range(*v);
            let end = if *a > 0 { high } else { low };
            Some(end).filter(usable)?.checked_mul(*a)?.checked_add(sum)
        });
        known.into_iter().chain(each.filter(usable)).min()
    }

    /// Whether the condition holds, if that can be seen.
    fn says(&self, c: &Cond) -> Option<bool> {
        match c {
            Cond::Is(b) => Some(*b),
            Cond::Var(v) => self.bools.get(v).copied(),
            Cond::Not(c) => self.says(c).map(|b| !b),
            Cond::All(cs) => {
                let mut all = Some(true);
                for c in cs.iter() {
                    match self.says(c) {
                        Some(false) => return Some(false),
                        Some(true) => {}
                        None => all = None,
                    }
                }
                all
            }
            Cond::Le(s) => {
                if self.largest(&s.terms).is_some_and(|n| n + s.rest <= 0) {
                    return Some(true);
                }
                let other = s.times(-1)?;
                // The smallest value is above 0.
                self.largest(&other.terms).filter(|n| n - s.rest < 0).map(|_| false)
            }
            Cond::Zero(s) => {
                let other = s.times(-1)?;
                let (high, low) = (self.largest(&s.terms), self.largest(&other.terms).map(|n| -n));
                if high.is_some_and(|n| n + s.rest < 0) || low.is_some_and(|n| n + s.rest > 0) {
                    return Some(false);
                }
                let both = high.zip(low).is_some_and(|(high, low)| high == low && high + s.rest == 0);
                both.then_some(true)
            }
        }
    }
}

struct Search<'a> {
    ranges: &'a [(i128, i128)],
    steps: &'a mut u64,
}

impl Search<'_> {
    fn pay(&mut self, n: usize) -> bool {
        let left = self.steps.checked_sub(n as u64 + 1);
        *self.steps = left.unwrap_or(0);
        left.is_some()
    }

    fn never(&mut self, todo: Vec<(Cond, bool)>, mut known: Known, depth: usize) -> bool {
        if !self.take(todo, &mut known) || !self.settle(&mut known) {
            return true;
        }
        if !self.pay(known.le.len() + known.zero.len()) {
            return false;
        }
        if self.rest(&known, None).is_none() {
            return true;
        }
        if depth >= MAX_SPLITS {
            return false;
        }
        let ways = |c: &Cond| if let Cond::All(cs) = c { cs.len() } else { 2 };
        let Some(at) = (0..known.open.len()).min_by_key(|i| known.open.get(*i).map_or(0, ways)) else {
            return false;
        };
        let parts: Vec<(Cond, bool)> = match known.open.swap_remove(at) {
            Cond::All(cs) => cs.iter().map(|c| (c.clone(), false)).collect(),
            // Not 0 is below or above it.
            Cond::Zero(s) => {
                let one = Sum::constant(1);
                let sides = [s.plus(&one), s.times(-1).and_then(|s| s.plus(&one))];
                let Some(sides) = sides.into_iter().collect::<Option<Vec<_>>>() else { return false };
                sides.into_iter().map(|s| (Cond::Le(Rc::new(s)), true)).collect()
            }
            _ => return false,
        };
        parts.into_iter().all(|p| self.never(vec![p], known.clone(), depth + 1))
    }

    /// Decides what follows at once: a condition with one way left takes it, and one that holds anyway is
    /// dropped. `false` if one of them has no way left.
    fn settle(&mut self, known: &mut Known) -> bool {
        loop {
            let (mut next, mut open) = (Vec::new(), Vec::new());
            let before = std::mem::take(&mut known.open);
            let seen = Seen::new(self.ranges, known);
            for cond in before {
                if !self.pay(4) {
                    open.push(cond);
                    continue;
                }
                let Cond::All(parts) = &cond else {
                    match seen.says(&cond) {
                        Some(true) => return false,
                        Some(false) => {}
                        None => open.push(cond),
                    }
                    continue;
                };
                // Not all of them hold. Those that do are no way out.
                let mut left = Vec::new();
                let mut holds = false;
                for part in parts.iter() {
                    match seen.says(part) {
                        Some(true) => {}
                        Some(false) => holds = true,
                        None => left.push(part.clone()),
                    }
                }
                match left.as_slice() {
                    _ if holds => {}
                    [] => return false,
                    [only] => next.push((only.clone(), false)),
                    _ if left.len() < parts.len() => open.push(Cond::All(left.into())),
                    _ => open.push(cond),
                }
            }
            known.open = open;
            if next.is_empty() {
                return true;
            }
            if !self.take(next, known) {
                return false;
            }
        }
    }

    /// Sorts conditions into what is known. `false` if they contradict each other at once.
    fn take(&mut self, mut todo: Vec<(Cond, bool)>, known: &mut Known) -> bool {
        while let Some((cond, holds)) = todo.pop() {
            if !self.pay(0) {
                return true;
            }
            match (cond, holds) {
                (Cond::Is(b), holds) => {
                    if b != holds {
                        return false;
                    }
                }
                (Cond::Var(v), holds) => {
                    if known.bools.insert(v, holds).is_some_and(|before| before != holds) {
                        return false;
                    }
                }
                (Cond::Not(c), holds) => todo.push(((*c).clone(), !holds)),
                (Cond::All(cs), true) => todo.extend(cs.iter().map(|c| (c.clone(), true))),
                (Cond::Le(s), true) => known.le.push(s),
                // Not at most 0 is at least 1.
                (Cond::Le(s), false) => {
                    if let Some(s) = s.times(-1).and_then(|s| s.plus(&Sum::constant(1))) {
                        known.le.push(Rc::new(s));
                    }
                }
                (Cond::Zero(s), true) => known.zero.push(s),
                (c @ (Cond::Zero(_) | Cond::All(_)), false) => known.open.push(c),
            }
        }
        true
    }

    /// What is left of the sums that are known when every variable but `keep` is eliminated. `None` if no
    /// whole numbers satisfy them. Something may be missing in what is left.
    fn rest(&mut self, known: &Known, keep: Option<Var>) -> Option<Rows> {
        let mut zero: Vec<Sum> = known.zero.iter().map(|s| (**s).clone()).collect();
        let mut le: Vec<Sum> = known.le.iter().map(|s| (**s).clone()).collect();
        let mut vars: Vec<Var> = zero.iter().chain(&le).flat_map(Sum::vars).collect();
        vars.sort_unstable();
        vars.dedup();
        for v in vars.into_iter().filter(|v| Some(*v) != keep) {
            let (low, high) = self.ranges.get(v).copied().unwrap_or((i128::MIN, i128::MAX));
            if high < MAX_FACTOR {
                le.push(Sum { terms: vec![(v, 1)], rest: -high });
            }
            if low > -MAX_FACTOR {
                le.push(Sum { terms: vec![(v, -1)], rest: low });
            }
        }
        // A variable that an equation gives is replaced everywhere.
        while let Some(s) = zero.pop() {
            let g = s.divisor();
            if g == 0 {
                if s.rest != 0 {
                    return None;
                }
                continue;
            }
            if s.rest % g != 0 {
                return None;
            }
            let s = Sum { terms: s.terms.iter().map(|(v, a)| (*v, a / g)).collect(), rest: s.rest / g };
            let single = |(v, a): &&(Var, i128)| a.abs() == 1 && Some(*v) != keep;
            let Some((v, a)) = s.terms.iter().find(single).copied() else {
                le.extend(s.times(-1));
                le.push(s);
                continue;
            };
            if !self.pay((zero.len() + le.len()) * s.terms.len()) {
                return Some(Rows::new());
            }
            for other in zero.iter_mut().chain(&mut le) {
                let b = other.factor(v);
                if b != 0 {
                    // Adding this many times the equation removes the variable.
                    match other.and(&s, -b * a) {
                        Some(new) => *other = new,
                        // What cannot be said is left out.
                        None => *other = Sum::default(),
                    }
                }
            }
        }
        self.eliminate(le, keep)
    }

    fn eliminate(&mut self, le: Vec<Sum>, keep: Option<Var>) -> Option<Rows> {
        let mut rows = Rows::new();
        for s in le {
            if !add(&mut rows, s) {
                return None;
            }
        }
        loop {
            let mut uses: BTreeMap<Var, (usize, usize)> = BTreeMap::new();
            for (v, a) in rows.keys().flatten().filter(|(v, _)| Some(*v) != keep) {
                let (above, below) = uses.entry(*v).or_default();
                *(if *a > 0 { above } else { below }) += 1;
            }
            if !self.pay(rows.len() * 4) {
                return Some(rows);
            }
            let Some((v, (above, below))) = uses.into_iter().min_by_key(|(_, (p, n))| p * n) else {
                return Some(rows);
            };
            if rows.len() + above * below > MAX_ROWS || !self.pay(above * below * 8) {
                return Some(rows);
            }
            let mut kept = BTreeMap::new();
            let (mut upper, mut lower) = (Vec::new(), Vec::new());
            for (terms, rest) in std::mem::take(&mut rows) {
                let sum = Sum { terms, rest };
                match Some(sum.factor(v)).filter(|a| *a != 0) {
                    None => drop(kept.insert(sum.terms, rest)),
                    Some(a) if a > 0 => upper.push((a, sum)),
                    Some(a) => lower.push((-a, sum)),
                }
            }
            rows = kept;
            for (a, up) in &upper {
                for (b, low) in &lower {
                    let g = gcd(*a, *b);
                    let up = if *b == g { Some(up.clone()) } else { up.times(b / g) };
                    if let Some(s) = up.and_then(|up| up.and(low, a / g)) {
                        if !add(&mut rows, s) {
                            return None;
                        }
                    }
                }
            }
        }
    }
}

/// Adds `s <= 0`, sharpened for whole numbers. `false` if it can never hold.
fn add(rows: &mut Rows, s: Sum) -> bool {
    let g = s.divisor();
    if g == 0 {
        return s.rest <= 0;
    }
    let (mut terms, mut rest) = (s.terms, s.rest);
    if g != 1 {
        terms.iter_mut().for_each(|(_, a)| *a /= g);
        // The sum is a multiple of g, so what is left over can be rounded up.
        rest = rest.div_euclid(g) + i128::from(rest.rem_euclid(g) != 0);
    }
    let sharpest = rows.entry(terms).or_insert(rest);
    *sharpest = rest.max(*sharpest);
    true
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    /// Numbers that look random and are the same every time.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            (z ^ (z >> 31)) % n
        }

        fn sum(&mut self) -> Sum {
            let mut s = Sum::constant(i128::from(self.roll(15)) - 7);
            for v in 0..3 {
                if self.roll(3) > 0 {
                    let a = i128::from(self.roll(7)) - 3;
                    s = s.plus(&Sum::var(v).times(a).unwrap()).unwrap();
                }
            }
            s
        }

        fn cond(&mut self, deep: u64) -> Cond {
            let zero = Sum::constant(0);
            match self.roll(if deep == 0 { 4 } else { 8 }) {
                0 | 1 => Cond::at_most(&self.sum(), &zero).unwrap(),
                2 => Cond::equal(&self.sum(), &zero).unwrap(),
                3 => Cond::Var(3 + self.roll(2) as usize),
                4 => self.cond(deep - 1).not(),
                5 => Cond::all([self.cond(deep - 1), self.cond(deep - 1)]),
                6 => Cond::any([self.cond(deep - 1), self.cond(deep - 1)]),
                _ => Cond::any([self.cond(deep - 1), self.cond(deep - 1), self.cond(deep - 1)]),
            }
        }
    }

    fn holds(c: &Cond, x: &[i128; 5]) -> bool {
        let value = |s: &Sum| s.rest + s.terms.iter().map(|(v, a)| a * x[*v]).sum::<i128>();
        match c {
            Cond::Is(b) => *b,
            Cond::Var(v) => x[*v] == 1,
            Cond::Le(s) => value(s) <= 0,
            Cond::Zero(s) => value(s) == 0,
            Cond::Not(c) => !holds(c, x),
            Cond::All(cs) => cs.iter().all(|c| holds(c, x)),
        }
    }

    /// Three numbers from -4 to 4 and two booleans, all of them.
    fn solutions() -> impl Iterator<Item = [i128; 5]> {
        (0..9 * 9 * 9 * 4).map(|n: i128| [n % 9 - 4, n / 9 % 9 - 4, n / 81 % 9 - 4, n / 729 % 2, n / 1458])
    }

    fn solution(conds: &[Cond]) -> Option<[i128; 5]> {
        solutions().find(|x| conds.iter().all(|c| holds(c, x)))
    }

    #[test]
    fn what_never_holds_has_no_solution() {
        let ranges = [(-4, 4), (-4, 4), (-4, 4), (0, 1), (0, 1)];
        let (mut never, mut missed) = (0, 0);
        for seed in 0..6_000 {
            let mut dice = Dice(seed);
            let conds: Vec<Cond> = (0..=dice.roll(5)).map(|_| dice.cond(2)).collect();
            let mut left = 1_000_000;
            let said = Solver { ranges: &ranges, left: &mut left }.never(conds.clone());
            let found = solution(&conds);
            assert!(!said || found.is_none(), "{seed}: {conds:?} holds for {found:?}");
            never += u32::from(said);
            missed += u32::from(!said && found.is_none());
        }
        // It may miss some, but one that finds next to nothing would be of no use.
        assert!(never > 500 && missed * 5 < never, "{never} found, {missed} missed");
    }

    #[test]
    fn bounds_leave_no_solution_out() {
        let ranges = [(-4, 4), (-4, 4), (-4, 4), (0, 1), (0, 1)];
        let (mut sharp, mut all) = (0, 0);
        for seed in 0..6_000 {
            let mut dice = Dice(seed);
            let conds: Vec<Cond> = (0..=dice.roll(4)).map(|_| dice.cond(1)).collect();
            let sum = dice.sum();
            let mut left = 1_000_000;
            let said = Solver { ranges: &ranges, left: &mut left }.bounds(conds.clone(), &sum);
            let value = |x: &[i128; 5]| sum.rest + sum.terms.iter().map(|(v, a)| a * x[*v]).sum::<i128>();
            let found: Vec<i128> =
                solutions().filter(|x| conds.iter().all(|c| holds(c, x))).map(|x| value(&x)).collect();
            let (Some(least), Some(most)) = (found.iter().min(), found.iter().max()) else { continue };
            let (low, high) = said.unwrap_or_else(|| panic!("{seed}: {conds:?} has solutions"));
            assert!(low.is_none_or(|n| n <= *least) && high.is_none_or(|n| n >= *most), "{seed}: {conds:?}");
            all += 1;
            sharp += u32::from((low, high) == (Some(*least), Some(*most)));
        }
        assert!(sharp * 2 > all, "{sharp} of {all}");
    }

    #[test]
    fn large_numbers_and_long_searches_end() {
        let max = i128::from(i64::MAX);
        let ranges = vec![(-max - 1, max); 60];
        let mut left = 3_000_000;
        // 2x + 2y = 1 has no solution in whole numbers.
        let two = Sum::var(0).plus(&Sum::var(1)).unwrap().times(2).unwrap();
        let odd = Cond::equal(&two, &Sum::constant(1)).unwrap();
        assert!(Solver { ranges: &ranges, left: &mut left }.never(vec![odd]));
        // The largest number plus one is no number of the machine.
        let next = Cond::at_most(&Sum::constant(max + 1), &Sum::var(0)).unwrap();
        assert!(Solver { ranges: &ranges, left: &mut left }.never(vec![next]));
        let conds: Vec<Cond> = (0..58)
            .map(|v| {
                let one = |v, n| Cond::equal(&Sum::var(v), &Sum::constant(n)).unwrap();
                Cond::any([one(v, 1), one(v + 1, 2), one(v + 2, 3)])
            })
            .collect();
        assert!(!Solver { ranges: &ranges, left: &mut left }.never(conds));
        // Factors that are too large leave a sum out.
        let huge = Sum::var(0).times(1 << 99).unwrap();
        assert!(huge.times(-(1 << 28)).is_none() && huge.plus(&huge).is_none());
        left = 0;
        assert!(!Solver { ranges: &ranges, left: &mut left }.never(vec![Cond::Is(false)]));
    }
}
