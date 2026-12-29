//! Reproducible test signals: used by the tests, by `falcotuner --demo` and
//! by the pedal test host. Not part of the detection path.
use std::f64::consts::TAU;

pub fn sine(hz: f64, rate: u32, seconds: f64, amp: f32) -> Vec<f32> {
    harmonics(hz, rate, seconds, &[f64::from(amp)], 0.0)
}

/// Sum of harmonics `k·hz` with amplitudes `amps[k-1]`; `inharm` is the
/// string inharmonicity coefficient B (partial k at k·hz·√(1+B·k²)).
pub fn harmonics(hz: f64, rate: u32, seconds: f64, amps: &[f64], inharm: f64) -> Vec<f32> {
    let n = (seconds * f64::from(rate)) as usize;
    let parts: Vec<(f64, f64)> = amps
        .iter()
        .enumerate()
        .map(|(i, &a)| {
            let k = (i + 1) as f64;
            (
                TAU * k * hz * (1.0 + inharm * k * k).sqrt() / f64::from(rate),
                a,
            )
        })
        .collect();
    (0..n)
        .map(|i| {
            parts
                .iter()
                .enumerate()
                .map(|(k, &(w, a))| a * (w * i as f64 + 0.37 * k as f64).sin())
                .sum::<f64>() as f32
        })
        .collect()
}

/// A plucked string: rich attack, upper partials dying first.
pub fn pluck(hz: f64, rate: u32, seconds: f64, inharm: f64) -> Vec<f32> {
    let mut s = Pluck::new(rate);
    s.trigger(hz, 0.6, inharm);
    let mut out = vec![0.0; (seconds * f64::from(rate)) as usize];
    s.render(&mut out);
    out
}

/// Deterministic white noise in [−amp, amp].
pub fn noise(n: usize, amp: f32, seed: u64) -> Vec<f32> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            ((x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0) * amp
        })
        .collect()
}

/// Real-time friendly plucked-string voice (no allocation after `new`).
/// Eight decaying partials with a strong second harmonic, like a bass
/// played near the bridge.
pub struct Pluck {
    rate: f64,
    phase: [f64; 8],
    step: [f64; 8],
    amp: [f64; 8],
    decay: [f64; 8],
    pub detune_cents: f64,
    base_hz: f64,
    inharm: f64,
}

impl Pluck {
    pub fn new(rate: u32) -> Self {
        Self {
            rate: f64::from(rate.max(1)),
            phase: [0.0; 8],
            step: [0.0; 8],
            amp: [0.0; 8],
            decay: [1.0; 8],
            detune_cents: 0.0,
            base_hz: 0.0,
            inharm: 0.0,
        }
    }

    pub fn trigger(&mut self, hz: f64, level: f64, inharm: f64) {
        self.base_hz = hz;
        self.inharm = inharm;
        const SPECTRUM: [f64; 8] = [0.45, 0.8, 0.45, 0.3, 0.2, 0.12, 0.08, 0.05];
        for k in 0..8 {
            let kk = (k + 1) as f64;
            // Partial k lasts about 4 s / k.
            let seconds = 4.0 / kk;
            self.decay[k] = (-1.0 / (seconds * self.rate)).exp();
            self.amp[k] = SPECTRUM[k] * level;
            self.phase[k] = 0.0;
        }
        self.retune();
    }

    /// Apply a new `detune_cents` to a ringing string.
    pub fn retune(&mut self) {
        let f = self.base_hz * 2f64.powf(self.detune_cents / 1200.0);
        for k in 0..8 {
            let kk = (k + 1) as f64;
            self.step[k] = TAU * kk * f * (1.0 + self.inharm * kk * kk).sqrt() / self.rate;
        }
    }

    pub fn render(&mut self, out: &mut [f32]) {
        for o in out.iter_mut() {
            let mut v = 0.0;
            for k in 0..8 {
                v += self.amp[k] * self.phase[k].sin();
                self.phase[k] = (self.phase[k] + self.step[k]) % TAU;
                self.amp[k] *= self.decay[k];
            }
            *o = v as f32;
        }
    }
}
