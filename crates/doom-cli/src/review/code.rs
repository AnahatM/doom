//! What the bytecode of each function does, in a form that two versions of a program can be compared by.
//!
//! A verdict is only what somebody wrote beside a program, so nothing here comes from it. A value is known by a
//! digest of how it is made. Positions of functions and constants, and numbers of variables, are not part of
//! that, because they differ from one version to the next.

use doom_code::{sha256_hex, Builtin, Cap, Const, Function, Instr, Program};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

/// A digest of how a value is made.
type Made = Rc<str>;

/// What a review compares of one function.
#[derive(Default)]
pub(crate) struct Code {
    /// A digest of its own instructions.
    pub own: String,
    /// Each `expect`: the pattern, and the text that it is about.
    pub accepted: BTreeSet<(String, String)>,
    /// Each statement of SQL, and the values that are bound in it.
    pub sql: BTreeSet<(String, String)>,
    /// Each program that is started, and its arguments.
    pub exec: BTreeSet<(String, String)>,
    /// Each contract at its beginning and end: `requires` or `ensures`, and the condition with all that it calls.
    pub promises: BTreeSet<(&'static str, String)>,
    /// How many other conditions it checks: on the way, or for a struct.
    pub checks: usize,
    pub capabilities: BTreeSet<Cap>,
}

/// What a page, a job or `main` can set off, through all functions that it calls.
#[derive(Default, Clone)]
pub(crate) struct Reach {
    pub capabilities: BTreeSet<Cap>,
    pub sql: BTreeSet<String>,
}

/// How much of what a value is made of counts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Depth {
    /// The names of the functions that are called. A review lists each function that changed anyway.
    Names,
    /// Also what they do.
    All,
    /// The same, and what a function gives is only `result`, as in a contract.
    Contract,
}

pub(crate) struct Reader<'p> {
    program: &'p Program,
    /// A digest of each function and of all that it calls, through all levels.
    whole: Vec<Made>,
    authors: Vec<usize>,
}

fn digest(text: &str) -> Made {
    sha256_hex(text.as_bytes()).into()
}

fn both(kind: &str, parts: &[&str]) -> Made {
    digest(&format!("{kind}({})", parts.join(",")))
}

/// How a function is known: its module and its name.
pub(crate) type Name = (String, String);

pub(crate) fn name_of(program: &Program, f: &Function) -> Name {
    (program.modules.get(f.module).map(|m| m.name.clone()).unwrap_or_default(), f.name.clone())
}

/// For each function the one of the source for which the compiler made it, such as the one with the loop of a list, or
/// else itself. An artifact says itself which ones were made. If it lies, what such a function does still counts, and is
/// said of another one of the same module.
pub(crate) fn authors(program: &Program) -> Vec<usize> {
    let names: HashMap<(usize, &str), usize> =
        program.functions.iter().enumerate().map(|(at, f)| ((f.module, f.name.as_str()), at)).collect();
    let made = |at: usize| program.lines.functions.get(at).is_some_and(|of| of.inner);
    let author = |(first, f): (usize, &Function)| {
        let (mut at, mut name) = (first, f.name.as_str());
        while made(at) {
            // The name of a loop is that of its function with `_list_` and a number behind it.
            let of =
                name.rsplit_once("_list_").and_then(|(name, _)| Some((names.get(&(f.module, name))?, name)));
            let Some((of, short)) = of else { return first };
            (at, name) = (*of, short);
        }
        at
    };
    program.functions.iter().enumerate().map(author).collect()
}

fn shown(program: &Program, at: usize) -> String {
    let (module, name) = program.functions.get(at).map(|f| name_of(program, f)).unwrap_or_default();
    format!("{module}.{name}")
}

/// Positions of constants and functions differ from program to program, so they stand here as what they mean.
fn own(program: &Program, f: &Function) -> String {
    let mut out = format!("fn {:?} {} {}\n", name_of(program, f), f.params, f.public);
    for i in &f.code {
        out += &match i {
            Instr::Const(c) => format!("const {:?}\n", program.consts.get(*c)),
            Instr::Call { func, argc } => format!("call {} {argc}\n", shown(program, *func)),
            other => format!("{other:?}\n"),
        };
    }
    sha256_hex(out.as_bytes())
}

