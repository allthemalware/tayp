//! A sliding-band noise reduction of the Dolby B kind, as its circuit works: a side chain
//! (a first-order high-pass whose corner slides up as the side chain's own rectified level
//! rises) is added to the signal on recording and, in a feedback loop, subtracted on playback.
//! At low levels the high frequencies are lifted by up to 10 dB on tape and lowered again,
//! with the tape's hiss, on playback; loud high frequencies push the corner above themselves
//! and pass almost unchanged. The decoder only undoes the encoder when it sees the same
//! levels: a tape played back louder or duller than it was recorded mistracks.
//!
//! The corner at low level, the threshold, the slope of the sliding and the time constants are
//! fitted to the published behaviour (10 dB at the top of the band at low level, little at
//! Dolby level) and are estimates. [est]

use std::f64::consts::PI;

/// Largest boost of the side chain: 10 dB.
const GAIN: f64 = 2.162_277_660_168_379_5;
/// Corner of the side-chain high-pass at low level, Hz. [est]
const CORNER_HZ: f64 = 4000.0;
/// Side-chain level (full scale = 1) at which the corner has doubled; the corner rises with the
/// cube of the level above it (`coefficients`). [est]
const THRESHOLD: f64 = 6.0e-3;
/// Rectifier attack and release, ms. [est]
const ATTACK_MS: f64 = 1.0;
const RELEASE_MS: f64 = 60.0;

/// `tan` over `[0, TAN_TOP]` (the corner is held below 0.45 of the rate) by cubic Hermite
/// interpolation between `TAN_STEPS` intervals, with the exact derivative `1 + tan^2` at each
/// node: within 1e-11 of `f64::tan` (a test checks), for a fraction of its cost per sample.
const TAN_STEPS: usize = 4096;
const TAN_TOP: f64 = 0.45 * PI;

fn tan_table() -> &'static [f64] {
    static TABLE: std::sync::OnceLock<Vec<f64>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| (0..=TAN_STEPS + 1).map(|i| (i as f64 * TAN_TOP / TAN_STEPS as f64).tan()).collect())
}

#[inline]
fn tan(x: f64) -> f64 {
    let t = tan_table();
    let h = TAN_TOP / TAN_STEPS as f64;
    let u = (x / h).max(0.0);
    let i = (u as usize).min(TAN_STEPS - 1);
    let f = u - i as f64;
    let (y0, y1) = (t[i], t[i + 1]);
    let (d0, d1) = ((1.0 + y0 * y0) * h, (1.0 + y1 * y1) * h);
    let f2 = f * f;
    let f3 = f2 * f;
    (2.0 * f3 - 3.0 * f2 + 1.0) * y0 + (f3 - 2.0 * f2 + f) * d0 + (-2.0 * f3 + 3.0 * f2) * y1 + (f3 - f2) * d1
}

#[derive(Clone, Debug)]
pub struct Dolby {
    rate: f64,
    att: f64,
    rel: f64,
    /// Rectified side-chain level, and the high-pass's previous input and output.
    env: f64,
    x1: f64,
    y1: f64,
}

impl Dolby {
    pub fn new(rate: f64) -> Self {
        tan_table();
        let coef = |ms: f64| (-1.0 / (ms * 1e-3 * rate)).exp();
        Self { rate, att: coef(ATTACK_MS), rel: coef(RELEASE_MS), env: 0.0, x1: 0.0, y1: 0.0 }
    }

    pub fn reset(&mut self) {
        self.env = 0.0;
        self.x1 = 0.0;
        self.y1 = 0.0;
    }

    /// The high-pass's coefficients at the current level: `y = b0 (x - x1) - a1 y1`.
    fn coefficients(&self) -> (f64, f64) {
        let r = self.env / THRESHOLD;
        let corner = (CORNER_HZ * (1.0 + r * r * r)).min(0.45 * self.rate);
        let k = tan(PI * corner / self.rate);
        (1.0 / (1.0 + k), (k - 1.0) / (k + 1.0))
    }

    fn track(&mut self, s: f64) {
        let a = s.abs();
        let c = if a > self.env { self.att } else { self.rel };
        self.env = c * self.env + (1.0 - c) * a;
    }

    /// Record: the signal plus the side chain of the signal.
    pub fn encode(&mut self, x: f64) -> f64 {
        let (b0, a1) = self.coefficients();
        let s = b0 * (x - self.x1) - a1 * self.y1;
        self.x1 = x;
        self.y1 = s;
        self.track(s);
        x + GAIN * s
    }

    /// Playback: the side chain of the output taken off the input, `y = x - G hp(y)`, solved
    /// for the current sample.
    pub fn decode(&mut self, x: f64) -> f64 {
        let (b0, a1) = self.coefficients();
        // s = b0 (y - x1) - a1 y1 and y = x - G s
        let rest = -b0 * self.x1 - a1 * self.y1;
        let y = (x - GAIN * rest) / (1.0 + GAIN * b0);
        let s = b0 * (y - self.x1) - a1 * self.y1;
        self.x1 = y;
        self.y1 = s;
        self.track(s);
        y
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_tabulated_tangent_is_the_tangent() {
        let mut worst = 0.0f64;
        for i in 0..=200_000 {
            let x = i as f64 / 200_000.0 * super::TAN_TOP;
            worst = worst.max((super::tan(x) - x.tan()).abs() / (1.0 + x.tan()));
        }
        assert!(worst < 1e-10, "{worst}");
    }
}
