//! Decides, where it can, that conditions on whole numbers never hold together.
//!
//! The conditions are made of sums such as `2*a - b + 3 <= 0` and of boolean variables, joined with and, or
//! and not. [`Solver::never`] answers `true` only if there is no solution. `false` means that there is one or
//! that nobody found out: every step may lose something in this direction, and none in the other.
//!
//! The method is the elimination of one variable after the other (Fourier and Motzkin), sharpened for whole
//! numbers, with a separate look at each way to satisfy an `or`. All of it is bounded, and counts its steps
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
    terms: BTreeMap<Var, i128>,
    rest: i128,
}

impl Sum {
    pub fn constant(n: i128) -> Sum {
        Sum { terms: BTreeMap::new(), rest: n }
    }

    pub fn var(v: Var) -> Sum {
        Sum { terms: BTreeMap::from([(v, 1)]), rest: 0 }
    }

    pub fn known(&self) -> Option<i128> {
        self.terms.is_empty().then_some(self.rest)
    }

    pub fn times(&self, n: i128) -> Option<Sum> {
        let small = |x: i128| Some(x).filter(usable);
        if n == 0 {
            return Some(Sum::constant(0));
        }
        let terms = self.terms.iter().map(|(v, a)| Some((*v, small(a.checked_mul(n)?)?)));
        Some(Sum { terms: terms.collect::<Option<_>>()?, rest: small(self.rest.checked_mul(n)?)? })
    }

    pub fn plus(&self, other: &Sum) -> Option<Sum> {
        let mut out = self.clone();
        out.rest = out.rest.checked_add(other.rest).filter(usable)?;
        for (v, a) in &other.terms {
            let sum = out.terms.entry(*v).or_insert(0);
            *sum = sum.checked_add(*a).filter(usable)?;
            if *sum == 0 {
                out.terms.remove(v);
            }
        }
        (out.terms.len() <= MAX_TERMS).then_some(out)
    }

    pub fn minus(&self, other: &Sum) -> Option<Sum> {
        self.plus(&other.times(-1)?)
    }

    fn factor(&self, v: Var) -> i128 {
        self.terms.get(&v).copied().unwrap_or(0)
    }

    fn divisor(&self) -> i128 {
        self.terms.values().fold(0, |g, a| gcd(g, a.abs()))
    }
}

/// Without `abs`, which the smallest number of all does not have.
fn usable(n: &i128) -> bool {
    (-MAX_FACTOR < *n) && (*n < MAX_FACTOR)
}

fn gcd(mut a: i128, mut b: i128) -> i128 {
    while b != 0 {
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
            Cond::Le(s) | Cond::Zero(s) => out.extend(s.terms.keys()),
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
        if !self.take(todo, &mut known) {
            return true;
        }
        if !self.pay(known.le.len() + known.zero.len()) {
            return false;
        }
        if self.empty(&known) {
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

    /// Whether no whole numbers satisfy the sums that are known.
    fn empty(&mut self, known: &Known) -> bool {
        let mut zero: Vec<Sum> = known.zero.iter().map(|s| (**s).clone()).collect();
        let mut le: Vec<Sum> = known.le.iter().map(|s| (**s).clone()).collect();
        let mut vars: Vec<Var> = zero.iter().chain(&le).flat_map(|s| s.terms.keys().copied()).collect();
        vars.sort_unstable();
        vars.dedup();
        for v in vars {
            let (low, high) = self.ranges.get(v).copied().unwrap_or((i128::MIN, i128::MAX));
            if high < MAX_FACTOR {
                le.push(Sum { terms: BTreeMap::from([(v, 1)]), rest: -high });
            }
            if low > -MAX_FACTOR {
                le.push(Sum { terms: BTreeMap::from([(v, -1)]), rest: low });
            }
        }
        // A variable that an equation gives is replaced everywhere.
        while let Some(s) = zero.pop() {
            let g = s.divisor();
            if g == 0 {
                if s.rest != 0 {
                    return true;
                }
                continue;
            }
            if s.rest % g != 0 {
                return true;
            }
            let s = Sum { terms: s.terms.iter().map(|(v, a)| (*v, a / g)).collect(), rest: s.rest / g };
            let Some((v, a)) = s.terms.iter().find(|(_, a)| a.abs() == 1).map(|(v, a)| (*v, *a)) else {
                le.extend(s.times(-1));
                le.push(s);
                continue;
            };
            if !self.pay((zero.len() + le.len()) * s.terms.len()) {
                return false;
            }
            for other in zero.iter_mut().chain(&mut le) {
                let b = other.factor(v);
                if b != 0 {
                    // Adding this many times the equation removes the variable.
                    match s.times(-b * a).and_then(|s| other.plus(&s)) {
                        Some(new) => *other = new,
                        // What cannot be said is left out.
                        None => *other = Sum::default(),
                    }
                }
            }
        }
        self.eliminate(le)
    }

    fn eliminate(&mut self, le: Vec<Sum>) -> bool {
        // For each left side only the sharpest condition counts.
        let mut rows: BTreeMap<BTreeMap<Var, i128>, i128> = BTreeMap::new();
        for s in le {
            if !add(&mut rows, s) {
                return true;
            }
        }
        loop {
            let mut uses: BTreeMap<Var, (usize, usize)> = BTreeMap::new();
            for (v, a) in rows.keys().flatten() {
                let (above, below) = uses.entry(*v).or_default();
                *(if *a > 0 { above } else { below }) += 1;
            }
            if !self.pay(rows.len() * 4) {
                return false;
            }
            let Some((v, (above, below))) = uses.into_iter().min_by_key(|(_, (p, n))| p * n) else {
                return false;
            };
            if rows.len() + above * below > MAX_ROWS || !self.pay(above * below * 8) {
                return false;
            }
            let mut kept = BTreeMap::new();
            let (mut upper, mut lower) = (Vec::new(), Vec::new());
            for (terms, rest) in std::mem::take(&mut rows) {
                match terms.get(&v).copied() {
                    None => drop(kept.insert(terms, rest)),
                    Some(a) if a > 0 => upper.push((a, Sum { terms, rest })),
                    Some(a) => lower.push((-a, Sum { terms, rest })),
                }
            }
            rows = kept;
            for (a, up) in &upper {
                for (b, low) in &lower {
                    let g = gcd(*a, *b);
                    let both = up.times(b / g).zip(low.times(a / g));
                    if let Some(s) = both.and_then(|(x, y)| x.plus(&y)) {
                        if !add(&mut rows, s) {
                            return true;
                        }
                    }
                }
            }
        }
    }
}

/// Adds `s <= 0`, sharpened for whole numbers. `false` if it can never hold.
fn add(rows: &mut BTreeMap<BTreeMap<Var, i128>, i128>, s: Sum) -> bool {
    let g = s.divisor();
    if g == 0 {
        return s.rest <= 0;
    }
    let terms = s.terms.iter().map(|(v, a)| (*v, a / g)).collect();
    // The sum is a multiple of g, so what is left over can be rounded up.
    let rest = s.rest.div_euclid(g) + i128::from(s.rest.rem_euclid(g) != 0);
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
    fn solution(conds: &[Cond]) -> Option<[i128; 5]> {
        (0..9 * 9 * 9 * 4)
            .map(|n: i128| [n % 9 - 4, n / 9 % 9 - 4, n / 81 % 9 - 4, n / 729 % 2, n / 1458])
            .find(|x| conds.iter().all(|c| holds(c, x)))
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
