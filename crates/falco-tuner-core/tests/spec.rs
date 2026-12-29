//! Acceptance tests of FalcoTuner_SPEC.md §8 that need no hardware:
//! synthetic signal → detector → musical logic, frame by frame as the
//! analysis worker would run it (hop 1024 at 48 kHz).
use falco_tuner_core::music::{self, Instrument, Preset};
use falco_tuner_core::pitch::Yin;
use falco_tuner_core::{Reading, Tuner, detector_for, synth};
use std::time::{Duration, Instant};

/// Run `signal` through detector and tuner; return the last reading.
fn run(
    instrument: Instrument,
    preset: Preset,
    rate: u32,
    signal: &[f32],
    pin: Option<usize>,
) -> Reading {
    let mut yin = Yin::new(detector_for(instrument, rate));
    let mut tuner = Tuner::new(instrument, preset);
    tuner.set_input(true);
    tuner.pin(pin);
    let hop = (rate as usize / 47).next_power_of_two();
    let n = yin.frame_len();
    let t0 = Instant::now();
    let mut end = n;
    while end <= signal.len() {
        let m = yin.analyze(&signal[end - n..end]);
        tuner.feed(
            &m,
            t0 + Duration::from_secs_f64(end as f64 / f64::from(rate)),
        );
        end += hop;
    }
    *tuner.reading()
}

fn detuned(midi: i32, cents: f64) -> f64 {
    music::midi_hz(midi) * 2f64.powf(cents / 1200.0)
}

#[test]
fn every_string_of_every_preset_at_44k1_and_48k() {
    for rate in [44_100, 48_000] {
        for instrument in Instrument::ALL {
            for preset in [Preset::EStandard, Preset::DropD, Preset::DStandard] {
                for (i, &m) in music::strings(instrument, preset).iter().enumerate() {
                    let s = synth::sine(music::midi_hz(m), rate, 0.6, 0.3);
                    let r = run(instrument, preset, rate, &s, None);
                    let note = r.note.expect("a note");
                    assert_eq!(
                        note.midi, m,
                        "{instrument:?} {preset:?} string {i} at {rate}"
                    );
                    assert_eq!(r.string, Some(i));
                    let c = r.cents.unwrap();
                    assert!(c.abs() < 2.0, "{} at {rate}: {c:.3} cents", note.label());
                    assert!(r.locked, "{} should be green", note.label());
                }
            }
        }
    }
}

#[test]
fn plucked_bass_d1_and_e1_with_strong_second_harmonic() {
    // synth::pluck has the second partial louder than the fundamental.
    for (m, preset) in [(26, Preset::DropD), (28, Preset::EStandard)] {
        let s = synth::pluck(music::midi_hz(m), 48_000, 2.0, 0.0002);
        let r = run(Instrument::Bass, preset, 48_000, &s, None);
        assert_eq!(r.note.unwrap().midi, m, "no persistent octave jump");
        assert!(r.cents.unwrap().abs() < 3.0);
    }
}

#[test]
fn minus_twenty_zero_plus_twenty_cents() {
    for (c, green) in [(-20.0, false), (0.0, true), (20.0, false)] {
        for (instrument, m) in [(Instrument::Bass, 28), (Instrument::Guitar, 59)] {
            let s = synth::pluck(detuned(m, c), 48_000, 1.5, 0.0001);
            let r = run(instrument, Preset::EStandard, 48_000, &s, None);
            let got = r.cents.unwrap();
            assert!((got - c).abs() < 2.5, "{instrument:?} {c}: {got:.2}");
            assert_eq!(got < -5.0, c < 0.0, "sign");
            assert_eq!(r.locked, green, "{instrument:?} {c}");
        }
    }
}

#[test]
fn same_d1_on_drop_d_and_d_standard() {
    let s = synth::pluck(music::midi_hz(26), 48_000, 1.5, 0.0001);
    for (preset, third) in [(Preset::DropD, 33), (Preset::DStandard, 31)] {
        let r = run(Instrument::Bass, preset, 48_000, &s, None);
        assert_eq!(r.string, Some(0), "fourth string");
        assert_eq!(music::string_number(Instrument::Bass, 0), 4);
        assert_eq!(music::strings(Instrument::Bass, preset)[1], third);
    }
}

#[test]
fn chromatic_nearest_note_and_pinned_string() {
    let s = synth::sine(detuned(61, 12.0), 48_000, 0.6, 0.3); // C#4 +12
    let r = run(Instrument::Guitar, Preset::Chromatic, 48_000, &s, None);
    assert_eq!(r.note.unwrap().label(), "C#4");
    assert!((r.cents.unwrap() - 12.0).abs() < 2.0);
    // A2 played with the low E pinned: reference kept, real value shown.
    let s = synth::sine(music::midi_hz(45), 48_000, 0.6, 0.3);
    let r = run(Instrument::Guitar, Preset::EStandard, 48_000, &s, Some(0));
    assert_eq!(r.note.unwrap().label(), "E2");
    assert!((r.cents.unwrap() - 500.0).abs() < 2.0);
}

#[test]
fn silence_and_noise_leave_no_note() {
    let mut s = synth::pluck(music::midi_hz(28), 48_000, 1.0, 0.0001);
    s.extend(std::iter::repeat_n(0.0, 48_000));
    let r = run(Instrument::Bass, Preset::EStandard, 48_000, &s, None);
    assert!(r.note.is_none() && !r.locked, "{r:?}");
    let n = synth::noise(96_000, 0.2, 3);
    let r = run(Instrument::Bass, Preset::EStandard, 48_000, &n, None);
    assert!(r.note.is_none() && !r.locked, "{r:?}");
}
