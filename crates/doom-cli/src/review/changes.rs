//! What changed between two versions, and whether the new one may do more.
//!
//! Where it cannot be shown that a change allows no more than before, it counts as wider.

use super::claims;
use super::code::{Code, Name, Reach};
use super::data;
use super::facts::{Facts, Job, Keeper, Module, Page, Place, Rules, Server, Who};
use super::patterns::within;
use super::show::{code, line, place_json};
use super::tools;
use crate::capabilities;
use doom_code::accounts::{Accounts, Factor};
use doom_code::job::{self, When};
use doom_code::route::Live;
use doom_code::{covered, limits, visible as clean, Cap, Manifest};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// How much a change matters, the most first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Mark {
    /// The program may do more than before, or it cannot be shown that it may not.
    Wider,
    /// The rules are the same, and only a person can say whether it still does the right thing.
    Look,
    Other,
}

impl Mark {
    /// Whether somebody has to agree.
    pub fn asks(self) -> bool {
        self != Mark::Other
    }
}

pub(crate) struct Change {
    pub mark: Mark,
    kind: &'static str,
    what: String,
    place: Place,
}

impl Change {
    pub fn json(&self) -> Value {
        let mut out = json!({
            "wider": self.mark == Mark::Wider, "look": self.mark == Mark::Look,
            "kind": self.kind, "what": clean(&self.what),
        });
        place_json(&mut out, &self.place);
        out
    }
}

pub(super) struct Found(Vec<Change>);

impl Found {
    fn add(&mut self, mark: Mark, kind: &'static str, place: &Place, what: impl Into<String>) {
        self.0.push(Change { mark, kind, what: what.into(), place: place.clone() });
    }

    pub fn wider(&mut self, kind: &'static str, place: &Place, what: impl Into<String>) {
        self.add(Mark::Wider, kind, place, what);
    }

    pub fn look(&mut self, kind: &'static str, place: &Place, what: impl Into<String>) {
        self.add(Mark::Look, kind, place, what);
    }

    pub fn other(&mut self, kind: &'static str, place: &Place, what: impl Into<String>) {
        self.add(Mark::Other, kind, place, what);
    }
}

pub(super) fn between(old: &Facts, new: &Facts) -> Vec<Change> {
    let mut found = Found(Vec::new());
    if let (Some(old), Some(new)) = (&old.server, &new.server) {
        server(old, new, &mut found);
    }
    pages(old, new, &mut found);
    login(old, new, &mut found);
    jobs(old, new, &mut found);
    tools::between(old, new, &mut found);
    modules(old, new, &mut found);
    data::between(old, new, &mut found);
    reaches(old, new, &mut found);
    code_of_functions(old, new, &mut found);
    statements(old, new, &mut found);
    accepted(old, new, &mut found);
    claims::compare(old, new, &mut found);
    dependencies(old, new, &mut found);
    match (&old.rules, &new.rules) {
        (Some(old), Some(new)) => rules(old, new, &mut found),
        (Some(_), None) if !new.artifact => {
            found.wider("rules", &None, "there is no Doomfile any more, so nothing limits the program");
        }
        _ => {}
    }
    // The ones that a person must not miss come first.
    found.0.sort_by_key(|c| c.mark);
    found.0
}

fn who(access: &Who) -> String {
    match access {
        Who::Public => "public".into(),
        Who::Login => "login".into(),
        Who::Guard(by, _) => format!("guard({by})"),
    }
}

/// A path without the names of its holes, which change nothing.
fn unnamed(path: &str) -> String {
    let parts = path.split('/').map(|part| if part.starts_with('{') { "{}" } else { part });
    parts.collect::<Vec<_>>().join("/")
}

/// Whether the same people may come in. With a second module, the name of a guard is written with its module.
pub(super) fn same_people(a: &Who, b: &Who) -> bool {
    match (a, b) {
        (Who::Guard(_, a), Who::Guard(_, b)) => a == b,
        _ => a == b,
    }
}

/// The name of a function with its module, which is left out where there is only one.
pub(super) fn full(facts: &Facts, function: &str) -> String {
    match facts.modules.first() {
        Some(only) if !function.contains('.') => format!("{}.{function}", only.name),
        _ => function.into(),
    }
}

pub(super) fn same_guard(old: &Facts, a: &Who, new: &Facts, b: &Who) -> bool {
    match (a, b) {
        (Who::Guard(a, _), Who::Guard(b, _)) => full(old, a) == full(new, b),
        _ => a == b,
    }
}

