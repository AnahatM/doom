//! What a server does by itself (SPEC.md section 14.3). Jobs run on the machine that makes the changes, in one
//! row with the requests that could change something.

use crate::doom::{Doom, Res, FAULT};
use crate::machine::{Machine, Turn};
use doom_code::job::{Job, When};
use serde_json::json;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DAY: u64 = 24 * 3600;
/// A clock on the wall can be set while the server waits, so it is looked at again after this time.
const LOOK: Duration = Duration::from_secs(60);

/// The time on both clocks. One of them only goes on, and the other one shows the time of the day.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Clock {
    pub at: Instant,
    /// Seconds since 1970.
    pub wall: u64,
}

impl Clock {
    pub fn now() -> Clock {
        let wall = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        Clock { at: Instant::now(), wall }
    }
}

/// When each job runs next.
pub(crate) struct Plan(Vec<Next>);

#[derive(Debug, Clone, Copy)]
enum Next {
    Every {
        seconds: u32,
        at: Instant,
    },
    /// In seconds since 1970.
    Daily {
        minutes: u16,
        at: u64,
    },
}

/// The first time of the day `minutes` that comes after `wall`.
fn after(wall: u64, minutes: u16) -> u64 {
    let today = wall - wall % DAY + u64::from(minutes) * 60;
    if today > wall {
        today
    } else {
        today + DAY
    }
}

impl Next {
    /// How long this job should have run already. `None` if its time has not come.
    fn late(self, now: Clock) -> Option<Duration> {
        match self {
            Next::Every { at, .. } => now.at.checked_duration_since(at),
            Next::Daily { at, .. } => now.wall.checked_sub(at).map(Duration::from_secs),
        }
    }

    /// The next time after `now`. What was missed is not made up for.
    fn again(self, now: Clock) -> Next {
        match self {
            Next::Every { seconds, at } => {
                let missed = now.at.saturating_duration_since(at).as_secs() / u64::from(seconds.max(1));
                let step = Duration::from_secs((missed + 1).saturating_mul(seconds.into()));
                Next::Every { seconds, at: at.checked_add(step).unwrap_or(now.at + LOOK) }
            }
            // If the clock went back a little, the job of this day has still run.
            Next::Daily { minutes, at } => Next::Daily { minutes, at: after(now.wall.max(at), minutes) },
        }
    }
}

impl Plan {
    pub fn new(jobs: &[Job], now: Clock) -> Plan {
        let first = |j: &Job| match j.when {
            When::Every(seconds) => Next::Every { seconds, at: now.at + Duration::from_secs(seconds.into()) },
            When::Daily(minutes) => Next::Daily { minutes, at: after(now.wall, minutes) },
        };
        Plan(jobs.iter().map(first).collect())
    }

    /// The job that has waited longest since its time came, by its position.
    pub fn due(&mut self, now: Clock) -> Option<usize> {
        for next in &mut self.0 {
            if let Next::Daily { minutes, at } = next {
                // The clock was far ahead when this was planned, and has been put right.
                if *at > now.wall + 2 * DAY {
                    *at = after(now.wall, *minutes);
                }
            }
        }
        let late = self.0.iter().enumerate().filter_map(|(i, next)| Some((next.late(now)?, i)));
        late.max_by_key(|(late, i)| (*late, std::cmp::Reverse(*i))).map(|(_, i)| i)
    }

    /// Plans the next run of a job that has just run.
    pub fn done(&mut self, job: usize, now: Clock) {
        self.0.get_mut(job).into_iter().for_each(|next| *next = next.again(now));
    }

    /// When to look again. Without jobs there is no need to.
    pub fn wake(&self, now: Clock) -> Option<Instant> {
        let wake = |next: &Next| match next {
            Next::Every { at, .. } => *at,
            Next::Daily { at, .. } => now.at + Duration::from_secs(at.saturating_sub(now.wall)).min(LOOK),
        };
        self.0.iter().map(wake).min()
    }
}

