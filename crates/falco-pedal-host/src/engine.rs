//! Audio side of the test host: one instrument chain plus an independent
//! backing track, processed in blocks of 128 frames at 48 kHz (the
//! reference quantum).
//!
//! ```text
//! source ─► Chain[ Tuner (clean send) │ Test Drive │ Test Delay ] ─► chain out ─┐
//! (synth or                                    ▲                    ▲         ├─► mix
//!  PipeWire input)                     upstream tap         Tuner mute       │
//!                                      (pre-mute)           (5 ms ramp)      │
//! backing (independent, never muted by the pedal) ──────────────────────────┘
//! ```
use crate::testfx::{TestDelay, TestDrive};
use falco_pedal::Chain;
use falco_tuner_core::ring::Consumer;
use falco_tuner_core::synth::Pluck;
use falco_tuner_pedal::TunerPedal;
use std::f64::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

pub const RATE: u32 = 48_000;
pub const BLOCK: usize = 128;
pub const SLOT_TUNER: usize = 0;
pub const SLOT_DRIVE: usize = 1;
pub const SLOT_DELAY: usize = 2;
pub const SLOTS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    Synth,
    /// Samples from the PipeWire capture ring.
    Input,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    /// One footswitch press on a slot: one transition.
    Footswitch(usize),
    /// Insert into / remove from the board.
    Present(usize, bool),
    UserMute(bool),
    Fader(f32),
    /// Pluck a MIDI note on the synthetic string.
    Pluck(i32),
    Detune(f64),
    AutoPluck(bool),
    Source(Source),
    Backing(bool),
}

/// Peaks since the GUI last read them, and slot states (atomics only).
#[derive(Default)]
pub struct Meters {
    pub input: AtomicU32,
    pub upstream: AtomicU32,
    pub chain: AtomicU32,
    pub backing: AtomicU32,
    pub mix: AtomicU32,
    pub pedal_gain: AtomicU32,
    pub engaged: [AtomicBool; SLOTS],
    pub present: [AtomicBool; SLOTS],
    pub underruns: AtomicU64,
    pub blocks: AtomicU64,
}

impl Meters {
    /// Read and reset a peak.
    pub fn take(a: &AtomicU32) -> f32 {
        f32::from_bits(a.swap(0, Ordering::AcqRel))
    }
}

fn peak(buf: &[f32]) -> f32 {
    buf.iter().fold(0.0, |m, x| m.max(x.abs()))
}

fn store_peak(a: &AtomicU32, v: f32) {
    // Positive floats order like their bits.
    a.fetch_max(v.to_bits(), Ordering::AcqRel);
}

pub struct Engine {
    pub chain: Chain,
    voice: Pluck,
    note: i32,
    detune: f64,
    auto: bool,
    since: u64,
    source: Source,
    input: Option<Consumer>,
    backing_on: bool,
    phase: [f64; 3],
    lfo: f64,
    meters: Arc<Meters>,
    buf: Vec<f32>,
    back: Vec<f32>,
}

impl Engine {
    pub fn new(tuner: TunerPedal, input: Option<Consumer>, meters: Arc<Meters>) -> Self {
        let mut chain = Chain::new(RATE, BLOCK);
        chain.push(Box::new(tuner));
        chain.push(Box::new(TestDrive::new()));
        chain.push(Box::new(TestDelay::new()));
        let voice = Pluck::new(RATE);
        let mut e = Self {
            chain,
            voice,
            note: 28,
            detune: -12.0,
            auto: true,
            since: 0,
            source: Source::Synth,
            input,
            backing_on: true,
            phase: [0.0; 3],
            lfo: 0.0,
            meters,
            buf: vec![0.0; BLOCK],
            back: vec![0.0; BLOCK],
        };
        e.pluck();
        e.publish();
        e
    }

    fn publish(&self) {
        for (i, s) in self.chain.slots().iter().enumerate().take(SLOTS) {
            self.meters.engaged[i].store(s.present && s.pedal.engaged(), Ordering::Release);
            self.meters.present[i].store(s.present, Ordering::Release);
        }
        self.meters
            .pedal_gain
            .store(self.chain.output.mute_gain().to_bits(), Ordering::Release);
    }

