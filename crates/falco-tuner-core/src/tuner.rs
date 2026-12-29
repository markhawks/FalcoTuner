//! Musical logic over the detector output: chooses the target (nearest note,
//! nearest string or pinned string), computes the cents and stabilises the
//! reading (median, octave-jump guard, note hysteresis, green lock with
//! hysteresis, clearing after silence). Pure and deterministic: time comes
//! from the caller, so the tests drive it with synthetic instants.
use crate::music::{self, Instrument, Note, Preset};
use crate::pitch::Measure;
use std::time::{Duration, Instant};

/// Proposed values from the specification, to be tuned on real instruments.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// Green when within ±this many cents…
    pub lock_cents: f64,
    /// …for at least this long.
    pub lock_hold: Duration,
    /// Green is lost beyond ±this many cents.
    pub unlock_cents: f64,
    /// The last note is cleared after this long without a valid pitch.
    pub clear_after: Duration,
    /// Frames below this clarity count as unstable.
    pub min_clarity: f64,
    /// Consecutive consistent frames needed to accept a jump of more than
    /// a semitone (octave errors, string change).
    pub jump_frames: u32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            lock_cents: 3.0,
            lock_hold: Duration::from_millis(100),
            unlock_cents: 5.0,
            clear_after: Duration::from_millis(350),
            min_clarity: 0.75,
            jump_frames: 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// No source selected, or the source is disconnected.
    NoInput,
    /// Source connected, level below the gate.
    Silence,
    /// Signal present but no reliable pitch.
    Unstable,
    /// A valid pitch.
    Pitched,
}

/// What the display shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub status: Status,
    /// Target note: nearest note (Chromatic) or the string's note.
    pub note: Option<Note>,
    /// Index of the target string in the preset (lowest = 0).
    pub string: Option<usize>,
    /// Stabilised detected frequency.
    pub hz: Option<f64>,
    /// Real deviation from the target, not clamped to the ±50 scale.
    pub cents: Option<f64>,
    /// Stable within tolerance: green.
    pub locked: bool,
    /// The note is the last valid one, kept briefly during a dropout.
    pub held: bool,
    /// Input level of the last frame (linear RMS).
    pub level: f32,
}

impl Reading {
    pub const EMPTY: Reading = Reading {
        status: Status::NoInput,
        note: None,
        string: None,
        hz: None,
        cents: None,
        locked: false,
        held: false,
        level: 0.0,
    };
}

const HISTORY: usize = 5;

pub struct Tuner {
    params: Params,
    instrument: Instrument,
    preset: Preset,
    pinned: Option<usize>,
    input: bool,
    history: [f64; HISTORY],
    count: usize,
    next: usize,
    jump: Option<(f64, u32)>,
    since: Option<Instant>,
    last_valid: Option<Instant>,
    last_measure: Option<Instant>,
    reading: Reading,
}

impl Tuner {
    pub fn new(instrument: Instrument, preset: Preset) -> Self {
        Self {
            params: Params::default(),
            instrument,
            preset,
            pinned: None,
            input: false,
            history: [0.0; HISTORY],
            count: 0,
            next: 0,
            jump: None,
            since: None,
            last_valid: None,
            last_measure: None,
            reading: Reading::EMPTY,
        }
    }

