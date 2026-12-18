//! A longitudinal tape deck recording and playing back: the line input through the record
//! amplifier (an optional level control and noise reduction, the record equaliser) into the
//! head's field and the tape's remanence; the transport's speed error; the playback head's
//! losses and the playback equaliser; tape and amplifier noise, dropouts and supply hum.
//!
//! The deck is aligned, as a technician would align it, for one formulation (`recorded_as`) on
//! new heads: the bias that records the whole coating with a margin, a record level that puts
//! the format's reference flux on tape for a -18 dBFS input, and a record equaliser that makes
//! the overall response flat up to the limit of its boost. Everything that departs from that
//! alignment (another formulation, worn or dirty heads, an azimuth error, a bias trim, the
//! playback equaliser set for another tape) changes the sound through the physics of
//! `physics.rs`, not through a rule.

use super::dolby::Dolby;
use super::format::{Format, FormatSpec, Formulation};
use super::physics::{bias_for, design_fir, noise_depth, record_layers, tape_response, wavenumber, Layer, C64};
use super::transport::Transport;
use super::{Fir, Oscillator, CHUNK};
use vhsphys_core::dsp::Biquad;
use vhsphys_core::rng::Rng;
use vhsphys_core::tape_audio::{alpha_of, read_delayed, spacing_taps, Alc, NoiseGen};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Input level that records the format's reference flux, dBFS (rms of a sine).
pub const REF_DBFS: f64 = -18.0;
/// Bias above the one that just reaches the back of the coating, as decks are aligned to overbias. [est]
const OVERBIAS: f64 = 1.25;
/// Largest boost of the record equaliser over its low-frequency gain, and of the playback
/// amplifier's head-loss compensation, dB. [est]
const REC_EQ_MAX_DB: f64 = 15.0;
const HEAD_COMP_MAX_DB: f64 = 6.0;
/// Bandwidth of the playback amplifier (a first-order pole above the equaliser's zero), Hz. [est]
const PB_AMP_HZ: f64 = 40_000.0;
/// Low-frequency limit of the record equaliser's bass boost (the 3180 us turnover's partner), Hz. [est]
const REC_BASS_LIMIT_HZ: f64 = 20.0;
/// Head wear: extra spacing (um) and gap widening (fraction) of a fully worn head; a clog's
/// spacing (um). [est]
const WEAR_SPACING_UM: f64 = 0.3;
const WEAR_GAP: f64 = 0.4;
const CLOG_SPACING_UM: f64 = 0.7;
/// Tape ageing: remanence lost and particulate noise added at the full ageing figure. [est]
const AGE_REMANENCE_LOSS: f64 = 0.15;
const AGE_NOISE: f64 = 0.5;
/// Tape noise (rms per sqrt(Hz) at the output, relative to full scale) of 5 um of ferric oxide
/// on a 600 um track at 4.76 cm/s, and the head amplifier's, on the same track and speed.
/// Set so that a ferric cassette measures about 47 dB unweighted (20 Hz to 20 kHz) below Dolby
/// level and the amplifier lies about 10 dB under the tape. [est]
const TAPE_NOISE: f64 = 7.0e-7;
const AMP_NOISE: f64 = 6.0e-7;
const REF_TRACK_UM: f64 = 600.0;
const REF_SPEED: f64 = 0.047625;
const REF_COATING_UM: f64 = 5.0;
/// Modulation noise: relative fluctuation of the recorded level (white, before the playback losses). [est]
const MOD_NOISE: f64 = 2.0e-3;
/// Level control: threshold (the reference level's peak), ratio, attack and release (ms). [est]
const ALC: (f64, f64, f64, f64) = (0.178, 8.0, 5.0, 1500.0);
/// Supply hum at the output per IRE of the supply model's ripple (as the VHS audio path). [est]
const HUM_PER_IRE: f64 = 1.3e-4;
/// Azimuth errors the latency leaves room for, arcmin.
const AZIMUTH_MAX_ARCMIN: f64 = 60.0;
/// The transport is evaluated every this many samples and interpolated.
const TRANSPORT_STEP: i64 = 16;
/// Half length of the record and playback filters at 48 kHz.
const EQ_HALF: usize = 32;
/// Dropouts: defect cells (um along and across the tape), size law, kinds and cleaning by play,
/// as the VHS tape model. Lift of debris and the coverage of a track as `tape.rs` does it.
const CELL_U: f64 = 2000.0;
const CELL_V: f64 = 1000.0;
const R_MIN_UM: f64 = 3.0;
const R_MAX_UM: f64 = 400.0;
const SIZE_ALPHA: f64 = 2.5;
const VOID_FRACTION: f64 = 0.35;
const WASH_PASSES: f64 = 3.0;
/// The deepest debris lift the dropout filters cover, um.
const LIFT_MAX_UM: f64 = 5.0;
/// Rng streams of the decks (the VHS model uses 11..15, 31..33, 51, 71..72, 121).
const STREAM_REC: u64 = 91;
const STREAM_PLAY: u64 = 92;
const STREAM_NOISE: u64 = 93;
const STREAM_MOD: u64 = 95;
const STREAM_DEFECT: u64 = 97;
const STREAM_HUM: u64 = 98;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DeckParams {
    pub format: Format,
    /// The tape.
    pub formulation: Formulation,
    /// The tape-type switch the recording was made at (bias and equalisation); `None`: the tape's own.
    pub recorded_as: Option<Formulation>,
    /// Playback equaliser time constant, us; `None`: the one the tape was recorded with.
    pub playback_tau_us: Option<f64>,
    /// Bias away from the alignment, dB.
    pub bias_trim_db: f64,
    /// Playback head's azimuth against the recording, arcmin.
    pub azimuth_arcmin: f64,
    pub dolby_record: bool,
    pub dolby_playback: bool,
    /// Automatic record level control (portables, dictation and answering machines).
    pub alc: bool,
    /// 0 = a new transport .. 1 = worn out (wow and flutter between the format's figures; a
    /// stretched tape adds to it, up to the worn figure).
    pub transport_wear: f64,
    /// Scale of the transport's speed error (1 = as worn; 0 = an ideal transport, for measuring).
    pub wow_scale: f64,
    /// 0 .. 1 head wear and clog.
    pub head_wear: f64,
    pub head_clog: f64,
    /// The tape's age, storage (0 dry shelf .. 1 hot attic), quality (dropouts), times played,
    /// stretch (adds to the speed error) and position (m).
    pub tape_age_years: f64,
    pub tape_storage: f64,
    pub tape_quality: f64,
    pub tape_passes: f64,
    pub tape_stretch: f64,
    pub tape_position_m: f64,
    /// The deck's supply: age, inside temperature, mains frequency and sag, switch-mode or not.
    pub deck_age_years: f64,
    pub deck_temp_c: f64,
    pub mains_hz: f64,
    pub mains_sag: f64,
    pub psu_smps: bool,
    pub seed: u64,
}

