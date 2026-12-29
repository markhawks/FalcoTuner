//! Analysis worker: the audio side only copies samples into a lock-free
//! ring ([`Feed::push`]); a background thread keeps a sliding window and runs
//! the detector every `hop` samples. If the worker falls behind, it analyses
//! only the newest window (obsolete measures are skipped), and the output
//! queue keeps only the latest frames.
use crate::pitch::{DetectorConfig, Measure, Yin};
use crate::ring::{self, Consumer, Mark, Producer};
use std::collections::VecDeque;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnalyzerConfig {
    pub detector: DetectorConfig,
    /// Samples between analyses. 1024 at 48 kHz: one frame every 21 ms.
    pub hop: usize,
    /// RMS gate for silence (linear).
    pub gate: f32,
}

impl AnalyzerConfig {
    pub fn new(detector: DetectorConfig) -> Self {
        Self {
            hop: (detector.sample_rate as usize / 47)
                .next_power_of_two()
                .max(256),
            detector,
            gate: 0.0015,
        }
    }
}

/// A measure with the time it was computed and the generation it belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub measure: Measure,
    pub at: Instant,
}

const OUT_CAP: usize = 32;

struct Shared {
    quit: AtomicBool,
    /// Bumped by reset/reconfigure; frames of older generations are dropped.
    generation: AtomicU64,
    /// Ring write position at the last reset: older samples are skipped.
    reset_at: AtomicUsize,
    config: Mutex<AnalyzerConfig>,
    out: Mutex<VecDeque<(u64, Frame)>>,
    /// Analyses run (for diagnostics and tests).
    analyses: AtomicU64,
}

/// Producer side, owned by the audio callback.
pub struct Feed(Producer);

impl Feed {
    /// Real-time safe: copies what fits, drops the rest.
    #[inline]
    pub fn push(&self, samples: &[f32]) {
        self.0.push(samples);
    }
}

pub struct Analyzer {
    shared: Arc<Shared>,
    mark: Mark,
    thread: Option<JoinHandle<()>>,
}

impl Analyzer {
    /// Start the worker. The ring holds about 0.7 s at 48 kHz.
    pub fn spawn(config: AnalyzerConfig) -> (Analyzer, Feed) {
        let (producer, consumer) = ring::ring(32_768);
        let shared = Arc::new(Shared {
            quit: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            reset_at: AtomicUsize::new(0),
            config: Mutex::new(config),
            out: Mutex::new(VecDeque::with_capacity(OUT_CAP)),
            analyses: AtomicU64::new(0),
        });
        let s = shared.clone();
        let thread = std::thread::Builder::new()
            .name("falcotuner-analysis".into())
            .spawn(move || worker(&s, &consumer))
            .expect("cannot start the analysis thread");
        (
            Analyzer {
                shared,
                mark: producer.mark(),
                thread: Some(thread),
            },
            Feed(producer),
        )
    }

    /// Discard buffered samples and pending frames (line change).
    pub fn reset(&self) {
        self.shared
            .reset_at
            .store(self.mark.written(), Ordering::Release);
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
        lock(&self.shared.out).clear();
    }

    /// New detector settings (instrument range, sample rate); implies reset.
    pub fn reconfigure(&self, config: AnalyzerConfig) {
        *lock(&self.shared.config) = config;
        self.reset();
    }

    pub fn config(&self) -> AnalyzerConfig {
        *lock(&self.shared.config)
    }

    /// Frames computed since the last call, oldest first.
    pub fn drain(&self) -> Vec<Frame> {
        let generation = self.shared.generation.load(Ordering::Acquire);
        lock(&self.shared.out)
            .drain(..)
            .filter(|&(g, _)| g == generation)
            .map(|(_, f)| f)
            .collect()
    }

    pub fn analyses(&self) -> u64 {
        self.shared.analyses.load(Ordering::Relaxed)
    }
}

impl Drop for Analyzer {
    fn drop(&mut self) {
        self.shared.quit.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            let _ = t.join();
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn worker(shared: &Shared, input: &Consumer) {
    let mut generation = 0;
    let mut cfg = *lock(&shared.config);
    let mut yin = Yin::new(cfg.detector);
    let mut window = vec![0.0f32; yin.frame_len()];
    let mut filled = 0usize;
    let mut pending = 0usize;
    let mut chunk = vec![0.0f32; 4096];
    let mut idle = 0u32;
    while !shared.quit.load(Ordering::Acquire) {
        let g = shared.generation.load(Ordering::Acquire);
        if g != generation {
            generation = g;
            let new = *lock(&shared.config);
            if new.detector != cfg.detector {
                yin = Yin::new(new.detector);
                window = vec![0.0; yin.frame_len()];
            }
            cfg = new;
            yin.gate = cfg.gate;
            input.skip_to(shared.reset_at.load(Ordering::Acquire));
            filled = 0;
            pending = 0;
        }
        let n = input.pop(&mut chunk);
        if n == 0 {
            // Short sleeps while audio flows, longer ones when idle.
            idle = idle.saturating_add(1);
            let ms = if idle > 50 { 20 } else { 4 };
            std::thread::park_timeout(Duration::from_millis(ms));
            continue;
        }
        idle = 0;
        let len = window.len();
        let new = &chunk[..n];
        if n >= len {
            window.copy_from_slice(&new[n - len..]);
        } else {
            window.copy_within(n.., 0);
            window[len - n..].copy_from_slice(new);
        }
        filled = (filled + n).min(len);
        pending += n;
        if pending < cfg.hop || filled < len {
            continue;
        }
        // However many hops are pending, analyse only the newest window.
        pending = 0;
        let measure = yin.analyze(&window);
        shared.analyses.fetch_add(1, Ordering::Relaxed);
        let mut out = lock(&shared.out);
        if out.len() >= OUT_CAP {
            out.pop_front();
        }
        out.push_back((
            generation,
            Frame {
                measure,
                at: Instant::now(),
            },
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth;

    fn wait_for(a: &Analyzer, pred: impl Fn(&[Frame]) -> bool) -> Vec<Frame> {
        let mut all = vec![];
        for _ in 0..200 {
            all.extend(a.drain());
            if pred(&all) {
                return all;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("timeout: {} frames", all.len());
    }

    #[test]
    fn measures_a_fed_signal() {
        let cfg = AnalyzerConfig::new(DetectorConfig::bass(48_000));
        let (a, feed) = Analyzer::spawn(cfg);
        let s = synth::sine(41.203, 48_000, 0.4, 0.3);
        for block in s.chunks(128) {
            feed.push(block);
        }
        let frames = wait_for(&a, |f| {
            f.iter()
                .any(|f| matches!(f.measure, Measure::Pitched { .. }))
        });
        let Some(Measure::Pitched { estimate, .. }) = frames.last().map(|f| f.measure) else {
            panic!()
        };
        assert!((estimate.hz - 41.203).abs() < 0.05);
    }

    #[test]
    fn reset_discards_old_line() {
        let (a, feed) = Analyzer::spawn(AnalyzerConfig::new(DetectorConfig::guitar(48_000)));
        let s = synth::sine(110.0, 48_000, 0.3, 0.3);
        feed.push(&s);
        wait_for(&a, |f| !f.is_empty());
        a.reset();
        // A new line: only its frequency appears after the reset.
        let s = synth::sine(196.0, 48_000, 0.3, 0.3);
        feed.push(&s);
        let frames = wait_for(&a, |f| !f.is_empty());
        for f in frames {
            if let Measure::Pitched { estimate, .. } = f.measure {
                assert!((estimate.hz - 196.0).abs() < 1.0, "{}", estimate.hz);
            }
        }
    }
}
