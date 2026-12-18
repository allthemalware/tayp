//! Tayp: longitudinal tape recorders and the telephone line in front of an answering machine,
//! as physical models. Compact cassette, microcassette and quarter-inch open reel share one
//! deck model (`deck`): the recording is the head's field and the tape's magnetics
//! (`physics`), the speed error comes from the capstan and the pinch roller (`transport`),
//! and the noise reduction is a circuit (`dolby`). `phone` is the line from a caller's handset
//! to an answering machine. None of it depends on the television raster; see `docs/TAYP.md`.

pub mod deck;
pub mod dolby;
pub mod format;
pub mod phone;
pub mod physics;
pub mod transport;

pub use deck::{DeckParams, TapeDeck, REF_DBFS};
pub use format::{Format, Formulation};
pub use phone::{Exchange, PhoneLine, PhoneParams};

/// Frames processed per internal step (bounds the working memory).
pub const CHUNK: usize = 2048;

/// A sine of absolute time, `amp sin(2 pi frac(f k / rate) + phase)` at sample `k`, by a rotating
/// phasor: exact at every sample index that is a multiple of `ANCHOR` and turned one step per
/// sample from there, so a value depends on its index only, not on how the stream was split (a
/// run that starts elsewhere turns forward from the anchor before it). Within 1e-10 of the
/// direct formula (whose own `fract` rounds at about 1e-11 at large indices).
#[derive(Clone, Debug)]
pub struct Oscillator {
    amp: f64,
    freq: f64,
    phase: f64,
    rate: f64,
    step: (f64, f64),
    /// The phasor (cos, sin) at sample `next`.
    at: (f64, f64),
    next: i64,
}

impl Oscillator {
    const ANCHOR: i64 = 1024;

    pub fn new(amp: f64, freq: f64, phase: f64, rate: f64) -> Self {
        let w = 2.0 * std::f64::consts::PI * freq / rate;
        Self { amp, freq, phase, rate, step: (w.cos(), w.sin()), at: (1.0, 0.0), next: i64::MIN }
    }

    fn exact(&self, k: i64) -> (f64, f64) {
        let a = 2.0 * std::f64::consts::PI * (self.freq * k as f64 / self.rate).fract() + self.phase;
        (a.cos(), a.sin())
    }

    #[inline]
    fn turn(&self, (c, s): (f64, f64)) -> (f64, f64) {
        let (cw, sw) = self.step;
        (c * cw - s * sw, s * cw + c * sw)
    }

    /// Add samples `k0 .. k0 + out.len()` to `out`.
    pub fn add_to(&mut self, k0: i64, out: &mut [f64]) {
        if self.next != k0 {
            let a = k0.div_euclid(Self::ANCHOR) * Self::ANCHOR;
            self.at = self.exact(a);
            for _ in a..k0 {
                self.at = self.turn(self.at);
            }
        }
        for (i, o) in out.iter_mut().enumerate() {
            let k = k0 + i as i64;
            if k.rem_euclid(Self::ANCHOR) == 0 {
                self.at = self.exact(k);
            }
            *o += self.amp * self.at.1;
            self.at = self.turn(self.at);
        }
        self.next = k0 + out.len() as i64;
    }
}

#[cfg(test)]
mod oscillator_tests {
    #[test]
    fn the_oscillator_is_the_sine_of_absolute_time_however_it_is_called() {
        let (amp, f, ph, rate) = (0.3, 120.0 * 1.0003, 1.1, 44_100.0);
        let direct = |k: i64| amp * (2.0 * std::f64::consts::PI * (f * k as f64 / rate).fract() + ph).sin();
        let k0 = 9_876_543i64;
        let mut whole = vec![0.0; 5000];
        super::Oscillator::new(amp, f, ph, rate).add_to(k0, &mut whole);
        let mut split = vec![0.0; 5000];
        let mut o = super::Oscillator::new(amp, f, ph, rate);
        let mut at = 0;
        for n in [1usize, 63, 1000, 7, 2929, 1000] {
            o.add_to(k0 + at as i64, &mut split[at..at + n]);
            at += n;
        }
        for (i, (a, b)) in whole.iter().zip(&split).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "sample {i}");
            // the direct formula itself rounds at about 1e-11 this far into the tape
            assert!((a - direct(k0 + i as i64)).abs() < 1e-9, "sample {i}: {a} vs {}", direct(k0 + i as i64));
        }
    }
}