impl Default for DeckParams {
    fn default() -> Self {
        Self {
            format: Format::Cassette,
            formulation: Formulation::Ferric,
            recorded_as: None,
            playback_tau_us: None,
            bias_trim_db: 0.0,
            azimuth_arcmin: 0.0,
            dolby_record: false,
            dolby_playback: false,
            alc: false,
            transport_wear: 0.0,
            wow_scale: 1.0,
            head_wear: 0.0,
            head_clog: 0.0,
            tape_age_years: 0.0,
            tape_storage: 0.0,
            tape_quality: 0.8,
            tape_passes: 1.0,
            tape_stretch: 0.0,
            tape_position_m: 20.0,
            deck_age_years: 2.0,
            deck_temp_c: 40.0,
            mains_hz: 60.0,
            mains_sag: 0.0,
            psu_smps: false,
            seed: 1,
        }
    }
}

/// Ageing figure of a tape (as `condition.rs` derives it for VHS).
fn tape_ageing(p: &DeckParams) -> f64 {
    (p.tape_age_years / 30.0).min(1.5) * (0.4 + 1.2 * p.tape_storage)
}

/// The speed error of the whole transport (both passes), rms fraction.
fn wow_rms(f: &FormatSpec, p: &DeckParams) -> f64 {
    let wear = (p.transport_wear + 0.4 * p.tape_stretch).clamp(0.0, 1.0);
    (f.wow_new + (f.wow_worn - f.wow_new) * wear) * p.wow_scale.clamp(0.0, 1.0)
}

#[derive(Clone, Copy, Debug)]
struct Defect {
    u: f64,
    v: f64,
    r: f64,
    void: bool,
    strength: f64,
}

/// Per-channel state.
struct Chan {
    alc: Alc,
    enc: Dolby,
    dec: Dolby,
    rec_lf: Option<Biquad>,
    rec_std: Biquad,
    pb_eq: Biquad,
    rec_eq: Fir,
    /// Remanence before the variable delay.
    hist: Vec<f32>,
    play: Fir,
    hist_drop: Vec<f32>,
    noise_fir: Fir,
    pb_lf: Option<Biquad>,
    noise: NoiseGen,
    modn: NoiseGen,
    /// Extra delay of this channel's track from the azimuth error, samples.
    skew: f64,
    /// Lateral band of the track, um across the tape.
    band: (f64, f64),
}

