//! How the server is doing, and how it ends (SPEC.md section 13.6). Nothing here waits for the program, so the
//! operator gets an answer also when the program is busy.

use crate::db::Db;
use crate::login::Logins;
use crate::numbers::{Now, Numbers};
use crate::post::Post;
use crate::proxy::Proxies;
use crate::queue::{Lanes, Queue};
use crate::records::{Id, LogFormat};
use crate::room::Room;
use crate::serve::{Task, ENDING, WORKERS};
use crate::wire::Ends;
use doom_code::Program;
use std::fmt;
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// A request that takes so long is stuck. The program itself cannot take this much time, only what it waits for.
pub(crate) const STUCK: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 60_000 });
/// How often a stop looks whether everything is done.
const PAUSE: Duration = Duration::from_millis(20);
/// What a last answer to the operator may take beyond the time for the stop.
const LAST_WORD: Duration = Duration::from_secs(5);
/// What an answer about the database is good for. Whoever asks more often gets the same one.
const FRESH: Duration = Duration::from_secs(1);

/// What the operator sets for a server that others depend on. A program cannot see or change any of it.
#[derive(Debug, Clone)]
pub struct Operator {
    pub log: LogFormat,
    /// Requests and jobs that take longer are written to the log.
    pub slow: Option<Duration>,
    pub private: Option<Private>,
    /// How long a stop waits for what still runs.
    pub stop_within: Duration,
    pub proxies: Proxies,
    pub cut_off: CutOff,
}

impl Default for Operator {
    fn default() -> Self {
        Operator {
            log: LogFormat::Text,
            slow: None,
            private: None,
            stop_within: Duration::from_secs(30),
            proxies: Proxies::default(),
            cut_off: CutOff::default(),
        }
    }
}

/// A second address, on which the runtime tells how it is doing.
#[derive(Clone)]
pub struct Private {
    pub listener: Arc<TcpListener>,
    /// Who knows this may stop the server. Without it nobody can.
    pub token: Option<String>,
    /// The file that holds it. The program must not reach it.
    pub control: Option<PathBuf>,
}

impl fmt::Debug for Private {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Private({:?})", self.listener)
    }
}

/// Ends the process when the time for a stop is over. The thread that runs the program may be the one that
/// does not end, so this comes from another one and gets the last line for the log.
#[derive(Clone)]
pub struct CutOff(pub Arc<dyn Fn(&str) + Send + Sync>);

impl Default for CutOff {
    fn default() -> Self {
        CutOff(Arc::new(|_| {}))
    }
}

impl fmt::Debug for CutOff {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("CutOff")
    }
}

const STARTING: u8 = 0;
const SERVING: u8 = 1;
const STOPPING: u8 = 2;

/// What the machines share and the operator may count.
#[derive(Default)]
pub(crate) struct Watched {
    pub memory: Room,
    /// `None` without a log-in.
    pub logins: Option<Arc<Mutex<Logins>>>,
    pub post: Arc<Post>,
    /// The file of the database, if there is one that can be asked beside the program.
    pub database: Option<PathBuf>,
}

/// What was not finished when the time for a stop was over.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Cut {
    pub requests: usize,
    pub mails: usize,
}

pub(crate) struct Operations {
    operator: Arc<Operator>,
    pub numbers: Numbers,
    phase: AtomicU8,
    started: Instant,
    /// For each machine since when it works on something, in milliseconds after the start and one more, and
    /// `ASKS` if it may wait for another server meanwhile. The first one makes the changes.
    busy: [AtomicU64; WORKERS + 1],
    /// Machines beside the first one.
    readers: AtomicUsize,
    /// Requests that were handed in and whose answer is not sent yet.
    open: AtomicUsize,
    /// One for each connection, and one more.
    pub places: Arc<()>,
    queues: OnceLock<Queues>,
    /// Set when a stop begins, for what asks other servers and changes nothing here.
    pub asking_ends: Ends,
    watched: Watched,
    /// Whether the database answered, and when.
    answered: Mutex<Option<(Instant, bool)>>,
    /// Whether whoever stopped the server has the answer.
    told: AtomicBool,
}

struct Queues {
    changes: Arc<Queue<Task>>,
    reads: Option<Arc<Lanes<Task>>>,
}

/// Stands beside the time since when a machine works. No server runs long enough to need this bit for the time.
const ASKS: u64 = 1 << 63;

/// Marks a machine as being at work until it is dropped, also by a fault.
pub(crate) struct AtWork<'o>(&'o AtomicU64);

