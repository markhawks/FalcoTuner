//! Test fixtures for the host chain. **Not** the future Falco Effects
//! pedals: just enough colour and tail to check where the Tuner taps the
//! signal and where the chain is muted.
use falco_pedal::{Pedal, PedalInfo, PedalKind};

/// Soft clipper.
pub struct TestDrive {
    on: bool,
}

impl TestDrive {
    pub fn new() -> Self {
        Self { on: false }
    }
}

impl Pedal for TestDrive {
    fn info(&self) -> PedalInfo {
        PedalInfo {
            id: "test.drive",
            name: "Test Drive",
            kind: PedalKind::Effect,
        }
    }
    fn prepare(&mut self, _: u32, _: usize) {}
    fn process(&mut self, buf: &mut [f32]) {
        if self.on {
            let k = 6.0f32;
            let norm = k.tanh();
            buf.iter_mut()
                .for_each(|x| *x = (*x * k).tanh() / norm * 0.5);
        }
    }
    fn engaged(&self) -> bool {
        self.on
    }
    fn set_engaged(&mut self, on: bool) {
        self.on = on;
    }
}

/// Feedback delay: 320 ms, long tails. The tail keeps ringing after the
/// pedal is switched off, as on a real board.
pub struct TestDelay {
    on: bool,
    line: Vec<f32>,
    pos: usize,
}

impl TestDelay {
    pub fn new() -> Self {
        Self {
            on: false,
            line: vec![],
            pos: 0,
        }
    }
}

impl Pedal for TestDelay {
    fn info(&self) -> PedalInfo {
        PedalInfo {
            id: "test.delay",
            name: "Test Delay",
            kind: PedalKind::Effect,
        }
    }
    fn prepare(&mut self, sample_rate: u32, _: usize) {
        self.line = vec![0.0; (sample_rate as usize * 32) / 100];
        self.pos = 0;
    }
    fn process(&mut self, buf: &mut [f32]) {
        if self.line.is_empty() {
            return;
        }
        for x in buf.iter_mut() {
            let d = self.line[self.pos];
            let input = if self.on { *x } else { 0.0 };
            self.line[self.pos] = input + d * 0.55;
            self.pos = (self.pos + 1) % self.line.len();
            *x += d * 0.6;
        }
    }
    fn engaged(&self) -> bool {
        self.on
    }
    fn set_engaged(&mut self, on: bool) {
        self.on = on;
    }
}
