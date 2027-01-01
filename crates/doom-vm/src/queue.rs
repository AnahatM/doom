//! Work that waits for a thread.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

/// Hands out each thing once, in the order in which they came. How many can wait is limited by whoever puts
/// them here: there are only so many connections.
pub(crate) struct Queue<T> {
    state: Mutex<State<T>>,
    changed: Condvar,
}

struct State<T> {
    waiting: VecDeque<T>,
    closed: bool,
}

/// What there is to do.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Next<T> {
    One(T),
    /// Nothing came until the time that was given.
    Late,
    Closed,
}

impl<T> Default for Queue<T> {
    fn default() -> Self {
        let state = State { waiting: VecDeque::new(), closed: false };
        Queue { state: Mutex::new(state), changed: Condvar::new() }
    }
}

impl<T> Queue<T> {
    fn state(&self) -> MutexGuard<'_, State<T>> {
        // Nothing here can stop half-way.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether somebody will take it. What comes after the end is dropped.
    pub fn push(&self, one: T) -> bool {
        let mut state = self.state();
        if state.closed {
            return false;
        }
        state.waiting.push_back(one);
        drop(state);
        self.changed.notify_one();
        true
    }

    /// Waits for the next one, at most until `end`.
    pub fn pop(&self, end: Option<Instant>) -> Next<T> {
        let mut state = self.state();
        loop {
            if state.closed {
                return Next::Closed;
            }
            if let Some(one) = state.waiting.pop_front() {
                return Next::One(one);
            }
            state = match end {
                None => self.changed.wait(state).unwrap_or_else(PoisonError::into_inner),
                Some(end) => {
                    let left = end.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Next::Late;
                    }
                    self.changed.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0
                }
            };
        }
    }

    /// How many wait.
    pub fn len(&self) -> usize {
        self.state().waiting.len()
    }

    pub fn closed(&self) -> bool {
        self.state().closed
    }

    /// Ends the work. What still waits is dropped.
    pub fn close(&self) {
        let mut state = self.state();
        state.closed = true;
        let rest = std::mem::take(&mut state.waiting);
        drop(state);
        self.changed.notify_all();
        drop(rest);
    }
}

/// What waits for the machines that read, in two rows: what is answered at once, and what asks other servers and
/// can take long. Of the machines, some are always left for the first row.
pub(crate) struct Lanes<T> {
    state: Mutex<Rows<T>>,
    changed: Condvar,
    /// How many may be busy with the second row at the same time, and how many may wait in it.
    most: usize,
    waiting: usize,
}

struct Rows<T> {
    first: VecDeque<T>,
    aside: VecDeque<T>,
    busy: usize,
    closed: bool,
}

/// A place of a machine that is busy with the second row. It is free again when this is dropped, however the work
/// ended.
pub(crate) struct Place<'q, T>(&'q Lanes<T>);

impl<T> Drop for Place<'_, T> {
    fn drop(&mut self) {
        self.0.state().busy -= 1;
        self.0.changed.notify_one();
    }
}

impl<T> Lanes<T> {
    /// For so many machines. Half of them at most are busy with the second row.
    pub fn new(machines: usize, waiting: usize) -> Lanes<T> {
        let rows = Rows { first: VecDeque::new(), aside: VecDeque::new(), busy: 0, closed: false };
        Lanes { state: Mutex::new(rows), changed: Condvar::new(), most: (machines / 2).max(1), waiting }
    }

    fn state(&self) -> MutexGuard<'_, Rows<T>> {
        // Nothing here can stop half-way.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether somebody will take it. What comes after the end is dropped.
    pub fn push(&self, one: T) -> bool {
        let mut state = self.state();
        if state.closed {
            return false;
        }
        state.first.push_back(one);
        drop(state);
        self.changed.notify_one();
        true
    }

    /// Puts it into the second row, or gives it back if too many wait there.
    pub fn push_aside(&self, one: T) -> Result<bool, T> {
        let mut state = self.state();
        if state.closed {
            return Ok(false);
        }
        if state.aside.len() >= self.waiting {
            return Err(one);
        }
        state.aside.push_back(one);
        drop(state);
        self.changed.notify_one();
        Ok(true)
    }

