//! Each stream recycles its own sample storage after the worker finishes reading it.

use crossbeam_queue::ArrayQueue;
use std::sync::Arc;

// Only idle buffers are bounded. A busy worker must never make capture wait or drop audio.
const SPARES: usize = 4;

pub(crate) struct Pool(Arc<ArrayQueue<Vec<f32>>>);

impl Pool {
    pub fn new() -> Self {
        Self(Arc::new(ArrayQueue::new(SPARES)))
    }

    pub fn take(&self) -> Packet {
        Packet {
            samples: self.0.pop().unwrap_or_default(),
            pool: Some(Arc::clone(&self.0)),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Packet {
    pub samples: Vec<f32>,
    pool: Option<Arc<ArrayQueue<Vec<f32>>>>,
}

impl From<Vec<f32>> for Packet {
    fn from(samples: Vec<f32>) -> Self {
        Self {
            samples,
            pool: None,
        }
    }
}

impl std::ops::Deref for Packet {
    type Target = [f32];

    fn deref(&self) -> &[f32] {
        &self.samples
    }
}

impl Drop for Packet {
    fn drop(&mut self) {
        if let Some(pool) = &self.pool {
            self.samples.clear();
            let _ = pool.push(std::mem::take(&mut self.samples));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuses_storage_without_overwriting_packets_still_in_flight() {
        let pool = Pool::new();
        let mut held = pool.take();
        held.samples.extend_from_slice(&[0.25, -0.25]);
        let mut first = pool.take();
        first.samples.resize(1920, 1.0);
        let ptr = first.as_ptr();
        drop(first);
        for _ in 0..1000 {
            let mut packet = pool.take();
            assert!(packet.is_empty());
            packet.samples.resize(1920, 0.0);
            assert_eq!(packet.as_ptr(), ptr);
        }
        assert_eq!(&*held, &[0.25, -0.25]);
        let burst: Vec<_> = (0..16).map(|_| pool.take()).collect();
        drop(burst);
        assert_eq!(pool.0.len(), SPARES);
    }
}
