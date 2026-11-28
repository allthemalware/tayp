//! The physics of longitudinal recording and playback, as responses in frequency.
//!
//! Record: the head's field follows Karlqvist's expression for a gap of length `g`. With AC
//! bias a particle is recorded where, as it leaves the gap, the decaying bias field falls
//! through its coercivity (the recording zone, Bertram, *Theory of Magnetic Recording*, ch. 8).
//! The signal field there is the coercivity times the signal-to-bias current ratio, the same at
//! every depth, so the recorded remanence is one memoryless function of the signal current
//! (the anhysteretic curve of aligned uniaxial particles, `tanh`) for every layer of the
//! coating. What differs from layer to layer is linear: where the layer is recorded (a delay),
//! how sharply (the field gradient against the switching-field distribution smears the
//! recording), and whether the bias reaches it at all.
//!
//! Playback: each layer is read through its distance from the head (Wallace's spacing loss
//! `exp(-k d)`), the gap loss `sin(k g / 2) / (k g / 2)` and the azimuth loss
//! `sin(k w tan(a) / 2) / (k w tan(a) / 2)`, `k = 2 pi f / v`.

use std::f64::consts::PI;

/// Layers the coating is divided into.
pub const LAYERS: usize = 8;

/// A complex number, enough for the responses here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct C64 {
    pub re: f64,
    pub im: f64,
}

impl C64 {
    pub const ONE: C64 = C64 { re: 1.0, im: 0.0 };
    pub fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }
    pub fn real(re: f64) -> Self {
        Self { re, im: 0.0 }
    }
    /// `exp(i phi)`.
    pub fn cis(phi: f64) -> Self {
        Self { re: phi.cos(), im: phi.sin() }
    }
    pub fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }
    pub fn scale(self, s: f64) -> Self {
        Self { re: self.re * s, im: self.im * s }
    }
    pub fn conj(self) -> Self {
        Self { re: self.re, im: -self.im }
    }
    pub fn exp(self) -> Self {
        Self::cis(self.im).scale(self.re.exp())
    }
    pub fn sqrt(self) -> Self {
        let r = self.abs().sqrt();
        let a = self.im.atan2(self.re) / 2.0;
        Self::cis(a).scale(r)
    }
    pub fn recip(self) -> Self {
        let d = self.re * self.re + self.im * self.im;
        Self { re: self.re / d, im: -self.im / d }
    }
}

impl std::ops::Add for C64 {
    type Output = C64;
    fn add(self, o: C64) -> C64 {
        C64::new(self.re + o.re, self.im + o.im)
    }
}
impl std::ops::Sub for C64 {
    type Output = C64;
    fn sub(self, o: C64) -> C64 {
        C64::new(self.re - o.re, self.im - o.im)
    }
}
impl std::ops::Mul for C64 {
    type Output = C64;
    fn mul(self, o: C64) -> C64 {
        C64::new(self.re * o.re - self.im * o.im, self.re * o.im + self.im * o.re)
    }
}
impl std::ops::Div for C64 {
    type Output = C64;
    #[allow(clippy::suspicious_arithmetic_impl)]
    fn div(self, o: C64) -> C64 {
        self * o.recip()
    }
}

/// `sin(z) / z`.
pub fn sinc(z: f64) -> f64 {
    if z.abs() < 1e-9 {
        1.0
    } else {
        z.sin() / z
    }
}

/// Karlqvist's longitudinal field of a gap of length `g` at `x` along the tape from the gap
/// centre and `y` from the head, relative to the deep-gap field (all um).
pub fn karlqvist(x: f64, y: f64, g: f64) -> f64 {
    let y = y.max(1e-6);
    (((g / 2.0 + x) / y).atan() + ((g / 2.0 - x) / y).atan()) / PI
}

/// Its derivative along the tape, per um.
pub fn karlqvist_dx(x: f64, y: f64, g: f64) -> f64 {
    let y = y.max(1e-6);
    (y / (y * y + (g / 2.0 + x).powi(2)) - y / (y * y + (g / 2.0 - x).powi(2))) / PI
}

