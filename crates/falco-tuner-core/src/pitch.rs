//! Monophonic pitch detection (YIN), independent of GUI, PipeWire and
//! musical notions.
//!
//! The difference function is computed through an FFT cross-correlation, so
//! one analysis costs O(N log N) instead of O(W · τmax): with the bass range
//! (down to 27 Hz) and 48 kHz that is one 8192-point complex FFT pair instead
//! of about six million multiply-adds.
//!
//! Reference: A. de Cheveigné, H. Kawahara, "YIN, a fundamental frequency
//! estimator for speech and music", JASA 111(4), 2002.
use crate::fft::{Complex, Fft};

/// Detector parameters. Use [`DetectorConfig::bass`] / [`DetectorConfig::guitar`]
/// for the usual ranges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DetectorConfig {
    pub sample_rate: u32,
    /// Lowest fundamental searched, in Hz. Sets the window length.
    pub min_hz: f32,
    /// Highest fundamental searched, in Hz.
    pub max_hz: f32,
    /// YIN absolute threshold on the normalised difference.
    pub threshold: f64,
    /// Above this normalised difference the frame is called unpitched.
    pub max_aperiodicity: f64,
}

impl DetectorConfig {
    /// 4-string bass: D1 is 36.7 Hz; a little margin below for flat strings.
    pub fn bass(sample_rate: u32) -> Self {
        Self {
            sample_rate,
            min_hz: 28.0,
            max_hz: 520.0,
            threshold: 0.12,
            max_aperiodicity: 0.35,
        }
    }
    /// 6-string guitar: D2 is 73.4 Hz; up to the 24th fret of the high E.
    pub fn guitar(sample_rate: u32) -> Self {
        Self {
            sample_rate,
            min_hz: 60.0,
            max_hz: 1400.0,
            threshold: 0.12,
            max_aperiodicity: 0.35,
        }
    }
}

/// A pitched frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    /// Fundamental frequency in Hz.
    pub hz: f64,
    /// 1 − normalised difference at the chosen period: 1 is perfectly periodic.
    pub clarity: f64,
}

/// Result of one analysis frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Measure {
    /// Level below the gate: nothing was analysed.
    Silence {
        rms: f32,
    },
    /// Signal present but no reliable period (noise, chords, attack).
    Unpitched {
        rms: f32,
    },
    Pitched {
        rms: f32,
        estimate: Estimate,
    },
}

impl Measure {
    pub fn rms(&self) -> f32 {
        match *self {
            Measure::Silence { rms }
            | Measure::Unpitched { rms }
            | Measure::Pitched { rms, .. } => rms,
        }
    }
}

/// YIN detector with all buffers preallocated in [`Yin::new`].
pub struct Yin {
    cfg: DetectorConfig,
    tau_min: usize,
    tau_max: usize,
    window: usize,
    fft: Fft,
    z: Vec<Complex>,
    x: Vec<f64>,
    prefix: Vec<f64>,
    diff: Vec<f64>,
    cmnd: Vec<f64>,
    /// RMS below which a frame is [`Measure::Silence`] (linear, full scale 1).
    pub gate: f32,
}

impl Yin {
    pub fn new(cfg: DetectorConfig) -> Self {
        let sr = f64::from(cfg.sample_rate.max(1000));
        let tau_max = (sr / f64::from(cfg.min_hz)).ceil() as usize + 2;
        let tau_min = ((sr / f64::from(cfg.max_hz)).floor() as usize).max(2);
        // Two periods of the lowest note in the integration window.
        let window = 2 * tau_max;
        let total = window + tau_max + 2;
        let n = total.next_power_of_two();
        Self {
            cfg,
            tau_min,
            tau_max,
            window,
            fft: Fft::new(n),
            z: vec![Complex::default(); n],
            x: vec![0.0; total],
            prefix: vec![0.0; total + 1],
            diff: vec![0.0; tau_max + 2],
            cmnd: vec![1.0; tau_max + 2],
            gate: 0.0015, // about −56 dBFS
        }
    }

    pub fn config(&self) -> &DetectorConfig {
        &self.cfg
    }

    /// Samples one call to [`Yin::analyze`] needs: the most recent ones.
    pub fn frame_len(&self) -> usize {
        self.x.len()
    }

    /// Analyse the last [`Yin::frame_len`] samples of `frame` (shorter input
    /// is treated as silence).
    pub fn analyze(&mut self, frame: &[f32]) -> Measure {
        let total = self.x.len();
        if frame.len() < total {
            return Measure::Silence { rms: 0.0 };
        }
        let frame = &frame[frame.len() - total..];
        let mean = frame.iter().map(|&v| f64::from(v)).sum::<f64>() / total as f64;
        let mut energy = 0.0;
        for (d, &s) in self.x.iter_mut().zip(frame) {
            *d = f64::from(s) - mean;
            energy += *d * *d;
        }
        let rms = (energy / total as f64).sqrt() as f32;
        if rms < self.gate {
            return Measure::Silence { rms };
        }
        self.difference();
        self.normalise();
        match self.pick() {
            Some(estimate) => Measure::Pitched { rms, estimate },
            None => Measure::Unpitched { rms },
        }
    }