fn calls(f: &Function) -> impl Iterator<Item = usize> + '_ {
    f.code.iter().filter_map(|i| if let Instr::Call { func, .. } = i { Some(*func) } else { None })
}

/// Functions that call each other are one group, and each group comes after those that it calls.
fn groups(calls: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let of = |f: usize| calls.get(f).map(Vec::as_slice).unwrap_or_default();
    let mut order = vec![usize::MAX; calls.len()];
    let mut low = vec![0; calls.len()];
    let mut open = vec![false; calls.len()];
    let (mut waiting, mut found, mut next) = (Vec::new(), Vec::new(), 0);
    for start in 0..calls.len() {
        let mut path = vec![(start, 0)];
        while let Some((f, nth)) = path.last_mut().map(|(f, n)| (*f, std::mem::replace(n, *n + 1))) {
            if nth == 0 {
                if order[f] != usize::MAX {
                    path.pop();
                    continue;
                }
                (order[f], low[f], open[f]) = (next, next, true);
                next += 1;
                waiting.push(f);
            }
            if let Some(&called) = of(f).get(nth) {
                match order.get(called) {
                    Some(&usize::MAX) => path.push((called, 0)),
                    Some(&at) if open[called] => low[f] = low[f].min(at),
                    _ => {}
                }
                continue;
            }
            path.pop();
            if let Some((caller, _)) = path.last() {
                low[*caller] = low[*caller].min(low[f]);
            }
            if low[f] == order[f] {
                let at = waiting.iter().rposition(|w| *w == f).unwrap_or(0);
                let group = waiting.split_off(at);
                group.iter().for_each(|g| open[*g] = false);
                found.push(group);
            }
        }
    }
    found
}

/// Where control is, and what the variables and the stack hold there.
#[derive(Clone)]
struct State {
    stack: Vec<Made>,
    locals: Vec<Made>,
    /// The last condition on the way here, in [`Values::ways`].
    way: usize,
    /// What was ensured since the result was made.
    ensured: BTreeSet<Made>,
}

/// A condition, whether it held, and the way before it.
struct Way {
    before: usize,
    depth: usize,
    said: Made,
}

struct Values<'r, 'p> {
    reader: &'r Reader<'p>,
    f: &'r Function,
    depth: Depth,
    /// The digest of the function, for whatever cannot be followed.
    unknown: Made,
    ways: Vec<Way>,
    /// The variables that hold what a function with a contract gives.
    results: BTreeSet<usize>,
}

/// A built-in that is called, and how its arguments are made.
struct Called {
    builtin: Builtin,
    args: Vec<Made>,
    /// Whether it always runs, and before anything that the function does.
    first: bool,
}

impl<'p> Reader<'p> {
    pub fn new(program: &'p Program) -> Reader<'p> {
        let own: Vec<String> = program.functions.iter().map(|f| own(program, f)).collect();
        let called: Vec<Vec<usize>> = program.functions.iter().map(|f| calls(f).collect()).collect();
        let mut whole: Vec<Made> = vec!["".into(); own.len()];
        for group in groups(&called) {
            let inside: BTreeSet<usize> = group.iter().copied().collect();
            let mut parts = BTreeSet::new();
            for f in &group {
                parts.extend(own.get(*f).map(|d| Made::from(d.as_str())));
                let outside = called.get(*f).into_iter().flatten().filter(|c| !inside.contains(c));
                parts.extend(outside.filter_map(|c| whole.get(*c).cloned()));
            }
            let all = parts.into_iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",");
            for f in group {
                let each = own.get(f).map(String::as_str).unwrap_or_default();
                if let Some(slot) = whole.get_mut(f) {
                    *slot = both("group", &[each, &all]);
                }
            }
        }
        Reader { program, whole, authors: authors(program) }
    }