impl Drop for AtWork<'_> {
    fn drop(&mut self) {
        self.0.store(0, Ordering::SeqCst);
    }
}

/// One request from its handing in until its answer is sent.
pub(crate) struct Open(Arc<Operations>);

impl Drop for Open {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Waits until nothing is left, or until the time is over, and says what was left then. The look that ends the wait
/// decides: a moment later the machine can wake up to write a line about the stop, and with a second look that would
/// be something that was cut off.
pub(crate) fn finished(until: Instant, mut left: impl FnMut() -> Cut) -> Cut {
    loop {
        let cut = left();
        if cut == Cut::default() || Instant::now() >= until {
            return cut;
        }
        thread::sleep(PAUSE);
    }
}

impl Operations {
    pub fn new(program: &Program, operator: Arc<Operator>, watched: Watched) -> Operations {
        Operations {
            operator,
            numbers: Numbers::new(program),
            phase: AtomicU8::new(STARTING),
            started: Instant::now(),
            busy: Default::default(),
            readers: AtomicUsize::new(0),
            open: AtomicUsize::new(0),
            places: Arc::default(),
            queues: OnceLock::new(),
            asking_ends: Ends::default(),
            watched,
            answered: Mutex::default(),
            told: AtomicBool::new(false),
        }
    }

    pub fn operator(&self) -> &Operator {
        &self.operator
    }

    /// A name for the next request, if the form of the log has a place for it.
    pub fn id(&self) -> Option<Id> {
        (self.operator.log == LogFormat::Json).then(Id::new).flatten()
    }

    /// Notes where requests wait, and that visitors get answers from now on. Returns whether they do: somebody may
    /// have stopped the server while `main` was running.
    pub fn serve(
        &self,
        changes: &Arc<Queue<Task>>,
        reads: Option<&Arc<Lanes<Task>>>,
        readers: usize,
    ) -> bool {
        self.readers.store(readers, Ordering::SeqCst);
        // Before the phase, so that a stop either finds the queues or is noticed here.
        let queues = Queues { changes: changes.clone(), reads: reads.cloned() };
        let _ = self.queues.set(queues);
        self.phase.compare_exchange(STARTING, SERVING, Ordering::SeqCst, Ordering::SeqCst).is_ok()
    }

    pub fn stopping(&self) -> bool {
        self.phase.load(Ordering::SeqCst) == STOPPING
    }

    /// Counts a request as open. `None` if the server takes no more of them.
    pub fn enter(self: &Arc<Self>) -> Option<Open> {
        self.open.fetch_add(1, Ordering::SeqCst);
        // Counted first: a stop that does not see it has set the phase before, and is seen here.
        let open = Open(self.clone());
        (!self.stopping()).then_some(open)
    }

    /// Notes that a machine begins with something, which `asks` other servers and may wait long for them, or
    /// not. The first one has the number 0.
    pub fn work(&self, machine: usize, asks: bool) -> Option<AtWork<'_>> {
        let since = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(ASKS).min(ASKS - 2);
        let place = self.busy.get(machine)?;
        place.store((since + 1) | if asks { ASKS } else { 0 }, Ordering::SeqCst);
        Some(AtWork(place))
    }

    /// Since when a machine has been at work on one thing.
    fn working(&self, machine: usize) -> Option<Duration> {
        let since = (self.busy.get(machine)?.load(Ordering::SeqCst) & !ASKS).checked_sub(1)?;
        Some(self.started.elapsed().saturating_sub(Duration::from_millis(since)))
    }

    /// Whether what a machine works on may wait for another server.
    fn asks(&self, machine: usize) -> bool {
        self.busy.get(machine).is_some_and(|since| since.load(Ordering::SeqCst) & ASKS != 0)
    }

