//! What the server counts (SPEC.md section 13.6), in the text form that Prometheus reads. All names and labels
//! come from the program and the runtime and none from a visitor, so there is an end to them.

use crate::doom::Doom;
use crate::request::{Refused, To};
use doom_code::accounts::{below, Page};
use doom_code::route::Login;
use doom_code::{Cap, Program};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Routes that are counted one by one. All others count as one.
const ROUTES: usize = 100;
/// The log-in page, the log-in, the log-out and the messages of agents.
const OWN: usize = 4;
/// The states of an answer. What is not here counts as the last one.
const STATUSES: [u16; 20] =
    [200, 201, 202, 303, 400, 401, 403, 404, 405, 408, 409, 410, 413, 415, 421, 422, 429, 500, 503, 0];
/// The steps of a duration in milliseconds. The last one has no end.
const STEPS: [u64; 6] = [5, 25, 100, 500, 2_500, 10_000];

#[derive(Default)]
struct Route {
    name: String,
    statuses: [AtomicU64; STATUSES.len()],
    steps: [AtomicU64; STEPS.len() + 1],
    micros: AtomicU64,
    fuel: AtomicU64,
}

#[derive(Default)]
struct Job {
    name: String,
    ended: AtomicU64,
    doomed: AtomicU64,
    /// Seconds since 1970 of the last run, and whether it ended well.
    last: Mutex<Option<(u64, bool)>>,
}

pub(crate) struct Numbers {
    /// First the requests of the log-in and the one of agents, then the other pages of the runtime, the routes of the program,
    /// and last one for all others.
    routes: Vec<Route>,
    jobs: Vec<Job>,
    refused: Mutex<BTreeMap<(u16, &'static str), u64>>,
    stopped: Mutex<BTreeMap<&'static str, u64>>,
    /// `None` for a program that sends none.
    mail: Option<Mail>,
}

#[derive(Default)]
struct Mail {
    sent: AtomicU64,
    failed: AtomicU64,
    last_failed: AtomicBool,
}

/// How things are at the moment.
#[derive(Debug, Default)]
pub(crate) struct Now {
    pub up: Duration,
    pub ready: bool,
    pub memory: usize,
    pub workers: usize,
    pub busy: usize,
    pub changing: bool,
    pub changes_waiting: usize,
    pub pages_waiting: usize,
    pub aside_waiting: usize,
    /// Machines that work on something that runs `aside`.
    pub asking: usize,
    pub connections: usize,
    /// `None` without a log-in.
    pub sessions: Option<usize>,
    pub mail_waiting: usize,
}

fn add<K: Ord>(to: &Mutex<BTreeMap<K, u64>>, key: K) {
    *to.lock().unwrap_or_else(PoisonError::into_inner).entry(key).or_default() += 1;
}

/// The value of a label. The names in a program need no escapes, and a forged one could hold anything.
fn label(text: &str) -> String {
    let shown = |c: char| match c {
        '"' | '\\' => format!("\\{c}"),
        c if c.is_control() || !c.is_ascii() => "?".into(),
        c => c.into(),
    };
    text.chars().take(200).map(shown).collect()
}

impl Numbers {
    pub fn new(program: &Program) -> Numbers {
        let login = program.login.as_ref().map(|l| l.path.to_string()).unwrap_or_default();
        let tools = program.toolbox.as_ref().map(|b| b.path.to_string()).unwrap_or_default();
        let own = [
            format!("GET {login}"),
            format!("POST {login}"),
            format!("POST {}", Login::logout()),
            format!("POST {tools}"),
        ];
        // Both ways to ask for one of these are one page.
        let pages = Page::ALL.map(|page| {
            let methods: Vec<&str> = page.methods().iter().map(|m| m.name()).collect();
            let path = program.login.as_ref().map(|l| below(&l.path, page).to_string());
            format!("{} {}", methods.join(" "), path.unwrap_or_default())
        });
        let routes = program.routes.iter().take(ROUTES);
        let routes = routes.map(|r| format!("{} {}", r.method.name(), r.path));
        let names = own.into_iter().chain(pages).chain(routes).chain(["other".into()]);
        let name =
            |handler: usize| program.functions.get(handler).map(|f| program.shown(f)).unwrap_or_default();
        let jobs = program.jobs.iter().map(|j| format!("{} {}", j.when, name(j.handler)));
        Numbers {
            routes: names.map(|name| Route { name, ..Route::default() }).collect(),
            jobs: jobs.map(|name| Job { name, ..Job::default() }).collect(),
            refused: Mutex::default(),
            stopped: Mutex::default(),
            mail: program.modules.iter().any(|m| m.manifest.contains_key(&Cap::Mail)).then(Mail::default),
        }
    }

