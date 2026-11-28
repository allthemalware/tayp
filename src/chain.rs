//! The signal path as a list of stages, each with its own latency: the telephone line (when
//! there is one), the machine for every generation, and the machine of a final copy. Stereo runs
//! between the stages; a mono stage records the sum of the two channels at half level, as a mono
//! deck's line input takes a stereo source, and plays it on both.

use crate::params::*;
use std::ops::RangeInclusive;
use crate::machines::{DeckParams, Exchange, Format, Formulation, PhoneLine, PhoneParams, TapeDeck};

pub mod ntsc_deck {
    use vhsphys_core::ntsc as eng;
    include!("deck.rs");
}

pub mod pal_deck {
    use vhsphys_core::pal as eng;
    include!("deck.rs");
}

/// One stage of the path.
enum Stage {
    Ntsc(ntsc_deck::Processor, usize),
    Pal(pal_deck::Processor, usize),
    Deck(TapeDeck),
    Phone(PhoneLine),
}

impl Stage {
    fn channels(&self) -> usize {
        match self {
            Stage::Ntsc(_, c) | Stage::Pal(_, c) => *c,
            Stage::Deck(d) => d.channels(),
            Stage::Phone(_) => 1,
        }
    }
    fn latency(&self) -> usize {
        match self {
            Stage::Ntsc(p, _) => p.latency(),
            Stage::Pal(p, _) => p.latency(),
            Stage::Deck(d) => d.latency(),
            Stage::Phone(l) => l.latency(),
        }
    }
    fn process_into(&mut self, x: &[f32], start: i64, out: &mut [f32]) {
        match self {
            Stage::Ntsc(p, _) => p.process_into(x, start, out),
            Stage::Pal(p, _) => p.process_into(x, start, out),
            Stage::Deck(d) => d.process_into(x, start, out),
            Stage::Phone(l) => l.process_into(x, start, out),
        }
    }
    fn restart(&mut self) {
        match self {
            Stage::Ntsc(p, _) => p.restart(),
            Stage::Pal(p, _) => p.restart(),
            Stage::Deck(d) => d.restart(),
            Stage::Phone(l) => l.restart(),
        }
    }
}

/// What computes the Hi-Fi fields of one VHS stage, to run on another thread.
#[derive(Clone)]
pub enum FieldSource {
    Ntsc(ntsc_deck::Fields),
    Pal(pal_deck::Fields),
}

/// The ranges of fields to keep around the playhead, the loop start and the parked position.
pub type Windows = [Option<RangeInclusive<i64>>; 3];

/// One computed Hi-Fi field of either raster.
pub enum AnyField {
    Ntsc(ntsc_deck::Field),
    Pal(pal_deck::Field),
}

impl FieldSource {
    pub fn compute(&self, n: i64) -> AnyField {
        match self {
            FieldSource::Ntsc(f) => AnyField::Ntsc(f.compute(n)),
            FieldSource::Pal(f) => AnyField::Pal(f.compute(n)),
        }
    }

    /// Fields read when `frames` frames are processed from absolute sample `start`.
    pub fn fields_for(&self, start: i64, frames: usize) -> RangeInclusive<i64> {
        match self {
            FieldSource::Ntsc(f) => f.fields_for(start, frames),
            FieldSource::Pal(f) => f.fields_for(start, frames),
        }
    }
}

impl AnyField {
    pub fn field(&self) -> i64 {
        match self {
            AnyField::Ntsc(f) => f.field(),
            AnyField::Pal(f) => f.field(),
        }
    }
}

/// The tape format of a format choice (1 to 4).
fn format_of(i: usize) -> Format {
    Format::ALL[(i.max(1) - 1).min(3)]
}