    /// Whether visitors get answers, or the part that keeps them from it. How much there is to do does not count,
    /// or else a crowd of visitors could make the server look broken and have it restarted.
    pub fn ready(&self) -> Result<(), &'static str> {
        match self.phase.load(Ordering::SeqCst) {
            STARTING => return Err("starting"),
            SERVING => {}
            _ => return Err("stopping"),
        }
        // What asks a slow server is not stuck, and has an end of its own. A visitor decides when somebody asks.
        let stuck =
            |machine: usize| !self.asks(machine) && self.working(machine).is_some_and(|time| time >= STUCK);
        if stuck(0) {
            return Err("changes");
        }
        let readers = self.readers.load(Ordering::SeqCst);
        // There is always one that asks nobody. If all of those are stuck, no page is answered.
        let mut pages = (1..=readers).filter(|m| !self.asks(*m)).peekable();
        if pages.peek().is_some() && pages.all(stuck) {
            return Err("pages");
        }
        if !self.database() {
            return Err("database");
        }
        Ok(())
    }

    fn database(&self) -> bool {
        let Some(path) = &self.watched.database else { return true };
        // Held while somebody asks, so that many questions at once are one.
        let mut answered = self.answered.lock().unwrap_or_else(PoisonError::into_inner);
        match *answered {
            Some((at, well)) if at.elapsed() < FRESH => well,
            _ => {
                let well = Db::answers(path);
                *answered = Some((Instant::now(), well));
                well
            }
        }
    }

    pub fn text(&self) -> String {
        let readers = self.readers.load(Ordering::SeqCst);
        let queues = self.queues.get();
        let sessions =
            self.watched.logins.as_ref().and_then(|l| l.lock().ok().map(|l| l.open_sessions(Instant::now())));
        let (pages, aside) = queues.and_then(|q| q.reads.as_ref()).map_or((0, 0), |q| q.len());
        self.numbers.text(&Now {
            up: self.started.elapsed(),
            ready: self.ready().is_ok(),
            memory: self.watched.memory.taken(),
            workers: readers.max(1),
            busy: (1..=readers).filter(|m| self.working(*m).is_some()).count(),
            changing: self.working(0).is_some(),
            changes_waiting: queues.map_or(0, |q| q.changes.len()),
            pages_waiting: pages,
            aside_waiting: aside,
            asking: (0..=readers).filter(|m| self.asks(*m)).count(),
            connections: Arc::strong_count(&self.places).saturating_sub(1),
            sessions,
            mail_waiting: self.watched.post.waiting(),
        })
    }

    /// Stops the server: takes no more requests, waits for those that run, and says what was cut off.
    /// `answer` tells whoever asked before the process ends, or gets `None` if somebody else is stopping the
    /// server already.
    pub fn stop(&self, answer: impl FnOnce(Option<Cut>)) {
        if self.phase.swap(STOPPING, Ordering::SeqCst) == STOPPING {
            return answer(None);
        }
        self.tell(Task::Stopping);
        self.end_asking();
        self.watched.post.hurry();
        let until = Instant::now() + self.operator.stop_within;
        // What `main` or a job does counts as one.
        let left = || Cut {
            requests: self.open.load(Ordering::SeqCst).max(usize::from(self.working(0).is_some())),
            mails: self.watched.post.waiting(),
        };
        let cut = finished(until, left);
        answer(Some(cut));
        self.told.store(true, Ordering::SeqCst);
        if cut != Cut::default() {
            let s = |n| if n == 1 { "" } else { "s" };
            let Cut { requests, mails } = cut;
            let requests = (requests > 0).then(|| {
                format!("; {requests} request{} did not end in time and got no answer", s(requests))
            });
            let mails = (mails > 0).then(|| format!("; {mails} mail{} not sent", s(mails)));
            let line = format!("stopped{}{}", requests.unwrap_or_default(), mails.unwrap_or_default());
            (self.operator.cut_off.0)(&self.operator.log.said(&line));
        }
        self.tell(Task::Stopped);
    }

    /// Waits until whoever stopped the server has the answer, for a server that has no row of the changes in which it
    /// would find the end of the stop. Without this, the process could be gone before the answer.
    pub fn last_word(&self) {
        let until = Instant::now() + self.operator.stop_within + LAST_WORD;
        while !self.told.load(Ordering::SeqCst) && Instant::now() < until {
            thread::sleep(PAUSE);
        }
    }

    /// What asks other servers changes nothing here, and could take longer than a stop waits. What waits for its
    /// turn is refused, and what waits for an answer goes on without one.
    fn end_asking(&self) {
        self.asking_ends.store(true, Ordering::SeqCst);
        let Some(reads) = self.queues.get().and_then(|q| q.reads.as_ref()) else { return };
        for task in reads.end_aside() {
            if let Task::Read(_, visitor) = task {
                reads.push(Task::Read(Err(ENDING), visitor));
            }
        }
    }

    /// Puts something into the row of the changes, if there is one already.
    pub fn tell(&self, task: Task) {
        if let Some(queues) = self.queues.get() {
            queues.changes.push(task);
        }
    }
}