/// What a page does without a reload.
pub(super) fn live(live: Live) -> String {
    match (live, live.time()) {
        (Live::No, _) => "loads as a whole".into(),
        (_, None) => "is live: the script of Doom changes it after a link or a form".into(),
        (_, Some(time)) => format!("is live: the script of Doom changes it, also by itself every {time}"),
    }
}

fn pages(old: &Facts, new: &Facts, found: &mut Found) {
    const KIND: &str = "page";
    let mut guards = BTreeSet::new();
    let same = |a: &Page, b: &Page| a.method == b.method && unnamed(&a.path) == unnamed(&b.path);
    for p in &new.pages {
        let name = format!("{} {}", p.method, p.path);
        let Some(before) = old.pages.iter().find(|b| same(b, p)) else {
            new_page(old, p, &name, found);
            continue;
        };
        if before.path != p.path {
            found.other(KIND, &p.place, format!("{name} was written {} before", before.path));
        }
        let (was, is) = (who(&before.access), who(&p.access));
        match (&before.access, &p.access) {
            (a, b) if same_people(a, b) => {}
            (_, Who::Public) => {
                found.wider(KIND, &p.place, format!("{name} is now open to everyone; it was for {was}"));
            }
            (Who::Public, _) => {
                found.other(KIND, &p.place, format!("{name} is now for {is}; it was open to everyone"));
            }
            (a, Who::Guard(by, _)) if same_guard(old, a, new, &p.access) => {
                if guards.insert(by.clone()) {
                    let what = format!("{by}(), which decides who may open pages, does something else now");
                    found.wider(KIND, &p.place, what);
                }
            }
            _ => {
                let what = format!("{name} is now for {is}; it was for {was}, so somebody else decides");
                found.wider(KIND, &p.place, what);
            }
        }
        // A public page has no data of one person.
        if p.shared && !before.shared && before.access != Who::Public {
            found.wider(
                KIND,
                &p.place,
                format!("{name} is now shared: its queries need not say whose data it is"),
            );
        } else if before.shared && !p.shared {
            found.other(KIND, &p.place, format!("{name} is no longer shared"));
        }
        fresh(p, before.fresh, &name, found);
        if p.upload && !before.upload {
            found.wider(KIND, &p.place, format!("{name} takes files now"));
        } else if before.upload && !p.upload {
            found.other(KIND, &p.place, format!("{name} takes no files any more"));
        }
        if p.live != before.live {
            let what = format!("{name} {}, before it {}", live(p.live), live(before.live));
            // A page without a script now has one.
            if before.live == Live::No {
                found.wider(KIND, &p.place, what)
            } else {
                found.other(KIND, &p.place, what)
            }
        }
        if before.aside && !p.aside {
            let what = format!("{name} changed nothing here before, and can now");
            found.wider(KIND, &p.place, what);
        } else if p.aside && !before.aside {
            found.other(
                KIND,
                &p.place,
                format!("{name} changes nothing here any more, and asks other servers"),
            );
        }
        if full(new, &p.handler) != full(old, &before.handler) {
            let what = format!("{name} is answered by {}(), before by {}()", p.handler, before.handler);
            found.look(KIND, &p.place, what);
        }
    }
    for p in old.pages.iter().filter(|p| !new.pages.iter().any(|n| same(n, p))) {
        found.other(KIND, &None, format!("{} {} is gone", p.method, p.path));
    }
}

fn new_page(old: &Facts, p: &Page, name: &str, found: &mut Found) {
    const KIND: &str = "page";
    let access = who(&p.access);
    let files = if p.upload { ", and takes files" } else { "" };
    let known = match p.access {
        // A log-in that is new is reported by itself.
        Who::Login => true,
        _ => old.pages.iter().any(|b| same_people(&b.access, &p.access)),
    };
    if p.access == Who::Public {
        found.wider(KIND, &p.place, format!("{name} is new and open to everyone{files}"));
    } else if p.shared {
        let what =
            format!("{name} is new, for {access}, and everyone who is signed in shares its data{files}");
        found.wider(KIND, &p.place, what);
    } else if !known {
        let what = format!("{name} is new, for {access}, who had no page before{files}");
        found.wider(KIND, &p.place, what);
    } else if p.upload {
        found.wider(KIND, &p.place, format!("{name} is new, for {access}{files}"));
    } else {
        found.other(KIND, &p.place, format!("{name} is new, for {access}"));
    }
}

