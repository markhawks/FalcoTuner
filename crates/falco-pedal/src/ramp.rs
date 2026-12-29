/// Linear gain ramp between 0 and 1, sample accurate, no allocation.
#[derive(Clone, Debug)]
pub struct GainRamp {
    current: f32,
    target: f32,
    step: f32,
}

impl GainRamp {
    /// Starts at `gain`, ramps over `seconds` at `rate` for a full 0↔1 swing.
    pub fn new(gain: f32, seconds: f32, rate: u32) -> Self {
        let mut r = Self {
            current: gain,
            target: gain,
            step: 1.0,
        };
        r.set_time(seconds, rate);
        r
    }

    pub fn set_time(&mut self, seconds: f32, rate: u32) {
        let n = (seconds * rate as f32).max(1.0);
        self.step = 1.0 / n;
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target.clamp(0.0, 1.0);
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn current(&self) -> f32 {
        self.current
    }

    pub fn settled(&self) -> bool {
        self.current == self.target
    }

    #[inline]
    fn next(&mut self) -> f32 {
        let d = self.target - self.current;
        // Snap the last half step so rounding never adds a sample.
        if d.abs() <= self.step * 1.5 {
            self.current = if d.abs() <= self.step * 0.5 {
                self.target
            } else {
                self.current + self.step.copysign(d)
            };
            if (self.target - self.current).abs() <= self.step * 0.5 {
                self.current = self.target;
            }
        } else {
            self.current += self.step.copysign(d);
        }
        self.current
    }

    /// Multiply `buf` by the ramped gain.
    pub fn apply(&mut self, buf: &mut [f32]) {
        if self.settled() {
            let g = self.current;
            if g == 0.0 {
                buf.fill(0.0);
            } else if g != 1.0 {
                buf.iter_mut().for_each(|x| *x *= g);
            }
            return;
        }
        for x in buf {
            *x *= self.next();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_ms_at_48k() {
        let mut r = GainRamp::new(1.0, 0.005, 48_000);
        r.set_target(0.0);
        let mut buf = vec![1.0; 240];
        r.apply(&mut buf);
        assert!(r.settled());
        assert!(buf[0] > 0.99 && buf[239] == 0.0);
        assert!(buf.windows(2).all(|w| w[1] <= w[0]));
        let mut more = vec![1.0; 16];
        r.apply(&mut more);
        assert!(more.iter().all(|&x| x == 0.0));
    }
}
