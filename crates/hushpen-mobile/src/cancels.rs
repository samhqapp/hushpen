//! Ends a cleanup that waits: for memory, for a model, for an answer, or between two pieces.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// How soon a cancel is seen.
const POLL: Duration = Duration::from_millis(100);

/// Counts the cancels. Each cleanup compares the count with the one at its own start, so a cancel
/// ends only what already runs.
#[derive(Default)]
pub(crate) struct Cancels(AtomicUsize);

impl Cancels {
    pub(crate) const fn new() -> Self {
        Self(AtomicUsize::new(0))
    }

    pub(crate) fn cancel(&self) {
        self.0.fetch_add(1, Ordering::AcqRel);
    }

    /// Call it once, before the first piece of a text.
    pub(crate) fn watch(&self) -> Watch<'_> {
        Watch {
            count: &self.0,
            start: self.0.load(Ordering::Acquire),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Watch<'a> {
    count: &'a AtomicUsize,
    start: usize,
}

impl Watch<'_> {
    pub(crate) fn generation(&self) -> u64 {
        self.start as u64
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.count.load(Ordering::Acquire) != self.start
    }

    /// Asks `poll` with a short time to wait until it has an answer. `None` after `limit` or a cancel.
    pub(crate) fn wait<T>(
        &self,
        limit: Duration,
        mut poll: impl FnMut(Duration) -> Option<T>,
    ) -> Option<T> {
        let began = Instant::now();
        while !self.cancelled() && began.elapsed() < limit {
            let answer = poll(POLL.min(limit.saturating_sub(began.elapsed())));
            if answer.is_some() {
                return answer;
            }
        }
        None
    }
}