/// Seed of generation `g`, as `config::generation_params` derives it.
fn seed_of(seed: u64, g: usize) -> u64 {
    if g == 0 {
        seed
    } else {
        vhsphys_core::rng::mix(seed ^ (g as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }
}

/// Mains frequency of the room: the standard's, or as chosen, and how far off.
fn mains_hz(s: &Settings) -> f64 {
    let base = match s.index(MAINS_FREQ) {
        1 => 50.0,
        2 => 60.0,
        _ if s.index(STANDARD) == STANDARD_PAL => 50.0,
        _ => 60.0,
    };
    base + s.get(MAINS_DEVIATION)
}

/// The deck and tape of a cassette or reel generation.
pub fn deck_params(s: &Settings, format: Format, seed: u64) -> DeckParams {
    let rec = s.index(RECORDED_AS_TYPE).min(3);
    DeckParams {
        format,
        formulation: Formulation::ALL[s.index(FORMULATION).min(2)],
        recorded_as: (rec > 0).then(|| Formulation::ALL[rec - 1]),
        playback_tau_us: match s.index(PLAYBACK_EQ) {
            1 => Some(120.0),
            2 => Some(70.0),
            _ => None,
        },
        bias_trim_db: s.get(BIAS_TRIM),
        azimuth_arcmin: s.get(AZIMUTH),
        dolby_record: s.on(DOLBY_RECORD),
        dolby_playback: s.on(DOLBY_PLAYBACK),
        alc: s.on(AUTO_LEVEL),
        transport_wear: s.get(TRANSPORT_WEAR),
        wow_scale: 1.0,
        head_wear: s.get(HEAD_WEAR),
        head_clog: s.get(HEAD_CLOG),
        tape_age_years: s.get(TAPE_AGE),
        tape_storage: s.get(TAPE_STORAGE),
        tape_quality: s.get(TAPE_QUALITY),
        tape_passes: s.get(TAPE_PASSES),
        tape_stretch: s.get(TAPE_STRETCH),
        tape_position_m: s.get(TAPE_POSITION),
        deck_age_years: s.get(DECK_AGE),
        deck_temp_c: s.get(DECK_TEMP),
        mains_hz: mains_hz(s),
        mains_sag: s.get(MAINS_SAG),
        psu_smps: s.on(PSU_SMPS),
        seed,
    }
}

/// The final copy's machine: the same room and deck wear, a new tape of the format's
/// ordinary kind, recorded and played on the same machine; a microcassette machine records
/// with its automatic level.
fn copy_params(s: &Settings, format: Format, seed: u64) -> DeckParams {
    DeckParams {
        formulation: Formulation::Ferric,
        recorded_as: None,
        playback_tau_us: None,
        bias_trim_db: 0.0,
        azimuth_arcmin: 0.0,
        dolby_record: false,
        dolby_playback: false,
        alc: format == Format::Microcassette,
        tape_age_years: 0.0,
        tape_storage: 0.0,
        tape_quality: 0.8,
        tape_passes: 1.0,
        tape_stretch: 0.0,
        ..deck_params(s, format, seed)
    }
}

pub struct Chain {
    stages: Vec<Stage>,
    /// Latency of the stages before each one: stage `i` plays programme sample `k - offsets[i]`
    /// when the host's sample `k` enters, as the command line's chain of generations does.
    offsets: Vec<i64>,
    latency: usize,
    /// Each stage's Hi-Fi field source (`None` for all but VHS stages playing Hi-Fi), made once so
    /// the audio thread can work out the fields' windows without copying anything.
    sources: Vec<Option<FieldSource>>,
    layout: [usize; 4],
    max_frames: usize,
    a: Vec<f32>,
    b: Vec<f32>,
    mono_in: Vec<f32>,
    mono_out: Vec<f32>,
}

impl Chain {
    /// The path for `settings` at `rate`, for host blocks of at most `max_frames` frames.
    pub fn new(settings: &Settings, rate: f64, max_frames: usize) -> Result<Self, String> {
        let mut stages = Vec::new();
        let seed = settings.seed();
        let gens = settings.generations();
        if settings.phone_line() > 0 {
            let p = PhoneParams {
                exchange: if settings.phone_line() == 2 { Exchange::Digital } else { Exchange::Analog },
                loop_km: settings.get(LINE_KM),
                loaded: settings.on(LINE_LOADED),
                mains_hz: mains_hz(settings),
                seed,
            };
            stages.push(Stage::Phone(PhoneLine::new(&p, rate)));
        }
        let vhs = |s: &Settings, stages: &mut Vec<Stage>| -> Result<(), String> {
            let ch = s.channels();
            if s.index(STANDARD) == STANDARD_PAL {
                stages.extend(pal_deck::build(s, rate)?.into_iter().map(|p| Stage::Pal(p, ch)));
            } else {
                stages.extend(ntsc_deck::build(s, rate)?.into_iter().map(|p| Stage::Ntsc(p, ch)));
            }
            Ok(())
        };
        match settings.format() {
            FORMAT_VHS => vhs(settings, &mut stages)?,
            FORMAT_NONE => {}
            f => {
                for g in 0..gens {
                    stages.push(Stage::Deck(TapeDeck::new(&deck_params(settings, format_of(f), seed_of(seed, g)), rate, settings.channels())));
                }
            }
        }
        if let Some(c) = settings.copy_onto() {
            let copy_seed = seed_of(seed, gens);
            if c == FORMAT_VHS {
                // a VHS deck as the settings describe it, one generation on its own tape
                let mut s = *settings;
                s.set(GENERATIONS, 1.0);
                s.set(TAPE_SEED, (copy_seed % 9999 + 1) as f64);
                vhs(&s, &mut stages)?;
            } else if c != FORMAT_NONE {
                stages.push(Stage::Deck(TapeDeck::new(&copy_params(settings, format_of(c), copy_seed), rate, settings.channels())));
            }
        }
        let mut offsets = Vec::with_capacity(stages.len());
        let mut sum = 0usize;
        for st in &stages {
            offsets.push(sum as i64);
            sum += st.latency();
        }
        let sources = stages
            .iter()
            .map(|st| match st {
                Stage::Ntsc(p, _) if p.uses_hifi() => Some(FieldSource::Ntsc(p.hifi_fields())),
                Stage::Pal(p, _) if p.uses_hifi() => Some(FieldSource::Pal(p.hifi_fields())),
                _ => None,
            })
            .collect();
        let max_frames = max_frames.max(1);
        Ok(Self {
            stages,
            offsets,
            latency: sum,
            sources,
            layout: settings.layout(),
            max_frames,
            a: vec![0.0; 2 * max_frames],
            b: vec![0.0; 2 * max_frames],
            mono_in: vec![0.0; max_frames],
            mono_out: vec![0.0; max_frames],
        })
    }

    /// Samples from the host's input to the output of the last stage.
    pub fn latency(&self) -> usize {
        self.latency
    }

    /// What this chain was built for (see `Settings::layout`).
    pub fn layout(&self) -> [usize; 4] {
        self.layout
    }

    /// Number of stages (the line, every generation, the copy).
    pub fn stages(&self) -> usize {
        self.stages.len()
    }

    pub fn max_frames(&self) -> usize {
        self.max_frames
    }

    /// The latency before stage `g`.
    pub fn offset(&self, g: usize) -> i64 {
        self.offsets[g]
    }

    /// A copy of each stage's field source (`None` but for VHS stages playing Hi-Fi), for the worker.
    pub fn field_sources(&self) -> Vec<Option<FieldSource>> {
        self.sources.clone()
    }

    pub fn set_field_cache_capacity(&mut self, cap: usize) {
        for st in self.stages.iter_mut() {
            match st {
                Stage::Ntsc(p, _) => p.set_field_cache_capacity(cap),
                Stage::Pal(p, _) => p.set_field_cache_capacity(cap),
                _ => {}
            }
        }
    }

    /// Hand stage `g` a field; returns what its cache gives up (or the field itself when it does
    /// not belong there).
    pub fn offer(&self, g: usize, f: AnyField) -> Option<AnyField> {
        match (self.stages.get(g), f) {
            (Some(Stage::Ntsc(p, _)), AnyField::Ntsc(f)) => p.offer_field(f).map(AnyField::Ntsc),
            (Some(Stage::Pal(p, _)), AnyField::Pal(f)) => p.offer_field(f).map(AnyField::Pal),
            (_, f) => Some(f),
        }
    }

    /// Give up the cached fields of every VHS stage outside the windows that `window` gives for it
    /// (from its field source and offset), handing them to `spent`.
    pub fn release_fields(&self, window: &dyn Fn(&FieldSource, i64) -> Windows, spent: &mut dyn FnMut(AnyField)) {
        for (g, src) in self.sources.iter().enumerate() {
            let Some(src) = src else { continue };
            let w = window(src, self.offsets[g]);
            match &self.stages[g] {
                Stage::Ntsc(p, _) => p.release_fields(|n| in_any(&w, n), |f| spent(AnyField::Ntsc(f))),
                Stage::Pal(p, _) => p.release_fields(|n| in_any(&w, n), |f| spent(AnyField::Pal(f))),
                _ => {}
            }
        }
    }

    /// Whether every Hi-Fi field that `process` reads for `frames` frames from programme sample
    /// `k` is in the decks' caches. When one is not, `process` would compute it on the calling
    /// thread, which allocates and takes tens of milliseconds.
    pub fn ready(&self, k: i64, frames: usize) -> bool {
        self.stages.iter().zip(&self.offsets).all(|(st, off)| match st {
            Stage::Ntsc(p, _) => p.fields_touched(k - off, frames).is_none_or(|mut r| r.all(|n| p.has_field(n))),
            Stage::Pal(p, _) => p.fields_touched(k - off, frames).is_none_or(|mut r| r.all(|n| p.has_field(n))),
            _ => true,
        })
    }

    /// Start from empty tape on the next block.
    pub fn restart(&mut self) {
        self.stages.iter_mut().for_each(|s| s.restart());
    }

    /// Play `left`/`right` (at most `max_frames` frames, whose first is programme sample `k`)
    /// through every stage into `out_l`/`out_r`. The record level ramps from `rec0` to `rec1`.
    #[allow(clippy::too_many_arguments)]
    pub fn process(&mut self, left: &[f32], right: &[f32], out_l: &mut [f32], out_r: &mut [f32], k: i64, rec0: f32, rec1: f32) {
        let n = left.len();
        assert!(n <= self.max_frames && right.len() == n && out_l.len() == n && out_r.len() == n);
        let step = (rec1 - rec0) / n.max(1) as f32;
        for i in 0..n {
            let g = rec0 + step * i as f32;
            self.a[2 * i] = left[i] * g;
            self.a[2 * i + 1] = right[i] * g;
        }
        for (st, off) in self.stages.iter_mut().zip(&self.offsets) {
            if st.channels() == 2 {
                st.process_into(&self.a[..2 * n], k - off, &mut self.b[..2 * n]);
            } else {
                for i in 0..n {
                    self.mono_in[i] = 0.5 * (self.a[2 * i] + self.a[2 * i + 1]);
                }
                st.process_into(&self.mono_in[..n], k - off, &mut self.mono_out[..n]);
                for i in 0..n {
                    self.b[2 * i] = self.mono_out[i];
                    self.b[2 * i + 1] = self.mono_out[i];
                }
            }
            std::mem::swap(&mut self.a, &mut self.b);
        }
        for i in 0..n {
            out_l[i] = self.a[2 * i];
            out_r[i] = self.a[2 * i + 1];
        }
    }
}

fn in_any(w: &[Option<RangeInclusive<i64>>], n: i64) -> bool {
    w.iter().flatten().any(|r| r.contains(&n))
}