    /// How many wait, in the first row and in the second.
    pub fn len(&self) -> (usize, usize) {
        let state = self.state();
        (state.first.len(), state.aside.len())
    }

    /// Gives back what waits in the second row and has not begun.
    pub fn end_aside(&self) -> VecDeque<T> {
        std::mem::take(&mut self.state().aside)
    }

    /// Waits for the next one. `None` is the end.
    pub fn pop(&self) -> Option<(T, Option<Place<'_, T>>)> {
        let mut state = self.state();
        loop {
            if state.closed {
                return None;
            }
            // The second row goes first where it may, because the other half of the machines never takes from it.
            if state.busy < self.most {
                if let Some(one) = state.aside.pop_front() {
                    state.busy += 1;
                    return Some((one, Some(Place(self))));
                }
            }
            if let Some(one) = state.first.pop_front() {
                return Some((one, None));
            }
            state = self.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }

    pub fn closed(&self) -> bool {
        self.state().closed
    }

    /// Ends the work. What still waits is dropped.
    pub fn close(&self) {
        let mut state = self.state();
        state.closed = true;
        let rest = (std::mem::take(&mut state.first), std::mem::take(&mut state.aside));
        drop(state);
        self.changed.notify_all();
        drop(rest);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[test]
    fn each_is_handed_out_once_and_the_end_wakes_everybody() {
        let (queue, taken, sum) = (Queue::default(), AtomicUsize::new(0), AtomicUsize::new(0));
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    while let Next::One(n) = queue.pop(None) {
                        sum.fetch_add(n, Ordering::Relaxed);
                        taken.fetch_add(1, Ordering::Relaxed);
                    }
                });
            }
            for n in 1..=1_000 {
                assert!(queue.push(n));
            }
            while taken.load(Ordering::Relaxed) < 1_000 {
                std::thread::yield_now();
            }
            queue.close();
        });
        assert_eq!(sum.into_inner(), 500_500);
        assert!(!queue.push(1));
        assert_eq!(queue.pop(None), Next::Closed);
    }

    #[test]
    fn it_waits_no_longer_than_it_may() {
        let queue: Queue<u8> = Queue::default();
        let end = Instant::now() + Duration::from_millis(20);
        assert_eq!(queue.pop(Some(end)), Next::Late);
        assert!(Instant::now() >= end);
        queue.push(1);
        // What is there goes before a time that has passed.
        assert_eq!(queue.pop(Some(end)), Next::One(1));
    }

    #[test]
    fn half_of_the_machines_are_left_for_what_is_quick() {
        let lanes: Lanes<u8> = Lanes::new(4, 3);
        for n in 1..=3 {
            assert_eq!(lanes.push_aside(n), Ok(true));
        }
        // Too many wait.
        assert_eq!(lanes.push_aside(9), Err(9));
        assert!(lanes.push(10) && lanes.push(11));
        let (first, second) = (lanes.pop().unwrap(), lanes.pop().unwrap());
        assert_eq!((first.0, second.0), (1, 2));
        let quick = lanes.pop().unwrap();
        assert!(quick.0 == 10 && quick.1.is_none());
        assert_eq!(lanes.push_aside(4), Ok(true));
        // A place is free again however the work ends.
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _place = first.1;
            panic!("broken");
        }))
        .is_err());
        assert_eq!(lanes.pop().unwrap().0, 3);
        lanes.close();
        assert!(lanes.pop().is_none() && lanes.closed() && !lanes.push(1));
        assert_eq!(lanes.push_aside(1), Ok(false));
    }

    #[test]
    fn a_free_place_wakes_somebody() {
        let (lanes, taken) = (Lanes::new(2, 100), AtomicUsize::new(0));
        std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| {
                    while let Some((_, place)) = lanes.pop() {
                        std::thread::yield_now();
                        drop(place);
                        taken.fetch_add(1, Ordering::Relaxed);
                    }
                });
            }
            for n in 0..100 {
                assert_eq!(lanes.push_aside(n), Ok(true));
                assert!(lanes.push(n));
            }
            let end = Instant::now() + Duration::from_secs(20);
            while taken.load(Ordering::Relaxed) < 200 {
                assert!(Instant::now() < end, "{}", taken.load(Ordering::Relaxed));
                std::thread::yield_now();
            }
            lanes.close();
        });
    }
}