/// A causal FIR with its history: `run` takes a block (at most `CHUNK` samples) and returns
/// it filtered, delayed by `half()` for the linear-phase filters of `physics::design_fir`.
pub struct Fir {
    /// Taps reversed, so a window of the input in time order meets them by a dot product.
    rev: Vec<f32>,
    dot: fn(&[f32], &[f32]) -> f32,
    hist: Vec<f32>,
    buf: Vec<f32>,
}

impl Fir {
    pub fn new(taps: Vec<f32>) -> Self {
        let n = taps.len();
        let rev = taps.into_iter().rev().collect();
        Self { rev, dot: dot_fn(), hist: vec![0.0; n - 1], buf: Vec::with_capacity(n - 1 + CHUNK) }
    }

    pub fn half(&self) -> usize {
        (self.rev.len() - 1) / 2
    }

    pub fn reset(&mut self) {
        self.hist.iter_mut().for_each(|v| *v = 0.0);
    }

    pub fn run(&mut self, x: &[f32], out: &mut [f32]) {
        let n = self.rev.len();
        self.buf.clear();
        self.buf.extend_from_slice(&self.hist);
        self.buf.extend_from_slice(x);
        for (i, o) in out.iter_mut().enumerate().take(x.len()) {
            *o = (self.dot)(&self.rev, &self.buf[i..i + n]);
        }
        let keep = self.buf.len() - (n - 1);
        self.hist.copy_from_slice(&self.buf[keep..]);
    }
}

/// The dot product of `vhsphys_core::tape_audio::dot`, bit for bit: eight running sums, lane `j`
/// taking elements `8 m + j`, added in lane order, then the tail. The fastest form this
/// processor runs is chosen once.
pub fn dot_fn() -> fn(&[f32], &[f32]) -> f32 {
    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("avx") {
            return |a, b| unsafe { dot_avx(a, b) };
        }
    }
    vhsphys_core::tape_audio::dot
}

/// The same sums in one 256-bit register: a multiply and an add per lane (no fused
/// multiply-add, which would round differently).
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx")]
unsafe fn dot_avx(a: &[f32], b: &[f32]) -> f32 {
    use std::arch::x86_64::*;
    let n = a.len().min(b.len());
    let whole = n - n % 8;
    let mut acc = _mm256_setzero_ps();
    let mut i = 0;
    while i < whole {
        let x = _mm256_loadu_ps(a.as_ptr().add(i));
        let y = _mm256_loadu_ps(b.as_ptr().add(i));
        acc = _mm256_add_ps(acc, _mm256_mul_ps(x, y));
        i += 8;
    }
    let mut lanes = [0.0f32; 8];
    _mm256_storeu_ps(lanes.as_mut_ptr(), acc);
    let tail: f32 = a[whole..n].iter().zip(&b[whole..n]).map(|(x, y)| x * y).sum();
    lanes.iter().sum::<f32>() + tail
}

#[cfg(test)]
mod dot_tests {
    #[test]
    fn the_fast_dot_product_is_the_reference_bit_for_bit() {
        let mut h = 0x1234_5678_9abc_def0u64;
        let mut r = || {
            h ^= h << 13;
            h ^= h >> 7;
            h ^= h << 17;
            (h >> 40) as f32 / (1u64 << 23) as f32 - 1.0
        };
        let fast = super::dot_fn();
        for n in [1, 7, 8, 9, 31, 65, 161, 321, 641] {
            let a: Vec<f32> = (0..n).map(|_| r()).collect();
            let b: Vec<f32> = (0..n).map(|_| r() * 1e-3).collect();
            assert_eq!(fast(&a, &b).to_bits(), vhsphys_core::tape_audio::dot(&a, &b).to_bits(), "{n} taps");
        }
    }
}
