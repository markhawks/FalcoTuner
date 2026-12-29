//! Contract between a Falco Studio virtual pedalboard (the host, future
//! Falco Effects) and its pedals. No GTK, no PipeWire, no allocation on the
//! audio path.
//!
//! - [`Pedal`]: what every pedal implements (Tuner today; Distortion,
//!   Overdrive, Chorus, Delay, Compressor later).
//! - [`Chain`]: one instrument chain: clean send, inline pedals in order,
//!   then the chain output stage ([`ChainOutput`]) before the common mix.
//! - [`GainRamp`], [`Footswitch`]: small building blocks shared by hosts.
//!
//! Signal convention: mono `f32` blocks, processed in place, at the rate
//! given to [`Pedal::prepare`]. Stereo pedals (chorus) will need an extended
//! I/O type; the trait is versioned by [`API_VERSION`].
mod chain;
mod ramp;

pub use chain::{Chain, ChainOutput, Slot};
pub use ramp::GainRamp;

/// Bumped on incompatible changes of [`Pedal`].
pub const API_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PedalKind {
    /// Measures or controls, does not colour the sound (tuner).
    Utility,
    /// Changes the sound (drive, modulation, time, dynamics).
    Effect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PedalInfo {
    /// Stable identifier, e.g. `"falco.tuner"`.
    pub id: &'static str,
    pub name: &'static str,
    pub kind: PedalKind,
}

/// Where the host feeds the pedal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tap {
    /// In chain order; the pedal's output continues down the chain.
    Inline,
    /// A copy of the clean chain input, taken before every effect. The
    /// pedal's output is discarded (analysis only).
    CleanSend,
}

/// What a pedal asks the host to do outside the pedal itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostRequests {
    /// Silence this chain at its output, after every effect and before the
    /// common mix, with the host's ramp. Separate from fader and user mute.
    pub mute_chain: bool,
}

/// A virtual pedal.
///
/// Real-time rules for [`Pedal::process`], [`Pedal::set_engaged`] and
/// [`Pedal::requests`]: no allocation, no blocking lock, no I/O, no logging.
/// Allocation belongs in [`Pedal::prepare`].
pub trait Pedal: Send {
    fn info(&self) -> PedalInfo;
    fn tap(&self) -> Tap {
        Tap::Inline
    }
    /// Called before processing and whenever rate or block size change.
    fn prepare(&mut self, sample_rate: u32, max_block: usize);
    /// Process one block in place. Called in bypass too: a bypassed pedal
    /// leaves `buf` untouched.
    fn process(&mut self, buf: &mut [f32]);
    fn engaged(&self) -> bool;
    fn set_engaged(&mut self, on: bool);
    fn requests(&self) -> HostRequests {
        HostRequests::default()
    }
    /// The pedal is taken off the board: stop work, drop requests.
    fn release(&mut self) {
        self.set_engaged(false);
    }
}

/// Footswitch edge detection: one transition per press, however long the
/// key or button is held (keyboard auto-repeat included).
#[derive(Debug, Default)]
pub struct Footswitch {
    down: bool,
}

impl Footswitch {
    /// Returns `true` only for the press that should toggle.
    pub fn press(&mut self) -> bool {
        !std::mem::replace(&mut self.down, true)
    }
    pub fn release(&mut self) {
        self.down = false;
    }
    pub fn is_down(&self) -> bool {
        self.down
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footswitch_ignores_auto_repeat() {
        let mut f = Footswitch::default();
        assert!(f.press());
        assert!(!f.press());
        assert!(!f.press());
        f.release();
        assert!(f.press());
    }
}
