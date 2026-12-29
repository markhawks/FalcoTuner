//! One instrument chain of a pedalboard.
//!
//! ```text
//! input ─┬─────────────────────────► [CleanSend pedals: tuner]   (analysis)
//!        └─► [Inline pedal 1] ─► … ─► pre-mute tap ─► ChainOutput ─► mix
//!                                       (upstream     fader · user mute ·
//!                                        recording)   pedal mute ramp
//! ```
//!
//! The pedal mute is a dedicated gain, separate from fader and user mute:
//! the chain is audible only if all three allow it. Removing a pedal drops
//! only its own request.
use crate::{GainRamp, Pedal, Tap};

/// Ramp of the pedal-requested mute (5 ms, from the specification).
pub const MUTE_RAMP_SECONDS: f32 = 0.005;

/// Output stage of a chain, applied after every effect, before the mix.
///
/// User mute and pedal mute are separate flags, but they are smoothed by a
/// single ramp on their product: two ramps moving in opposite directions
/// (user mutes while the Tuner is removed) would let a few milliseconds of
/// signal through.
pub struct ChainOutput {
    /// Fader as linear gain (owned by the Mixer in the real system).
    pub fader: f32,
    /// User mute (owned by the Mixer).
    pub user_mute: bool,
    pedal_mute: bool,
    gate: GainRamp,
}

impl ChainOutput {
    pub fn new(rate: u32) -> Self {
        Self {
            fader: 1.0,
            user_mute: false,
            pedal_mute: false,
            gate: GainRamp::new(1.0, MUTE_RAMP_SECONDS, rate),
        }
    }

    pub fn set_rate(&mut self, rate: u32) {
        self.gate.set_time(MUTE_RAMP_SECONDS, rate);
    }

    /// Mute gain before the fader (1 open, 0 silent): pedal and user mute.
    pub fn mute_gain(&self) -> f32 {
        self.gate.current()
    }

    /// A pedal currently asks for the mute.
    pub fn pedal_mute(&self) -> bool {
        self.pedal_mute
    }

    pub fn apply(&mut self, buf: &mut [f32], pedal_mute: bool) {
        self.pedal_mute = pedal_mute;
        let open = !pedal_mute && !self.user_mute;
        self.gate.set_target(if open { 1.0 } else { 0.0 });
        self.gate.apply(buf);
        if self.fader != 1.0 {
            let f = self.fader.max(0.0);
            buf.iter_mut().for_each(|x| *x *= f);
        }
    }
}

pub struct Slot {
    pub pedal: Box<dyn Pedal>,
    /// On the board. A removed slot is skipped and its requests ignored.
    pub present: bool,
}

pub struct Chain {
    slots: Vec<Slot>,
    clean: Vec<f32>,
    pre_mute: Vec<f32>,
    len: usize,
    rate: u32,
    max_block: usize,
    pub output: ChainOutput,
}

impl Chain {
    pub fn new(rate: u32, max_block: usize) -> Self {
        Self {
            slots: Vec::new(),
            clean: vec![0.0; max_block],
            pre_mute: vec![0.0; max_block],
            len: 0,
            rate,
            max_block,
            output: ChainOutput::new(rate),
        }
    }

    /// Add a pedal at the end (not real-time: allocates).
    pub fn push(&mut self, mut pedal: Box<dyn Pedal>) -> usize {
        pedal.prepare(self.rate, self.max_block);
        self.slots.push(Slot {
            pedal,
            present: true,
        });
        self.slots.len() - 1
    }

    pub fn slots(&self) -> &[Slot] {
        &self.slots
    }

    pub fn slot_mut(&mut self, i: usize) -> Option<&mut Slot> {
        self.slots.get_mut(i)
    }

    /// Put a pedal on the board or take it off. Inserted pedals start in
    /// bypass; removal releases the pedal and drops its requests.
    pub fn set_present(&mut self, i: usize, present: bool) {
        if let Some(s) = self.slots.get_mut(i)
            && s.present != present
        {
            s.present = present;
            s.pedal.release();
        }
    }

    /// Footswitch of slot `i`.
    pub fn toggle(&mut self, i: usize) {
        if let Some(s) = self.slots.get_mut(i).filter(|s| s.present) {
            let on = !s.pedal.engaged();
            s.pedal.set_engaged(on);
        }
    }

    /// Some present pedal asks for the chain mute.
    pub fn mute_requested(&self) -> bool {
        self.slots
            .iter()
            .any(|s| s.present && s.pedal.requests().mute_chain)
    }

    /// The last block before the output stage (upstream recording point).
    pub fn pre_mute(&self) -> &[f32] {
        &self.pre_mute[..self.len]
    }

    /// Process one block in place: `buf` is the clean instrument signal on
    /// entry and the chain output on return. Blocks longer than the
    /// prepared size are processed in pieces.
    pub fn process(&mut self, buf: &mut [f32]) {
        for part in buf.chunks_mut(self.max_block.max(1)) {
            self.block(part);
        }
    }

