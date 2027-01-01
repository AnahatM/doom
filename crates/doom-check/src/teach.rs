//! What to do about something that is only `checked`: why it is not proved, with which values it goes wrong,
//! and what to write. A line that is suggested was tried: with it in the program, the place is proved.

use crate::contracts::{self, Purity};
use crate::prove::{self, Found, Kind, Open, Proof};
use crate::routes::Server;
use crate::scope::{self, Scope};
use crate::shown::source;
use crate::tries::{self, Example};
use crate::types::{self, Facts};
use crate::Report;
use doom_code::Builtin;
use doom_syntax::{Claim, Contract, Expr, ExprKind, Function, Module, Stmt, StmtKind};
use std::collections::{BTreeMap, BTreeSet};

#[path = "teach_code.rs"]
mod code;

use code::{condition, fixed, needs, place, replaced, statement, tame};

/// Changed programs that are looked at, for one place and for all together.
const TRIES: u32 = 24;
const ALL_TRIES: u32 = 160;
/// Steps of the prover for all changed programs together.
const STEPS: u64 = 12_000_000;
/// Invariants that are tried at one loop.
const GUESSES: usize = 30;
/// The first number of an expression that stands in no source, and how many each condition has.
const NEW: u32 = prove::SUPPOSED;
const NUMBERS: u32 = 1_000;
/// The number of the `false` in a `check false` that is tried.
const NOBODY: u32 = u32::MAX;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Advice {
    /// One sentence.
    pub why: String,
    pub example: Option<Example>,
    pub suggest: Option<Suggestion>,
}

/// Something to write, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// Position of the module.
    pub module: usize,
    pub line: u32,
    pub place: Place,
    /// Lines of source, or the head of an `if`.
    pub write: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Below the line, before the body.
    Below,
    /// Around the statement that begins in the line.
    Around,
}

/// A change of a program that is tried.
enum Edit {
    Requires(usize, String),
    Keeps(usize, String),
    /// At the loop that begins in this line of a function.
    Invariants(usize, u32, Vec<String>),
    /// Before the statement with this expression.
    Check(usize, u32, String),
}

pub(crate) struct Adviser<'a> {
    pub modules: &'a [Module],
    pub scope: &'a Scope<'a>,
    pub facts: &'a Facts<'a>,
    pub server: &'a Server,
    pub purity: &'a Purity,
    /// Functions that the server and the runtime call.
    pub entries: BTreeSet<usize>,
    /// Functions that can stop the program.
    stops: BTreeSet<usize>,
    left: u32,
    steps: u64,
}

impl<'a> Adviser<'a> {
    pub fn new(
        modules: &'a [Module],
        scope: &'a Scope<'a>,
        facts: &'a Facts<'a>,
        server: &'a Server,
        purity: &'a Purity,
        stops: BTreeSet<usize>,
    ) -> Self {
        let entries = prove::entries(scope, server);
        Adviser { modules, scope, facts, server, purity, entries, stops, left: ALL_TRIES, steps: STEPS }
    }

    pub fn advise(&mut self, proofs: &mut [Proof]) {
        let open = |p: &&mut Proof| p.found == Found::Checked;
        let wanted = proofs.iter_mut().filter(open).map(|p| p.key).collect();
        let mut examples = tries::examples(self.scope, self.facts, self.purity, &wanted);
        for p in proofs.iter_mut().filter(open) {
            let example = examples.remove(&p.key);
            let why = self.why(p, example.as_ref());
            let suggest = self.suggest(p);
            p.advice = Some(Advice { why, example, suggest });
        }
    }

    fn function(&self, at: usize) -> Option<(usize, &'a Function)> {
        self.scope.functions.get(at).copied()
    }

    // ---- why