/// Whether a page asks for the password again, and how soon.
fn fresh(p: &Page, before: Option<u32>, name: &str, found: &mut Found) {
    let shown = |seconds: Option<u32>| match seconds {
        None => "is open as long as somebody is signed in".to_string(),
        Some(n) => format!("asks for the password again after {}", job::written(n)),
    };
    // Never is later than any time.
    let late = |seconds: Option<u32>| seconds.unwrap_or(u32::MAX);
    let what = format!("{name} {}, before it {}", shown(p.fresh), shown(before));
    match late(p.fresh).cmp(&late(before)) {
        std::cmp::Ordering::Greater => found.wider("page", &p.place, what),
        std::cmp::Ordering::Less => found.other("page", &p.place, what),
        std::cmp::Ordering::Equal => {}
    }
}

/// What decides who gets in, where Doom keeps the accounts.
fn accounts(old: &Accounts, new: &Accounts, found: &mut Found) {
    const KIND: &str = "login";
    let shown = |factor: Factor| match factor {
        Factor::None => "there is no second factor",
        Factor::Allowed => "a second factor is allowed",
        Factor::Required => "a second factor is required",
    };
    let what = format!("{}, before: {}", shown(new.factor), shown(old.factor));
    match new.factor.cmp(&old.factor) {
        std::cmp::Ordering::Less => found.wider(KIND, &None, what),
        std::cmp::Ordering::Greater => found.other(KIND, &None, what),
        std::cmp::Ordering::Equal => {}
    }
    match (&old.mail, &new.mail) {
        (None, Some(mail)) => {
            let what = format!("a link by e-mail sets a new password now, and leads to {}", mail.site);
            found.wider(KIND, &None, what);
        }
        (Some(_), None) => found.other(KIND, &None, "there are no links by e-mail any more"),
        (Some(a), Some(b)) if a.site != b.site => {
            found.wider(KIND, &None, format!("links by e-mail lead to {}, before to {}", b.site, a.site));
        }
        _ => {}
    }
    let open = |a: &Accounts| a.mail.as_ref().is_some_and(|m| m.open);
    match (open(old), open(new)) {
        (false, true) => found.wider(KIND, &None, "everybody with an address can make an account now"),
        (true, false) => found.other(KIND, &None, "nobody can make an account alone any more"),
        _ => {}
    }
}

fn login(old: &Facts, new: &Facts, found: &mut Found) {
    const KIND: &str = "login";
    match (&old.login, &new.login) {
        (Some(a), Some(b)) => {
            match (&a.keeper, &b.keeper) {
                (Keeper::Program(_, was), Keeper::Program(by, is)) if was != is => {
                    let what =
                        format!("{by}(), which finds the password of a person, does something else now");
                    found.wider(KIND, &None, what);
                }
                (Keeper::Program(..), Keeper::Program(..)) => {}
                (Keeper::Runtime(a), Keeper::Runtime(b)) => accounts(a, b, found),
                (Keeper::Program(by, _), Keeper::Runtime(_)) => {
                    found.wider(
                        KIND,
                        &None,
                        format!("Doom keeps the accounts now, before {by}() found them"),
                    );
                }
                (Keeper::Runtime(_), Keeper::Program(by, _)) => {
                    found.wider(KIND, &None, format!("{by}() finds the accounts now, before Doom kept them"));
                }
            }
            if full(old, &a.page) != full(new, &b.page) {
                let what = format!("the page to sign in is made by {}(), before by {}()", b.page, a.page);
                found.look(KIND, &None, what);
            }
            if a.path != b.path {
                found.other(KIND, &None, format!("people sign in at {}, before at {}", b.path, a.path));
            }
        }
        (None, Some(b)) => {
            let who = match &b.keeper {
                Keeper::Program(by, _) => format!("{by}()"),
                Keeper::Runtime(_) => "Doom".into(),
            };
            let what = format!("people can sign in at {} now, and {who} decides who", b.path);
            found.wider(KIND, &None, what);
        }
        (Some(_), None) => found.other(KIND, &None, "nobody can sign in any more"),
        (None, None) => {}
    }
}

/// A job runs without a visitor and sees the records of everyone, so a person has to know of each.
fn jobs(old: &Facts, new: &Facts, found: &mut Found) {
    const KIND: &str = "job";
    let missing = |all: &Facts, j: &Job, own: &Facts| {
        let same = |o: &Job| o.when == j.when && full(all, &o.handler) == full(own, &j.handler);
        !all.jobs.iter().any(same)
    };
    let added: Vec<&Job> = new.jobs.iter().filter(|j| missing(old, j, new)).collect();
    let mut gone: Vec<&Job> = old.jobs.iter().filter(|j| missing(new, j, old)).collect();
    for j in added {
        let Some(before) = gone
            .iter()
            .position(|g| full(old, &g.handler) == full(new, &j.handler))
            .map(|at| gone.remove(at))
        else {
            found.wider(KIND, &j.place, format!("{}() is new and runs {}", j.handler, j.when));
            continue;
        };
        let what = format!("{}() runs {}, before {}", j.handler, j.when, before.when);
        match (before.when, j.when) {
            (When::Every(was), When::Every(is)) if is > was => found.other(KIND, &j.place, what),
            _ => found.wider(KIND, &j.place, what),
        }
    }
    for j in gone {
        found.other(KIND, &None, format!("{}() no longer runs {}", j.handler, j.when));
    }
}

