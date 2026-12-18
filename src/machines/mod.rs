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