    fn why(&self, p: &Proof, example: Option<&Example>) -> String {
        if let Some(e) = example {
            let with: Vec<String> = e.with.iter().map(|(name, v)| format!("{name} = {v}")).collect();
            let with = if with.is_empty() { String::new() } else { format!(" with {}", with.join(", ")) };
            let of = if p.kind == Kind::Requires || e.function != p.function {
                format!(" when '{}' is called{with}", e.function)
            } else {
                with
            };
            return match p.kind {
                Kind::Overflow => format!("the result is too large or too small{of}"),
                Kind::Division => format!("the division fails{of}"),
                Kind::Index => format!("there is nothing at this position{of}"),
                Kind::Decreases => format!("this does not get smaller{of}"),
                _ => format!("this does not hold{of}"),
            };
        }
        let list = |names: &[String]| names.join(" and ");
        match &p.open {
            _ if p.kind == Kind::Requires && self.entries.contains(&p.key.0) => {
                format!("the server calls '{}' with what a visitor sends", p.function)
            }
            Some(Open::Lost) => {
                format!("'{}' is too large to be followed to its end; smaller functions can be", p.function)
            }
            Some(Open::Stops(f)) => {
                let name = self.function(*f).map_or("", |(_, f)| f.name.as_str());
                format!("it calls '{name}', where something can stop the program that is not proved either")
            }
            Some(Open::Unknown { names, call: Some((from, line)) }) => {
                let from = self.function(*from).map_or("", |(_, f)| f.name.as_str());
                let about = if names.is_empty() { String::new() } else { format!(" about {}", list(names)) };
                format!("the call in line {line}, in '{from}', does not show it: too little is known{about}")
            }
            Some(Open::Unknown { names, .. }) if !names.is_empty() => {
                format!("too little is known about {}", list(names))
            }
            Some(Open::Unknown { .. }) => "this is more than the prover can follow".into(),
            None => {
                format!("nothing in this program calls '{}', so nobody knows with which values", p.function)
            }
        }
    }

    // ---- what to write

    fn suggest(&mut self, p: &Proof) -> Option<Suggestion> {
        if matches!(p.open, Some(Open::Lost | Open::Stops(_))) || self.left == 0 {
            return None;
        }
        if p.kind == Kind::Requires {
            return self.at_call(p);
        }
        let mut tries = TRIES.min(self.left);
        self.left -= tries;
        let found = self.search(p, &mut tries);
        self.left += tries;
        found
    }

    /// The `requires` of a function that is called, in the words of the caller.
    fn at_call(&self, p: &Proof) -> Option<Suggestion> {
        let Some(Open::Unknown { call: Some((from, line)), .. }) = &p.open else { return None };
        let (_, f) = self.function(p.key.0)?;
        let (module, caller) = self.function(*from)?;
        let cond = &f.contracts.get(usize::try_from(p.key.2).ok()?)?.cond;
        let mut found = None;
        contracts::expressions(&caller.body, &mut |e| {
            if let ExprKind::Call(name, args) = &e.kind {
                let to = Builtin::from_source(name).is_none().then(|| self.scope.function(module, name).ok());
                if e.line == *line && to.flatten() == Some(p.key.0) {
                    found = found.or(Some((e.id, args)));
                }
            }
        });
        let (id, args) = found?;
        let given = f.params.iter().map(|p| p.name.as_str()).zip(args.iter().cloned()).collect();
        let cond = replaced(cond, &given)?;
        if let Some((at, write)) = code::promised(self.scope, &cond).filter(|_| !fixed(caller, &cond)) {
            let (module, s) = self.scope.structs.get(at)?;
            return Some(Suggestion { module: *module, line: s.line, place: Place::Below, write });
        }
        Some(self.guard(*from, module, caller, id, &cond))
    }

    /// A condition that a caller has to show if it is about parameters alone, and that is tested if not.
    fn guard(&self, at: usize, module: usize, f: &Function, id: u32, cond: &Expr) -> Suggestion {
        let write = source(cond);
        if fixed(f, cond) && !self.entries.contains(&at) {
            return Suggestion {
                module,
                line: f.line,
                place: Place::Below,
                write: format!("requires {write}"),
            };
        }
        let line = statement(&f.body, id).map_or(f.line, |s| s.line);
        Suggestion { module, line, place: Place::Around, write: format!("if {write} {{ ... }}") }
    }

