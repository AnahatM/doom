//! One version of a program, for people and as data.
//!
//! Names, patterns and lines come from a program that nobody has looked at yet. So nothing in them can move the
//! cursor of a terminal or become Markdown.

use super::data;
use super::facts::{Facts, Keeper, Login, Place, Promise, Who};
use crate::capabilities;
use crate::doomfile::value;
use crate::shown::Shown;
use doom_code::accounts::Factor;
use doom_code::origin::NetKey;
use doom_code::route::Live;
use doom_code::{job, mail, visible as clean, Cap};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// How much of a line of the source is shown.
const SHOWN: usize = 100;

/// Text as code in Markdown, whatever is in it.
pub(super) fn code(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let ticks = "`".repeat(longest + 1);
    let edge = if text.starts_with('`') || text.ends_with('`') { " " } else { "" };
    format!("{ticks}{edge}{text}{edge}{ticks}")
}

fn at(place: &Place) -> Option<String> {
    let (file, line) = place.as_ref()?;
    Some(format!("{}:{line}", clean(&file.shown())))
}

pub(super) fn line(text: &str, place: &Place) -> String {
    at(place).map_or_else(|| text.to_string(), |at| format!("{text}  ({at})"))
}

pub(super) fn place_json(out: &mut Value, place: &Place) {
    if let Some((file, line)) = place {
        out["file"] = json!(file.shown());
        out["line"] = json!(line);
    }
}

impl Facts {
    pub fn title(&self) -> String {
        format!("{} {}", self.name, self.version.as_deref().unwrap_or_default()).trim().to_string()
    }

    fn listed(&self, cap: Cap) -> impl Iterator<Item = &String> {
        self.modules.iter().filter_map(move |m| m.needs.get(&cap)).flatten()
    }

    fn servers(&self) -> BTreeSet<&str> {
        self.listed(Cap::Net).chain(self.listed(Cap::Mail)).map(String::as_str).collect()
    }

    /// The names of secrets, also of those that only the runtime sees.
    fn secrets(&self) -> BTreeSet<String> {
        let keys =
            self.listed(Cap::NetKey).filter_map(|k| NetKey::parse(k).ok()).map(|k| k.secret.to_string());
        let mail = self.listed(Cap::Mail).next().map(|_| [mail::USER, mail::PASSWORD].map(String::from));
        self.listed(Cap::Secrets).cloned().chain(keys).chain(mail.into_iter().flatten()).collect()
    }

    fn unproved(&self) -> impl Iterator<Item = &Promise> {
        self.promises.iter().filter(|p| !p.proved)
    }
}

/// The log-in in one line.
fn login_line(l: &Login) -> String {
    let accounts = match &l.keeper {
        Keeper::Program(by, _) => {
            return format!("people sign in at {}; {by}() finds their password hash", l.path)
        }
        Keeper::Runtime(accounts) => accounts,
    };
    let factor = match accounts.factor {
        Factor::None => "without a second factor",
        Factor::Allowed => "with a second factor if they want one",
        Factor::Required => "with a second factor",
    };
    let mail = match &accounts.mail {
        None => String::new(),
        Some(m) if m.open => format!("; everybody can join with a link by e-mail to {}", m.site),
        Some(m) => format!("; a link by e-mail to {} sets a new password", m.site),
    };
    format!("people sign in at {} {factor}; Doom keeps their accounts{mail}", l.path)
}

struct Section {
    title: &'static str,
    lines: Vec<String>,
}