impl Machine<'_> {
    /// Runs one job. Its changes to the database are kept all together or not at all, and a doom ends only this
    /// run.
    pub fn job(&mut self, at: usize) -> Res<()> {
        let program = self.program;
        let job = program.jobs.get(at).ok_or(FAULT)?;
        let began = Instant::now();
        *self.turn = Turn { id: self.shared.operations.id(), used: 0 };
        let when = job.when.to_string();
        let f = self.program.functions.get(job.handler).ok_or(FAULT)?;
        let module = self.program.modules.get(f.module).ok_or(FAULT)?;
        let handler = format!("{}.{}", module.name, f.name);
        self.module = self.program.entry;
        self.note(json!({ "event": "job.begun", "job": when, "handler": handler }))?;
        // Before it runs, so that a record of it is there whatever happens.
        self.report()?;
        let stopped = |m: &mut Self, d: Doom| {
            m.module = m.program.entry;
            m.note(json!({
                "event": "job.doomed", "job": when, "handler": handler, "code": d.code, "reason": d.msg
            }))?;
            m.tell_stop(d, "job")
        };
        let done = self.step(false, |m| m.call(job.handler, Vec::new()).map(drop), stopped)?;
        if done.is_some() {
            self.module = self.program.entry;
            self.note(json!({ "event": "job.ended", "job": when, "handler": handler }))?;
        }
        self.shared.operations.numbers.job(at, done.is_some());
        self.slow(began.elapsed(), |ms| json!({ "fuel": self.turn.used, "job": when, "ms": ms }))?;
        self.report()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const MIDNIGHT: u64 = 20_000 * DAY;

    fn plan(all: &[When], now: Clock) -> Plan {
        Plan::new(&all.iter().map(|when| Job { when: *when, handler: 0 }).collect::<Vec<_>>(), now)
    }

    fn later(from: Clock, seconds: u64) -> Clock {
        Clock { at: from.at + Duration::from_secs(seconds), wall: from.wall + seconds }
    }

    #[test]
    fn a_job_runs_at_its_time_and_not_before() {
        let start = Clock { at: Instant::now(), wall: MIDNIGHT + 2 * 3600 };
        let mut p = plan(&[When::Every(600), When::Daily(180)], start);
        assert_eq!(p.due(start), None);
        assert_eq!(p.due(later(start, 599)), None);
        assert_eq!(p.due(later(start, 600)), Some(0));
        p.done(0, later(start, 601));
        // It stays in step with the start, however long a run takes.
        assert_eq!((p.due(later(start, 1_199)), p.due(later(start, 1_200))), (None, Some(0)));
        p.done(0, later(start, 3_599));
        assert_eq!(p.due(later(start, 3_599)), None);
        // At three o'clock both are due. The first one does not keep the other one waiting.
        assert_eq!(p.due(later(start, 3_600)), Some(0));
        p.done(0, later(start, 3_601));
        assert_eq!(p.due(later(start, 3_601)), Some(1));
        p.done(1, later(start, 3_602));
        assert_eq!(p.due(later(start, 3_602)), None);
        p.done(0, later(start, 3_600 + DAY));
        assert_eq!(p.due(later(start, 3_599 + DAY)), None);
        assert_eq!(p.due(later(start, 3_600 + DAY)), Some(1));
    }

    #[test]
    fn what_was_missed_runs_once() {
        let start = Clock { at: Instant::now(), wall: MIDNIGHT };
        let mut p = plan(&[When::Every(10), When::Daily(1)], start);
        // The computer slept for a week.
        let now = later(start, 7 * DAY + 65);
        let mut ran = Vec::new();
        while let Some(at) = p.due(now) {
            ran.push(at);
            p.done(at, now);
        }
        ran.sort_unstable();
        assert_eq!(ran, [0, 1]);
        assert_eq!(p.wake(now), Some(later(start, 7 * DAY + 70).at));
    }

    #[test]
    fn a_clock_that_is_set_runs_no_day_twice_and_leaves_none_out() {
        let start = Clock { at: Instant::now(), wall: MIDNIGHT + 3600 };
        let mut p = plan(&[When::Daily(180)], start);
        let at =
            |hours: u64, minutes: u64| Clock { at: start.at, wall: MIDNIGHT + hours * 3600 + minutes * 60 };
        assert_eq!(p.due(at(3, 0)), Some(0));
        p.done(0, at(3, 1));
        // Back by half an hour, and over three o'clock once more.
        assert_eq!((p.due(at(2, 31)), p.due(at(3, 2))), (None, None));
        assert_eq!(p.due(at(27, 0)), Some(0));
        // A clock that was years ahead at the start.
        let mut p = plan(&[When::Daily(180)], Clock { wall: MIDNIGHT * 2, ..start });
        assert_eq!((p.due(at(1, 0)), p.due(at(3, 0))), (None, Some(0)));
        // The server does not sleep until then, because the clock could be set meanwhile.
        assert_eq!(p.wake(at(3, 0)).map(|wake| wake <= start.at + LOOK), Some(true));
        assert_eq!(plan(&[], start).wake(start), None);
    }

    /// A job that cannot be put on record does not run, because nobody would know what it did.
    #[test]
    fn a_job_is_on_record_before_it_does_something() {
        use crate::machine::{machine, Config};
        let code = |params: usize, code: serde_json::Value| json!({ "params": params, "nlocals": params, "public": false, "code": code });
        let does = |name: &str, constant: usize| {
            json!([["CONST", constant, 0], ["MKLIST", 0, 0], ["CALLB", name, 2], ["RET", 0, 0]])
        };
        let body = json!({
            "magic": "DOOMED", "version": doom_code::VERSION_SERVER, "module": "m", "verdict": {},
            "consts": [null, "CREATE TABLE t (n INTEGER)", "INSERT INTO t VALUES (1)", [""]],
            "routes": [{ "method": "GET", "path": "/", "public": true, "handler": "m.home" }],
            "jobs": [{ "every": "10s", "handler": "m.work" }],
            "modules": { "m": { "manifest": { "db": [], "http.serve": ["8080"] }, "functions": {
                "home": code(1, does("html", 3)), "main": code(0, does("db.exec", 1)), "work": code(0, does("db.exec", 2)),
            } } }
        });
        let sealed = doom_code::seal_artifact(body, None).unwrap();
        let judged = doom_judge::judge(sealed.as_bytes(), doom_judge::Trust::default()).unwrap();
        for full in [false, true] {
            let (mut out, mut log) = (Vec::new(), Vec::new());
            let log: &mut (dyn std::io::Write + Send) = if full { &mut crate::tests::Full } else { &mut log };
            // Without a record at first, so that only that of the job finds the disk full.
            let mut m = machine(&judged, Config::default(), &mut out, log);
            m.prepare().unwrap();
            m.call(judged.program().main().unwrap(), Vec::new()).unwrap();
            m.config.audit = true;
            assert_eq!(m.job(0).is_err(), full);
            let heap = m.heap.clone();
            let found =
                m.db().unwrap().query(&heap, &mut 1_000, "SELECT count(*) FROM t", &[], None).unwrap();
            assert_eq!(found.text_form(false).unwrap(), if full { "[[0]]" } else { "[[1]]" });
        }
    }
}