    /// Whether two versions of a function do the same shows in its code and in that of all it calls.
    pub fn whole(&self, function: usize) -> String {
        self.whole.get(function).map(|d| d.to_string()).unwrap_or_default()
    }

    pub fn named(&self, name: &Name) -> String {
        let all = &self.program.functions;
        all.iter()
            .position(|f| name_of(self.program, f) == *name)
            .map(|at| self.whole(at))
            .unwrap_or_default()
    }

    /// What can happen when this function is called.
    pub fn reach(&self, function: usize, codes: &BTreeMap<Name, Code>) -> Reach {
        let (mut seen, mut next) = (BTreeSet::from([function]), vec![function]);
        let mut found = Reach::default();
        while let Some(f) = next.pop().and_then(|i| self.program.functions.get(i)) {
            if let Some(code) = codes.get(&name_of(self.program, f)) {
                found.capabilities.extend(&code.capabilities);
                found.sql.extend(code.sql.iter().map(|(text, _)| text.clone()));
            }
            next.extend(calls(f).filter(|called| seen.insert(*called)));
        }
        found
    }

    /// Whether this is a part of another function.
    fn made(&self, at: usize) -> bool {
        self.authors.get(at).is_some_and(|author| *author != at)
    }

    fn used<'a>(&'a self, f: &Function, b: Builtin) -> impl Iterator<Item = Cap> + 'a {
        let module = self.program.modules.get(f.module);
        module.into_iter().flat_map(|m| m.manifest.keys()).filter(move |cap| b.uses(**cap)).copied()
    }

    fn text(&self, at: usize) -> Option<&'p str> {
        match self.program.consts.get(at) {
            Some(Const::Str(text)) => Some(text),
            _ => None,
        }
    }

    /// The same with what the compiler made as a part of the functions that it was made for.
    pub fn joined(&self, mut codes: BTreeMap<Name, Code>) -> BTreeMap<Name, Code> {
        for (at, f) in self.program.functions.iter().enumerate().filter(|(at, _)| self.made(*at)) {
            let Some(author) = self.authors.get(at).and_then(|at| self.program.functions.get(*at)) else {
                continue;
            };
            let Some(part) = codes.remove(&name_of(self.program, f)) else { continue };
            let whole = codes.entry(name_of(self.program, author)).or_default();
            whole.own = both("part", &[&whole.own, &part.own]).to_string();
            whole.accepted.extend(part.accepted);
            whole.sql.extend(part.sql);
            whole.exec.extend(part.exec);
            whole.promises.extend(part.promises);
            whole.checks += part.checks;
            whole.capabilities.extend(part.capabilities);
        }
        codes
    }

    /// What each function does.
    pub fn codes(&self) -> BTreeMap<Name, Code> {
        self.program.functions.iter().map(|f| (name_of(self.program, f), self.code(f))).collect()
    }

    fn code(&self, f: &Function) -> Code {
        let mut out = Code { own: own(self.program, f), ..Code::default() };
        let builtins = || f.code.iter().filter_map(|i| if let Instr::CallB(b) = i { Some(*b) } else { None });
        builtins().for_each(|b| out.capabilities.extend(self.used(f, b)));
        let is_sql = |b| matches!(b, Builtin::DbQuery | Builtin::DbQueryTyped | Builtin::DbExec);
        let is_contract = |b| matches!(b, Builtin::Requires | Builtin::Ensures);
        // The text of a constant, by its digest.
        let texts: HashMap<Made, &str> = f
            .code
            .iter()
            .filter_map(|i| if let Instr::Const(c) = i { Some(*c) } else { None })
            .filter_map(|c| Some((self.constant(c), self.text(c)?)))
            .collect();
        let said = |made: Option<&Made>| {
            let text = made.and_then(|m| texts.get(m)).map(|t| t.to_string());
            // No compiler does that. It is still compared by how it is made.
            let made = made.and_then(|m| m.get(..16)).unwrap_or_default();
            text.unwrap_or_else(|| format!("(made while it runs, {made})"))
        };
        let rest = |args: &[Made]| args.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(",");
        if builtins().any(|b| b == Builtin::Expect) {
            let (all, _) = self.values(f, Depth::All);
            for c in all.iter().filter(|c| c.builtin == Builtin::Expect) {
                out.accepted.insert((said(c.args.get(1)), rest(c.args.get(..1).unwrap_or_default())));
            }
        }
        if builtins().any(|b| is_sql(b) || b == Builtin::Exec) {
            let (all, _) = self.values(f, Depth::Names);
            for c in all.iter().filter(|c| c.builtin == Builtin::Exec) {
                out.exec.insert((said(c.args.first()), rest(c.args.get(1..).unwrap_or_default())));
            }
            for c in all.iter().filter(|c| is_sql(c.builtin)) {
                let bound = rest(c.args.get(1..).unwrap_or_default());
                out.sql.insert((said(c.args.first()), format!("{} {bound}", c.builtin.source_name())));
            }
        }
        if builtins().any(is_contract) {
            let (all, ensured) = self.values(f, Depth::Contract);
            let asked = all.iter().filter(|c| c.builtin == Builtin::Requires && c.first);
            out.promises.extend(asked.map(|c| ("requires", rest(&c.args))));
            out.promises.extend(ensured.iter().map(|e| ("ensures", e.to_string())));
            let checked = all.iter().filter(|c| c.builtin == Builtin::Ensures).filter_map(|c| c.args.first());
            out.checks = checked.collect::<BTreeSet<_>>().iter().filter(|c| !ensured.contains(**c)).count();
        }
        out
    }

    fn constant(&self, at: usize) -> Made {
        digest(&format!("const {:?}", self.program.consts.get(at)))
    }

    /// Every call of a built-in with how its arguments are made, and what is ensured on every way out.
    fn values(&self, f: &Function, depth: Depth) -> (Vec<Called>, BTreeSet<Made>) {
        let has_ensures = f.code.contains(&Instr::CallB(Builtin::Ensures));
        let given = |w: &[Instr]| match w {
            [Instr::Load(at), Instr::Ret] => Some(*at),
            _ => None,
        };
        let results = if depth == Depth::Contract && has_ensures {
            f.code.windows(2).filter_map(given).collect()
        } else {
            BTreeSet::new()
        };
        let start = Way { before: 0, depth: 0, said: digest("start") };
        let unknown = both("unknown", &[&own(self.program, f)]);
        Values { reader: self, f, depth, unknown, ways: vec![start], results }.follow()
    }
}