/// What there is to look at, in the order in which it matters.
fn sections(f: &Facts) -> Vec<Section> {
    let mut out = Vec::new();
    let mut add = |title, lines: Vec<String>| {
        if !lines.is_empty() {
            out.push(Section { title, lines });
        }
    };
    if let Some(server) = &f.server {
        add("What this server allows and adds", server.shown.iter().map(|l| clean(l)).collect());
        let by =
            server.approved.as_ref().map_or("nobody approved it".into(), |id| format!("approved by {id}"));
        add("Its approval", vec![by]);
    }
    let pages = f.pages.iter().map(|p| {
        let access = match &p.access {
            Who::Public => "everyone".into(),
            Who::Login => "who is signed in".into(),
            Who::Guard(by, _) => format!("whom {by}() lets in"),
        };
        let shared = if p.shared { ", and all of them share the data" } else { "" };
        let files = if p.upload { ", with files" } else { "" };
        let aside = if p.aside { ", and only asks other servers" } else { "" };
        let fresh = p.fresh.map(|n| format!(", with a password not older than {}", job::written(n)));
        let fresh = fresh.unwrap_or_default();
        let live = match (p.live, p.live.time()) {
            (Live::No, _) => String::new(),
            (_, None) => ", live".into(),
            (_, Some(time)) => format!(", live every {time}"),
        };
        line(
            &clean(&format!("{} {}  {access}{shared}{fresh}{files}{aside}{live}", p.method, p.path)),
            &p.place,
        )
    });
    let login = f.login.iter().map(|l| clean(&login_line(l)));
    add("Pages, and who may open them", pages.chain(login).collect());
    let jobs = f.jobs.iter().map(|j| line(&clean(&format!("{}  {}()", j.when, j.handler)), &j.place));
    add("What it does by itself, for nobody and with the records of everyone", jobs.collect());
    let at = f.agents_at.iter().map(|path| clean(&format!("agents ask at {path}")));
    let tools = f.tools.iter().flat_map(|t| {
        let head = line(&clean(&format!("{}({})  {}", t.name, t.takes, t.access())), &t.place);
        std::iter::once(head).chain(t.told().map(|text| format!("    {}", clean(&text))))
    });
    add("Tools that AI agents may call, and what these are told", at.chain(tools).collect());
    let mut may = Vec::new();
    for m in &f.modules {
        let held = m.held.as_ref().map(|d| format!(" (dependency {d})")).unwrap_or_default();
        may.push(clean(&format!("{}{held}: {}", m.name, capabilities(&m.needs))));
        for u in &m.uses {
            let what = match &u.text {
                None => format!("{} in {}()", u.call, u.function),
                Some(text) => match text.char_indices().nth(SHOWN) {
                    Some((at, _)) => format!("{}...", text.get(..at).unwrap_or_default()),
                    None => text.clone(),
                },
            };
            may.push(line(&format!("    {:<11}{}", u.cap.name(), clean(&what)), &u.place));
        }
    }
    add("What each module may do, and where it does it", may);
    add("Servers that it can reach", f.servers().into_iter().map(clean).collect());
    add("Secrets that it is given", f.secrets().iter().map(|s| clean(s)).collect());
    let migrations = f.migrations.iter().map(|c| line(&clean(&data::told(c)), &c.place));
    add("Migrations, each once for a database, in this order", migrations.collect());
    let tables = f.tables.iter().map(|(table, columns)| clean(&format!("{table}: {}", columns.join(", "))));
    add("Tables that it makes", tables.collect());
    let accepted = f.accepted.iter().map(|a| line(&clean(&format!("{}: {}", a.module, a.pattern)), &a.place));
    add("Text from outside that it takes if it matches", accepted.collect());
    let shares =
        f.shares.iter().map(|s| line(&clean(&format!("in {}.{}()", s.module, s.function)), &s.place));
    add("Text about a person that may go to somebody else or to an AI model", shares.collect());
    let checked = f.unproved().map(|p| {
        let what = p.what.as_ref().map(|w| format!(" {w}")).unwrap_or_default();
        line(&clean(&format!("{}.{}() {}{what}", p.module, p.function, p.kind)), &p.place)
    });
    add("Contracts that are not proved, only checked while it runs", checked.collect());
    let held = f.dependencies.iter().map(|(name, d)| {
        let grants = d.grants.as_ref().map(|g| format!(", may use {}", capabilities(g))).unwrap_or_default();
        let modules = d.modules.keys().cloned().collect::<Vec<_>>().join(", ");
        clean(&format!("{name}: modules {modules}{grants}"))
    });
    add("Modules that somebody else wrote", held.collect());
    if let Some(r) = &f.rules {
        let mut lines = vec![format!("allows {}", capabilities(&r.grants))];
        lines.extend(r.modules.iter().map(|(m, g)| format!("allows module {m} only {}", capabilities(g))));
        lines.extend(r.fuel.map(|n| format!("limits a run to {n} instructions")));
        lines.extend(r.workers.map(|n| format!("answers at most {n} requests at the same time")));
        lines.push(match (r.signed, r.approved) {
            (true, true) => "asks for signed artifacts, and has an approval".into(),
            (true, false) => "asks for signed artifacts".into(),
            (false, true) => "has an approval".into(),
            (false, false) => "asks for no signature, and nobody approved it".into(),
        });
        add("The Doomfile", lines.iter().map(|l| clean(l)).collect());
    }
    out
}

pub(super) fn text(f: &Facts) -> Vec<String> {
    let mut out = vec![clean(&f.title())];
    for s in sections(f) {
        out.extend([String::new(), s.title.to_string()]);
        out.extend(s.lines.iter().map(|l| format!("    {l}")));
    }
    out
}

pub(super) fn markdown(f: &Facts) -> Vec<String> {
    let mut out = vec![format!("### What {} may do", code(&clean(&f.title())))];
    for s in sections(f) {
        out.extend([String::new(), format!("**{}**", s.title), String::new()]);
        for l in &s.lines {
            // Lines that belong to the one before are a list of their own.
            let inner = l.starts_with("    ");
            out.push(format!("{}- {}", if inner { "  " } else { "" }, code(l.trim_start())));
        }
    }
    out
}