/// Working buffers, sized once.
struct Scratch {
    grid: Vec<f64>,
    delays: Vec<f64>,
    a: Vec<f32>,
    b: Vec<f32>,
    c: Vec<f32>,
    w: Vec<f32>,
    buf: Vec<f32>,
    hiss: Vec<f32>,
    modn: Vec<f32>,
    defects: Vec<Defect>,
    cover: Vec<f64>,
    lift: Vec<f64>,
    alpha: Vec<f32>,
    cover32: Vec<f32>,
    mag: Vec<f32>,
    hum: Vec<f64>,
}

/// One deck and tape.
pub struct TapeDeck {
    p: DeckParams,
    rate: f64,
    channels: usize,
    speed: f64,
    /// Tanh drive of the recording (its argument per unit of record current) and the output
    /// scale of the remanence (the tape's remanence over the aligned tape's, over the drive
    /// at alignment).
    drive: f64,
    out_scale: f64,
    rec: Transport,
    play: Transport,
    max_dev: f64,
    base_delay: usize,
    loss: DropoutLoss,
    defect_density: f64,
    hum: Vec<Oscillator>,
    chan: Vec<Chan>,
    scratch: Scratch,
    next: Option<i64>,
}

impl TapeDeck {
    /// The deck of `p` at `rate` Hz with `channels` channels (1, or 2 on a stereo format).
    pub fn new(p: &DeckParams, rate: f64, channels: usize) -> Self {
        let f = p.format.spec();
        let channels = if f.stereo { channels.clamp(1, 2) } else { 1 };
        let tape = p.formulation.spec();
        let aligned = p.recorded_as.unwrap_or(p.formulation);
        let cal = aligned.spec();
        let v = f.speed_m_s;
        let width = if channels == 2 { f.track_stereo_um } else { f.track_mono_um };
        let coating = f.coating_um[p.formulation.index()];
        let cal_coating = f.coating_um[aligned.index()];

        // heads as they are, and new for the alignment
        let spacing = f.spacing_um + WEAR_SPACING_UM * p.head_wear + CLOG_SPACING_UM * p.head_clog;
        let gap_rec = f.gap_rec_um * (1.0 + WEAR_GAP * p.head_wear);
        let gap_pb = f.gap_pb_um * (1.0 + WEAR_GAP * p.head_wear);
        let hb_cal = bias_for(cal.hc_ka_m, f.gap_rec_um, f.spacing_um, cal_coating, OVERBIAS);
        let hb = hb_cal * 10f64.powf(p.bias_trim_db / 20.0);
        let cal_layers = record_layers(cal.hc_ka_m, cal.sfd, cal_coating, f.gap_rec_um, f.spacing_um, hb_cal);
        let layers = record_layers(tape.hc_ka_m, tape.sfd, coating, gap_rec, spacing, hb);

        // equalisation: the recording follows the time constant of the switch it was made at,
        // the playback the one the playback switch is at
        let tau_rec = f.tau_hf_us[aligned.index()] * 1e-6;
        let tau_pb = p.playback_tau_us.map_or(tau_rec, |t| t * 1e-6);
        let azimuth = (p.azimuth_arcmin / 60.0).to_radians().tan();
        let k_of = |fr: f64| wavenumber(fr, v);
        let nyq = |fr: f64| if fr < 0.49 * rate { 1.0 } else { 0.0 };
        let tape_read = |l: &[Layer], fr: f64, d: f64, g: f64, az: f64| {
            let k = k_of(fr);
            tape_response(l, k, d, cal_coating) * C64::real(super::physics::sinc(k * g / 2.0) * super::physics::sinc(k * width * az / 2.0))
        };
        let eq_pb = |fr: f64, tau: f64| C64::new(1.0, 2.0 * PI * fr * tau);
        let limit = |x: f64, max_db: f64| {
            let m = 10f64.powf(max_db / 20.0);
            x / (1.0 + (x / m).powi(2)).sqrt() * (1.0 + (1.0 / m).powi(2)).sqrt()
        };
        // the playback amplifier compensates the new head's spacing and gap losses, within its range
        let head_comp = |fr: f64| {
            let k = k_of(fr);
            limit(1.0 / ((-k * f.spacing_um).exp() * super::physics::sinc(k * f.gap_pb_um / 2.0)).max(1e-6), HEAD_COMP_MAX_DB)
        };
        // The standard's networks are first-order circuits (`rec_std`, `pb_eq`, and the bass
        // turnover); the filters designed here carry the tape and the heads.
        let p0 = tape_read(&cal_layers, 400.0, f.spacing_um, f.gap_pb_um, 0.0).abs() * head_comp(400.0);
        let sc = |fr: f64| tape_response(&cal_layers, k_of(fr), 0.0, cal_coating).abs();
        let sc0 = sc(400.0);
        let half = ((EQ_HALF as f64 * rate / 48_000.0).round() as usize).max(EQ_HALF);
        // record equaliser: together with the standard's high-frequency cut it puts the standard's
        // flux on the aligned tape (whose short-circuit flux response is `sc`), within its boost
        let n400 = eq_pb(400.0, tau_rec).abs();
        // (a corner past the Nyquist frequency, at a very low sample rate, would be unstable)
        let max_hz = 0.45 * rate;
        let rec_std = Biquad::one_pole_lp((1.0 / (2.0 * PI * tau_rec)).min(max_hz), rate).scaled(n400);
        let pb_eq = Biquad::first_order_pz((1.0 / tau_pb).min(2.0 * PI * max_hz), 2.0 * PI * max_hz.min(PB_AMP_HZ.max(0.25 * rate)), rate).scaled(1.0 / n400);
        // the circuits' digital twins are exact at low frequencies and warp towards the Nyquist
        // frequency; the filters below carry the ratio to the analog networks
        let iir = |b: &Biquad, fr: f64| {
            let (re, im) = b.response(fr.min(0.499 * rate), rate);
            re.hypot(im).max(1e-9)
        };
        let rec_fix = |fr: f64| n400 / eq_pb(fr, tau_rec).abs() / iir(&rec_std, fr);
        let pb_fix = |fr: f64| eq_pb(fr, tau_pb).abs() / (1.0 + (fr / PB_AMP_HZ).powi(2)).sqrt() / n400 / iir(&pb_eq, fr);
        let rec_taps = design_fir(half, rate, |fr| {
            let std = eq_pb(400.0, tau_rec).abs() / eq_pb(fr, tau_rec).abs();
            let want = std * sc0 / sc(fr).max(1e-9);
            C64::real(limit(want, REC_EQ_MAX_DB) / std * rec_fix(fr) * nyq(fr))
        });
        let play_taps = design_fir(half, rate, |fr| tape_read(&layers, fr, spacing, gap_pb, azimuth).scale(head_comp(fr) * pb_fix(fr) * nyq(fr) / p0));

        // noise: particulate noise of the whole coating read through the playback losses, and the
        // head amplifier's, whose share grows as the head's output falls with speed and width
        let ageing = tape_ageing(p);
        let tape_n = TAPE_NOISE * tape.noise * (1.0 + AGE_NOISE * ageing) * (REF_TRACK_UM / width).sqrt() * (REF_SPEED / v).sqrt() * (coating / REF_COATING_UM).sqrt();
        let amp_n = AMP_NOISE * (REF_TRACK_UM / width) * (REF_SPEED / v);
        let noise_taps = design_fir(half, rate, |fr| {
            let k = k_of(fr);
            let read = super::physics::sinc(k * gap_pb / 2.0) * super::physics::sinc(k * width * azimuth / 2.0);
            let tape_psd = tape_n * tape_n * noise_depth(k, spacing, coating) * read * read;
            let amp_psd = amp_n * amp_n;
            let eq = head_comp(fr) * pb_fix(fr) / p0;
            // a filter fed with unit white noise gives a one-sided density of 2 / rate per Hz
            C64::real(((tape_psd + amp_psd) * rate / 2.0).sqrt() * eq * nyq(fr))
        });

        // the record level: the reference input puts the reference flux on the aligned tape
        let r_ref = 10f64.powf(REF_DBFS / 20.0);
        let full_flux = cal.br_t * cal_coating * 1e-6 * 1e9; // nWb/m
        let drive_cal = f.ref_flux_nwb_m / (full_flux * r_ref);
        // the recording field is the coercivity times the signal-to-bias ratio: more bias, less drive
        let drive = drive_cal * hb_cal / hb;
        let remanence = tape.br_t / cal.br_t * (1.0 - AGE_REMANENCE_LOSS * ageing.min(1.0));
        let out_scale = remanence / drive_cal;

        let tau_lf = f.tau_lf_us.map(|t| t * 1e-6);
        let wow = wow_rms(&f, p) / std::f64::consts::SQRT_2;
        let rec = Transport::new(p.seed, STREAM_REC, v, f.capstan_mm, f.roller_mm, wow);
        let play = Transport::new(p.seed, STREAM_PLAY, v, f.capstan_mm, f.roller_mm, wow);
        // the latency depends on the format and the rate only: room for the worst transport and azimuth
        let worst = f.wow_worn / std::f64::consts::SQRT_2;
        // the recording and the playback pass are independent: their variances add
        let bound = std::f64::consts::SQRT_2 * Transport::bound(v, f.capstan_mm, f.roller_mm, worst);
        let skew_max = f.track_pitch_um * (AZIMUTH_MAX_ARCMIN / 60.0).to_radians().tan() / (v * 1e6);
        let base_delay = ((bound + skew_max) * rate).ceil() as usize + 4;
        let max_dev = bound;
        let skew_of = |c: usize| {
            if channels == 2 {
                (c as f64 - 0.5) * f.track_pitch_um * azimuth / (v * 1e6) * rate
            } else {
                0.0
            }
        };
        let band_of = |c: usize| {
            if channels == 2 {
                let lo = c as f64 * f.track_pitch_um;
                (lo, lo + f.track_stereo_um)
            } else {
                (0.0, f.track_mono_um)
            }
        };

        // dropouts: the debris lift's loss rate covers up to `LIFT_MAX_UM` at this speed
        let alpha_max = alpha_of(LIFT_MAX_UM, rate, v);
        let drop_half = ((6.0 * alpha_max).ceil() as usize).clamp(24, 160);
        let loss = DropoutLoss::new(drop_half, alpha_max / 7.0);
        let defect_density = 0.004 * (1.5 - p.tape_quality) * (1.0 + 6.0 * ageing);

        // supply hum from the same supply model as the VHS deck
        let ecap = vhsphys_core::ntsc::condition::electrolytic(p.deck_age_years, p.deck_temp_c);
        let sup = vhsphys_core::ntsc::condition::supply(ecap.c_ratio, ecap.esr_mult, p.mains_hz, p.mains_sag, p.psu_smps);
        let peaky = (0.3 + 0.7 * (ecap.esr_mult - 1.0) / 14.0).min(1.0);
        let phase = 2.0 * PI * Rng::new(p.seed, STREAM_HUM, 0).uniform();
        let amp = sup.hum_ire * HUM_PER_IRE;
        let hum = if p.mains_hz > 0.0 && amp > 0.0 {
            [(1.0, 0.4), (2.0, 1.0), (4.0, 0.5 * peaky), (6.0, 0.25 * peaky)]
                .iter()
                .filter(|(h, rel)| h * p.mains_hz < rate / 2.0 && *rel > 0.0)
                .map(|(h, rel)| Oscillator::new(amp * rel, h * p.mains_hz, h * phase, rate))
                .collect()
        } else {
            vec![]
        };

        let hist_len = 2 * base_delay + 8;
        let chan = (0..channels)
            .map(|c| Chan {
                alc: Alc::new(ALC.0, ALC.1, ALC.2, ALC.3, rate),
                enc: Dolby::new(rate),
                dec: Dolby::new(rate),
                rec_lf: tau_lf.map(|t| {
                    // (1 + s t) / (1 + s t_b) scaled to unity in the midband: the bass boost of the
                    // recorded flux below the 3180 us turnover, limited
                    let tb = 1.0 / (2.0 * PI * REC_BASS_LIMIT_HZ);
                    Biquad::first_order_pz(1.0 / t, 1.0 / tb, rate).scaled(tb / t)
                }),
                rec_std,
                pb_eq,
                rec_eq: Fir::new(rec_taps.clone()),
                hist: vec![0.0; hist_len],
                play: Fir::new(play_taps.clone()),
                hist_drop: vec![0.0; 2 * drop_half],
                noise_fir: Fir::new(noise_taps.clone()),
                pb_lf: tau_lf.map(|t| Biquad::one_pole_hp(1.0 / (2.0 * PI * t), rate)),
                noise: NoiseGen::new(p.seed, STREAM_NOISE + c as u64),
                modn: NoiseGen::new(p.seed, STREAM_MOD + c as u64),
                skew: skew_of(c),
                band: band_of(c),
            })
            .collect();
        let v32 = |n: usize| Vec::with_capacity(n);
        let scratch = Scratch {
            grid: Vec::with_capacity(CHUNK / TRANSPORT_STEP as usize + 3),
            delays: Vec::with_capacity(CHUNK),
            a: v32(CHUNK),
            b: v32(CHUNK),
            c: v32(CHUNK),
            w: v32(CHUNK),
            buf: v32(hist_len + 2 * drop_half + CHUNK),
            hiss: v32(CHUNK),
            modn: v32(CHUNK),
            defects: Vec::with_capacity(64),
            cover: Vec::with_capacity(CHUNK),
            lift: Vec::with_capacity(CHUNK),
            alpha: v32(CHUNK),
            cover32: v32(CHUNK),
            mag: v32(CHUNK),
            hum: Vec::with_capacity(CHUNK),
        };
        let mut d = Self {
            p: p.clone(),
            rate,
            channels,
            speed: v,
            drive,
            out_scale,
            rec,
            play,
            max_dev,
            base_delay,
            loss,
            defect_density,
            hum,
            chan,
            scratch,
            next: None,
        };
        d.reset();
        d
    }

