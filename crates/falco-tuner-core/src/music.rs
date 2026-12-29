//! Notes, instruments and tuning presets. Scientific pitch notation with
//! A4 = 440 Hz; MIDI numbers are used internally (A4 = 69, E1 = 28).

pub const A4_HZ: f64 = 440.0;

const NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// Frequency of a MIDI note.
pub fn midi_hz(midi: i32) -> f64 {
    A4_HZ * 2f64.powf(f64::from(midi - 69) / 12.0)
}

/// Frequency of a fractional MIDI number.
pub fn fmidi_hz(midi: f64) -> f64 {
    A4_HZ * 2f64.powf((midi - 69.0) / 12.0)
}

/// Fractional MIDI number of a frequency.
pub fn hz_midi(hz: f64) -> f64 {
    69.0 + 12.0 * (hz / A4_HZ).log2()
}

/// `1200 · log2(detected / target)`: negative is flat, positive sharp.
/// `None` for frequencies that are not positive and finite.
pub fn cents(detected: f64, target: f64) -> Option<f64> {
    (detected.is_finite() && target.is_finite() && detected > 0.0 && target > 0.0)
        .then(|| 1200.0 * (detected / target).log2())
}

/// A note name with its octave, from a MIDI number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    pub midi: i32,
}

impl Note {
    pub fn new(midi: i32) -> Self {
        Self { midi }
    }
    /// Nearest note to `hz`.
    pub fn nearest(hz: f64) -> Self {
        Self::new(hz_midi(hz).round() as i32)
    }
    /// Letter with accidental, e.g. `"F#"`.
    pub fn name(self) -> &'static str {
        NAMES[self.midi.rem_euclid(12) as usize]
    }
    /// Letter only, e.g. `'F'`.
    pub fn letter(self) -> &'static str {
        &self.name()[..1]
    }
    pub fn sharp(self) -> bool {
        self.name().len() > 1
    }
    pub fn octave(self) -> i32 {
        self.midi.div_euclid(12) - 1
    }
    pub fn hz(self) -> f64 {
        midi_hz(self.midi)
    }
    /// `"E1"`, `"F#3"`.
    pub fn label(self) -> String {
        format!("{}{}", self.name(), self.octave())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Instrument {
    Bass,
    Guitar,
}

impl Instrument {
    pub const ALL: [Instrument; 2] = [Instrument::Bass, Instrument::Guitar];
    pub fn key(self) -> &'static str {
        match self {
            Instrument::Bass => "bass",
            Instrument::Guitar => "guitar",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|i| i.key() == s.trim())
    }
    /// The label written vertically on the display.
    pub fn label(self) -> &'static str {
        match self {
            Instrument::Bass => "BASS",
            Instrument::Guitar => "GUITAR",
        }
    }
    pub fn other(self) -> Self {
        match self {
            Instrument::Bass => Instrument::Guitar,
            Instrument::Guitar => Instrument::Bass,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Preset {
    EStandard,
    DropD,
    DStandard,
    Chromatic,
}

impl Preset {
    /// Order of the selector.
    pub const ALL: [Preset; 4] = [
        Preset::EStandard,
        Preset::DropD,
        Preset::DStandard,
        Preset::Chromatic,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Preset::EStandard => "e-standard",
            Preset::DropD => "drop-d",
            Preset::DStandard => "d-standard",
            Preset::Chromatic => "chromatic",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.key() == s.trim())
    }
    pub fn label(self) -> &'static str {
        match self {
            Preset::EStandard => "E Standard",
            Preset::DropD => "Drop D",
            Preset::DStandard => "D Standard",
            Preset::Chromatic => "Chromatic",
        }
    }
    pub fn is_chromatic(self) -> bool {
        self == Preset::Chromatic
    }
}

/// Open strings from lowest to highest, as MIDI numbers. Empty for Chromatic.
pub fn strings(instrument: Instrument, preset: Preset) -> &'static [i32] {
    use Instrument::*;
    use Preset::*;
    match (instrument, preset) {
        // E1 A1 D2 G2
        (Bass, EStandard) => &[28, 33, 38, 43],
        // D1 A1 D2 G2
        (Bass, DropD) => &[26, 33, 38, 43],
        // D1 G1 C2 F2
        (Bass, DStandard) => &[26, 31, 36, 41],
        // E2 A2 D3 G3 B3 E4
        (Guitar, EStandard) => &[40, 45, 50, 55, 59, 64],
        // D2 A2 D3 G3 B3 E4
        (Guitar, DropD) => &[38, 45, 50, 55, 59, 64],
        // D2 G2 C3 F3 A3 D4
        (Guitar, DStandard) => &[38, 43, 48, 53, 57, 62],
        (_, Chromatic) => &[],
    }
}

/// Conventional string number: the lowest string is 4 on bass, 6 on guitar.
pub fn string_number(instrument: Instrument, index: usize) -> usize {
    let n = strings(instrument, Preset::EStandard).len();
    n - index
}

/// `"E1 A1 D2 G2"`: the sequence shown when a preset is chosen.
pub fn sequence(instrument: Instrument, preset: Preset) -> String {
    strings(instrument, preset)
        .iter()
        .map(|&m| Note::new(m).label())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_names_and_frequencies() {
        assert_eq!(Note::new(28).label(), "E1");
        assert!((Note::new(28).hz() - 41.2034).abs() < 1e-3);
        assert!((Note::new(26).hz() - 36.7081).abs() < 1e-3);
        assert_eq!(Note::new(69).label(), "A4");
        assert_eq!(Note::new(61).label(), "C#4");
        assert!(Note::new(61).sharp());
        assert_eq!(Note::new(61).letter(), "C");
        assert_eq!(Note::nearest(82.0).label(), "E2");
        assert_eq!(Note::new(-1).label(), "B-2");
    }

    #[test]
    fn spec_tables() {
        use Instrument::*;
        use Preset::*;
        assert_eq!(sequence(Bass, EStandard), "E1 A1 D2 G2");
        assert_eq!(sequence(Bass, DropD), "D1 A1 D2 G2");
        assert_eq!(sequence(Bass, DStandard), "D1 G1 C2 F2");
        assert_eq!(sequence(Guitar, EStandard), "E2 A2 D3 G3 B3 E4");
        assert_eq!(sequence(Guitar, DropD), "D2 A2 D3 G3 B3 E4");
        assert_eq!(sequence(Guitar, DStandard), "D2 G2 C3 F3 A3 D4");
        assert_eq!(string_number(Bass, 0), 4);
        assert_eq!(string_number(Guitar, 0), 6);
        assert_eq!(string_number(Guitar, 5), 1);
        for p in Preset::ALL {
            assert_eq!(Preset::from_key(p.key()), Some(p));
        }
    }

    #[test]
    fn cents_formula() {
        assert!((cents(440.0 * 2f64.powf(20.0 / 1200.0), 440.0).unwrap() - 20.0).abs() < 1e-9);
        assert!(cents(430.0, 440.0).unwrap() < 0.0);
        assert_eq!(cents(0.0, 440.0), None);
        assert_eq!(cents(f64::NAN, 440.0), None);
        // Real value kept beyond the ±50 scale.
        assert!((cents(880.0, 440.0).unwrap() - 1200.0).abs() < 1e-9);
    }
}
