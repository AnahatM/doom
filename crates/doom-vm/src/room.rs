//! A limit that several threads share.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// Counts what all of them have taken. Every copy counts together with the others.
#[derive(Debug, Clone, Default)]
pub(crate) struct Room {
    taken: Arc<AtomicUsize>,
    most: usize,
}

impl Room {
    pub fn new(most: usize) -> Room {
        Room { taken: Arc::default(), most }
    }

    /// Takes so many, or nothing if there is no room for all of them.
    pub fn take(&self, n: usize) -> bool {
        let mut taken = self.taken.load(Ordering::Relaxed);
        while let Some(all) = taken.checked_add(n).filter(|all| *all <= self.most) {
            match self.taken.compare_exchange_weak(taken, all, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => return true,
                Err(now) => taken = now,
            }
        }
        false
    }

    pub fn give_back(&self, n: usize) {
        self.taken.fetch_sub(n, Ordering::Relaxed);
    }

    pub fn taken(&self) -> usize {
        self.taken.load(Ordering::Relaxed)
    }
}
