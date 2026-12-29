//! Falco Tuner engine: pitch detection and musical logic.
//!
//! No dependency on GTK, PipeWire or the pedal host. Layers:
//!
//! - [`pitch`]: the detector (YIN). Mono samples and sample rate in,
//!   frequency, clarity and validity out. Knows nothing about notes.
//! - [`analyzer`]: runs the detector on a worker thread fed by a lock-free
//!   ring ([`ring`]), so the audio callback never waits for an analysis.
//! - [`music`]: notes, instruments, presets, cents.
//! - [`tuner`]: target choice and stabilisation of the displayed reading.
//! - [`synth`]: reproducible test signals (tests, demo, test host).
pub mod analyzer;
mod fft;
pub mod music;
pub mod pitch;
pub mod ring;
pub mod synth;
pub mod tuner;

pub use analyzer::{Analyzer, AnalyzerConfig, Feed, Frame};
pub use music::{Instrument, Note, Preset};
pub use pitch::{DetectorConfig, Estimate, Measure};
pub use tuner::{Reading, Status, Tuner};

/// Detector settings for an instrument at a sample rate.
pub fn detector_for(instrument: Instrument, sample_rate: u32) -> DetectorConfig {
    match instrument {
        Instrument::Bass => DetectorConfig::bass(sample_rate),
        Instrument::Guitar => DetectorConfig::guitar(sample_rate),
    }
}