    pub fn params(&self) -> &Params {
        &self.params
    }
    pub fn set_params(&mut self, p: Params) {
        self.params = p;
    }
    pub fn reading(&self) -> &Reading {
        &self.reading
    }
    pub fn instrument(&self) -> Instrument {
        self.instrument
    }
    pub fn preset(&self) -> Preset {
        self.preset
    }
    pub fn pinned(&self) -> Option<usize> {
        self.pinned
    }
    pub fn strings(&self) -> &'static [i32] {
        music::strings(self.instrument, self.preset)
    }

    /// Change instrument or preset: the reading starts over.
    pub fn configure(&mut self, instrument: Instrument, preset: Preset) {
        if (instrument, preset) != (self.instrument, self.preset) {
            self.instrument = instrument;
            self.preset = preset;
            self.pinned = None;
            self.reset();
        }
    }

    /// Fix a string as the reference (`None`: automatic recognition).
    /// Ignored in Chromatic and for indices outside the preset.
    pub fn pin(&mut self, string: Option<usize>) {
        let valid = string.filter(|&s| s < self.strings().len());
        if valid != self.pinned {
            self.pinned = valid;
            self.reading.locked = false;
            self.since = None;
            self.retarget();
        }
    }

    /// Source present or missing (selection, disconnection).
    pub fn set_input(&mut self, present: bool) {
        if present != self.input {
            self.input = present;
            self.reset();
        }
    }

    /// Forget samples-derived state (line change, configuration change).
    pub fn reset(&mut self) {
        self.count = 0;
        self.next = 0;
        self.jump = None;
        self.since = None;
        self.last_valid = None;
        self.last_measure = None;
        self.reading = Reading {
            status: if self.input {
                Status::Silence
            } else {
                Status::NoInput
            },
            ..Reading::EMPTY
        };
    }

    fn median(&self) -> f64 {
        let mut v = [0.0; HISTORY];
        let n = self.count;
        v[..n].copy_from_slice(&self.history[..n]);
        v[..n].sort_by(f64::total_cmp);
        if n % 2 == 1 {
            v[n / 2]
        } else {
            0.5 * (v[n / 2 - 1] + v[n / 2])
        }
    }

    fn clear_history(&mut self) {
        self.count = 0;
        self.next = 0;
    }

    /// Feed one analysis frame taken at `at`.
    pub fn feed(&mut self, m: &Measure, at: Instant) {
        if !self.input {
            return;
        }
        self.last_measure = Some(at);
        self.reading.level = m.rms();
        let estimate = match *m {
            Measure::Pitched { estimate, .. } if estimate.clarity >= self.params.min_clarity => {
                estimate
            }
            Measure::Silence { .. } => {
                self.clear_history();
                self.jump = None;
                self.lose(Status::Silence, at);
                return;
            }
            _ => {
                self.jump = None;
                self.lose(Status::Unstable, at);
                return;
            }
        };
        let m = music::hz_midi(estimate.hz);
        if self.count > 0 {
            let med = self.median();
            if (m - med).abs() > 1.0 {
                // A jump: accept it only when it repeats.
                let streak = match self.jump {
                    Some((c, n)) if (m - c).abs() < 0.5 => n + 1,
                    _ => 1,
                };
                self.jump = Some((m, streak));
                if streak < self.params.jump_frames {
                    return;
                }
                self.clear_history();
            }
        }
        self.jump = None;
        self.history[self.next] = m;
        self.next = (self.next + 1) % HISTORY;
        self.count = (self.count + 1).min(HISTORY);
        self.last_valid = Some(at);
        let hz = music::fmidi_hz(self.median());
        self.reading.status = Status::Pitched;
        self.reading.held = false;
        self.reading.hz = Some(hz);
        self.retarget();
        self.update_lock(at);
    }

    /// Advance time without a frame (no samples are arriving).
    pub fn tick(&mut self, now: Instant) {
        let clear = self.params.clear_after;
        let stale = self
            .last_measure
            .is_none_or(|t| now.saturating_duration_since(t) >= clear);
        if self.input && self.reading.status != Status::NoInput && stale {
            // Nothing arrives: as silence.
            self.clear_history();
            self.lose(Status::Silence, now);
        }
        self.tick_hold(now);
    }

    /// Valid pitch lost: no green, the note is held until `clear_after`.
    fn lose(&mut self, status: Status, now: Instant) {
        self.reading.status = status;
        self.reading.locked = false;
        self.since = None;
        if self.reading.note.is_some() {
            self.reading.held = true;
        }
        self.tick_hold(now);
    }

    fn tick_hold(&mut self, now: Instant) {
        if self.reading.held
            && self
                .last_valid
                .is_none_or(|t| now.saturating_duration_since(t) >= self.params.clear_after)
        {
            self.reading.note = None;
            self.reading.string = None;
            self.reading.hz = None;
            self.reading.cents = None;
            self.reading.held = false;
        }
    }

    /// Choose the target for the current frequency and compute the cents.
    fn retarget(&mut self) {
        let Some(hz) = self.reading.hz else { return };
        let m = music::hz_midi(hz);
        let old = self.reading.note;
        let strings = self.strings();
        let (note, string) = if strings.is_empty() {
            // Chromatic, with 10 cents of hysteresis around the boundary.
            let keep = old.filter(|n| (m - f64::from(n.midi)).abs() < 0.6);
            (keep.unwrap_or_else(|| Note::nearest(hz)), None)
        } else if let Some(p) = self.pinned {
            (Note::new(strings[p]), Some(p))
        } else {
            let dist = |i: usize| (m - f64::from(strings[i])).abs();
            let best = (0..strings.len())
                .min_by(|&a, &b| dist(a).total_cmp(&dist(b)))
                .unwrap_or(0);
            let s = match self.reading.string {
                Some(cur) if cur < strings.len() && dist(cur) < dist(best) + 0.3 => cur,
                _ => best,
            };
            (Note::new(strings[s]), Some(s))
        };
        if old != Some(note) {
            self.reading.locked = false;
            self.since = None;
        }
        self.reading.note = Some(note);
        self.reading.string = string;
        self.reading.cents = music::cents(hz, note.hz());
    }

    fn update_lock(&mut self, at: Instant) {
        let Some(c) = self.reading.cents.map(f64::abs) else {
            return;
        };
        if c <= self.params.lock_cents {
            let since = *self.since.get_or_insert(at);
            if at.saturating_duration_since(since) >= self.params.lock_hold {
                self.reading.locked = true;
            }
        } else if c > self.params.unlock_cents {
            self.reading.locked = false;
            self.since = None;
        } else if !self.reading.locked {
            self.since = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pitch::Estimate;

    const STEP: Duration = Duration::from_millis(21);

    fn pitched(hz: f64) -> Measure {
        Measure::Pitched {
            rms: 0.1,
            estimate: Estimate { hz, clarity: 0.95 },
        }
    }

    fn detuned(midi: i32, cents: f64) -> f64 {
        music::midi_hz(midi) * 2f64.powf(cents / 1200.0)
    }

    struct Run {
        t: Tuner,
        now: Instant,
    }

    impl Run {
        fn new(i: Instrument, p: Preset) -> Self {
            let mut t = Tuner::new(i, p);
            t.set_input(true);
            Self {
                t,
                now: Instant::now(),
            }
        }
        fn feed(&mut self, m: Measure, frames: usize) -> Reading {
            for _ in 0..frames {
                self.now += STEP;
                self.t.feed(&m, self.now);
            }
            *self.t.reading()
        }
    }

    #[test]
    fn direction_and_green_only_at_centre() {
        for (c, green) in [
            (-20.0, false),
            (0.0, true),
            (20.0, false),
            (2.5, true),
            (-4.0, false),
        ] {
            let mut r = Run::new(Instrument::Bass, Preset::EStandard);
            let got = r.feed(pitched(detuned(28, c)), 20);
            assert_eq!(got.note.unwrap().label(), "E1");
            assert_eq!(got.string, Some(0));
            let cents = got.cents.unwrap();
            assert!((cents - c).abs() < 0.01, "{c}: {cents}");
            assert_eq!(got.locked, green, "{c}");
        }
    }

    #[test]
    fn lock_needs_hold_time_and_has_hysteresis() {
        let mut r = Run::new(Instrument::Bass, Preset::EStandard);
        // 4 frames · 21 ms = 84 ms < 100 ms
        assert!(!r.feed(pitched(detuned(28, 1.0)), 4).locked);
        assert!(r.feed(pitched(detuned(28, 1.0)), 2).locked);
        // 4 cents: still green (exit beyond 5)
        assert!(r.feed(pitched(detuned(28, 4.0)), 6).locked);
        assert!(!r.feed(pitched(detuned(28, 6.0)), 6).locked);
    }

    #[test]
    fn same_d1_on_drop_d_and_d_standard() {
        for (preset, third) in [(Preset::DropD, "A1"), (Preset::DStandard, "G1")] {
            let mut r = Run::new(Instrument::Bass, preset);
            let got = r.feed(pitched(music::midi_hz(26)), 10);
            assert_eq!(got.string, Some(0));
            assert_eq!(got.note.unwrap().label(), "D1");
            assert_eq!(music::string_number(Instrument::Bass, 0), 4);
            let s = r.t.strings()[1];
            assert_eq!(Note::new(s).label(), third);
        }
    }

    #[test]
    fn chromatic_follows_nearest_and_pinned_keeps_reference() {
        let mut r = Run::new(Instrument::Guitar, Preset::Chromatic);
        let got = r.feed(pitched(detuned(61, 10.0)), 10);
        assert_eq!(got.note.unwrap().label(), "C#4");
        assert_eq!(got.string, None);
        let got = r.feed(pitched(music::midi_hz(63)), 10);
        assert_eq!(got.note.unwrap().label(), "D#4");

        let mut r = Run::new(Instrument::Guitar, Preset::EStandard);
        r.t.pin(Some(0)); // E2
        // A2 played: far beyond ±50 cents, reference kept.
        let got = r.feed(pitched(music::midi_hz(45)), 10);
        assert_eq!(got.note.unwrap().label(), "E2");
        assert!((got.cents.unwrap() - 500.0).abs() < 0.1);
        r.t.pin(None);
        let got = r.feed(pitched(music::midi_hz(45)), 2);
        assert_eq!(got.note.unwrap().label(), "A2");
    }

    #[test]
    fn chromatic_hysteresis_at_the_boundary() {
        let mut r = Run::new(Instrument::Guitar, Preset::Chromatic);
        r.feed(pitched(detuned(57, 45.0)), 10);
        // 55 cents above A3 is nearer A#3, but within the hysteresis band.
        let got = r.feed(pitched(detuned(57, 55.0)), 10);
        assert_eq!(got.note.unwrap().label(), "A3");
        assert!((got.cents.unwrap() - 55.0).abs() < 0.01);
    }

    #[test]
    fn octave_glitches_are_ignored() {
        let mut r = Run::new(Instrument::Bass, Preset::EStandard);
        r.feed(pitched(music::midi_hz(28)), 10);
        // Isolated octave-up frames do not move the reading.
        for _ in 0..5 {
            let got = r.feed(pitched(music::midi_hz(40)), 2);
            assert_eq!(got.note.unwrap().label(), "E1");
            r.feed(pitched(music::midi_hz(28)), 1);
        }
        // A real change (persistent) is accepted.
        let got = r.feed(pitched(music::midi_hz(33)), 4);
        assert_eq!(got.note.unwrap().label(), "A1");
    }

    #[test]
    fn silence_clears_green_at_once_and_note_after_a_while() {
        let mut r = Run::new(Instrument::Bass, Preset::EStandard);
        assert!(r.feed(pitched(music::midi_hz(28)), 10).locked);
        let got = r.feed(Measure::Silence { rms: 0.0 }, 1);
        assert!(!got.locked);
        assert!(got.held && got.note.is_some());
        assert_eq!(got.status, Status::Silence);
        let got = r.feed(Measure::Silence { rms: 0.0 }, 20);
        assert!(got.note.is_none() && got.cents.is_none() && !got.held);
        // Unstable is distinguished from silence.
        let got = r.feed(Measure::Unpitched { rms: 0.2 }, 1);
        assert_eq!(got.status, Status::Unstable);
    }

    #[test]
    fn no_frames_and_disconnection() {
        let mut r = Run::new(Instrument::Bass, Preset::EStandard);
        r.feed(pitched(music::midi_hz(28)), 10);
        r.t.tick(r.now + Duration::from_millis(100));
        assert!(r.t.reading().note.is_some());
        r.t.tick(r.now + Duration::from_millis(400));
        let got = *r.t.reading();
        assert!(got.note.is_none() && !got.locked);
        assert_eq!(got.status, Status::Silence);
        r.t.set_input(false);
        assert_eq!(r.t.reading().status, Status::NoInput);
        // Frames after the disconnection are ignored.
        r.feed(pitched(music::midi_hz(28)), 5);
        assert_eq!(r.t.reading().status, Status::NoInput);
    }

    #[test]
    fn configuration_change_resets() {
        let mut r = Run::new(Instrument::Bass, Preset::EStandard);
        r.feed(pitched(music::midi_hz(28)), 10);
        r.t.pin(Some(1));
        r.t.configure(Instrument::Guitar, Preset::EStandard);
        assert_eq!(r.t.pinned(), None);
        assert!(r.t.reading().note.is_none());
        r.t.pin(Some(9));
        assert_eq!(r.t.pinned(), None);
    }
}