    /// Channels this deck processes (a mono format plays one).
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Samples from the line input to the line output: the transport's room plus the
    /// record and playback filters and the dropout filter. Depends on the format and the rate only.
    pub fn latency(&self) -> usize {
        let c = &self.chan[0];
        self.base_delay + c.rec_eq.half() + c.play.half() + self.loss.half
    }

    /// Start from empty tape on the next call.
    pub fn restart(&mut self) {
        self.next = None;
    }

    fn reset(&mut self) {
        for c in self.chan.iter_mut() {
            c.alc.env = 0.0;
            c.enc.reset();
            c.dec.reset();
            if let Some(b) = c.rec_lf.as_mut() {
                b.reset();
            }
            if let Some(b) = c.pb_lf.as_mut() {
                b.reset();
            }
            c.rec_std.reset();
            c.pb_eq.reset();
            c.rec_eq.reset();
            c.play.reset();
            c.noise_fir.reset();
            c.hist.iter_mut().for_each(|v| *v = 0.0);
            c.hist_drop.iter_mut().for_each(|v| *v = 0.0);
        }
    }

    /// Process `interleaved` (frames x channels; its first frame is programme sample `start`)
    /// into `out`, delayed by `latency()`. Any split of the stream gives the same output.
    pub fn process_into(&mut self, interleaved: &[f32], start: i64, out: &mut [f32]) {
        assert_eq!(interleaved.len(), out.len());
        let ch = self.channels;
        let frames = interleaved.len() / ch;
        out[frames * ch..].iter_mut().for_each(|v| *v = 0.0);
        if self.next != Some(start) {
            self.reset();
        }
        let mut done = 0;
        while done < frames {
            let n = (frames - done).min(CHUNK);
            self.chunk(&interleaved[done * ch..(done + n) * ch], start + done as i64, &mut out[done * ch..(done + n) * ch]);
            done += n;
        }
        self.next = Some(start + frames as i64);
    }

