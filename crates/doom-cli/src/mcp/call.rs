//! Runs each call of a tool in a process of its own, for a limited time.

use super::scratch::Scratch;
use super::tools::Tool;
use crate::attached;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// How many calls run side by side, and how many may wait for that.
const AT_ONCE: usize = 4;
const WAITING: usize = 64;
/// How long the end of the server waits for calls that were stopped.
pub(super) const PATIENCE: Duration = Duration::from_secs(10);
/// Longest answer of a tool, in bytes.
const MOST: u64 = 16 * 1024 * 1024;

pub(super) enum Ended {
    Done(Value),
    /// Why there is no answer.
    Failed(String),
    Cancelled,
}

/// A call that has not ended.
#[derive(Default)]
struct Running {
    /// Nothing while it waits for its turn.
    child: Option<Child>,
    cancelled: bool,
}

#[derive(Default)]
struct Shared {
    running: Mutex<HashMap<String, Arc<Mutex<Running>>>>,
    /// How many processes there are.
    busy: Mutex<usize>,
    free: Condvar,
    /// Told whenever a call has ended.
    ended: Condvar,
    scratch: Scratch,
}

#[derive(Default)]
pub(super) struct Calls(Arc<Shared>);

/// A thread that was stopped leaves nothing half done here.
fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Calls {
    /// Calls a tool, and `answer` when it has ended.
    pub fn begin(
        &self,
        id: &Value,
        tool: &'static Tool,
        arguments: Value,
        answer: impl FnOnce(Ended) + Send + 'static,
    ) {
        let (key, shared) = (id.to_string(), Arc::clone(&self.0));
        let call = Arc::new(Mutex::new(Running::default()));
        {
            let mut running = held(&shared.running);
            if running.len() >= AT_ONCE + WAITING {
                return answer(Ended::Failed("too many calls at once; wait for the others".into()));
            }
            if running.contains_key(&key) {
                return answer(Ended::Failed("another call has this id and has not ended yet".into()));
            }
            running.insert(key.clone(), Arc::clone(&call));
        }
        std::thread::spawn(move || {
            {
                let mut busy = held(&shared.busy);
                while *busy >= AT_ONCE {
                    busy = shared.free.wait(busy).unwrap_or_else(PoisonError::into_inner);
                }
                *busy += 1;
            }
            let ended = run(&call, tool, &arguments, &shared.scratch);
            *held(&shared.busy) -= 1;
            shared.free.notify_one();
            held(&shared.running).remove(&key);
            shared.ended.notify_all();
            let cancelled = held(&call).cancelled;
            answer(if cancelled { Ended::Cancelled } else { ended });
        });
    }

    pub fn cancel(&self, id: &Value) {
        let call = held(&self.0.running).get(&id.to_string()).cloned();
        if let Some(call) = call {
            stop(&call, true);
        }
    }

    /// Stops all calls, waits until they have ended, and removes what they wrote. No other may begin meanwhile.
    pub fn end(&self) {
        let all: Vec<_> = held(&self.0.running).values().cloned().collect();
        all.iter().for_each(|call| stop(call, true));
        let running = held(&self.0.running);
        let waited = self.0.ended.wait_timeout_while(running, PATIENCE, |running| !running.is_empty());
        // The next server removes the folder if this takes longer.
        if waited.is_ok_and(|(running, _)| running.is_empty()) {
            self.0.scratch.end();
        }
    }
}

fn stop(call: &Mutex<Running>, cancelled: bool) {
    let mut call = held(call);
    call.cancelled |= cancelled;
    if let Some(child) = &mut call.child {
        let _ = child.kill();
    }
}

fn run(call: &Arc<Mutex<Running>>, tool: &'static Tool, arguments: &Value, scratch: &Scratch) -> Ended {
    // Tests write their files here, and a process that was stopped cannot tidy up.
    let folder = tool.writes_files.then(|| scratch.folder()).transpose();
    let ended = folder.and_then(|folder| {
        let ended = in_process(call, tool, arguments, folder.as_deref());
        folder.iter().for_each(|f| drop(std::fs::remove_dir_all(f)));
        ended
    });
    ended.unwrap_or_else(|e| Ended::Failed(format!("the tool could not run: {e}")))
}

fn in_process(
    call: &Arc<Mutex<Running>>,
    tool: &'static Tool,
    arguments: &Value,
    folder: Option<&Path>,
) -> io::Result<Ended> {
    let mut command = attached::doom()?;
    command.args(["mcp", "--call"]).stdout(Stdio::piped()).stderr(Stdio::null());
    // No tool needs a key or a secret.
    for (name, _) in std::env::vars_os() {
        if name.to_str().is_some_and(|n| n.starts_with("DOOM_SECRET_") || n == "DOOM_BUILD_KEY") {
            command.env_remove(name);
        }
    }
    for name in ["TMP", "TEMP", "TMPDIR"] {
        folder.map(|folder| command.env(name, folder));
    }
    let (mut to, mut from) = {
        let mut call = held(call);
        if call.cancelled {
            return Ok(Ended::Cancelled);
        }
        let mut child = command.spawn()?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        call.child = Some(child);
        pipes.ok_or_else(|| io::Error::other("no pipe"))?
    };
    // It stays open: the process ends by itself if this one is gone.
    let asked = writeln!(to, "{}", json!({ "tool": tool.name, "arguments": arguments }));
    let asked = asked.and_then(|()| to.flush());
    // The watch ends when `done` is dropped.
    let (done, waiting) = channel::<()>();
    let watched = Arc::clone(call);
    let watch = std::thread::spawn(move || {
        let late = waiting.recv_timeout(tool.time) == Err(RecvTimeoutError::Timeout);
        if late {
            stop(&watched, false);
        }
        late
    });
    let mut answer = Vec::new();
    let read = from.by_ref().take(MOST + 1).read_to_end(&mut answer);
    drop(done);
    let late = watch.join().unwrap_or(false);
    // Ends it if it still writes, and waits, so that it is not left behind.
    let mut call = held(call);
    if let Some(child) = &mut call.child {
        let _ = child.kill();
        child.wait()?;
    }
    if late {
        let seconds = tool.time.as_secs();
        return Ok(Ended::Failed(format!("this took longer than {seconds} seconds and was stopped")));
    }
    asked.and(read)?;
    if answer.len() as u64 > MOST {
        return Ok(Ended::Failed("the answer is too long".into()));
    }
    Ok(match serde_json::from_slice(&answer) {
        Ok(result) => Ended::Done(result),
        Err(_) => Ended::Failed("the tool stopped without an answer".into()),
    })
}
