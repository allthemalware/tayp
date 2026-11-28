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
/// Side-chain level (full scale = 1) at which the corner has doubled, and the exponent of the
/// sliding. [est]
const THRESHOLD: f64 = 6.0e-3;
const SLOPE: f64 = 3.0;
/// Rectifier attack and release, ms. [est]
const ATTACK_MS: f64 = 1.0;
const RELEASE_MS: f64 = 60.0;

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
        let corner = (CORNER_HZ * (1.0 + (self.env / THRESHOLD).powf(SLOPE))).min(0.45 * self.rate);
        let k = (PI * corner / self.rate).tan();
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