    pub fn process(&mut self, interleaved: &[f32], start: i64) -> Vec<f32> {
        let mut out = vec![0.0; interleaved.len()];
        self.process_into(interleaved, start, &mut out);
        out
    }

    /// Delay of the tape (both passes) for samples `n0 .. n0 + len`, on a grid anchored at zero.
    fn transport(&self, n0: i64, len: usize, grid: &mut Vec<f64>, out: &mut Vec<f64>) {
        let (g0, g1) = (n0.div_euclid(TRANSPORT_STEP), (n0 + len as i64 - 1).div_euclid(TRANSPORT_STEP) + 1);
        grid.clear();
        grid.extend((g0..=g1).map(|g| {
            let t = (g * TRANSPORT_STEP) as f64 / self.rate;
            (self.rec.delay(t) + self.play.delay(t)).clamp(-self.max_dev, self.max_dev)
        }));
        out.clear();
        out.extend((0..len as i64).map(|i| {
            let k = n0 + i;
            let (g, fr) = (k.div_euclid(TRANSPORT_STEP), k.rem_euclid(TRANSPORT_STEP) as f64 / TRANSPORT_STEP as f64);
            let j = (g - g0) as usize;
            self.base_delay as f64 + (grid[j] * (1.0 - fr) + grid[j + 1] * fr) * self.rate
        }));
    }