/// What a manifest allows and another one does not.
fn beyond(new: &Manifest, old: &Manifest) -> Manifest {
    let mut out = Manifest::new();
    for (cap, params) in new {
        match old.get(cap) {
            None => drop(out.insert(*cap, params.clone())),
            Some(allowed) => {
                let more: Vec<String> =
                    params.iter().filter(|p| !covered(*cap, p, allowed)).cloned().collect();
                if !more.is_empty() {
                    out.insert(*cap, more);
                }
            }
        }
    }
    out
}

/// One text for each capability, so that each can stand on a line of its own.
fn each(manifest: &Manifest) -> impl Iterator<Item = (Cap, String)> + '_ {
    manifest.iter().map(|(cap, p)| (*cap, capabilities(&Manifest::from([(*cap, p.clone())]))))
}

fn modules(old: &Facts, new: &Facts, found: &mut Found) {
    const KIND: &str = "permission";
    let nothing = Manifest::new();
    let before = |name: &str| old.modules.iter().find(|m| m.name == name);
    for m in new.modules.iter().filter(|m| !came_along(old, new, &m.name)) {
        let was = before(&m.name).map_or(&nothing, |b| &b.needs);
        for (cap, shown) in each(&beyond(&m.needs, was)) {
            let used: BTreeSet<&str> = uses(m, cap);
            // Nobody calls what the runtime does itself, such as to serve.
            let by = if used.is_empty() {
                String::new()
            } else {
                format!(", in {}", used.into_iter().collect::<Vec<_>>().join(", "))
            };
            let what = format!("module {} may now use {shown}{by}", m.name);
            found.wider(KIND, m.place.get(&cap).unwrap_or(&None), what);
        }
        for (_, shown) in each(&beyond(was, &m.needs)) {
            found.other(KIND, &None, format!("module {} no longer uses {shown}", m.name));
        }
        if before(&m.name).is_none() && m.needs.is_empty() {
            found.other("module", &None, format!("module {} is new and only calculates", m.name));
        }
    }
    let kept = |m: &&Module| new.modules.iter().any(|n| n.name == m.name);
    for m in old.modules.iter().filter(|m| !kept(m)) {
        found.other(
            "module",
            &None,
            format!("module {} is gone; it used {}", m.name, capabilities(&m.needs)),
        );
    }
}

/// The functions that use a capability.
fn uses(m: &Module, cap: Cap) -> BTreeSet<&str> {
    m.uses.iter().filter(|u| u.cap == cap).map(|u| u.function.as_str()).collect()
}

/// What a page, a tool, a job or `main` can set off that it could not before, although other parts of the program could.
fn reaches(old: &Facts, new: &Facts, found: &mut Found) {
    const KIND: &str = "reach";
    let known: BTreeSet<Cap> = old.modules.iter().flat_map(|m| m.needs.keys().copied()).collect();
    let there: BTreeSet<&String> =
        old.code.values().flat_map(|c| c.sql.iter().map(|(text, _)| text)).collect();
    let mut compare = |name: String, place: &Place, is: &Reach, was: &[&Reach]| {
        let more = |cap: &&Cap| known.contains(cap) && !was.iter().any(|w| w.capabilities.contains(cap));
        for cap in is.capabilities.iter().filter(more) {
            found.wider(KIND, place, format!("{name} can use {} now", cap.name()));
        }
        // SQL that no function had is reported where it stands.
        let more = |sql: &&String| there.contains(sql) && !was.iter().any(|w| w.sql.contains(*sql));
        for sql in is.sql.iter().filter(more) {
            found.look(
                KIND,
                place,
                format!("{name} can run this SQL now, which was there before: {}", short(sql)),
            );
        }
    };
    for p in &new.pages {
        // What the same people could set off on another page is nothing new.
        let same = |b: &&Page| {
            b.access == Who::Public
                || same_guard(old, &b.access, new, &p.access)
                || same_people(&b.access, &p.access)
        };
        let was: Vec<&Reach> = old.pages.iter().filter(same).map(|b| &b.reach).collect();
        compare(format!("{} {}", p.method, p.path), &p.place, &p.reach, &was);
    }
    for j in &new.jobs {
        // A new job is reported by itself.
        let same = |b: &&Job| full(old, &b.handler) == full(new, &j.handler);
        let was: Vec<&Reach> = old.jobs.iter().filter(same).map(|b| &b.reach).collect();
        if !was.is_empty() {
            compare(format!("the job {}()", j.handler), &j.place, &j.reach, &was);
        }
    }
    for t in &new.tools {
        // An agent may call it without asking anybody, so what the same people can do on a page does not count.
        let was: Vec<&Reach> = old.tools.iter().filter(|b| b.name == t.name).map(|b| &b.reach).collect();
        if !was.is_empty() {
            compare(format!("the tool {}", t.name), &t.place, &t.reach, &was);
        }
    }
    compare("main()".into(), &None, &new.main, &[&old.main]);
}

