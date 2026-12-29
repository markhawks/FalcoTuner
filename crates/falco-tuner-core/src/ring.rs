//! Single-producer single-consumer ring of `f32`, lock-free and without
//! `unsafe`: samples are stored as atomic bit patterns. The producer side is
//! safe to use in an audio callback: no allocation, no lock, no syscall.
//! When the consumer falls behind, new samples are dropped and counted.
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

struct Inner {
    buf: Box<[AtomicU32]>,
    mask: usize,
    /// Total samples written (producer-owned).
    head: AtomicUsize,
    /// Total samples read (consumer-owned).
    tail: AtomicUsize,
    dropped: AtomicU64,
}

pub struct Producer(Arc<Inner>);
pub struct Consumer(Arc<Inner>);
/// Read-only view of the write position, for a third thread.
#[derive(Clone)]
pub struct Mark(Arc<Inner>);

impl Mark {
    /// Total samples written so far.
    pub fn written(&self) -> usize {
        self.0.head.load(Ordering::Acquire)
    }
}

/// Create a ring holding at least `capacity` samples (rounded up to a power
/// of two).
pub fn ring(capacity: usize) -> (Producer, Consumer) {
    let cap = capacity.max(2).next_power_of_two();
    let inner = Arc::new(Inner {
        buf: (0..cap).map(|_| AtomicU32::new(0)).collect(),
        mask: cap - 1,
        head: AtomicUsize::new(0),
        tail: AtomicUsize::new(0),
        dropped: AtomicU64::new(0),
    });
    (Producer(inner.clone()), Consumer(inner))
}

impl Producer {
    pub fn mark(&self) -> Mark {
        Mark(self.0.clone())
    }

    /// Write as many samples as fit; returns how many were written.
    pub fn push(&self, data: &[f32]) -> usize {
        let i = &self.0;
        let head = i.head.load(Ordering::Relaxed);
        let tail = i.tail.load(Ordering::Acquire);
        let free = i.buf.len() - head.wrapping_sub(tail);
        let n = data.len().min(free);
        for (k, &v) in data[..n].iter().enumerate() {
            i.buf[(head + k) & i.mask].store(v.to_bits(), Ordering::Relaxed);
        }
        i.head.store(head.wrapping_add(n), Ordering::Release);
        if n < data.len() {
            i.dropped
                .fetch_add((data.len() - n) as u64, Ordering::Relaxed);
        }
        n
    }
}

impl Consumer {
    /// Read up to `out.len()` samples; returns how many were read.
    pub fn pop(&self, out: &mut [f32]) -> usize {
        let i = &self.0;
        let tail = i.tail.load(Ordering::Relaxed);
        let head = i.head.load(Ordering::Acquire);
        let n = out.len().min(head.wrapping_sub(tail));
        for (k, o) in out[..n].iter_mut().enumerate() {
            *o = f32::from_bits(i.buf[(tail + k) & i.mask].load(Ordering::Relaxed));
        }
        i.tail.store(tail.wrapping_add(n), Ordering::Release);
        n
    }

    /// Throw away everything written so far.
    pub fn clear(&self) {
        let head = self.0.head.load(Ordering::Acquire);
        self.0.tail.store(head, Ordering::Release);
    }

    /// Skip everything written before position `mark` (see [`Mark::written`]).
    pub fn skip_to(&self, mark: usize) {
        let tail = self.0.tail.load(Ordering::Relaxed);
        if (mark.wrapping_sub(tail) as isize) > 0 {
            self.0.tail.store(mark, Ordering::Release);
        }
    }

    pub fn available(&self) -> usize {
        let i = &self.0;
        i.head
            .load(Ordering::Acquire)
            .wrapping_sub(i.tail.load(Ordering::Relaxed))
    }

    /// Samples the producer could not write because the ring was full.
    pub fn dropped(&self) -> u64 {
        self.0.dropped.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifo_wraps_and_counts_drops() {
        let (p, c) = ring(8);
        assert_eq!(p.push(&[1.0, 2.0, 3.0, 4.0, 5.0]), 5);
        let mut out = [0.0; 3];
        assert_eq!(c.pop(&mut out), 3);
        assert_eq!(out, [1.0, 2.0, 3.0]);
        assert_eq!(p.push(&[6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0]), 6);
        assert_eq!(c.dropped(), 1);
        let mut out = [0.0; 16];
        assert_eq!(c.pop(&mut out), 8);
        assert_eq!(&out[..8], &[4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0]);
        p.push(&[1.0; 4]);
        c.clear();
        assert_eq!(c.available(), 0);
        let m = p.mark();
        p.push(&[1.0; 2]);
        let at = m.written();
        p.push(&[2.0; 3]);
        c.skip_to(at);
        assert_eq!(c.available(), 3);
        c.skip_to(at - 1); // never backwards
        assert_eq!(c.available(), 3);
    }

    #[test]
    fn threads() {
        let (p, c) = ring(64);
        let t = std::thread::spawn(move || {
            let mut sent = 0u32;
            while sent < 10_000 {
                let v = sent as f32;
                if p.push(&[v]) == 1 {
                    sent += 1;
                }
            }
        });
        let mut want = 0u32;
        let mut buf = [0.0; 7];
        while want < 10_000 {
            let n = c.pop(&mut buf);
            for &v in &buf[..n] {
                assert_eq!(v, want as f32);
                want += 1;
            }
        }
        t.join().unwrap();
    }
}