impl Values<'_, '_> {
    /// Goes through the code once from front to back. What a loop changes is one value, made of the whole loop.
    fn follow(mut self) -> (Vec<Called>, BTreeSet<Made>) {
        let code = &self.f.code;
        let mut loops: BTreeMap<usize, usize> = BTreeMap::new();
        for (at, i) in code.iter().enumerate() {
            if let Instr::Jmp(to) | Instr::JmpF(to) = i {
                if *to <= at {
                    let last = loops.entry(*to).or_default();
                    *last = at.max(*last);
                }
            }
        }
        // From inside of a loop a jump can lead further. Then all of that is one loop.
        let starts: Vec<usize> = loops.keys().copied().collect();
        for start in starts.into_iter().rev() {
            let mut end = loops.get(&start).copied().unwrap_or(start);
            while let Some(further) =
                loops.range(start..=end).map(|(_, last)| *last).max().filter(|l| *l > end)
            {
                end = further;
            }
            loops.insert(start, end);
        }
        let locals = (0..self.f.nlocals.max(self.f.params))
            .map(|n| if n < self.f.params { digest(&format!("param {n}")) } else { digest("unset") })
            .collect();
        let mut waiting: HashMap<usize, State> = HashMap::new();
        let mut here = Some(State { stack: Vec::new(), locals, way: 0, ensured: BTreeSet::new() });
        let (mut found, mut ensured) = (Vec::new(), None::<BTreeSet<Made>>);
        let nothing = digest(&format!("const {:?}", Some(&Const::None)));
        // Whether the function did something, and not only looked at its arguments.
        let mut begun = false;
        for (at, i) in code.iter().enumerate() {
            here = match (waiting.remove(&at), here.take()) {
                (Some(a), Some(b)) => Some(self.meet(a, b)),
                (a, b) => a.or(b),
            };
            if let Some(last) = loops.get(&at) {
                here = Some(self.repeated(here, at, *last));
            }
            // Nothing leads here.
            let Some(mut state) = here.take() else { continue };
            let mut jump = |this: &mut Self, to: usize, state: State| {
                let state = match waiting.remove(&to) {
                    Some(other) => this.meet(other, state),
                    None => state,
                };
                waiting.insert(to, state);
            };
            let mut args = state.stack.split_off(state.stack.len().saturating_sub(i.pops()));
            match i {
                Instr::Ret => {
                    // What is ensured is about the result, and this gives something else.
                    let other = args.pop().is_none_or(|v| v != digest("result") && v != nothing);
                    let here = if other { BTreeSet::new() } else { state.ensured };
                    ensured = Some(ensured.map_or(here.clone(), |all| &all & &here));
                    continue;
                }
                Instr::Jmp(to) => {
                    if *to > at {
                        jump(&mut self, *to, state);
                    }
                    continue;
                }
                Instr::JmpF(to) => {
                    let cond = args.pop().unwrap_or_else(|| self.unknown.clone());
                    if *to > at {
                        let mut other = state.clone();
                        other.way = self.way(state.way, both("not", &[&cond]));
                        jump(&mut self, *to, other);
                    }
                    state.way = self.way(state.way, cond);
                }
                Instr::Store(n) => {
                    let value = args.pop().unwrap_or_else(|| self.unknown.clone());
                    let is_result = self.results.contains(n);
                    if is_result {
                        state.ensured.clear();
                    }
                    let value = if is_result { digest("result") } else { value };
                    if let Some(slot) = state.locals.get_mut(*n) {
                        *slot = value;
                    }
                }
                Instr::Pop => {
                    let before = at.checked_sub(1).and_then(|at| code.get(at));
                    begun |= before != Some(&Instr::CallB(Builtin::Requires));
                    if !matches!(before, Some(Instr::CallB(Builtin::Requires | Builtin::Ensures))) {
                        // What was checked before a statement of the program is not about its end.
                        state.ensured.clear();
                    }
                }
                Instr::Load(n) => {
                    state.stack.push(state.locals.get(*n).unwrap_or(&self.unknown).clone());
                }
                Instr::Const(c) => state.stack.push(self.reader.constant(*c)),
                other => {
                    let kind = match other {
                        Instr::Call { func, .. } => self.function(*func),
                        other => format!("{other:?}"),
                    };
                    // Which pattern a text has to match is compared by itself.
                    let vouched = *other == Instr::CallB(Builtin::Expect) && self.depth == Depth::Names;
                    let counted = if vouched { 1 } else { args.len() };
                    let parts: Vec<&str> = args.iter().take(counted).map(|a| &**a).collect();
                    state.stack.push(both(&kind, &parts));
                    if let Instr::CallB(builtin) = other {
                        let shows = matches!(builtin, Builtin::Print | Builtin::Respond);
                        begun |= shows || builtin.cap().is_some();
                        if *builtin == Builtin::Ensures {
                            state.ensured.extend(args.first().cloned());
                        }
                        let first = !begun && state.way == 0;
                        found.push(Called { builtin: *builtin, args, first });
                    }
                }
            }
            here = Some(state);
        }
        (found, ensured.unwrap_or_default())
    }