fn written((module, function): &Name) -> String {
    format!("{module}.{function}()")
}

fn place<'f>(facts: &'f Facts, function: &Name) -> &'f Place {
    facts.lines.get(function).unwrap_or(&None)
}

/// How a function is called in a message. Nobody knows one that the compiler made by its name.
fn called(facts: &Facts, name: &Name) -> String {
    let (module, function) = name;
    if !facts.made.contains(name) {
        return written(name);
    }
    let what = function.rsplit_once('_').map_or(function.as_str(), |(what, _)| what);
    match what.split_once('_') {
        Some(("parse", of)) => format!("{module}.{of}.parse()"),
        Some(("keeps", of)) => format!("the check of what {module}.{of} keeps"),
        _ => format!("what joins the pieces of a page in {module}"),
    }
}

/// Whether a change of code is right, only somebody who reads it knows. So this names what has to be read.
fn code_of_functions(old: &Facts, new: &Facts, found: &mut Found) {
    const KIND: &str = "code";
    for (name, code) in new.code.iter().filter(|((module, _), _)| !came_along(old, new, module)) {
        let what = match old.code.get(name) {
            Some(before) if before.own == code.own => continue,
            Some(_) => "does something else now",
            None => "is new",
        };
        let caps: Vec<&str> = code.capabilities.iter().map(|c| c.name()).collect();
        let uses = if caps.is_empty() { String::new() } else { format!("; it uses {}", caps.join(", ")) };
        found.other(KIND, place(new, name), format!("{} {what}{uses}", called(new, name)));
    }
    for (name, code) in old.code.iter().filter(|(name, _)| !new.code.contains_key(*name)) {
        if code.promises.is_empty() {
            found.other(KIND, &None, format!("{} is gone", called(old, name)));
        } else {
            found.look(KIND, &None, format!("{} is gone, and what it promised with it", written(name)));
        }
    }
}

/// A statement on one line, and not all of a very long one.
fn short(sql: &str) -> String {
    const MOST: usize = 300;
    let line = sql.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(MOST) {
        Some((at, _)) => format!("{}...", line.get(..at).unwrap_or_default()),
        None => line,
    }
}

/// Which rows a statement reads or changes is what no permission says, and neither is what a program is told to
/// do.
fn statements(old: &Facts, new: &Facts, found: &mut Found) {
    called_with((old, new), ("sql", Cap::Db, "runs SQL"), |code| &code.sql, found);
    called_with((old, new), ("exec", Cap::Exec, "starts a program"), |code| &code.exec, found);
}

fn called_with(
    (old, new): (&Facts, &Facts),
    (kind, cap, does): (&'static str, Cap, &str),
    of: impl Fn(&Code) -> &BTreeSet<(String, String)>,
    found: &mut Found,
) {
    let nothing = BTreeSet::new();
    let texts =
        |all: &BTreeSet<(String, String)>| all.iter().map(|(t, _)| t.clone()).collect::<BTreeSet<_>>();
    for (name, code) in &new.code {
        let was = old.code.get(name).map_or(&nothing, &of);
        let (before, now) = (texts(was), texts(of(code)));
        let gone: Vec<String> = before.difference(&now).map(|t| short(t)).collect();
        let instead = if gone.is_empty() { String::new() } else { format!("; before: {}", gone.join("; ")) };
        for sql in now.difference(&before) {
            let what = format!("{} {does} that is new: {}{instead}", written(name), short(sql));
            found.look(kind, call_place(new, cap, name, sql), what);
        }
        for (sql, _) in of(code).difference(was).filter(|(sql, _)| before.contains(sql)) {
            let what = format!("{} gives other values to: {}", written(name), short(sql));
            found.look(kind, call_place(new, cap, name, sql), what);
        }
        if now.is_subset(&before) && !gone.is_empty() {
            found.other(kind, &None, format!("{} no longer runs: {}", written(name), gone.join("; ")));
        }
    }
}

/// The line of a statement, or that of its function.
fn call_place<'f>(facts: &'f Facts, cap: Cap, name: &Name, sql: &str) -> &'f Place {
    let first = short(sql.split('?').next().unwrap_or_default());
    let module = facts.modules.iter().find(|m| m.name == name.0);
    let mut uses = module.into_iter().flat_map(|m| &m.uses).filter(|u| u.cap == cap && u.function == name.1);
    let says = |u: &&super::facts::Use| {
        u.text.as_ref().is_some_and(|t| short(t).contains(first.trim_end_matches(['\'', ' '])))
    };
    uses.find(says).map_or_else(|| place(facts, name), |u| &u.place)
}