    /// What a struct promises, in the words of whoever makes a value of it with `e`.
    fn at_value(&self, p: &Proof, module: usize, f: &'a Function, e: &'a Expr) -> Option<Suggestion> {
        let of = *self.facts.built.get(&(module, e.id))?;
        let (_, s) = self.scope.structs.get(of)?;
        let (base, given) = match &e.kind {
            ExprKind::Struct(_, given) => (None, given),
            ExprKind::With(base, given) => (Some(base), given),
            _ => return None,
        };
        let mut values: BTreeMap<&str, Expr> = BTreeMap::new();
        if let Some(base) = base.filter(|b| tame(b)) {
            for f in &s.fields {
                values.insert(&f.name, condition(&format!("{}.{}", source(base), f.name), NEW, 0)?);
            }
        }
        values.extend(given.iter().map(|(name, v)| (name.as_str(), v.clone())));
        let promise = &s.keeps.get((p.key.2 & u64::from(u32::MAX)) as usize)?.cond;
        Some(self.guard(p.key.0, module, f, e.id, &replaced(promise, &values)?))
    }

    /// Tries one way after the other, the one that says most first.
    fn search(&mut self, p: &Proof, tries: &mut u32) -> Option<Suggestion> {
        let (module, f) = self.function(p.key.0)?;
        let changes = |n: &String| n.contains("(the loop ");
        let looped = matches!(&p.open, Some(Open::Unknown { names, .. }) if names.iter().any(changes));
        let ends = matches!(p.kind, Kind::Ensures | Kind::Invariant | Kind::Decreases);
        if looped || ends {
            if let Some(found) = self.invariants(p, module, f, tries) {
                return Some(found);
            }
        }
        let e = place(f, &p.key).or_else(|| code::claim(f, &p.key))?;
        if p.kind == Kind::Keeps {
            return self.at_value(p, module, f, e);
        }
        let mut needs = needs(p.kind, e, f);
        if p.kind == Kind::Division && !needs.is_empty() && !self.above_zero(p, &needs, tries) {
            needs = code::not_zero(e);
        }
        if let Some(found) = self.relation(p, module, f, &needs, tries) {
            return Some(found);
        }
        if let Some(found) = self.requires(p, module, f, &needs, tries) {
            return Some(found);
        }
        if let Some(found) = self.promise(p, &needs, tries) {
            return Some(found);
        }
        if p.kind != Kind::Overflow {
            // Numbers that are given or read from structs can be anything until somebody limits them.
            if let Some(found) = self.requires(p, module, f, &code::limits(f), tries) {
                return Some(found);
            }
            if let Some(found) = self.promise(p, &code::field_limits(self.scope, f), tries) {
                return Some(found);
            }
        }
        if ends || needs.is_empty() {
            return None;
        }
        let (at, id) = (p.key.0, e.id);
        let texts = needs.iter().map(source).collect();
        let least = self.least(p, texts, tries, |all| Edit::Check(at, id, all.join(" && ")))?;
        let line = statement(&f.body, id)?.line;
        let write = format!("if {} {{ ... }}", least.join(" && "));
        Some(Suggestion { module, line, place: Place::Around, write })
    }

    /// Whether these conditions about a divisor fit to what is known about it.
    fn above_zero(&mut self, p: &Proof, needs: &[Expr], tries: &mut u32) -> bool {
        let Some(e) = self.function(p.key.0).and_then(|(_, f)| place(f, &p.key)) else { return false };
        let conds: Vec<String> = needs.iter().map(source).collect();
        self.possible(p, &Edit::Check(p.key.0, e.id, conds.join(" && ")), tries)
    }

    /// Conditions about parameters alone, as few as are enough, for whoever calls the function.
    fn requires(
        &mut self,
        p: &Proof,
        module: usize,
        f: &Function,
        needs: &[Expr],
        tries: &mut u32,
    ) -> Option<Suggestion> {
        let at = p.key.0;
        if needs.is_empty() || !needs.iter().all(|c| fixed(f, c)) || self.entries.contains(&at) {
            return None;
        }
        let texts = needs.iter().map(source).collect();
        let least = self.least(p, texts, tries, |all| Edit::Requires(at, all.join(" && ")))?;
        let write = format!("requires {}", least.join(" && "));
        Some(Suggestion { module, line: f.line, place: Place::Below, write })
    }

