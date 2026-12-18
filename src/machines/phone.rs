//! The telephone line in front of an answering machine: the caller's handset, the two
//! subscriber loops (twisted pairs, as transmission lines with their resistance, inductance and
//! capacitance per kilometre, optionally loaded with 88 mH coils every 1.83 km), the exchange
//! between them, and the machine's line transformer.
//!
//! An analog exchange joins the two loops. A digital one samples the first loop's signal at
//! 8 kHz through the codec's band-limiting filter, codes it with the mu-law of G.711 (8 bits),
//! and rebuilds it for the second loop. The sampling instants are `n / 8000` s of programme
//! time, so the result is a pure function of the absolute sample index.

use super::physics::{design_fir, sinc, C64};
use super::{Fir, Oscillator};
use vhsphys_core::rng::Rng;
use vhsphys_core::tape_audio::NoiseGen;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Exchange {
    #[default]
    Analog,
    Digital,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PhoneParams {
    pub exchange: Exchange,
    /// Length of each subscriber loop, km.
    pub loop_km: f64,
    /// Loading coils on the loops (long rural loops).
    pub loaded: bool,
    /// Mains frequency of the hum picked up by the loops, Hz.
    pub mains_hz: f64,
    pub seed: u64,
}

impl Default for PhoneParams {
    fn default() -> Self {
        Self { exchange: Exchange::Analog, loop_km: 2.0, loaded: false, mains_hz: 60.0, seed: 1 }
    }
}

/// Primary constants of a 0.4 mm (26 AWG) pair: loop resistance (ohm/km), inductance (H/km) and
/// capacitance (F/km).
const R_KM: f64 = 274.0;
const L_KM: f64 = 0.6e-3;
const C_KM: f64 = 50e-9;
/// H88 loading: 88 mH coils every 1.83 km, the first at half that; coil resistance [est].
const COIL_H: f64 = 0.088;
const COIL_OHM: f64 = 9.0;
const COIL_KM: f64 = 1.83;
/// Source and load impedances (handset, exchange ports, the machine's input), ohm.
const Z_LINE: f64 = 600.0;
/// The handset's send response: a band-pass of the telephone band, rising towards 3 kHz,
/// approximating the ITU-T P.48 intermediate reference system. [est]
const SEND_LO_HZ: f64 = 300.0;
const SEND_HI_HZ: f64 = 3400.0;
const SEND_RISE_HZ: f64 = 1000.0;
/// High-pass of the answering machine's line transformer, Hz. [est]
const XFMR_HZ: f64 = 150.0;
/// Noise and hum on the line at the machine, dBm0. [est]
const NOISE_DBM0: f64 = -65.0;
const HUM_DBM0: f64 = -55.0;
/// Rms of a 0 dBm0 sine (the codec overloads at +3.17 dBm0 = full scale).
const DBM0_RMS: f64 = 0.694 / std::f64::consts::SQRT_2;
/// Half length of the line filters at 48 kHz (they reach down to the 150 Hz transformer).
const LINE_HALF: usize = 160;
/// Codec: band edge of its filter, its half length in 8 kHz samples, and the table resolution.
const CODEC_RATE: f64 = 8000.0;
const CODEC_HZ: f64 = 3600.0;
const CODEC_HALF: f64 = 24.0;
const KERNEL_OVER: usize = 256;
const STREAM_LINE: u64 = 121;

/// ABCD matrix of a two-port.
#[derive(Clone, Copy)]
struct Abcd([C64; 4]);

impl Abcd {
    fn mul(self, o: Abcd) -> Abcd {
        let (a, b) = (self.0, o.0);
        Abcd([a[0] * b[0] + a[1] * b[2], a[0] * b[1] + a[1] * b[3], a[2] * b[0] + a[3] * b[2], a[2] * b[1] + a[3] * b[3]])
    }
    fn identity() -> Abcd {
        Abcd([C64::ONE, C64::real(0.0), C64::real(0.0), C64::ONE])
    }
    /// A uniform line of `km` at angular frequency `w`.
    fn line(km: f64, w: f64) -> Abcd {
        let z = C64::new(R_KM, w * L_KM);
        let y = C64::new(0.0, w * C_KM);
        let gamma = (z * y).sqrt().scale(km);
        let z0 = (z / y).sqrt();
        let (e, ei) = (gamma.exp(), gamma.scale(-1.0).exp());
        let (ch, sh) = ((e + ei).scale(0.5), (e - ei).scale(0.5));
        Abcd([ch, z0 * sh, sh / z0, ch])
    }
    fn series(z: C64) -> Abcd {
        Abcd([C64::ONE, z, C64::real(0.0), C64::ONE])
    }
    /// A loop of `km`, loaded or not.
    fn subscriber_loop(km: f64, loaded: bool, w: f64) -> Abcd {
        if !loaded {
            return Abcd::line(km, w);
        }
        let coil = Abcd::series(C64::new(COIL_OHM, w * COIL_H));
        let mut m = Abcd::identity();
        let mut at = 0.0;
        let mut next = COIL_KM / 2.0;
        while next < km {
            m = m.mul(Abcd::line(next - at, w)).mul(coil);
            at = next;
            next += COIL_KM;
        }
        m.mul(Abcd::line(km - at, w))
    }
    /// Voltage at a load `zl` over the source's open-circuit voltage behind `zs`, relative to
    /// the same source and load joined directly.
    fn transfer(self, zs: f64, zl: f64) -> C64 {
        let [a, b, c, d] = self.0;
        let (zs, zl) = (C64::real(zs), C64::real(zl));
        let den = a * zl + b + c * zs * zl + d * zs;
        (zl / den).scale((Z_LINE + Z_LINE) / Z_LINE)
    }
}

/// Second-order Butterworth magnitudes.
fn hp2(f: f64, fc: f64) -> f64 {
    let x = (f / fc).powi(4);
    (x / (1.0 + x)).sqrt()
}
fn lp2(f: f64, fc: f64) -> f64 {
    1.0 / (1.0 + (f / fc).powi(4)).sqrt()
}

/// The handset's send response, 0 dB at 1 kHz.
fn send(f: f64) -> f64 {
    let shape = |f: f64| hp2(f, SEND_LO_HZ) * lp2(f, SEND_HI_HZ) * (1.0 + (f / SEND_RISE_HZ).powi(2)).powf(0.25);
    shape(f) / shape(1000.0)
}

/// The line transformer's first-order high-pass.
fn xfmr(f: f64) -> f64 {
    let x = f / XFMR_HZ;
    x / (1.0 + x * x).sqrt()
}

/// mu-law (mu = 255) with 8-bit code words, as G.711 approximates it.
fn mu_law(x: f64) -> f64 {
    let a = x.abs().min(1.0);
    let y = (1.0 + 255.0 * a).ln() / 256f64.ln();
    let q = (y * 127.0).round() / 127.0;
    x.signum() * (256f64.powf(q) - 1.0) / 255.0
}

/// The codec's band-limiting kernel at offset `tau` (8 kHz samples), per 8 kHz sample.
fn codec_kernel(tau: f64) -> f64 {
    if tau.abs() >= CODEC_HALF {
        return 0.0;
    }
    let w = 0.42 + 0.5 * (PI * tau / CODEC_HALF).cos() + 0.08 * (2.0 * PI * tau / CODEC_HALF).cos();
    let x = PI * 2.0 * CODEC_HZ / CODEC_RATE * tau;
    2.0 * CODEC_HZ / CODEC_RATE * sinc(x) * w
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 {
        a.abs()
    } else {
        gcd(b, a % b)
    }
}

/// The 8 kHz codec between the loops, run on the host's sample grid.
struct Codec {
    rate: f64,
    /// Kernel table over [-CODEC_HALF, CODEC_HALF] in steps of 1 / KERNEL_OVER.
    table: Vec<f32>,
    /// Input ring (host samples) and coded-sample ring (8 kHz), indexed by absolute index.
    input: Vec<f32>,
    coded: Vec<f32>,
    /// Next 8 kHz sample to code, and the host latency.
    next_n: i64,
    latency: usize,
    /// At a whole-number host rate `R`, the offset between host sample `k` and codec sample
    /// `n` is `(8000 k - n R) / R` codec samples exactly, and `8000 k - n R` is a multiple of
    /// `g = gcd(8000, R)`: the kernel at every offset that can occur, indexed by
    /// `(8000 k - n R) / g + mid`, with `(R, g, mid)`. `None` at other rates (the kernel is
    /// then interpolated from `table` for each tap).
    exact: Option<(Vec<f32>, i64, i64, i64)>,
}

impl Codec {
    fn new(rate: f64) -> Self {
        let n = (2.0 * CODEC_HALF) as usize * KERNEL_OVER + 2;
        let table = (0..n).map(|i| codec_kernel(i as f64 / KERNEL_OVER as f64 - CODEC_HALF) as f32).collect();
        let latency = (2.0 * CODEC_HALF / CODEC_RATE * rate).ceil() as usize + 2;
        let ring = (latency * 2 + 4096).next_power_of_two();
        let mut c = Self { rate, table, input: vec![0.0; ring], coded: vec![0.0; 1024], next_n: i64::MIN, latency, exact: None };
        let r = rate.round() as i64;
        if (rate - r as f64).abs() < 1e-9 && r > 0 {
            let g = gcd(CODEC_RATE as i64, r);
            let mid = (CODEC_HALF as i64 * r) / g + 1;
            if mid < 1 << 16 {
                let k: Vec<f32> = (0..=2 * mid).map(|i| c.kernel(((i - mid) * g) as f64 / r as f64) as f32).collect();
                c.exact = Some((k, r, g, mid));
            }
        }
        c
    }

    fn kernel(&self, tau: f64) -> f64 {
        let x = (tau + CODEC_HALF) * KERNEL_OVER as f64;
        if x < 0.0 || x >= (self.table.len() - 1) as f64 {
            return 0.0;
        }
        let i = x as usize;
        let f = (x - i as f64) as f32;
        (self.table[i] + (self.table[i + 1] - self.table[i]) * f) as f64
    }

    fn reset(&mut self) {
        self.input.iter_mut().for_each(|v| *v = 0.0);
        self.coded.iter_mut().for_each(|v| *v = 0.0);
        self.next_n = i64::MIN;
    }

    /// Code 8 kHz sample `n` from the input around `n / 8000` s.
    fn code(&mut self, n: i64) {
        let centre = n as f64 / CODEC_RATE * self.rate;
        let reach = CODEC_HALF / CODEC_RATE * self.rate;
        let (k0, k1) = ((centre - reach).ceil() as i64, (centre + reach).floor() as i64);
        let mask = self.input.len() - 1;
        let mut acc = 0.0;
        if let Some((tab, r, g, mid)) = &self.exact {
            let c = CODEC_RATE as i64;
            for k in k0..=k1 {
                let j = (c * k - n * r) / g + mid;
                acc += self.input[(k as usize) & mask] as f64 * tab[j as usize] as f64;
            }
        } else {
            for k in k0..=k1 {
                let tau = (k as f64 / self.rate - n as f64 / CODEC_RATE) * CODEC_RATE;
                acc += self.input[(k as usize) & mask] as f64 * self.kernel(tau);
            }
        }
        // the kernel is per 8 kHz sample; summed over host samples it needs 8000 / rate
        let s = acc * CODEC_RATE / self.rate;
        let cm = self.coded.len() - 1;
        self.coded[(n as usize) & cm] = mu_law(s) as f32;
    }

    /// Take host sample `k` and return the decoded signal `latency` samples back.
    fn tick(&mut self, k: i64, x: f32) -> f32 {
        let mask = self.input.len() - 1;
        self.input[(k as usize) & mask] = x;
        let t = (k - self.latency as i64) as f64 / self.rate;
        let n0 = ((t * CODEC_RATE) - CODEC_HALF).ceil() as i64;
        let n1 = ((t * CODEC_RATE) + CODEC_HALF).floor() as i64;
        if self.next_n == i64::MIN || self.next_n < n0 - 64 {
            self.next_n = n0;
        }
        while self.next_n <= n1 {
            let n = self.next_n;
            self.code(n);
            self.next_n += 1;
        }
        let cm = self.coded.len() - 1;
        let mut acc = 0.0;
        if let Some((tab, r, g, mid)) = &self.exact {
            let ck = CODEC_RATE as i64 * (k - self.latency as i64);
            for n in n0..=n1 {
                let j = (ck - n * r) / g + mid;
                acc += self.coded[(n as usize) & cm] as f64 * tab[j as usize] as f64;
            }
        } else {
            for n in n0..=n1 {
                acc += self.coded[(n as usize) & cm] as f64 * self.kernel(t * CODEC_RATE - n as f64);
            }
        }
        acc as f32
    }
}

/// The line, from the caller's handset to the answering machine's input. Mono.
pub struct PhoneLine {
    first: Fir,
    second: Option<Fir>,
    codec: Option<Codec>,
    noise: NoiseGen,
    noise_rms: f64,
    hum: Oscillator,
    hum_buf: Vec<f64>,
    latency: usize,
    scratch: Vec<f32>,
    hiss: Vec<f32>,
    next: Option<i64>,
}

impl PhoneLine {
    pub fn new(p: &PhoneParams, rate: f64) -> Self {
        let half = ((LINE_HALF as f64 * rate / 48_000.0).ceil() as usize).max(LINE_HALF);
        let w = |f: f64| 2.0 * PI * f.max(1.0);
        let lp = |f: f64| if f < 0.48 * rate { 1.0 } else { 0.0 };
        let (first, second, codec) = match p.exchange {
            Exchange::Analog => {
                let fir = design_fir(half, rate, |f| {
                    let m = Abcd::subscriber_loop(p.loop_km, p.loaded, w(f)).mul(Abcd::subscriber_loop(p.loop_km, p.loaded, w(f)));
                    m.transfer(Z_LINE, Z_LINE).scale(send(f) * xfmr(f) * lp(f))
                });
                (Fir::new(fir), None, None)
            }
            Exchange::Digital => {
                let a = design_fir(half, rate, |f| Abcd::subscriber_loop(p.loop_km, p.loaded, w(f)).transfer(Z_LINE, Z_LINE).scale(send(f) * lp(f)));
                let b = design_fir(half, rate, |f| Abcd::subscriber_loop(p.loop_km, p.loaded, w(f)).transfer(Z_LINE, Z_LINE).scale(xfmr(f) * lp(f)));
                (Fir::new(a), Some(Fir::new(b)), Some(Codec::new(rate)))
            }
        };
        let latency = first.half() + second.as_ref().map_or(0, |f| f.half()) + codec.as_ref().map_or(0, |c| c.latency);
        let phase = 2.0 * PI * Rng::new(p.seed, STREAM_LINE, 1).uniform();
        let hum_amp = DBM0_RMS * 10f64.powf(HUM_DBM0 / 20.0) * std::f64::consts::SQRT_2;
        Self {
            first,
            second,
            codec,
            noise: NoiseGen::new(p.seed, STREAM_LINE),
            noise_rms: DBM0_RMS * 10f64.powf(NOISE_DBM0 / 20.0),
            hum: Oscillator::new(hum_amp, p.mains_hz, phase, rate),
            hum_buf: vec![0.0; super::CHUNK],
            latency,
            scratch: vec![0.0; super::CHUNK],
            hiss: vec![0.0; super::CHUNK],
            next: None,
        }
    }

    pub fn latency(&self) -> usize {
        self.latency
    }

    pub fn restart(&mut self) {
        self.next = None;
    }

    fn reset(&mut self) {
        self.first.reset();
        if let Some(s) = self.second.as_mut() {
            s.reset();
        }
        if let Some(c) = self.codec.as_mut() {
            c.reset();
        }
    }

    /// Mono `input` (programme sample `start` first) into `out`, delayed by `latency()`.
    pub fn process_into(&mut self, input: &[f32], start: i64, out: &mut [f32]) {
        if self.next != Some(start) {
            self.reset();
        }
        let mut done = 0;
        while done < input.len() {
            let n = (input.len() - done).min(super::CHUNK);
            self.chunk(&input[done..done + n], start + done as i64, &mut out[done..done + n]);
            done += n;
        }
        self.next = Some(start + input.len() as i64);
    }

    fn chunk(&mut self, x: &[f32], k0: i64, out: &mut [f32]) {
        let n = x.len();
        let clean: &mut [f32] = &mut self.scratch[..n];
        for (c, v) in clean.iter_mut().zip(x) {
            *c = if v.is_finite() { *v } else { 0.0 };
        }
        self.first.run(clean, out);
        if let Some(codec) = self.codec.as_mut() {
            for (i, v) in out.iter_mut().enumerate() {
                *v = codec.tick(k0 + i as i64, *v);
            }
            let second = self.second.as_mut().unwrap();
            clean.copy_from_slice(out);
            second.run(clean, out);
        }
        let hiss = &mut self.hiss[..n];
        self.noise.fill(k0, hiss);
        let hum = &mut self.hum_buf[..n];
        hum.fill(0.0);
        self.hum.add_to(k0, hum);
        for (i, v) in out.iter_mut().enumerate() {
            *v = (*v as f64 + hiss[i] as f64 * self.noise_rms + hum[i]).clamp(-1.0, 1.0) as f32;
        }
    }
}
