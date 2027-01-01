//! What all machines of one run have in common. Each of them runs on a thread of its own, and nothing else
//! passes from one to the other.

use crate::doom::{doom, Res, FAULT};
use crate::files::Marks;
use crate::login::Logins;
use crate::operations::{Operations, Operator, Watched};
use crate::post::Post;
use crate::records::LogFormat;
use crate::room::Room;
use crate::sessions::Store;
use crate::wire::Ends;
use doom_code::{limits, Program};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard, Weak};
use std::time::Instant;

type Sink<'a> = Mutex<&'a mut (dyn Write + Send)>;

pub(crate) struct Shared<'a> {
    out: Sink<'a>,
    log: Sink<'a>,
    /// The limit for values is for the whole process.
    pub memory: Room,
    pub logins: Arc<Mutex<Logins>>,
    /// Where they are saved. Nobody waits for this while they hold the state itself.
    pub store: OnceLock<Mutex<Store>>,
    /// The mail that waits.
    pub post: Arc<Post>,
    /// The files that visitors are still taking.
    pub sending: Mutex<Vec<Weak<Vec<u8>>>>,
    /// Held by the one machine that works on a password of the program.
    pub password: Mutex<()>,
    /// Held while a file is read or written, so that nobody reads half of what another request writes.
    files: RwLock<()>,
    /// How far each large file was read. A visitor who reads on may come to another machine.
    pub marks: Marks,
    pub started: Instant,
    stopped: Ends,
    pub operations: Arc<Operations>,
}

/// Takes a lock. If a thread ended while it held it, nobody knows what it left behind, and nothing goes on.
pub(crate) fn held<T>(lock: &Mutex<T>) -> Res<MutexGuard<'_, T>> {
    lock.lock().map_err(|_| FAULT)
}

impl<'a> Shared<'a> {
    pub fn new(
        program: &Program,
        operator: Arc<Operator>,
        database: Option<PathBuf>,
        out: &'a mut (dyn Write + Send),
        log: &'a mut (dyn Write + Send),
    ) -> Self {
        let (memory, logins, post) = (Room::new(limits::HEAP), Arc::default(), Arc::default());
        let watched = Watched {
            memory: memory.clone(),
            logins: program.login.is_some().then(|| Arc::clone(&logins)),
            post: Arc::clone(&post),
            database,
        };
        let operations = Operations::new(program, operator, watched);
        Shared {
            out: Mutex::new(out),
            log: Mutex::new(log),
            memory,
            logins,
            store: OnceLock::new(),
            post,
            sending: Mutex::default(),
            password: Mutex::default(),
            files: RwLock::default(),
            marks: Marks::default(),
            started: Instant::now(),
            stopped: Ends::default(),
            operations: Arc::new(operations),
        }
    }

    /// Writes all of `text` to the output of the program before anybody else does.
    pub fn print(&self, text: &str) -> Res<()> {
        let mut out = held(&self.out)?;
        let written = out.write_all(text.as_bytes()).and_then(|()| out.flush());
        written.map_err(|_| doom("R050", "output could not be written"))
    }

    /// Writes whole lines for the operator. No line of another thread comes between them.
    pub fn log(&self, lines: &str) -> Res<()> {
        let mut log = held(&self.log)?;
        let written = log.write_all(lines.as_bytes()).and_then(|()| log.flush());
        written.map_err(|_| doom("R050", "the log could not be written"))
    }

    pub fn format(&self) -> LogFormat {
        self.operations.operator().log
    }

    /// Many can read files at the same time, and nobody changes one meanwhile.
    pub fn reading(&self) -> Res<RwLockReadGuard<'_, ()>> {
        self.files.read().map_err(|_| FAULT)
    }

    /// Nobody else reads or changes a file meanwhile.
    pub fn writing(&self) -> Res<RwLockWriteGuard<'_, ()>> {
        self.files.write().map_err(|_| FAULT)
    }

    /// The server ends, so that nothing long should begin any more.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        self.operations.asking_ends.store(true, Ordering::Relaxed);
    }

    /// The same for a connection that waits for somebody else. What only `asks` ends as soon as a stop begins, and
    /// everything else may finish.
    pub fn ends(&self, asks: bool) -> &Ends {
        if asks {
            &self.operations.asking_ends
        } else {
            &self.stopped
        }
    }

    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }
}