    fn route(&self, to: To) -> Option<&Route> {
        let at = match to {
            To::Tools => 3,
            To::LoginPage => 0,
            To::Login => 1,
            To::Logout => 2,
            To::Own(page) => OWN + Page::ALL.iter().position(|p| *p == page).unwrap_or_default(),
            To::Route(at) if at < ROUTES => OWN + Page::ALL.len() + at,
            To::Route(_) => self.routes.len(),
        };
        self.routes.get(at).filter(|_| at + 1 < self.routes.len()).or(self.routes.last())
    }

    /// The pattern of a route, which is all that is ever said about the address of a request.
    pub fn name(&self, to: To) -> &str {
        self.route(to).map_or("", |r| &r.name)
    }

    pub fn answered(&self, to: To, status: u16, took: Duration, fuel: u64) {
        let Some(route) = self.route(to) else { return };
        let at = STATUSES.iter().position(|s| *s == status).unwrap_or(STATUSES.len() - 1);
        let took_ms = u64::try_from(took.as_millis()).unwrap_or(u64::MAX);
        let step = STEPS.iter().position(|most| took_ms <= *most).unwrap_or(STEPS.len());
        let add = |count: &AtomicU64, n: u64| {
            count.fetch_add(n, Ordering::Relaxed);
        };
        route.statuses.get(at).into_iter().chain(route.steps.get(step)).for_each(|count| add(count, 1));
        add(&route.micros, u64::try_from(took.as_micros()).unwrap_or(u64::MAX));
        add(&route.fuel, fuel);
    }

    pub fn refused(&self, Refused(status, reason): Refused) {
        add(&self.refused, (status, reason));
    }

    pub fn stopped(&self, d: Doom) {
        add(&self.stopped, d.code);
    }

    /// A mail arrived at its server, or was given up. Whose it was is nobody's business here.
    pub fn mail(&self, sent: bool) {
        if let Some(mail) = &self.mail {
            if sent { &mail.sent } else { &mail.failed }.fetch_add(1, Ordering::Relaxed);
            mail.last_failed.store(!sent, Ordering::Relaxed);
        }
    }

    pub fn job(&self, at: usize, well: bool) {
        let Some(job) = self.jobs.get(at) else { return };
        if well { &job.ended } else { &job.doomed }.fetch_add(1, Ordering::Relaxed);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        *job.last.lock().unwrap_or_else(PoisonError::into_inner) = Some((now, well));
    }

