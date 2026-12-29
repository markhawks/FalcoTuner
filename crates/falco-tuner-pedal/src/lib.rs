//! Falco Tuner as a virtual pedal ([`falco_pedal::Pedal`]).
//!
//! The pedal is split in two halves:
//!
//! - [`TunerPedal`] lives on the host's audio thread. It takes the clean
//!   send ([`Tap::CleanSend`]), copies samples to the analysis ring only
//!   while engaged, and asks the host to mute the chain output while
//!   engaged. It never changes the audio itself.
//! - [`TunerView`] lives on the GUI thread: it owns the analysis worker and
//!   the musical logic and produces the [`Reading`] for the shared display.
//!
//! | Event            | Analysis              | Chain output                 |
//! |------------------|-----------------------|------------------------------|
//! | Inserted         | stopped               | unchanged                    |
//! | First press      | running on clean send | host ramps to zero           |
//! | Second press     | stopped               | host ramps back              |
//! | Removed          | released              | only the Tuner mute dropped  |
use falco_pedal::{HostRequests, Pedal, PedalInfo, PedalKind, Tap};
use falco_tuner_core::{
    Analyzer, AnalyzerConfig, Feed, Instrument, Preset, Reading, Tuner, detector_for,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Instant;

pub const INFO: PedalInfo = PedalInfo {
    id: "falco.tuner",
    name: "Falco Tuner",
    kind: PedalKind::Utility,
};

/// State shared between the two halves (atomics only).
#[derive(Default)]
struct Shared {
    engaged: AtomicBool,
    rate: AtomicU32,
}

/// Audio-thread half.
pub struct TunerPedal {
    feed: Feed,
    shared: Arc<Shared>,
    on: bool,
}

/// GUI-thread half.
pub struct TunerView {
    analyzer: Analyzer,
    shared: Arc<Shared>,
    tuner: Tuner,
    was_engaged: bool,
    rate: u32,
}

/// Create a tuner pedal and its view. `rate` is a first guess, corrected by
/// the host's [`Pedal::prepare`].
pub fn tuner_pedal(instrument: Instrument, preset: Preset, rate: u32) -> (TunerPedal, TunerView) {
    let (analyzer, feed) = Analyzer::spawn(AnalyzerConfig::new(detector_for(instrument, rate)));
    let shared = Arc::new(Shared::default());
    shared.rate.store(rate, Ordering::Relaxed);
    let mut tuner = Tuner::new(instrument, preset);
    tuner.set_input(false);
    (
        TunerPedal {
            feed,
            shared: shared.clone(),
            on: false,
        },
        TunerView {
            analyzer,
            shared,
            tuner,
            was_engaged: false,
            rate,
        },
    )
}

impl Pedal for TunerPedal {
    fn info(&self) -> PedalInfo {
        INFO
    }
    fn tap(&self) -> Tap {
        Tap::CleanSend
    }
    fn prepare(&mut self, sample_rate: u32, _max_block: usize) {
        self.shared.rate.store(sample_rate, Ordering::Relaxed);
    }
    fn process(&mut self, buf: &mut [f32]) {
        if self.on {
            self.feed.push(buf);
        }
    }
    fn engaged(&self) -> bool {
        self.on
    }
    fn set_engaged(&mut self, on: bool) {
        self.on = on;
        self.shared.engaged.store(on, Ordering::Release);
    }
    fn requests(&self) -> HostRequests {
        HostRequests {
            mute_chain: self.on,
        }
    }
}

impl TunerView {
    /// Pedal state as last published by the audio thread.
    pub fn engaged(&self) -> bool {
        self.shared.engaged.load(Ordering::Acquire)
    }

    pub fn tuner(&self) -> &Tuner {
        &self.tuner
    }

    pub fn configure(&mut self, instrument: Instrument, preset: Preset) {
        let old = self.tuner.instrument();
        self.tuner.configure(instrument, preset);
        if old != instrument {
            self.analyzer
                .reconfigure(AnalyzerConfig::new(detector_for(instrument, self.rate)));
        }
    }

    pub fn pin(&mut self, string: Option<usize>) {
        self.tuner.pin(string);
    }

    /// Poll from the GUI (each frame): returns the reading to display.
    /// In bypass the reading is empty: nothing is analysed.
    pub fn update(&mut self, now: Instant) -> Reading {
        let rate = self.shared.rate.load(Ordering::Relaxed);
        if rate != self.rate && rate > 0 {
            self.rate = rate;
            self.analyzer.reconfigure(AnalyzerConfig::new(detector_for(
                self.tuner.instrument(),
                rate,
            )));
        }
        let engaged = self.engaged();
        if engaged != self.was_engaged {
            self.was_engaged = engaged;
            // Each TUNE session starts clean.
            self.analyzer.reset();
            self.tuner.set_input(engaged);
        }
        for f in self.analyzer.drain() {
            self.tuner.feed(&f.measure, f.at);
        }
        self.tuner.tick(now);
        *self.tuner.reading()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use falco_pedal::Chain;
    use falco_tuner_core::{Status, synth};
    use std::time::Duration;

    #[test]
    fn engage_measures_clean_signal_and_mutes_chain() {
        let (pedal, mut view) = tuner_pedal(Instrument::Bass, Preset::DropD, 48_000);
        let mut chain = Chain::new(48_000, 128);
        let slot = chain.push(Box::new(pedal));
        assert_eq!(view.update(Instant::now()).status, Status::NoInput);
        assert!(!chain.mute_requested());

        let signal = synth::pluck(36.708, 48_000, 2.0, 0.0001);
        chain.toggle(slot);
        assert!(chain.mute_requested());
        let mut found = None;
        for block in signal.chunks(128) {
            let mut b = block.to_vec();
            chain.process(&mut b);
            let r = view.update(Instant::now());
            if r.locked {
                found = Some(r);
                break;
            }
            // Roughly real time, so the worker keeps up.
            std::thread::sleep(Duration::from_micros(600));
        }
        let r = found.expect("no stable reading");
        assert_eq!(r.note.unwrap().label(), "D1");
        assert_eq!(r.string, Some(0));
        // Chain output silent after the ramp, clean send untouched.
        let mut b = vec![0.3; 128];
        chain.process(&mut b);
        assert!(b.iter().all(|&x| x == 0.0));
        // Second press: analysis stops and the reading is cleared.
        chain.toggle(slot);
        assert!(!chain.mute_requested());
        let r = view.update(Instant::now());
        assert_eq!(r.status, Status::NoInput);
        assert!(r.note.is_none());
    }
}