    fn function(&self, at: usize) -> String {
        let name = shown(self.reader.program, at);
        match self.depth {
            // The number of a loop changes with those before it.
            Depth::Names if self.reader.made(at) => format!("call {}", self.reader.whole(at)),
            Depth::Names => format!("call {name}"),
            Depth::All | Depth::Contract => format!("call {name} {}", self.reader.whole(at)),
        }
    }

    fn way(&mut self, before: usize, said: Made) -> usize {
        let depth = self.ways.get(before).map_or(0, |w| w.depth) + 1;
        self.ways.push(Way { before, depth, said });
        self.ways.len() - 1
    }

    /// What two ways that meet have in common, and the conditions of each after that.
    fn apart(&self, a: usize, b: usize) -> (usize, String, String) {
        let (mut from, mut said) = ([a, b], [String::new(), String::new()]);
        while from[0] != from[1] {
            let depth = |i: usize| self.ways.get(from[i]).map_or(0, |w| w.depth);
            let back = usize::from(depth(1) > depth(0));
            let Some(way) = self.ways.get(from[back]) else { break };
            said[back] = both("way", &[&said[back], &way.said]).to_string();
            from[back] = way.before;
        }
        let [x, y] = said;
        (from[0], x, y)
    }

    fn meet(&self, a: State, b: State) -> State {
        let (way, x, y) = self.apart(a.way, b.way);
        let one = |(a, b): (Made, Made)| if a == b { a } else { both("either", &[&a, &x, &b, &y]) };
        let all = |a: Vec<Made>, b: Vec<Made>| a.into_iter().zip(b).map(one).collect();
        let ensured = &a.ensured & &b.ensured;
        State { stack: all(a.stack, b.stack), locals: all(a.locals, b.locals), way, ensured }
    }