    /// Everything, as text. What never happened is left out.
    pub fn text(&self, now: &Now) -> String {
        let mut out = Out(String::new());
        out.one("up_seconds", "gauge", "How long the server has been running.", now.up.as_secs());
        out.one("ready", "gauge", "Whether it can answer visitors.", now.ready.into());
        out.one("memory_bytes", "gauge", "Memory of the values of all requests.", now.memory as u64);
        let most = doom_code::limits::HEAP as u64;
        out.one("memory_limit_bytes", "gauge", "The most that all of them may take.", most);
        out.one(
            "workers",
            "gauge",
            "Requests that only read and can be answered at the same time.",
            now.workers as u64,
        );
        out.one("workers_busy", "gauge", "How many of them are at work.", now.busy as u64);
        out.one("changing", "gauge", "Whether a change or a job is at work.", now.changing.into());
        out.one("asking", "gauge", "How many requests that run aside are at work.", now.asking as u64);
        let waiting =
            [("changes", now.changes_waiting), ("pages", now.pages_waiting), ("aside", now.aside_waiting)];
        out.head("waiting", "gauge", "Requests that wait for their turn.");
        waiting.iter().for_each(|(kind, n)| out.line("waiting", &[("for", kind)], *n as u64));
        out.one("connections", "gauge", "Open connections of visitors.", now.connections as u64);
        if let Some(sessions) = now.sessions {
            out.one(
                "sessions",
                "gauge",
                "People who are signed in, counted for each browser.",
                sessions as u64,
            );
        }

        let count = |c: &AtomicU64| c.load(Ordering::Relaxed);
        let used: Vec<&Route> = self.routes.iter().filter(|r| r.steps.iter().any(|s| count(s) > 0)).collect();
        out.head("requests_total", "counter", "Answers by route and status.");
        for r in &used {
            for (status, n) in STATUSES.iter().zip(&r.statuses).filter(|(_, n)| count(n) > 0) {
                let status = if *status == 0 { "other".into() } else { status.to_string() };
                out.line("requests_total", &[("route", &r.name), ("status", &status)], count(n));
            }
        }
        out.head("request_seconds", "histogram", "Time from the last byte of a request to its answer.");
        for r in &used {
            let mut all = 0;
            for (at, n) in r.steps.iter().enumerate() {
                all += count(n);
                let end = STEPS.get(at).map_or("+Inf".into(), |ms| format!("{}", *ms as f64 / 1000.0));
                out.line("request_seconds_bucket", &[("route", &r.name), ("le", &end)], all);
            }
            let name = label(&r.name);
            let seconds = count(&r.micros) as f64 / 1e6;
            let _ = writeln!(out.0, "doom_request_seconds_sum{{route=\"{name}\"}} {seconds}");
            out.line("request_seconds_count", &[("route", &r.name)], all);
        }
        out.head("fuel_total", "counter", "Instructions that the program ran for a route.");
        used.iter().for_each(|r| out.line("fuel_total", &[("route", &r.name)], count(&r.fuel)));

        out.head("refused_total", "counter", "Requests that never reached the program, and why.");
        for ((status, reason), n) in self.refused.lock().unwrap_or_else(PoisonError::into_inner).iter() {
            out.line("refused_total", &[("status", &status.to_string()), ("reason", reason)], *n);
        }
        out.head("doomed_total", "counter", "Requests and jobs that were stopped, by code.");
        for (code, n) in self.stopped.lock().unwrap_or_else(PoisonError::into_inner).iter() {
            out.line("doomed_total", &[("code", code)], *n);
        }
        if let Some(mail) = &self.mail {
            out.one("mail_waiting", "gauge", "Mails that are not on their way yet.", now.mail_waiting as u64);
            out.head(
                "mail_total",
                "counter",
                "Mails that the mail server took, and those that were given up.",
            );
            out.line("mail_total", &[("result", "sent")], count(&mail.sent));
            out.line("mail_total", &[("result", "failed")], count(&mail.failed));
            let ok = !mail.last_failed.load(Ordering::Relaxed);
            out.one("mail_last_ok", "gauge", "Whether the last mail was sent.", ok.into());
        }
        out.head("job_runs_total", "counter", "Runs of each job.");
        for j in &self.jobs {
            out.line("job_runs_total", &[("job", &j.name), ("result", "ended")], count(&j.ended));
            out.line("job_runs_total", &[("job", &j.name), ("result", "doomed")], count(&j.doomed));
        }
        let last = |j: &Job| *j.last.lock().unwrap_or_else(PoisonError::into_inner);
        out.head("job_last_ok", "gauge", "Whether the last run of a job ended well.");
        for j in &self.jobs {
            last(j).iter().for_each(|(_, well)| out.line("job_last_ok", &[("job", &j.name)], (*well).into()));
        }
        out.head("job_last_run_seconds", "gauge", "When a job ran last, in seconds since 1970.");
        for j in &self.jobs {
            last(j).iter().for_each(|(at, _)| out.line("job_last_run_seconds", &[("job", &j.name)], *at));
        }
        out.0
    }
}

struct Out(String);

impl Out {
    fn head(&mut self, name: &str, kind: &str, help: &str) {
        let _ = writeln!(self.0, "# HELP doom_{name} {help}\n# TYPE doom_{name} {kind}");
    }