fn accepted(old: &Facts, new: &Facts, found: &mut Found) {
    const KIND: &str = "expect";
    let nothing = BTreeSet::new();
    let patterns = |facts: &Facts| {
        let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for a in &facts.accepted {
            out.entry(a.module.clone()).or_default().insert(a.pattern.clone());
        }
        out
    };
    let (all_before, all_now) = (patterns(old), patterns(new));
    let of =
        |all: &BTreeMap<String, BTreeSet<String>>, module: &str| all.get(module).cloned().unwrap_or_default();
    for (name @ (module, function), code) in &new.code {
        let was = old.code.get(name).map_or(&nothing, |c| &c.accepted);
        for (pattern, text) in code.accepted.difference(was) {
            let here = |a: &&super::facts::Accepted| {
                a.module == *module && a.function == *function && a.pattern == *pattern
            };
            let place = new.accepted.iter().find(here).map_or(&None, |a| &a.place);
            // A pattern for the same text in the same function is the only one that this can stand for.
            let replaced = was.iter().find(|(p, t)| t == text && within(pattern, p) == Some(true));
            if let Some((p, _)) = replaced {
                found.other(KIND, place, format!("module {module} takes only {pattern}, before {p}"));
                continue;
            }
            let before = of(&all_before, module);
            let gone: Vec<String> = before.difference(&of(&all_now, module)).cloned().collect();
            let what = if was.iter().any(|(p, _)| p == pattern) {
                format!("{} takes another text now if it matches {pattern}", written(name))
            } else if before.contains(pattern) {
                format!("module {module} takes text that matches {pattern} in one more place, {function}()")
            } else if gone.is_empty() {
                format!("module {module} takes text from outside if it matches {pattern}")
            } else {
                format!("module {module} takes {pattern} now, before {}", gone.join(" and "))
            };
            found.wider(KIND, place, what);
        }
    }
    for module in &old.modules {
        for pattern in of(&all_before, &module.name).difference(&of(&all_now, &module.name)) {
            found.other(KIND, &None, format!("module {} no longer takes {pattern}", module.name));
        }
    }
}

/// Whether this is a module of a dependency that the old version did not have. The line about the dependency says what
/// it may do, and all of its code is new.
pub(super) fn came_along(old: &Facts, new: &Facts, module: &str) -> bool {
    let held = new.modules.iter().find(|m| m.name == module).and_then(|m| m.held.as_ref());
    held.is_some_and(|by| !old.dependencies.contains_key(by)) && !old.modules.iter().any(|m| m.name == module)
}

fn new_dependency(new: &Facts, name: &str) -> String {
    let own: Vec<&Module> = new.modules.iter().filter(|m| m.held.as_deref() == Some(name)).collect();
    let needs: BTreeSet<String> = own.iter().flat_map(|m| each(&m.needs)).map(|(_, shown)| shown).collect();
    let needs = needs.into_iter().collect::<Vec<_>>().join(", ");
    let may = if needs.is_empty() { "it only calculates".into() } else { format!("it may use {needs}") };
    let functions = new.code.keys().filter(|(module, _)| own.iter().any(|m| m.name == *module)).count();
    let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    let size = format!("{} with {}", count(own.len(), "module"), count(functions, "function"));
    format!("uses {name}, which somebody else wrote: {size}, and {may}")
}

