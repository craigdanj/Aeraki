//! Building blocks for the waveguide models: a fractional delay line for the
//! bore and the jet, the loop's lowpass, a DC blocker, and the nonlinear
//! tables that turn breath into oscillation.
//!
//! Every loop element delays the wave a little at the note's frequency, so
//! [`OnePole::phase_delay`] and [`DcBlocker::phase_delay`] give that delay in
//! samples, and the voice takes it off the bore's length to stay in tune.

use std::f32::consts::PI;

/// A delay line read at a fractional position with 4-point Hermite
/// interpolation: smooth enough to glide the bore's length without zipper
/// noise, and much less dull than linear interpolation at high notes.
#[derive(Debug, Clone)]
pub struct Delay {
    buf: Vec<f32>,
    mask: usize,
    /// Where the next sample goes.
    write: usize,
}

/// The shortest delay [`Delay::read`] accepts, in samples.
pub const MIN_DELAY: f32 = 2.0;

impl Delay {
    /// A delay line that can hold at least `max` samples.
    pub fn new(max: usize) -> Self {
        let n = (max + 8).next_power_of_two();
        Self {
            buf: vec![0.0; n],
            mask: n - 1,
            write: 0,
        }
    }

    /// The longest delay it can read.
    pub fn max_delay(&self) -> f32 {
        (self.buf.len() - 4) as f32
    }

    pub fn clear(&mut self) {
        self.buf.fill(0.0);
    }

    #[inline]
    fn at(&self, ago: usize) -> f32 {
        self.buf[self.write.wrapping_sub(ago) & self.mask]
    }

    /// The signal `delay` samples ago, where the last sample written is one
    /// sample ago. Read before [`write`](Self::write) in each sample so a
    /// loop through the line is exactly `delay` samples long.
    #[inline]
    pub fn read(&self, delay: f32) -> f32 {
        let d = delay.clamp(MIN_DELAY, self.max_delay());
        let i = d as usize;
        let f = d - i as f32;
        let (ym1, y0, y1, y2) = (self.at(i - 1), self.at(i), self.at(i + 1), self.at(i + 2));
        // Catmull-Rom between y0 and y1
        let c1 = 0.5 * (y1 - ym1);
        let c2 = ym1 - 2.5 * y0 + 2.0 * y1 - 0.5 * y2;
        let c3 = 0.5 * (y2 - ym1) + 1.5 * (y0 - y1);
        ((c3 * f + c2) * f + c1) * f + y0
    }

    #[inline]
    pub fn write(&mut self, x: f32) {
        self.buf[self.write] = x;
        self.write = (self.write + 1) & self.mask;
    }
}

/// `y = (1 - a)·x + a·y[n-1]`: the losses of the bore and its open end,
/// which take more from high harmonics than low ones.
#[derive(Debug, Clone, Copy, Default)]
pub struct OnePole {
    pub a: f32,
    y: f32,
}

impl OnePole {
    pub fn reset(&mut self) {
        self.y = 0.0;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.y = (1.0 - self.a) * x + self.a * self.y;
        self.y
    }

    /// Its delay at `w` radians per sample, in samples.
    pub fn phase_delay(a: f32, w: f32) -> f32 {
        (a * w.sin()).atan2(1.0 - a * w.cos()) / w
    }
}

/// `y = x - x[n-1] + r·y[n-1]`: keeps the breath's steady pressure from
/// building up in the loop.
#[derive(Debug, Clone, Copy)]
pub struct DcBlocker {
    pub r: f32,
    x: f32,
    y: f32,
}

impl DcBlocker {
    /// A blocker with its corner at `hz`.
    pub fn new(hz: f32, sample_rate: f32) -> Self {
        Self {
            r: Self::coefficient(hz, sample_rate),
            x: 0.0,
            y: 0.0,
        }
    }

    pub fn coefficient(hz: f32, sample_rate: f32) -> f32 {
        (1.0 - 2.0 * PI * hz / sample_rate).clamp(0.9, 0.99999)
    }

    pub fn reset(&mut self) {
        self.x = 0.0;
        self.y = 0.0;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.y = x - self.x + self.r * self.y;
        self.x = x;
        self.y
    }

    /// Its delay at `w` radians per sample, in samples: negative, since a
    /// highpass leads the phase.
    pub fn phase_delay(r: f32, w: f32) -> f32 {
        let zero = 0.5 * (PI - w);
        let pole = (r * w.sin()).atan2(1.0 - r * w.cos());
        -(zero - pole) / w
    }
}

/// The air jet of a flute crossing the embouchure hole's edge: a cubic
/// that saturates, `x·(x² - 1)`, bounded to ±1.
#[inline]
pub fn jet(x: f32) -> f32 {
    (x * (x * x - 1.0)).clamp(-1.0, 1.0)
}

/// How far a reed lets air through for a pressure difference across it: a
/// straight line from `offset` falling (or rising) with `slope`, bounded to
/// ±1 (fully open or shut against the mouthpiece).
#[inline]
pub fn reed(x: f32, offset: f32, slope: f32) -> f32 {
    (offset + slope * x).clamp(-1.0, 1.0)
}

/// A small, fast random source (xorshift32), for noise and drift.
#[derive(Debug, Clone, Copy)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453) | 1)
    }

    /// In `0..1`.
    #[inline]
    pub fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }

    /// In `-1..1`.
    #[inline]
    pub fn bipolar(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delay_returns_what_went_in_after_whole_and_fractional_delays() {
        let mut d = Delay::new(64);
        // a slow ramp is reproduced exactly by cubic interpolation
        for n in 0..40 {
            d.write(n as f32);
        }
        // last written: 39, one sample ago
        assert!((d.read(1.0 + 2.0) - 37.0).abs() < 1e-5);
        assert!((d.read(5.5) - 34.5).abs() < 1e-5);
    }

    #[test]
    fn phase_delays_match_a_measured_sine() {
        // push a sine through each filter and compare zero crossings
        let w = 2.0 * PI * 440.0 / 48_000.0;
        let measure = |f: &mut dyn FnMut(f32) -> f32| {
            let mut last = 0.0;
            let mut crossing = 0.0;
            for n in 0..48_000 {
                let y = f((w * n as f32).sin());
                if n > 24_000 && last < 0.0 && y >= 0.0 {
                    let frac = -last / (y - last);
                    crossing = n as f32 - 1.0 + frac;
                }
                last = y;
            }
            // the input crosses upward at multiples of the period
            let period = 2.0 * PI / w;
            let lag = crossing.rem_euclid(period);
            if lag > period / 2.0 { lag - period } else { lag }
        };
        let mut lp = OnePole {
            a: 0.6,
            ..Default::default()
        };
        let lag = measure(&mut |x| lp.process(x));
        assert!((lag - OnePole::phase_delay(0.6, w)).abs() < 0.05, "{lag}");
        let mut dc = DcBlocker::new(20.0, 48_000.0);
        let r = dc.r;
        let lag = measure(&mut |x| dc.process(x));
        assert!((lag - DcBlocker::phase_delay(r, w)).abs() < 0.05, "{lag}");
    }
}