pub(super) fn json(f: &Facts) -> Value {
    let placed = |mut out: Value, place: &Place| {
        place_json(&mut out, place);
        out
    };
    let access = |who: &Who| match who {
        Who::Public => "public",
        Who::Login => "login",
        Who::Guard(..) => "guard",
    };
    let pages = f.pages.iter().map(|p| {
        let mut out = json!({
            "method": p.method, "path": p.path, "access": access(&p.access), "shared": p.shared,
            "upload": p.upload, "aside": p.aside,
            "handler": p.handler,
        });
        if let Some(seconds) = p.fresh {
            out["fresh"] = json!(job::written(seconds));
        }
        if let Who::Guard(by, _) = &p.access {
            out["guard"] = json!(by);
        }
        if p.live != Live::No {
            out["live"] = p.live.time().map_or(json!(true), |time| json!(time));
        }
        placed(out, &p.place)
    });
    let tools = f.tools.iter().map(|t| {
        let mut out = json!({
            "name": t.name, "access": access(&t.access), "shared": t.shared, "reads": t.reads,
            "aside": t.aside, "takes": t.takes, "handler": t.handler,
            "tells": t.about.iter().map(|(of, text)| json!({ "about": of, "text": text })).collect::<Vec<_>>(),
        });
        if let Who::Guard(by, _) = &t.access {
            out["guard"] = json!(by);
        }
        placed(out, &t.place)
    });
    let shares =
        f.shares.iter().map(|s| placed(json!({ "module": s.module, "function": s.function }), &s.place));
    let modules = f.modules.iter().map(|m| {
        let uses = m.uses.iter().map(|u| {
            let use_ = json!({
                "capability": u.cap.name(), "call": u.call, "function": u.function, "text": u.text,
            });
            placed(use_, &u.place)
        });
        json!({
            "name": m.name, "dependency": m.held, "needs": value(&m.needs),
            "uses": uses.collect::<Vec<_>>(),
        })
    });
    let accepted = f.accepted.iter().map(|a| {
        placed(json!({ "module": a.module, "function": a.function, "pattern": a.pattern }), &a.place)
    });
    let migrations =
        f.migrations.iter().map(|c| placed(json!({ "name": c.migration.name, "takes": c.takes }), &c.place));
    let promise = |p: &Promise| {
        let out = json!({ "module": p.module, "function": p.function, "kind": p.kind, "what": p.what });
        placed(out, &p.place)
    };
    let dependencies = f.dependencies.iter().map(
        |(name, d)| json!({ "name": name, "modules": d.modules, "grants": d.grants.as_ref().map(value) }),
    );
    let rules = f.rules.as_ref().map(|r| {
        json!({
            "grants": value(&r.grants),
            "modules": r.modules.iter().map(|(m, g)| (m.clone(), value(g))).collect::<Value>(),
            // A number of the file can be larger than a number in JSON may be.
            "fuel": r.fuel.map(|n| n.to_string()), "workers": r.workers,
            "require_signature": r.signed, "keys": r.keys.keys().collect::<Vec<_>>(),
            "approved": r.approved, "approved_by": r.approver,
        })
    });
    let jobs = f
        .jobs
        .iter()
        .map(|j| placed(json!({ (j.when.word()): j.when.time(), "handler": j.handler }), &j.place));
    let login = f.login.as_ref().map(|l| match &l.keeper {
        Keeper::Program(by, _) => json!({ "path": l.path, "account": by, "page": l.page }),
        Keeper::Runtime(a) => json!({
            "path": l.path, "accounts": true, "page": l.page, "second_factor": a.factor.name(),
            "mail": a.mail.as_ref().map(|m| &m.site), "open": a.mail.as_ref().is_some_and(|m| m.open),
        }),
    });
    if let Some(server) = &f.server {
        return json!({ "name": f.name, "server": server.rules, "approved_by": server.approved });
    }
    json!({
        "name": f.name,
        "version": f.version,
        "from": if f.artifact { "artifact" } else { "source" },
        "pages": pages.collect::<Vec<_>>(),
        "login": login,
        "jobs": jobs.collect::<Vec<_>>(),
        "tools": tools.collect::<Vec<_>>(),
        "shared": shares.collect::<Vec<_>>(),
        "modules": modules.collect::<Vec<_>>(),
        "servers": f.servers(),
        "secrets": f.secrets(),
        "expect": accepted.collect::<Vec<_>>(),
        "unproved": f.unproved().map(promise).collect::<Vec<_>>(),
        "proved": f.promises.iter().filter(|p| p.proved).count(),
        "dependencies": dependencies.collect::<Vec<_>>(),
        "rules": rules,
        "migrations": migrations.collect::<Vec<_>>(),
        "tables": f.tables,
    })
}