    fn pluck(&mut self) {
        self.voice.detune_cents = self.detune;
        self.voice
            .trigger(falco_tuner_core::music::midi_hz(self.note), 0.5, 0.0001);
        self.voice.retune();
        self.since = 0;
    }

    pub fn command(&mut self, c: Cmd) {
        match c {
            Cmd::Footswitch(i) => self.chain.toggle(i),
            Cmd::Present(i, on) => self.chain.set_present(i, on),
            Cmd::UserMute(m) => self.chain.output.user_mute = m,
            Cmd::Fader(f) => self.chain.output.fader = f.clamp(0.0, 1.0),
            Cmd::Pluck(n) => {
                self.note = n;
                self.pluck();
            }
            Cmd::Detune(d) => {
                self.detune = d;
                self.voice.detune_cents = d;
                self.voice.retune();
            }
            Cmd::AutoPluck(a) => self.auto = a,
            Cmd::Source(s) => {
                self.source = s;
                if let Some(i) = &self.input {
                    i.clear();
                }
            }
            Cmd::Backing(b) => self.backing_on = b,
        }
        self.publish();
    }

    /// One block: `mix` receives chain output + backing. Real-time safe.
    pub fn block(&mut self, mix: &mut [f32]) {
        let n = mix.len().min(BLOCK);
        if self.source == Source::Synth && self.auto && self.since > u64::from(RATE) * 3 {
            self.pluck();
        }
        let buf = &mut self.buf[..n];
        match self.source {
            Source::Synth => {
                self.voice.render(buf);
                self.since += n as u64;
            }
            Source::Input => {
                let got = match &self.input {
                    Some(i) if i.available() >= n => i.pop(buf),
                    _ => 0,
                };
                if got < n {
                    buf[got..].fill(0.0);
                    self.meters.underruns.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        store_peak(&self.meters.input, peak(buf));
        self.chain.process(buf);
        store_peak(&self.meters.upstream, peak(self.chain.pre_mute()));
        store_peak(&self.meters.chain, peak(buf));
        // Backing: a soft A minor chord with a slow swell, never touched by
        // the pedal.
        let back = &mut self.back[..n];
        if self.backing_on {
            const HZ: [f64; 3] = [220.0, 261.63, 329.63];
            for x in back.iter_mut() {
                self.lfo = (self.lfo + TAU * 0.25 / f64::from(RATE)) % TAU;
                let g = 0.05 * (0.75 + 0.25 * self.lfo.sin());
                let mut v = 0.0;
                for (p, hz) in self.phase.iter_mut().zip(HZ) {
                    *p = (*p + TAU * hz / f64::from(RATE)) % TAU;
                    v += p.sin();
                }
                *x = (v * g) as f32;
            }
        } else {
            back.fill(0.0);
        }
        store_peak(&self.meters.backing, peak(back));
        for ((m, c), b) in mix.iter_mut().zip(buf.iter()).zip(back.iter()) {
            *m = c + b;
        }
        store_peak(&self.meters.mix, peak(&mix[..n]));
        self.meters
            .pedal_gain
            .store(self.chain.output.mute_gain().to_bits(), Ordering::Release);
        self.meters.blocks.fetch_add(1, Ordering::Relaxed);
    }
}

/// Run the engine in real time on its own thread until `stop`.
pub fn spawn(
    mut engine: Engine,
    commands: Receiver<Cmd>,
    stop: Arc<AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("falco-pedal-host-audio".into())
        .spawn(move || {
            let mut mix = [0.0f32; BLOCK];
            let start = Instant::now();
            let mut frames = 0u64;
            while !stop.load(Ordering::Acquire) {
                while let Ok(c) = commands.try_recv() {
                    engine.command(c);
                }
                engine.block(&mut mix);
                frames += BLOCK as u64;
                let due = start + Duration::from_secs_f64(frames as f64 / f64::from(RATE));
                match due.checked_duration_since(Instant::now()) {
                    Some(wait) => std::thread::sleep(wait),
                    // Far behind (suspended?): do not try to catch up.
                    None if Instant::now() - due > Duration::from_millis(200) => {
                        frames = (start.elapsed().as_secs_f64() * f64::from(RATE)) as u64;
                    }
                    None => {}
                }
            }
        })
        .expect("cannot start the audio thread")
}

#[cfg(test)]
mod tests {
    use super::*;
    use falco_tuner_core::{Instrument, Preset};

    fn engine() -> (Engine, falco_tuner_pedal::TunerView, Arc<Meters>) {
        let (pedal, view) =
            falco_tuner_pedal::tuner_pedal(Instrument::Bass, Preset::EStandard, RATE);
        let meters = Arc::new(Meters::default());
        (Engine::new(pedal, None, meters.clone()), view, meters)
    }

    fn run(e: &mut Engine, blocks: usize) -> Vec<f32> {
        let mut out = vec![];
        let mut mix = [0.0; BLOCK];
        for _ in 0..blocks {
            e.block(&mut mix);
            out.extend_from_slice(&mix);
        }
        out
    }

    #[test]
    fn tune_silences_only_the_chain_including_delay_tail() {
        let (mut e, _view, m) = engine();
        e.command(Cmd::Backing(false));
        e.command(Cmd::Footswitch(SLOT_DELAY));
        run(&mut e, 200);
        assert!(Meters::take(&m.chain) > 0.05);
        // Tuner on: after the 5 ms ramp the chain is silent, tail included,
        // while the upstream tap still carries the instrument.
        e.command(Cmd::Footswitch(SLOT_TUNER));
        run(&mut e, 2);
        Meters::take(&m.chain);
        Meters::take(&m.upstream);
        let out = run(&mut e, 100);
        assert!(out.iter().all(|&x| x == 0.0));
        assert!(Meters::take(&m.upstream) > 0.05);
        assert!(m.engaged[SLOT_TUNER].load(Ordering::Acquire));
    }

    #[test]
    fn backing_is_untouched_by_tune() {
        let (mut e, _view, m) = engine();
        e.command(Cmd::AutoPluck(false));
        e.command(Cmd::Present(SLOT_DRIVE, false));
        // Silence the instrument to compare the backing alone.
        e.command(Cmd::UserMute(true));
        run(&mut e, 10);
        let before = run(&mut e, 50);
        let (pedal, _v) = falco_tuner_pedal::tuner_pedal(Instrument::Bass, Preset::EStandard, RATE);
        let mut twin = Engine::new(pedal, None, Arc::new(Meters::default()));
        twin.command(Cmd::AutoPluck(false));
        twin.command(Cmd::Present(SLOT_DRIVE, false));
        twin.command(Cmd::UserMute(true));
        run(&mut twin, 10);
        twin.command(Cmd::Footswitch(SLOT_TUNER));
        let tuned = run(&mut twin, 50);
        assert_eq!(
            before, tuned,
            "the backing is identical with and without TUNE"
        );
        assert!(Meters::take(&m.backing) > 0.01);
    }

    #[test]
    fn bypass_is_transparent() {
        let (mut e, _view, _m) = engine();
        e.command(Cmd::Backing(false));
        e.command(Cmd::AutoPluck(false));
        // Same synth with and without the tuner slot present.
        let a = run(&mut e, 20);
        let (pedal, _v) = falco_tuner_pedal::tuner_pedal(Instrument::Bass, Preset::EStandard, RATE);
        let mut b = Engine::new(pedal, None, Arc::new(Meters::default()));
        b.command(Cmd::Backing(false));
        b.command(Cmd::AutoPluck(false));
        b.command(Cmd::Present(SLOT_TUNER, false));
        assert_eq!(a, run(&mut b, 20));
    }

    #[test]
    fn removal_during_tune_keeps_user_mute() {
        let (mut e, _view, _m) = engine();
        e.command(Cmd::Backing(false));
        e.command(Cmd::Footswitch(SLOT_TUNER));
        run(&mut e, 5);
        e.command(Cmd::UserMute(true));
        e.command(Cmd::Present(SLOT_TUNER, false));
        assert!(!e.chain.mute_requested());
        assert!(run(&mut e, 10).iter().all(|&x| x == 0.0));
        e.command(Cmd::UserMute(false));
        run(&mut e, 2);
        assert!(run(&mut e, 10).iter().any(|&x| x != 0.0));
    }
}
