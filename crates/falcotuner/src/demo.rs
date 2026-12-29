//! `--demo`: simulated plucked strings fed to the analyser in real time,
//! with the "peg" slowly brought to pitch. No PipeWire access.
use falco_tuner_core::{Feed, synth::Pluck};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const RATE: u32 = 48_000;
const BLOCK: usize = 128;

pub struct Demo {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Demo {
    /// Cycle through `notes` (MIDI), each plucked for 4 s, starting flat and
    /// tuned up to pitch in about 2.5 s.
    pub fn start(notes: Vec<i32>, feed: Arc<Feed>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let thread = std::thread::Builder::new()
            .name("falcotuner-demo".into())
            .spawn(move || run(&notes, &feed, &s))
            .expect("cannot start the demo thread");
        Self {
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for Demo {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(notes: &[i32], feed: &Feed, stop: &AtomicBool) {
    let mut voice = Pluck::new(RATE);
    let mut buf = [0.0f32; BLOCK];
    let start = Instant::now();
    let mut frames: u64 = 0;
    let per_note = 4 * RATE as u64;
    let mut current = usize::MAX;
    while !stop.load(Ordering::Acquire) {
        let which = ((frames / per_note) as usize) % notes.len().max(1);
        let t = (frames % per_note) as f64 / f64::from(RATE);
        if which != current {
            current = which;
            let hz = falco_tuner_core::music::midi_hz(notes.get(which).copied().unwrap_or(28));
            voice.detune_cents = -32.0;
            voice.trigger(hz, 0.5, 0.0001);
        }
        // Peg turned up: −32 → −1.2 cents (a hair flat, still green).
        voice.detune_cents = if t < 2.5 {
            -32.0 + 30.8 * (t / 2.5)
        } else {
            -1.2
        };
        voice.retune();
        voice.render(&mut buf);
        feed.push(&buf);
        frames += BLOCK as u64;
        // Real-time pacing.
        let due = start + Duration::from_secs_f64(frames as f64 / f64::from(RATE));
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
    }
}
