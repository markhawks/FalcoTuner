//! Minimal in-place radix-2 complex FFT, enough for the YIN difference
//! function. Twiddles and bit-reversal tables are computed once, so a
//! transform allocates nothing.

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Complex {
    pub re: f64,
    pub im: f64,
}

pub struct Fft {
    n: usize,
    twiddles: Vec<Complex>,
    rev: Vec<u32>,
}

impl Fft {
    /// `n` must be a power of two, at least 2.
    pub fn new(n: usize) -> Self {
        assert!(
            n >= 2 && n.is_power_of_two(),
            "FFT size must be a power of two"
        );
        let bits = n.trailing_zeros();
        let rev = (0..n as u32)
            .map(|i| i.reverse_bits() >> (32 - bits))
            .collect();
        let twiddles = (0..n / 2)
            .map(|k| {
                let a = -2.0 * std::f64::consts::PI * k as f64 / n as f64;
                Complex {
                    re: a.cos(),
                    im: a.sin(),
                }
            })
            .collect();
        Self { n, twiddles, rev }
    }

    pub fn len(&self) -> usize {
        self.n
    }

    /// Forward transform (`inverse == false`) or unnormalised inverse.
    pub fn run(&self, x: &mut [Complex], inverse: bool) {
        assert_eq!(x.len(), self.n);
        for (i, &r) in self.rev.iter().enumerate() {
            let j = r as usize;
            if j > i {
                x.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= self.n {
            let half = len / 2;
            let step = self.n / len;
            for start in (0..self.n).step_by(len) {
                for k in 0..half {
                    let mut w = self.twiddles[k * step];
                    if inverse {
                        w.im = -w.im;
                    }
                    let a = x[start + k];
                    let b = x[start + k + half];
                    let t = Complex {
                        re: b.re * w.re - b.im * w.im,
                        im: b.re * w.im + b.im * w.re,
                    };
                    x[start + k] = Complex {
                        re: a.re + t.re,
                        im: a.im + t.im,
                    };
                    x[start + k + half] = Complex {
                        re: a.re - t.re,
                        im: a.im - t.im,
                    };
                }
            }
            len *= 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_naive_dft_and_inverts() {
        let n = 16;
        let input: Vec<Complex> = (0..n)
            .map(|i| Complex {
                re: (i as f64 * 0.7).sin() + 0.3,
                im: (i as f64 * 0.2).cos(),
            })
            .collect();
        let mut x = input.clone();
        let fft = Fft::new(n);
        fft.run(&mut x, false);
        for (k, got) in x.iter().enumerate() {
            let mut want = Complex::default();
            for (j, v) in input.iter().enumerate() {
                let a = -2.0 * std::f64::consts::PI * (j * k) as f64 / n as f64;
                want.re += v.re * a.cos() - v.im * a.sin();
                want.im += v.re * a.sin() + v.im * a.cos();
            }
            assert!((got.re - want.re).abs() < 1e-9 && (got.im - want.im).abs() < 1e-9);
        }
        fft.run(&mut x, true);
        for (a, b) in x.iter().zip(&input) {
            assert!((a.re / n as f64 - b.re).abs() < 1e-12);
            assert!((a.im / n as f64 - b.im).abs() < 1e-12);
        }
    }
}