    /// One condition about the fields of a struct is a promise of the struct, unless the function makes such
    /// values itself and would have to keep it.
    fn relation(
        &mut self,
        p: &Proof,
        module: usize,
        f: &Function,
        needs: &[Expr],
        tries: &mut u32,
    ) -> Option<Suggestion> {
        let [only] = needs else { return None };
        let (of, write) = code::promised(self.scope, only)?;
        let mut makes = false;
        contracts::expressions(&f.body, &mut |e| makes |= self.facts.built.get(&(module, e.id)) == Some(&of));
        let cond = write.strip_prefix("keeps ")?.to_string();
        let edit = Edit::Keeps(of, cond);
        if makes || !self.proves(p, &edit, tries) || !self.possible(p, &edit, tries) {
            return None;
        }
        let (module, s) = self.scope.structs.get(of)?;
        Some(Suggestion { module: *module, line: s.line, place: Place::Below, write })
    }

    /// Numbers in a struct that nothing limits: a promise of the struct would.
    fn promise(&mut self, p: &Proof, needs: &[Expr], tries: &mut u32) -> Option<Suggestion> {
        let mut of = None;
        let mut texts = Vec::new();
        for c in needs {
            let ExprKind::Binary(_, a, _) = &c.kind else { return None };
            let ExprKind::Field(_, name) = &a.kind else { continue };
            let all = self.scope.structs.iter().enumerate();
            let mut having = all.filter(|(_, (_, s))| s.fields.iter().any(|f| f.name == *name));
            let (Some((at, _)), None) = (having.next(), having.next()) else { continue };
            if at < self.scope.built_in || of.is_some_and(|of| of != at) {
                continue;
            }
            of = Some(at);
            let text = source(c);
            texts.push(text.get(text.find(&format!(".{name}"))? + 1..)?.to_string());
        }
        let of = of?;
        let mut seen = BTreeSet::new();
        texts.retain(|t| seen.insert(t.clone()));
        let least = self.least(p, texts, tries, |all| Edit::Keeps(of, all.join(" && ")))?;
        let (module, s) = self.scope.structs.get(of)?;
        let write = format!("keeps {}", least.join(" && "));
        Some(Suggestion { module: *module, line: s.line, place: Place::Below, write })
    }

    /// As few of these conditions as are enough to prove the place, if all of them are. `None` also if nothing
    /// could ever meet them: that would prove everything.
    fn least(
        &mut self,
        p: &Proof,
        mut all: Vec<String>,
        tries: &mut u32,
        edit: impl Fn(&[String]) -> Edit,
    ) -> Option<Vec<String>> {
        if !self.proves(p, &edit(&all), tries) {
            return None;
        }
        let mut at = 0;
        while at < all.len() && all.len() > 1 {
            let mut fewer = all.clone();
            fewer.remove(at);
            if self.proves(p, &edit(&fewer), tries) {
                all = fewer;
            } else {
                at += 1;
            }
        }
        self.possible(p, &edit(&all), tries).then_some(all)
    }

    fn proves(&mut self, p: &Proof, edit: &Edit, tries: &mut u32) -> bool {
        self.with(p.key.0, edit, None, tries)
            .is_some_and(|all| all.iter().any(|q| q.key == p.key && q.found == Found::Proved))
    }

    /// Whether the program can still come to the place after an edit, as far as the prover knows.
    fn possible(&mut self, p: &Proof, edit: &Edit, tries: &mut u32) -> bool {
        let place = self.function(p.key.0).and_then(|(_, f)| place(f, &p.key)).map(|e| e.id);
        let proofs = self.with(p.key.0, edit, Some((p.key.0, place)), tries);
        let nobody = |q: &Proof| q.key.2 == u64::from(NOBODY) && q.found == Found::Proved;
        proofs.is_some_and(|all| !all.iter().any(nobody))
    }

