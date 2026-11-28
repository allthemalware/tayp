//! The transport of a longitudinal recorder: the capstan and the pinch roller each turn once
//! per their circumference of tape, and an eccentric or out-of-round one speeds the tape up and
//! slows it down at that rate; the motor's speed control drifts slowly; the tape scraping over
//! the heads and guides adds flutter. A speed deviation `A sin(2 pi f t)` displaces the signal
//! in time by `A / (2 pi f)`, so the transport is a variable delay. Each component is a
//! sinusoid of absolute time with a phase (and, for the drift and scrape, a frequency) drawn
//! from the seed, so the delay is a pure function of time.

use vhsphys_core::rng::Rng;
use std::f64::consts::PI;

/// Shares of the speed variance (capstan, pinch roller, motor, slow drift, scrape flutter). [est]
const SHARES: [f64; 5] = [0.4, 0.2, 0.15, 0.15, 0.1];
/// Frequency of the motor's speed-control hunting, Hz. [est]
const MOTOR_HZ: f64 = 0.7;
/// Ranges of the slow drift and the scrape flutter, Hz, and the number of components in each. [est]
const DRIFT_HZ: (f64, f64) = (0.2, 0.5);
const SCRAPE_HZ: (f64, f64) = (20.0, 200.0);
const SPREAD: usize = 3;
/// Slip of the tape against the capstan and roller: each pass turns them at a rate a little off
/// the nominal one, so the speed error written into the tape and the one of the playback beat
/// slowly instead of keeping a fixed phase. Largest relative offset. [est]
const SLIP: f64 = 0.005;
/// Standard deviations of the displacement the delay line leaves room for.
const BOUND_SIGMAS: f64 = 3.5;

/// The delay of one pass of the tape (recording or playback) as a sum of sinusoids.
#[derive(Clone, Debug)]
pub struct Transport {
    /// (amplitude s, frequency Hz, phase rad)
    lines: Vec<(f64, f64, f64)>,
}

impl Transport {
    /// A transport at tape speed `speed` (m/s) with capstan and roller diameters in mm and an
    /// rms speed deviation `wow_rms` (fraction of the speed).
    pub fn new(seed: u64, stream: u64, speed: f64, capstan_mm: f64, roller_mm: f64, wow_rms: f64) -> Self {
        let mut rng = Rng::new(seed, stream, 0);
        let mut lines = Vec::new();
        let mut add = |share: f64, f: f64, rng: &mut Rng| {
            // a sinusoid of peak a has rms a / sqrt(2)
            let a = (2.0 * share).sqrt() * wow_rms;
            lines.push((a / (2.0 * PI * f), f, 2.0 * PI * rng.uniform()));
        };
        let slip = 1.0 + SLIP * (2.0 * rng.uniform() - 1.0);
        let capstan = speed / (PI * capstan_mm * 1e-3) * slip;
        let roller = speed / (PI * roller_mm * 1e-3) * slip;
        add(SHARES[0], capstan, &mut rng);
        add(SHARES[1], roller, &mut rng);
        add(SHARES[2], MOTOR_HZ * slip, &mut rng);
        for _ in 0..SPREAD {
            let f = rng.range(DRIFT_HZ.0, DRIFT_HZ.1);
            add(SHARES[3] / SPREAD as f64, f, &mut rng);
        }
        for _ in 0..SPREAD {
            let f = rng.range(SCRAPE_HZ.0, SCRAPE_HZ.1);
            add(SHARES[4] / SPREAD as f64, f, &mut rng);
        }
        Self { lines }
    }

    /// Delay deviation at time `t`, seconds.
    pub fn delay(&self, t: f64) -> f64 {
        self.lines.iter().map(|(a, f, ph)| a * (2.0 * PI * (f * t).fract() + ph).sin()).sum()
    }

    /// The largest deviation the delay can reach, seconds.
    pub fn max_dev(&self) -> f64 {
        self.lines.iter().map(|l| l.0.abs()).sum()
    }

    /// Room the delay of a transport of this speed, these diameters and this rms deviation
    /// needs: `BOUND_SIGMAS` standard deviations of its displacement (the sinusoids' peaks
    /// rarely line up; where they would pass it, the delay is held at it). Does not depend on
    /// the drawn frequencies.
    pub fn bound(speed: f64, capstan_mm: f64, roller_mm: f64, wow_rms: f64) -> f64 {
        // a sinusoid of peak speed deviation a at f displaces by a / (2 pi f); its variance is half the square
        let var = |share: f64, f: f64| {
            let a = (2.0 * share).sqrt() * wow_rms / (2.0 * PI * f * (1.0 - SLIP));
            a * a / 2.0
        };
        let capstan = speed / (PI * capstan_mm * 1e-3);
        let roller = speed / (PI * roller_mm * 1e-3);
        let total = var(SHARES[0], capstan) + var(SHARES[1], roller) + var(SHARES[2], MOTOR_HZ) + var(SHARES[3], DRIFT_HZ.0) + var(SHARES[4], SCRAPE_HZ.0);
        BOUND_SIGMAS * total.sqrt()
    }
}