    /// Defects of the tape in cell `(iu, iv)`, as the VHS tape draws them.
    fn cell(&self, iu: i64, iv: i64, out: &mut Vec<Defect>) {
        let mut rng = Rng::new(self.p.seed, STREAM_DEFECT, iu.wrapping_mul(100_003).wrapping_add(iv));
        let lam = self.defect_density * CELL_U * CELL_V / 1.0e6;
        for _ in 0..rng.poisson(lam) {
            let u = (iu as f64 + rng.uniform()) * CELL_U;
            let v = (iv as f64 + rng.uniform()) * CELL_V;
            let r = rng.power_law(SIZE_ALPHA, R_MIN_UM, R_MAX_UM);
            let void = rng.uniform() < VOID_FRACTION;
            let stick = rng.uniform();
            let ln = rng.gauss() as f64;
            if !void && stick > (-self.p.tape_passes / WASH_PASSES).exp() * 0.9 + 0.1 {
                continue;
            }
            let strength = if void { (0.8 + 0.2 * stick).min(1.0) } else { (0.25 * (r / 20.0).powf(0.6) * (0.5 * ln).exp()).clamp(0.03, 3.0) };
            out.push(Defect { u, v, r, void, strength });
        }
    }

    /// Extra loss rate, covered fraction and level factor of the track in `band` over samples
    /// `k0 .. k0 + len` into the scratch (as the VHS linear track); false when nothing touches it.
    fn defects(&self, band: (f64, f64), k0: i64, len: usize, s: &mut Scratch) -> bool {
        if self.defect_density <= 0.0 {
            return false;
        }
        let (v0, v1) = band;
        let (centre, half) = ((v0 + v1) / 2.0, (v1 - v0) / 2.0);
        let um_per_sample = self.speed * 1e6 / self.rate;
        let pos = self.p.tape_position_m * 1e6;
        let u_at = |k: i64| pos + k as f64 * um_per_sample;
        let (u0, u1) = (u_at(k0) - R_MAX_UM, u_at(k0 + len as i64) + R_MAX_UM);
        let (w0, w1) = (v0 - R_MAX_UM, v1 + R_MAX_UM);
        s.defects.clear();
        let width = self.p.format.spec().tape_width_um;
        for iu in (u0 / CELL_U).floor().max(0.0) as i64..=(u1 / CELL_U).floor() as i64 {
            for iv in (w0 / CELL_V).floor().max(0.0) as i64..=(w1 / CELL_V).floor() as i64 {
                if iv as f64 * CELL_V <= width {
                    self.cell(iu, iv, &mut s.defects);
                }
            }
        }
        let mut touched = false;
        for i in 0..s.defects.len() {
            let d = s.defects[i];
            let rho = d.v - centre;
            if rho.abs() >= d.r + half {
                continue;
            }
            let ka = (((d.u - d.r - pos) / um_per_sample).ceil() as i64).max(k0);
            let kb = (((d.u + d.r - pos) / um_per_sample).floor() as i64).min(k0 + len as i64 - 1);
            for k in ka..=kb {
                if !touched {
                    s.cover.clear();
                    s.cover.resize(len, 0.0);
                    s.lift.clear();
                    s.lift.resize(len, 0.0);
                    s.mag.clear();
                    s.mag.resize(len, 1.0);
                    touched = true;
                }
                let i = (k - k0) as usize;
                let ds = u_at(k) - d.u;
                let hc = (d.r * d.r - ds * ds).max(0.0).sqrt();
                let frac = ((rho + hc).min(half) - (rho - hc).max(-half)).max(0.0) / (2.0 * half);
                if d.void {
                    s.mag[i] *= (1.0 - d.strength * frac.min(1.0)) as f32;
                } else {
                    let x = ds / d.r;
                    s.cover[i] += frac;
                    s.lift[i] += frac * d.strength * (1.0 - x * x).powi(2);
                }
            }
        }
        if touched {
            let (rate, v) = (self.rate, self.speed);
            s.alpha.clear();
            s.alpha.extend(s.lift.iter().zip(&s.cover).map(|(l, c)| if *c > 0.0 { alpha_of(l / c, rate, v) as f32 } else { 0.0 }));
            s.cover32.clear();
            s.cover32.extend(s.cover.iter().map(|c| c.min(1.0) as f32));
        }
        touched
    }

