//! The threads that connections run on. One that is done waits a while for the next connection, because to start a thread
//! takes longer than a short answer.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// Threads that wait at the same time, at most.
const IDLE: usize = 16;
/// How long one of them does.
const PATIENCE: Duration = Duration::from_secs(5);

struct State<T> {
    /// Never more than there are threads that wait, so that none of these has to wait for another one to end.
    given: VecDeque<T>,
    idle: usize,
}

pub(crate) struct Hands<T> {
    state: Mutex<State<T>>,
    more: Condvar,
    work: Box<dyn Fn(T) + Send + Sync>,
}

impl<T: Send + 'static> Hands<T> {
    pub fn new(work: impl Fn(T) + Send + Sync + 'static) -> Arc<Self> {
        let state = Mutex::new(State { given: VecDeque::new(), idle: 0 });
        Arc::new(Hands { state, more: Condvar::new(), work: Box::new(work) })
    }

    /// Works on it at once, on a thread that waits or on a new one. Without a thread, `task` is dropped.
    pub fn give(self: &Arc<Self>, task: T) {
        let mut state = self.state();
        if state.given.len() < state.idle {
            state.given.push_back(task);
            // Before the other thread wakes up, or it would wait for the lock at once.
            drop(state);
            self.more.notify_one();
            return;
        }
        drop(state);
        let hands = self.clone();
        // One that breaks down ends its thread and is not among those that wait.
        let _ = thread::Builder::new().spawn(move || {
            let mut next = Some(task);
            while let Some(task) = next {
                (hands.work)(task);
                next = hands.wait();
            }
        });
    }

    /// Nothing can break down while somebody holds it.
    fn state(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The next task for the thread that asks, or nothing if it shall end.
    fn wait(&self) -> Option<T> {
        let until = Instant::now() + PATIENCE;
        let mut state = self.state();
        if state.idle >= IDLE {
            return None;
        }
        state.idle += 1;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let task = state.given.pop_front();
            if task.is_some() || left.is_zero() {
                state.idle -= 1;
                return task;
            }
            state = self.more.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::mpsc;

    /// Each task says on which thread it ran, and ends when it is told to.
    type Task = (mpsc::Sender<thread::ThreadId>, mpsc::Receiver<()>);

    fn hands() -> Arc<Hands<Task>> {
        Hands::new(|(on, end): Task| {
            on.send(thread::current().id()).unwrap();
            let _ = end.recv();
        })
    }

    fn give(hands: &Arc<Hands<Task>>) -> (thread::ThreadId, mpsc::Sender<()>) {
        let ((on, ran), (end, ended)) = (mpsc::channel(), mpsc::channel());
        hands.give((on, ended));
        (ran.recv().unwrap(), end)
    }

    fn until_idle(hands: &Hands<Task>, threads: usize) {
        while hands.state().idle != threads {
            thread::yield_now();
        }
    }

    #[test]
    fn a_thread_is_used_again_and_nobody_waits_for_a_busy_one() {
        let hands = hands();
        let (first, end) = give(&hands);
        // The first one is busy, so these get threads of their own.
        let others: Vec<_> = (0..40).map(|_| give(&hands)).collect();
        let on: HashSet<_> = others.iter().map(|(on, _)| *on).chain([first]).collect();
        assert_eq!(on.len(), 41);
        drop(end);
        until_idle(&hands, 1);
        assert_eq!(give(&hands).0, first);
        drop(others);
        until_idle(&hands, IDLE);
        assert!(on.contains(&give(&hands).0));
    }

    #[test]
    fn one_that_breaks_down_takes_nothing_with_it() {
        let hands = Hands::new(|on: Option<mpsc::Sender<()>>| on.unwrap().send(()).unwrap());
        hands.give(None);
        let (on, ran) = mpsc::channel();
        hands.give(Some(on));
        ran.recv().unwrap();
        assert!(hands.state().idle <= 1);
    }

    #[test]
    fn only_so_many_threads_wait() {
        let hands = hands();
        let begun = Instant::now();
        hands.state().idle = IDLE;
        assert!(hands.wait().is_none() && begun.elapsed() < PATIENCE);
        assert_eq!(hands.state().idle, IDLE);
    }
}
