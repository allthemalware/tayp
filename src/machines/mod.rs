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
    hist: Vec<f32>,
    buf: Vec<f32>,
}

impl Fir {
    pub fn new(taps: Vec<f32>) -> Self {
        let n = taps.len();
        let rev = taps.into_iter().rev().collect();
        Self { rev, hist: vec![0.0; n - 1], buf: Vec::with_capacity(n - 1 + CHUNK) }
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
            *o = vhsphys_core::tape_audio::dot(&self.rev, &self.buf[i..i + n]);
        }
        let keep = self.buf.len() - (n - 1);
        self.hist.copy_from_slice(&self.buf[keep..]);
    }
}