    /// d(τ) = Σ_{j<W} (x_j − x_{j+τ})², through one FFT pair.
    fn difference(&mut self) {
        let (w, total, n) = (self.window, self.x.len(), self.fft.len());
        // a = x[..W] in the real part, b = x[..total] in the imaginary part.
        for (j, z) in self.z.iter_mut().enumerate() {
            *z = Complex {
                re: if j < w { self.x[j] } else { 0.0 },
                im: if j < total { self.x[j] } else { 0.0 },
            };
        }
        self.fft.run(&mut self.z, false);
        // Separate A and B, then R = conj(A)·B, in place (pairs k, n−k).
        for k in 0..=n / 2 {
            let m = (n - k) % n;
            let (zk, zm) = (self.z[k], self.z[m]);
            let r = |zk: Complex, zm: Complex| {
                // A = (Zk + conj Zm)/2, B = (Zk − conj Zm)/(2i)
                let a = Complex {
                    re: (zk.re + zm.re) * 0.5,
                    im: (zk.im - zm.im) * 0.5,
                };
                let b = Complex {
                    re: (zk.im + zm.im) * 0.5,
                    im: -(zk.re - zm.re) * 0.5,
                };
                Complex {
                    re: a.re * b.re + a.im * b.im,
                    im: a.re * b.im - a.im * b.re,
                }
            };
            let rk = r(zk, zm);
            let rm = r(zm, zk);
            self.z[k] = rk;
            self.z[m] = rm;
        }
        self.fft.run(&mut self.z, true);
        let scale = 1.0 / n as f64;
        self.prefix[0] = 0.0;
        for j in 0..total {
            self.prefix[j + 1] = self.prefix[j] + self.x[j] * self.x[j];
        }
        let ea = self.prefix[w];
        for tau in 0..=self.tau_max {
            let eb = self.prefix[tau + w] - self.prefix[tau];
            self.diff[tau] = (ea + eb - 2.0 * self.z[tau].re * scale).max(0.0);
        }
    }

    /// Cumulative mean normalised difference d′(τ).
    fn normalise(&mut self) {
        self.cmnd[0] = 1.0;
        let mut sum = 0.0;
        for tau in 1..=self.tau_max {
            sum += self.diff[tau];
            self.cmnd[tau] = if sum > 0.0 {
                self.diff[tau] * tau as f64 / sum
            } else {
                1.0
            };
        }
    }

    /// Lowest point of the dip containing `tau`, walking downhill.
    fn valley(&self, mut tau: usize) -> usize {
        while tau < self.tau_max && self.cmnd[tau + 1] < self.cmnd[tau] {
            tau += 1;
        }
        while tau > self.tau_min && self.cmnd[tau - 1] < self.cmnd[tau] {
            tau -= 1;
        }
        tau
    }

    /// Deepest d′ in [lo, hi].
    fn deepest(&self, lo: usize, hi: usize) -> usize {
        let hi = hi.min(self.tau_max);
        (lo..=hi)
            .min_by(|&a, &b| self.cmnd[a].total_cmp(&self.cmnd[b]))
            .unwrap_or(lo)
    }