    /// The state where a loop begins that ends at `last`.
    fn repeated(&self, before: Option<State>, first: usize, last: usize) -> State {
        let Some(mut state) = before else {
            // No compiler makes a loop that is entered from the side.
            let unknown = |n: usize| vec![self.unknown.clone(); n];
            return State {
                stack: unknown(doom_code::limits::STACK),
                locals: unknown(self.f.nlocals),
                way: 0,
                ensured: BTreeSet::new(),
            };
        };
        let body = self.f.code.get(first..=last).unwrap_or_default();
        // Variables count in the order in which the loop names them.
        let mut numbers: HashMap<usize, usize> = HashMap::new();
        let mut order = Vec::new();
        let mut number = |n: usize| {
            *numbers.entry(n).or_insert_with(|| {
                order.push(n);
                order.len()
            })
        };
        let mut text = String::new();
        for (at, i) in body.iter().enumerate() {
            text += &match i {
                Instr::Const(c) => self.reader.constant(*c).to_string(),
                Instr::Call { func, .. } => self.function(*func),
                Instr::Load(n) => format!("load {}", number(*n)),
                Instr::Store(n) => format!("store {}", number(*n)),
                Instr::Jmp(to) => format!("jump {}", *to as i64 - (first + at) as i64),
                Instr::JmpF(to) => format!("unless {}", *to as i64 - (first + at) as i64),
                other => format!("{other:?}"),
            };
            text.push('\n');
        }
        for n in &order {
            text += state.locals.get(*n).map(|v| &**v).unwrap_or_default();
        }
        let whole = digest(&text);
        let stored: BTreeSet<usize> =
            body.iter().filter_map(|i| if let Instr::Store(n) = i { Some(*n) } else { None }).collect();
        for (nth, n) in order.iter().enumerate() {
            if stored.contains(n) {
                if let Some(slot) = state.locals.get_mut(*n) {
                    *slot = both("loop", &[&whole, &nth.to_string()]);
                }
            }
        }
        if self.results.iter().any(|n| stored.contains(n)) {
            state.ensured.clear();
        }
        state.stack.iter_mut().for_each(|v| *v = both("loop", &[&whole, v]));
        state
    }
}

#[cfg(test)]
mod tests {
    use super::groups;

    #[test]
    fn functions_that_call_each_other_are_one_group() {
        let found = groups(&[vec![1, 3], vec![2], vec![1, 2], vec![], vec![0]]);
        let found: Vec<Vec<usize>> = found
            .into_iter()
            .map(|mut g| {
                g.sort_unstable();
                g
            })
            .collect();
        assert_eq!(found, [vec![1, 2], vec![3], vec![0], vec![4]]);
        // A chain of any length needs no stack of its own.
        assert_eq!(groups(&(1..=100_000).map(|n| vec![n]).collect::<Vec<_>>()).len(), 100_000);
        assert!(groups(&[]).is_empty());
    }
}