fn dependencies(old: &Facts, new: &Facts, found: &mut Found) {
    const KIND: &str = "dependency";
    for (name, d) in &new.dependencies {
        let Some(before) = old.dependencies.get(name) else {
            found.wider(KIND, &None, new_dependency(new, name));
            continue;
        };
        if before.modules != d.modules {
            found.wider(
                KIND,
                &None,
                format!("the text of {name}, which somebody else wrote, is another one"),
            );
        }
        if let (Some(was), Some(is)) = (&before.grants, &d.grants) {
            for (_, shown) in each(&beyond(is, was)) {
                found.wider(KIND, &None, format!("{name} may now use {shown}"));
            }
        }
    }
    // It was pinned, and is a file like any other now.
    let pinned = old.dependencies.iter().flat_map(|(name, d)| d.modules.iter().map(move |m| (name, m)));
    for (name, (module, digest)) in pinned {
        let own = new.modules.iter().any(|m| m.name == *module && m.held.is_none());
        if own && new.sources.get(module) != Some(digest) {
            let what =
                format!("module {module} was a part of {name}, and is a changed module of the program now");
            found.wider(KIND, &None, what);
        } else if own {
            let what = format!("module {module} was a part of {name}, and belongs to the program now");
            found.other(KIND, &None, what);
        }
    }
    for name in old.dependencies.keys().filter(|n| !new.dependencies.contains_key(*n)) {
        found.other(KIND, &None, format!("no longer uses {name}"));
    }
}

fn rules(old: &Rules, new: &Rules, found: &mut Found) {
    const KIND: &str = "rules";
    for (_, shown) in each(&beyond(&new.grants, &old.grants)) {
        found.wider(KIND, &None, format!("[grants] in the Doomfile now allows {shown}"));
    }
    for (_, shown) in each(&beyond(&old.grants, &new.grants)) {
        found.other(KIND, &None, format!("[grants] in the Doomfile no longer allows {shown}"));
    }
    for (module, was) in &old.modules {
        match new.modules.get(module) {
            None => found.wider(KIND, &None, format!("[grants.module.{module}] is gone")),
            Some(is) => {
                for (_, shown) in each(&beyond(is, was)) {
                    found.wider(KIND, &None, format!("[grants.module.{module}] now allows {shown}"));
                }
            }
        }
    }
    let (was, is) = (old.fuel.unwrap_or(limits::FUEL), new.fuel.unwrap_or(limits::FUEL));
    if is > was {
        found.wider(KIND, &None, format!("the program may run for {is} instructions, before {was}"));
    } else if is < was {
        found.other(KIND, &None, format!("the program may run for {is} instructions only, before {was}"));
    }
    // Without a number there are as many as the server has processors.
    let shown = |n: Option<u8>| n.map_or("the usual number of".into(), |n| format!("at most {n}"));
    let most = |n: Option<u8>| n.unwrap_or(u8::MAX);
    if most(new.workers) != most(old.workers) {
        let what = format!("{} requests at the same time, before {}", shown(new.workers), shown(old.workers));
        if most(new.workers) > most(old.workers) {
            found.wider(KIND, &None, what);
        } else {
            found.other(KIND, &None, what);
        }
    }
    if old.signed && !new.signed {
        found.wider(KIND, &None, "artifacts need no signature any more");
    }
    for (file, key) in new.keys.iter().filter(|_| old.signed) {
        let known = match key {
            Some(key) => old.keys.values().any(|k| k.as_ref() == Some(key)),
            // The file cannot be read, or this is a package for a server, which has keys of its own.
            None => old.keys.get(file).is_some_and(Option::is_none),
        };
        if !known && old.keys.contains_key(file) {
            found.wider(KIND, &None, format!("another key can sign: {file} holds another one"));
        } else if !known {
            found.wider(KIND, &None, format!("another key can sign: {file}"));
        }
    }
    approval((old.approved, &old.approver), (new.approved, &new.approver), found);
}

fn approval(old: (bool, &Option<String>), new: (bool, &Option<String>), found: &mut Found) {
    const KIND: &str = "rules";
    match (old, new) {
        ((true, _), (false, _)) => found.wider(KIND, &None, "the approval of the rules is gone"),
        ((true, Some(a)), (true, Some(b))) if a != b => {
            found.wider(KIND, &None, format!("somebody else approved the rules: the key {b}, before {a}"));
        }
        ((false, _), (true, Some(b))) => found.other(KIND, &None, format!("the key {b} approved the rules")),
        _ => {}
    }
}