    fn chunk(&mut self, x: &[f32], n0: i64, out: &mut [f32]) {
        let ch = self.channels;
        let len = out.len() / ch;
        let mut s = std::mem::replace(&mut self.scratch, Scratch::empty());
        self.transport(n0, len, &mut s.grid, &mut s.delays);
        // the supply's hum, the same on every channel
        s.hum.clear();
        s.hum.resize(len, 0.0);
        for o in self.hum.iter_mut() {
            o.add_to(n0, &mut s.hum);
        }
        let mut chans = std::mem::take(&mut self.chan);
        let half_drop = self.loss.half;
        let (drive, out_scale) = (self.drive, self.out_scale);
        for (c, st) in chans.iter_mut().enumerate() {
            // 1. record amplifier: level control, noise reduction, the bass turnover of the record equaliser
            s.a.clear();
            for i in 0..len {
                let v = x[i * ch + c];
                let mut v = if v.is_finite() { v as f64 } else { 0.0 };
                if self.p.alc {
                    v = st.alc.tick(v);
                }
                if self.p.dolby_record {
                    v = st.enc.encode(v);
                }
                if let Some(b) = st.rec_lf.as_mut() {
                    v = b.tick(v);
                }
                v = st.rec_std.tick(v);
                s.a.push(v as f32);
            }
            // 2. record equaliser, then the remanence the head's field leaves on the tape
            s.b.clear();
            s.b.resize(len, 0.0);
            st.rec_eq.run(&s.a, &mut s.b);
            s.modn.clear();
            s.modn.resize(len, 0.0);
            st.modn.fill(n0, &mut s.modn);
            for i in 0..len {
                let m = (drive * s.b[i] as f64).tanh() * out_scale;
                s.b[i] = (m * (1.0 + MOD_NOISE * s.modn[i] as f64)) as f32;
            }
            // 3. the transport: a variable delay, the same for both tracks, shifted by the azimuth skew
            let h = st.hist.len();
            s.buf.clear();
            s.buf.extend_from_slice(&st.hist);
            s.buf.extend_from_slice(&s.b);
            s.c.clear();
            for i in 0..len {
                s.c.push(read_delayed(&s.buf, h + i, s.delays[i] + st.skew));
            }
            st.hist.copy_from_slice(&s.buf[len..]);
            // 4. playback head and equaliser
            s.w.clear();
            s.w.resize(len, 0.0);
            st.play.run(&s.c, &mut s.w);
            // 5. dropouts: debris lifts the tape off the head, voids take the level away
            s.buf.clear();
            s.buf.extend_from_slice(&st.hist_drop);
            s.buf.extend_from_slice(&s.w);
            let dirty = self.defects(st.band, n0 - half_drop as i64, len, &mut s);
            if dirty {
                self.loss.apply(&s.buf, &s.alpha, &s.cover32, &mut s.c);
                for (v, m) in s.c.iter_mut().zip(&s.mag) {
                    *v *= m;
                }
            } else {
                for i in 0..len {
                    s.c[i] = s.buf[half_drop + i];
                }
            }
            let keep = s.buf.len() - 2 * half_drop;
            st.hist_drop.copy_from_slice(&s.buf[keep..]);
            // 6. tape and amplifier noise, the bass end of the playback equaliser, noise reduction, hum
            s.hiss.clear();
            s.hiss.resize(len, 0.0);
            st.noise.fill(n0, &mut s.hiss);
            s.w.clear();
            s.w.resize(len, 0.0);
            st.noise_fir.run(&s.hiss, &mut s.w);
            for i in 0..len {
                let mut y = st.pb_eq.tick(s.c[i] as f64 + s.w[i] as f64);
                if let Some(b) = st.pb_lf.as_mut() {
                    y = b.tick(y);
                }
                if self.p.dolby_playback {
                    y = st.dec.decode(y);
                }
                y += s.hum[i];
                out[i * ch + c] = y.clamp(-1.0, 1.0) as f32;
            }
        }
        self.chan = chans;
        self.scratch = s;
    }
}