    /// What is found out about a function once the program is changed. `ask` puts a `check false` before the
    /// statement with this expression of a function, or at its beginning.
    fn with(
        &mut self,
        function: usize,
        edit: &Edit,
        ask: Option<(usize, Option<u32>)>,
        tries: &mut u32,
    ) -> Option<Vec<Proof>> {
        if *tries == 0 || self.steps == 0 {
            return None;
        }
        *tries -= 1;
        let mut modules = self.modules.to_vec();
        self.apply(edit, &mut modules)?;
        if let Some((at, before)) = ask {
            let f = self.copy(at, &mut modules)?;
            let check = Stmt { kind: StmtKind::Check(condition("false", NOBODY - 1, f.line)?), line: f.line };
            let inserted = before.and_then(|id| code::insert(&mut f.body, id, check.clone()));
            if inserted.is_none() {
                f.body.insert(0, check);
            }
        }
        let mut report = Report::default();
        let prelude = scope::prelude();
        let scope = Scope::new(&modules, &prelude, &mut report);
        let purity = contracts::check(&scope, &mut report);
        let facts = types::check(&scope, self.server, &mut report);
        if !report.findings.is_empty() {
            return None;
        }
        Some(prove::run_one((function, &self.stops), &scope, &facts, self.server, &purity, &mut self.steps))
    }

    /// The same function in a copy of the program.
    fn copy<'m>(&self, at: usize, modules: &'m mut [Module]) -> Option<&'m mut Function> {
        let (module, f) = self.function(at)?;
        modules.get_mut(module)?.functions.iter_mut().find(|g| g.name == f.name)
    }

    fn apply(&self, edit: &Edit, modules: &mut [Module]) -> Option<()> {
        match edit {
            Edit::Requires(at, cond) => {
                let f = self.copy(*at, modules)?;
                let cond = condition(cond, NEW, f.line)?;
                f.contracts.push(Contract { ensures: false, cond, line: f.line });
            }
            Edit::Invariants(at, line, conds) => {
                let f = self.copy(*at, modules)?;
                let claims = (0..).zip(conds).map(|(k, text)| {
                    Some(Claim { cond: condition(text, NEW + k * NUMBERS, *line)?, line: *line })
                });
                code::invariants(&mut f.body, *line)?.extend(claims.collect::<Option<Vec<_>>>()?);
            }
            Edit::Check(at, id, cond) => {
                let f = self.copy(*at, modules)?;
                let check = Stmt { kind: StmtKind::Check(condition(cond, NEW, f.line)?), line: f.line };
                code::insert(&mut f.body, *id, check)?;
            }
            Edit::Keeps(at, cond) => {
                let (module, s) = self.scope.structs.get(*at)?;
                let s = modules.get_mut(*module)?.structs.iter_mut().find(|t| t.name == s.name)?;
                s.keeps.push(Claim { cond: condition(cond, NEW, s.line)?, line: s.line });
            }
        }
        Some(())
    }

    // ---- invariants

    /// Looks for invariants at a loop that are enough for the place. The prover is given all that could hold,
    /// and says which do. Then as few of them as possible are kept.
    fn invariants(&mut self, p: &Proof, module: usize, f: &Function, tries: &mut u32) -> Option<Suggestion> {
        let at = p.key.0;
        let place = place(f, &p.key).map(|e| e.id);
        for l in code::loops(f, place) {
            let mut all = code::guesses(f, &l, code::claim(f, &p.key), self.facts, module);
            all.truncate(GUESSES);
            let proofs = self.with(at, &Edit::Invariants(at, l.line, all.clone()), None, tries)?;
            if !proofs.iter().any(|q| q.key == p.key && q.found == Found::Proved) {
                continue;
            }
            let mut own = u64::from(NEW)..;
            all.retain(|_| {
                let from = own.start;
                own.start += u64::from(NUMBERS);
                let kept = |q: &&Proof| q.key.1 == Kind::Invariant && q.found == Found::Proved;
                proofs.iter().filter(kept).any(|q| (from..own.start).contains(&q.key.2))
            });
            let Some(least) = self.least(p, all, tries, |all| Edit::Invariants(at, l.line, all.to_vec()))
            else {
                continue;
            };
            let lines: Vec<String> = least.iter().map(|c| format!("invariant {c}")).collect();
            let write = lines.join("\n");
            return Some(Suggestion { module, line: l.line, place: Place::Below, write });
        }
        None
    }
}