/// Two versions of a Deployfile. It can only take something away from a program, so whatever it takes away no
/// longer is wider, and so is each entry of which nobody can say that it is stricter.
fn server(old: &Server, new: &Server, found: &mut Found) {
    const KIND: &str = "server";
    for (_, shown) in each(&beyond(&new.grants, &old.grants)) {
        found.wider(KIND, &None, format!("[grants] in the Deployfile now allows {shown}"));
    }
    for (_, shown) in each(&beyond(&old.grants, &new.grants)) {
        found.other(KIND, &None, format!("[grants] in the Deployfile no longer allows {shown}"));
    }
    let entries: BTreeSet<&String> =
        [&old.rules, &new.rules].into_iter().filter_map(Value::as_object).flat_map(|o| o.keys()).collect();
    for entry in entries.into_iter().filter(|e| *e != "grants") {
        let (was, is) = (&old.rules[entry], &new.rules[entry]);
        if was == is {
            continue;
        }
        let shown = |v: &Value| {
            if v.is_null() {
                "nothing".into()
            } else {
                doom_code::canonical(v).unwrap_or_default()
            }
        };
        let what = format!("{} is {} now, before {}", entry.replace('_', " "), shown(is), shown(was));
        if stricter(entry, was, is) {
            found.other(KIND, &None, what);
        } else {
            found.wider(KIND, &None, what);
        }
    }
    approval((old.approved.is_some(), &old.approved), (new.approved.is_some(), &new.approved), found);
}

/// Whether an entry of a Deployfile surely allows less than before.
fn stricter(entry: &str, was: &Value, is: &Value) -> bool {
    // A number of the file can be written as a text, and none stands for no limit.
    let number = |v: &Value| v.as_u64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(u64::MAX);
    let names = |v: &Value| {
        let all = v.as_array().into_iter().flatten().filter_map(Value::as_str);
        all.map(String::from).collect::<BTreeSet<_>>()
    };
    match entry {
        "fuel" | "body" | "requests_per_minute" | "session_idle" | "session_total" | "workers" => {
            number(is) < number(was)
        }
        "trusted_keys" => names(is).is_subset(&names(was)),
        // Without names a server answers to whatever name it is called by.
        "hosts" => names(is).is_subset(&names(was)) && !names(is).is_empty(),
        // To refuse a program is stricter than to run it with less.
        "narrow" | "numbered_tables" => *is == false,
        "sessions" | "control" => is.is_null(),
        // Every other address could be one that more people reach.
        "private" => is.is_null() || (here(is) && !was.is_null()),
        // Then only these reach the server. With other ones, somebody else says who a visitor is.
        "proxies" => was.is_null(),
        // These allow nothing to anybody.
        "stop_within" | "slow" | "log_format" => true,
        _ => false,
    }
}

/// Whether only the computer of the server reaches an address with a port.
fn here(address: &Value) -> bool {
    let address = address.as_str().and_then(|a| a.parse::<std::net::SocketAddr>().ok());
    address.is_some_and(|a| a.ip().is_loopback())
}

fn headline(old: &Facts, new: &Facts, changes: &[Change]) -> String {
    let marked = |mark| changes.iter().filter(|c| c.mark == mark).count();
    let name = |f: &Facts| clean(&f.title());
    let count = match (changes.len(), marked(Mark::Wider), marked(Mark::Look)) {
        (0, ..) if new.server.is_some() => "the rules are the same".into(),
        (0, ..) => "the code and what it may do are the same".into(),
        // Whether the code that changed is right, this does not say. Each function of it stands below.
        (n, 0, 0) => format!("{n} changed, and nothing became wider"),
        (n, w, 0) => format!("{n} changed, {w} of them wider"),
        (n, 0, l) => format!("{n} changed, {l} of them for a person to look at"),
        (n, w, l) => format!("{n} changed, {w} of them wider, and {l} for a person to look at"),
    };
    format!("{} -> {}: {count}", name(old), name(new))
}

pub(super) fn text(old: &Facts, new: &Facts, changes: &[Change]) -> Vec<String> {
    let mut out = vec![headline(old, new, changes)];
    for c in changes {
        let mark = match c.mark {
            Mark::Wider => "WIDER ",
            Mark::Look => "LOOK  ",
            Mark::Other => "      ",
        };
        out.push(line(&format!("{mark} {:<11}{}", c.kind, clean(&c.what)), &c.place));
    }
    out
}

pub(super) fn markdown(old: &Facts, new: &Facts, changes: &[Change]) -> Vec<String> {
    let mut out = vec!["### What the program may do now".to_string(), String::new()];
    out.push(code(&headline(old, new, changes)));
    let titles = [
        (Mark::Wider, "Wider than before: a person has to agree"),
        (Mark::Look, "No rule says whether this is right: a person has to look"),
        (Mark::Other, "Other changes"),
    ];
    for (mark, title) in titles {
        let here: Vec<&Change> = changes.iter().filter(|c| c.mark == mark).collect();
        if !here.is_empty() {
            out.extend([String::new(), format!("**{title}**"), String::new()]);
            out.extend(here.iter().map(|c| format!("- {}", code(&line(&clean(&c.what), &c.place)))));
        }
    }
    out
}