    fn block(&mut self, buf: &mut [f32]) {
        let n = buf.len();
        self.len = n;
        for s in self.slots.iter_mut().filter(|s| s.present) {
            match s.pedal.tap() {
                Tap::CleanSend => {
                    // A fresh clean copy for each send pedal: its output is discarded.
                    self.clean[..n].copy_from_slice(buf);
                    s.pedal.process(&mut self.clean[..n]);
                }
                Tap::Inline => {}
            }
        }
        for s in self.slots.iter_mut().filter(|s| s.present) {
            if s.pedal.tap() == Tap::Inline {
                s.pedal.process(buf);
            }
        }
        self.pre_mute[..n].copy_from_slice(buf);
        let mute = self.mute_requested();
        self.output.apply(buf, mute);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HostRequests, PedalInfo, PedalKind};

    /// Clean-send pedal asking for the mute when engaged (tuner-like).
    struct Muter {
        on: bool,
        seen: f32,
    }
    impl Pedal for Muter {
        fn info(&self) -> PedalInfo {
            PedalInfo {
                id: "test.muter",
                name: "Muter",
                kind: PedalKind::Utility,
            }
        }
        fn tap(&self) -> Tap {
            Tap::CleanSend
        }
        fn prepare(&mut self, _: u32, _: usize) {}
        fn process(&mut self, buf: &mut [f32]) {
            self.seen = buf.iter().fold(0.0, |m, x| m.max(x.abs()));
            buf.fill(9.0); // must not leak into the chain
        }
        fn engaged(&self) -> bool {
            self.on
        }
        fn set_engaged(&mut self, on: bool) {
            self.on = on;
        }
        fn requests(&self) -> HostRequests {
            HostRequests {
                mute_chain: self.on,
            }
        }
    }

    /// Inline effect: doubles when engaged.
    struct Gain2(bool);
    impl Pedal for Gain2 {
        fn info(&self) -> PedalInfo {
            PedalInfo {
                id: "test.gain",
                name: "Gain",
                kind: PedalKind::Effect,
            }
        }
        fn prepare(&mut self, _: u32, _: usize) {}
        fn process(&mut self, buf: &mut [f32]) {
            if self.0 {
                buf.iter_mut().for_each(|x| *x *= 2.0);
            }
        }
        fn engaged(&self) -> bool {
            self.0
        }
        fn set_engaged(&mut self, on: bool) {
            self.0 = on;
        }
    }

    fn chain() -> Chain {
        let mut c = Chain::new(48_000, 128);
        c.push(Box::new(Muter {
            on: false,
            seen: 0.0,
        }));
        c.push(Box::new(Gain2(false)));
        c
    }

    fn run(c: &mut Chain, blocks: usize) -> Vec<f32> {
        let mut last = vec![];
        for _ in 0..blocks {
            let mut b = vec![0.5; 128];
            c.process(&mut b);
            last = b;
        }
        last
    }

    #[test]
    fn bypass_is_transparent_and_send_output_discarded() {
        let mut c = chain();
        assert_eq!(run(&mut c, 2), vec![0.5; 128]);
        c.toggle(1);
        assert_eq!(run(&mut c, 1), vec![1.0; 128]);
        assert_eq!(c.pre_mute(), &[1.0; 128][..]);
    }

    #[test]
    fn tune_mutes_after_ramp_and_upstream_keeps_signal() {
        let mut c = chain();
        c.toggle(0);
        let out = run(&mut c, 1);
        assert!(out[0] > 0.49 && out[127] < 0.5);
        let out = run(&mut c, 2); // 5 ms = 240 samples
        assert!(out.iter().all(|&x| x == 0.0));
        assert_eq!(
            c.pre_mute(),
            &[0.5; 128][..],
            "upstream tap still has signal"
        );
        c.toggle(0);
        let out = run(&mut c, 3);
        assert_eq!(out, vec![0.5; 128]);
    }

    #[test]
    fn user_mute_survives_tune_and_removal() {
        let mut c = chain();
        c.toggle(0);
        run(&mut c, 3);
        c.output.user_mute = true; // muted by the user during TUNE
        c.toggle(0);
        assert!(run(&mut c, 3).iter().all(|&x| x == 0.0));
        // Removal during TUNE removes only the tuner mute.
        c.output.user_mute = false;
        c.toggle(0);
        run(&mut c, 3);
        c.set_present(0, false);
        assert!(!c.mute_requested());
        assert_eq!(run(&mut c, 3), vec![0.5; 128]);
        c.toggle(0); // footswitch of a removed pedal does nothing
        assert!(!c.slots()[0].pedal.engaged());
    }

    #[test]
    fn user_mute_and_removal_in_the_same_block_never_open() {
        let mut c = chain();
        c.toggle(0);
        run(&mut c, 3);
        c.output.user_mute = true;
        c.set_present(0, false);
        for _ in 0..5 {
            assert!(run(&mut c, 1).iter().all(|&x| x == 0.0));
        }
    }

    #[test]
    fn fader_applies_after_mute() {
        let mut c = chain();
        c.output.fader = 0.5;
        assert_eq!(run(&mut c, 1), vec![0.25; 128]);
    }
}