    fn line(&mut self, name: &str, labels: &[(&str, &str)], n: u64) {
        let labels: Vec<String> = labels.iter().map(|(k, v)| format!("{k}=\"{}\"", label(v))).collect();
        let _ = writeln!(self.0, "doom_{name}{{{}}} {n}", labels.join(","));
    }

    fn one(&mut self, name: &str, kind: &str, help: &str, n: u64) {
        self.head(name, kind, help);
        let _ = writeln!(self.0, "doom_{name} {n}");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// The largest program, after everything that can happen has happened.
    #[test]
    fn there_is_an_end_to_the_series() {
        let route = |n: usize| Route { name: format!("GET /{n}"), ..Route::default() };
        let job = |n: usize| Job { name: format!("every 10s j{n}"), ..Job::default() };
        let numbers = Numbers {
            routes: (0..ROUTES + OWN + Page::ALL.len() + 1).map(route).collect(),
            jobs: (0..doom_code::job::MOST).map(job).collect(),
            refused: Mutex::default(),
            stopped: Mutex::default(),
            mail: Some(Mail::default()),
        };
        for to in (0..500).map(To::Route).chain(
            [To::LoginPage, To::Login, To::Logout, To::Tools].into_iter().chain(Page::ALL.map(To::Own)),
        ) {
            for status in STATUSES.into_iter().chain([418, 599]) {
                for ms in STEPS.into_iter().chain([60_000]) {
                    numbers.answered(to, status, Duration::from_millis(ms), 1);
                }
            }
        }
        (0..numbers.jobs.len()).for_each(|at| numbers.job(at, at % 2 == 0));
        let text = numbers.text(&Now { sessions: Some(1), ..Now::default() });
        // Reasons and codes are texts of this crate, about thirty of each.
        assert!((3_700..3_900).contains(&text.lines().count()), "{}", text.lines().count());
        assert_eq!(numbers.name(To::Route(499)), numbers.routes.last().unwrap().name);
        assert_ne!(numbers.name(To::Route(99)), numbers.name(To::Route(100)));
    }

    #[test]
    fn a_label_stays_inside_of_its_quotes() {
        assert_eq!(label("a\"} 1\ndoom_ready 0\\"), "a\\\"} 1?doom_ready 0\\\\");
        assert_eq!(label(&"x".repeat(1_000)).len(), 200);
    }

    /// Only what has happened is named.
    #[test]
    fn nothing_is_counted_that_never_was() {
        let route = |name: &str| Route { name: name.into(), ..Route::default() };
        let numbers = Numbers {
            routes: (0..OWN + Page::ALL.len())
                .map(|n| route(&format!("own {n}")))
                .chain([route("GET /a"), route("GET /b"), route("other")])
                .collect(),
            jobs: Vec::new(),
            refused: Mutex::default(),
            stopped: Mutex::default(),
            mail: None,
        };
        numbers.answered(To::Route(1), 200, Duration::ZERO, 1);
        let text = numbers.text(&Now::default());
        assert!(text.contains("doom_requests_total{route=\"GET /b\",status=\"200\"} 1\n"), "{text}");
        assert_eq!(text.matches("doom_requests_total{").count(), 1, "{text}");
        assert!(!text.contains("GET /a"), "{text}");
        // Behind the last one of its own, a route is one of the others.
        assert_eq!((numbers.name(To::Route(1)), numbers.name(To::Route(2))), ("GET /b", "other"));
    }
}