/// The spacing loss of debris on a clean head, as `vhsphys_core::tape_audio::SpacingLoss` with no
/// permanent loss (`alpha_static = 0`), whose nodes and taps it repeats: node 0 is then the
/// identity, so a sample nothing touches is the input itself, and only the touched samples pay
/// for the filters.
struct DropoutLoss {
    half: usize,
    nodes: Vec<f64>,
    taps: Vec<Vec<f32>>,
    dot: fn(&[f32], &[f32]) -> f32,
}

impl DropoutLoss {
    /// `SpacingLoss`'s node spacing (`ALPHA_FIRST`, `ALPHA_RATIO`, `ALPHA_MAX` in vhs-phys).
    const FIRST: f64 = 0.04;
    const RATIO: f64 = 1.6;
    const MAX: f64 = 7.0;

    fn new(half: usize, scale: f64) -> Self {
        let mut nodes = vec![0.0];
        let mut a = Self::FIRST * scale;
        while a < Self::MAX * scale * Self::RATIO.sqrt() {
            nodes.push(a);
            a *= Self::RATIO;
        }
        let taps = nodes.iter().map(|e| spacing_taps(*e, half)).collect();
        Self { half, nodes, taps, dot: super::dot_fn() }
    }

    /// As `SpacingLoss::apply` with `dirt`: `x` holds `2 half` past samples and the new ones.
    fn apply(&self, x: &[f32], extra: &[f32], cover: &[f32], out: &mut [f32]) {
        let len = 2 * self.half + 1;
        for (i, o) in out.iter_mut().enumerate() {
            let clean = x[i + self.half];
            let (e, c) = (extra[i] as f64, cover[i]);
            *o = if e <= 0.0 || c <= 0.0 {
                clean
            } else {
                let win = &x[i..i + len];
                let j = match self.nodes.iter().position(|n| *n > e) {
                    None => self.nodes.len() - 1,
                    Some(j) => j - 1,
                };
                let lossy = if j + 1 >= self.nodes.len() {
                    (self.dot)(&self.taps[j], win)
                } else {
                    let w = ((e - self.nodes[j]) / (self.nodes[j + 1] - self.nodes[j])) as f32;
                    (1.0 - w) * (self.dot)(&self.taps[j], win) + w * (self.dot)(&self.taps[j + 1], win)
                };
                clean + c * (lossy - clean)
            };
        }
    }
}

impl Scratch {
    fn empty() -> Self {
        Self {
            grid: Vec::new(),
            delays: Vec::new(),
            a: Vec::new(),
            b: Vec::new(),
            c: Vec::new(),
            w: Vec::new(),
            buf: Vec::new(),
            hiss: Vec::new(),
            modn: Vec::new(),
            defects: Vec::new(),
            cover: Vec::new(),
            lift: Vec::new(),
            alpha: Vec::new(),
            cover32: Vec::new(),
            mag: Vec::new(),
            hum: Vec::new(),
        }
    }
}