/// Bias field (deep-gap, kA/m) that just brings the field at the back of the coating
/// (`spacing + coating` from the head, at the gap centre) to the coercivity, times `overbias`.
pub fn bias_for(hc: f64, gap: f64, spacing: f64, coating: f64, overbias: f64) -> f64 {
    hc / karlqvist(0.0, spacing + coating, gap) * overbias
}

/// How one layer of the coating is recorded.
#[derive(Clone, Copy, Debug)]
pub struct Layer {
    /// Depth of the layer's middle below the tape surface, um.
    pub depth: f64,
    /// Thickness, um.
    pub thickness: f64,
    /// Whether the bias field reaches the switching fields of any of its particles there.
    pub recorded: bool,
    /// Share of its particles the bias field switches (the switching-field distribution
    /// spreads the coercivity by `sfd` on either side).
    pub share: f64,
    /// Where it is recorded, um past the gap centre.
    pub x: f64,
    /// Width of the recording zone (smear of the recorded wavelength), um.
    pub smear: f64,
}

/// The layers of a coating `coating` thick of coercivity `hc` and switching-field distribution
/// `sfd`, recorded by a head of gap `gap` at spacing `spacing` with deep-gap bias field `hb`.
pub fn record_layers(hc: f64, sfd: f64, coating: f64, gap: f64, spacing: f64, hb: f64) -> [Layer; LAYERS] {
    std::array::from_fn(|i| {
        let thickness = coating / LAYERS as f64;
        let depth = (i as f64 + 0.5) * thickness;
        let y = spacing + depth;
        let target = hc / hb.max(1e-9);
        // the deepest particles the bias reaches: those whose switching field lies below the
        // largest field there, spread uniformly over hc (1 +- sfd)
        let h_max = karlqvist(0.0, y, gap) / target;
        let share = ((h_max - (1.0 - sfd)) / (2.0 * sfd)).clamp(0.0, 1.0);
        let recorded = share > 0.0;
        let (mut x, mut smear) = (0.0, 0.0);
        if recorded {
            // where the field falls through the coercivity, or as far as it reaches
            let target = target.min(karlqvist(0.0, y, gap));
            // the field falls monotonically past the gap centre
            let (mut lo, mut hi) = (0.0, 500.0);
            for _ in 0..60 {
                let mid = 0.5 * (lo + hi);
                if karlqvist(mid, y, gap) > target {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            x = 0.5 * (lo + hi);
            let grad = (karlqvist_dx(x, y, gap) * hb).abs().max(1e-9);
            smear = sfd * hc / (PI * grad);
        }
        Layer { depth, thickness, recorded, share, x, smear }
    })
}

/// Response at wavenumber `k` (rad/um) of the recorded layers read at `pb_spacing`: the sum of
/// each layer's thickness (relative to `ref_coating`), its spacing and smear losses and its
/// place (relative to the layers' mean, so the response carries no bulk delay).
pub fn tape_response(layers: &[Layer], k: f64, pb_spacing: f64, ref_coating: f64) -> C64 {
    let total: f64 = layers.iter().filter(|l| l.recorded).map(|l| l.thickness * l.share).sum();
    if total <= 0.0 {
        return C64::real(0.0);
    }
    let mean_x = layers.iter().filter(|l| l.recorded).map(|l| l.x * l.thickness * l.share).sum::<f64>() / total;
    layers.iter().filter(|l| l.recorded).fold(C64::real(0.0), |acc, l| {
        let mag = l.thickness * l.share / ref_coating * (-k * (pb_spacing + l.depth + l.smear)).exp();
        acc + C64::cis(-k * (l.x - mean_x)).scale(mag)
    })
}

/// Power spectrum of particulate noise read from a coating `coating` thick at `spacing`,
/// relative to its long-wavelength value per um of coating: `exp(-2 k d) (1 - exp(-2 k c)) / (2 k c)`.
pub fn noise_depth(k: f64, spacing: f64, coating: f64) -> f64 {
    let x = 2.0 * k * coating;
    let depth = if x < 1e-9 { 1.0 } else { (1.0 - (-x).exp()) / x };
    (-2.0 * k * spacing).exp() * depth
}

/// Wavenumber (rad/um) of frequency `f` at tape speed `v` (m/s).
pub fn wavenumber(f: f64, v: f64) -> f64 {
    2.0 * PI * f / (v * 1e6)
}

/// Linear-phase FIR of `2 half + 1` taps (delay `half`) whose response at frequency `f` is
/// `resp(f)`, by frequency sampling and a Blackman window.
pub fn design_fir(half: usize, rate: f64, resp: impl Fn(f64) -> C64) -> Vec<f32> {
    let n = 16 * (half + 1);
    let grid: Vec<C64> = (0..=n / 2).map(|m| resp(m as f64 * rate / n as f64)).collect();
    (0..2 * half + 1)
        .map(|j| {
            let t = j as f64 - half as f64;
            let mut acc = grid[0].re;
            for (m, h) in grid.iter().enumerate().take(n / 2).skip(1) {
                let th = 2.0 * PI * m as f64 * t / n as f64;
                acc += 2.0 * (h.re * th.cos() - h.im * th.sin());
            }
            acc += grid[n / 2].re * (PI * t).cos();
            let w = 0.42 + 0.5 * (PI * t / (half as f64 + 1.0)).cos() + 0.08 * (2.0 * PI * t / (half as f64 + 1.0)).cos();
            (acc / n as f64 * w) as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_karlqvist_field_is_full_in_the_gap_and_falls_outside() {
        assert!((karlqvist(0.0, 1e-4, 1.0) - 1.0).abs() < 1e-3);
        assert!(karlqvist(0.0, 0.5, 1.0) < karlqvist(0.0, 0.1, 1.0));
        assert!(karlqvist(2.0, 0.3, 1.0) < karlqvist(0.5, 0.3, 1.0));
        let (x, y, g, e) = (0.8, 0.4, 1.2, 1e-5);
        let num = (karlqvist(x + e, y, g) - karlqvist(x - e, y, g)) / (2.0 * e);
        assert!((num - karlqvist_dx(x, y, g)).abs() < 1e-6);
    }

    #[test]
    fn more_bias_records_deeper_and_further_from_the_gap() {
        let hb = bias_for(28.0, 1.2, 0.2, 5.0, 1.0);
        let full = record_layers(28.0, 0.35, 5.0, 1.2, 0.2, hb * 1.4);
        assert!(full.iter().all(|l| l.share == 1.0));
        let weak = record_layers(28.0, 0.35, 5.0, 1.2, 0.2, hb * 0.6);
        assert!(weak.iter().any(|l| !l.recorded) && weak[0].recorded);
        let more = record_layers(28.0, 0.35, 5.0, 1.2, 0.2, hb * 1.6);
        assert!(more[3].x > full[3].x);
    }

    #[test]
    fn the_fir_follows_the_response() {
        let rate = 48_000.0;
        let h = design_fir(32, rate, |f| C64::real(1.0 / (1.0 + (f / 5000.0).powi(2)).sqrt()));
        for f in [100.0, 5000.0, 12_000.0] {
            let (mut re, mut im) = (0.0, 0.0);
            for (j, t) in h.iter().enumerate() {
                let w = 2.0 * PI * f * (j as f64 - 32.0) / rate;
                re += *t as f64 * w.cos();
                im -= *t as f64 * w.sin();
            }
            let want = 1.0 / (1.0 + (f / 5000.0f64).powi(2)).sqrt();
            assert!((re.hypot(im) - want).abs() < 0.01, "{f}: {} vs {want}", re.hypot(im));
        }
    }
}