    fn pick(&self) -> Option<Estimate> {
        let th = self.cfg.threshold;
        let mut tau = match (self.tau_min..=self.tau_max).find(|&t| self.cmnd[t] < th) {
            Some(t) => self.valley(t),
            None => self.deepest(self.tau_min, self.tau_max),
        };
        if self.cmnd[tau] > self.cfg.max_aperiodicity {
            return None;
        }
        // Octave guard: a strong second harmonic makes a dip at half the true
        // period. If the dip at twice the chosen period is clearly deeper, the
        // fundamental is really there (bass E1/D1 with weak fundamental).
        while 2 * tau + 2 <= self.tau_max {
            let lo = (2 * tau * 97) / 100;
            let hi = (2 * tau * 103) / 100 + 1;
            let t2 = self.deepest(lo, hi);
            let (d1, d2) = (self.cmnd[tau], self.cmnd[t2]);
            if d1 > 0.025 && d2 < 0.6 * d1 {
                tau = t2;
            } else {
                break;
            }
        }
        if tau <= self.tau_min || tau >= self.tau_max {
            return None;
        }
        // Parabolic interpolation on the raw difference function.
        let (a, b, c) = (self.diff[tau - 1], self.diff[tau], self.diff[tau + 1]);
        let den = a - 2.0 * b + c;
        let shift = if den.abs() > f64::EPSILON {
            (0.5 * (a - c) / den).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let period = tau as f64 + shift;
        Some(Estimate {
            hz: f64::from(self.cfg.sample_rate) / period,
            clarity: (1.0 - self.cmnd[tau]).clamp(0.0, 1.0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth;

    fn cents(a: f64, b: f64) -> f64 {
        1200.0 * (a / b).log2()
    }

    fn detect(cfg: DetectorConfig, signal: &[f32]) -> Measure {
        let mut y = Yin::new(cfg);
        let n = y.frame_len();
        y.analyze(&signal[signal.len() - n..])
    }

    #[test]
    fn frame_sizes_match_the_spec_range() {
        // 4096–8192 samples suggested; one FFT size per instrument.
        let bass = Yin::new(DetectorConfig::bass(48_000));
        assert!(
            (4096..=8192).contains(&bass.frame_len()),
            "{}",
            bass.frame_len()
        );
        assert_eq!(bass.fft.len(), 8192);
        let gtr = Yin::new(DetectorConfig::guitar(48_000));
        assert!(gtr.frame_len() < 4096);
    }

    #[test]
    fn sines_within_two_cents_at_44k1_and_48k() {
        for sr in [44_100, 48_000] {
            for (cfg, freqs) in [
                (
                    DetectorConfig::bass(sr),
                    &[36.708, 41.203, 48.999, 55.0, 65.406, 73.416, 87.307, 97.999][..],
                ),
                (
                    DetectorConfig::guitar(sr),
                    &[
                        73.416, 82.407, 97.999, 110.0, 130.81, 146.83, 174.61, 196.0, 220.0,
                        246.94, 293.66, 329.63,
                    ][..],
                ),
            ] {
                for &f in freqs {
                    let s = synth::sine(f, sr, 0.3, 0.5);
                    let Measure::Pitched { estimate, .. } = detect(cfg, &s) else {
                        panic!("{f} Hz at {sr} not pitched");
                    };
                    let e = cents(estimate.hz, f);
                    assert!(e.abs() < 2.0, "{f} Hz at {sr}: {e:.3} cents");
                }
            }
        }
    }

    #[test]
    fn strong_second_harmonic_does_not_jump_an_octave() {
        for f in [36.708, 41.203] {
            // Fundamental present but weak: harmonic 2 four times louder.
            let s = synth::harmonics(f, 48_000, 0.5, &[0.2, 0.8, 0.35, 0.2, 0.1], 0.0);
            let Measure::Pitched { estimate, .. } = detect(DetectorConfig::bass(48_000), &s) else {
                panic!("not pitched");
            };
            assert!(
                cents(estimate.hz, f).abs() < 3.0,
                "{f}: got {}",
                estimate.hz
            );
        }
    }

    #[test]
    fn plucked_string_with_decay_and_inharmonicity() {
        let f = 41.203;
        let s = synth::pluck(f, 48_000, 1.0, 0.0002);
        // Analyse after the attack.
        let mut y = Yin::new(DetectorConfig::bass(48_000));
        let n = y.frame_len();
        let at = 24_000;
        let Measure::Pitched { estimate, .. } = y.analyze(&s[at - n..at]) else {
            panic!()
        };
        assert!(cents(estimate.hz, f).abs() < 3.0, "{}", estimate.hz);
    }

    #[test]
    fn silence_and_noise() {
        let quiet = vec![0.0001f32; 8192];
        assert!(matches!(
            detect(DetectorConfig::bass(48_000), &quiet),
            Measure::Silence { .. }
        ));
        let noise = synth::noise(8192, 0.3, 7);
        assert!(matches!(
            detect(DetectorConfig::bass(48_000), &noise),
            Measure::Unpitched { .. }
        ));
    }
}

#[cfg(test)]
mod bench {
    use super::*;
    use crate::synth;

    /// `cargo test --release -p falco-tuner-core analysis_cost -- --ignored --nocapture`
    #[test]
    #[ignore = "timing, run in release"]
    fn analysis_cost() {
        for (name, cfg) in [
            ("bass", DetectorConfig::bass(48_000)),
            ("guitar", DetectorConfig::guitar(48_000)),
        ] {
            let mut y = Yin::new(cfg);
            let s = synth::pluck(41.2, 48_000, 1.0, 0.0001);
            let frame = &s[10_000..10_000 + y.frame_len()];
            let n = 2000;
            let t = std::time::Instant::now();
            for _ in 0..n {
                std::hint::black_box(y.analyze(std::hint::black_box(frame)));
            }
            let per = t.elapsed().as_secs_f64() / f64::from(n);
            // One analysis per hop of 1024 samples at 48 kHz: 46.9 per second.
            println!(
                "{name}: frame {} samples, FFT {}, {:.1} µs per analysis, {:.2} % of one core at 46.9/s",
                y.frame_len(),
                y.fft.len(),
                per * 1e6,
                per * 46.875 * 100.0
            );
        }
    }
}
