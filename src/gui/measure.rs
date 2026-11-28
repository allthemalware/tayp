//! The editor's figures, measured on the machine itself: a copy of the signal path for the
//! current settings is built on a thread of its own and played tones and silence, as a
//! technician would measure a deck. Nothing here is a formula of what the model should do.

use crate::chain::Chain;
use crate::params::{Settings, OUTPUT_LEVEL, RECORD_LEVEL};
use std::f64::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use vhsphys_core::dsp::Biquad;
use crate::machines::REF_DBFS;

const RATE: f64 = 48_000.0;
const BLOCK: usize = 4096;
/// Programme position the measurements are made at, samples.
const AT: i64 = 480_000;
/// Response: tones 20 dB below the reference, each this long, measured over windows of this length.
const TONE_S: f64 = 0.16;
const WINDOW_S: f64 = 0.02;
const RESPONSE_DB: f64 = -20.0;
/// Points of the response from 25 Hz to 20 kHz.
const POINTS: usize = 28;
/// Distortion: 315 Hz from this far below to this far above the reference, in these steps (dB).
const MOL_FROM: f64 = -6.0;
const MOL_TO: f64 = 16.0;
const MOL_STEP: f64 = 1.0;
const MOL_TONE_S: f64 = 0.12;
const HISS_S: f64 = 1.0;
/// How often the thread looks for new settings.
const POLL: Duration = Duration::from_millis(60);

/// What was measured, and for which settings.
pub struct Figures {
    pub settings: Settings,
    /// (frequency Hz, gain dB) at 20 dB below the reference.
    pub response: Vec<(f64, f64)>,
    /// Level above the reference at which a 315 Hz tone reaches 3 % third harmonic.
    pub mol_db: Option<f64>,
    /// Hiss below the reference, unweighted 20 Hz to 20 kHz, dB.
    pub hiss_db: f64,
    /// Upper -3 dB point relative to 1 kHz, Hz.
    pub bandwidth_hz: Option<f64>,
    pub latency_ms: f64,
}

pub struct Measurer {
    want: Arc<Mutex<Option<Settings>>>,
    got: Arc<Mutex<Option<Arc<Figures>>>>,
    busy: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// The settings that change the machine (the levels are the user's gain staging).
fn machine(s: &Settings) -> Settings {
    let mut m = *s;
    m.v[RECORD_LEVEL] = 0.0;
    m.v[OUTPUT_LEVEL] = 0.0;
    m
}

impl Measurer {
    pub fn new() -> Self {
        let want: Arc<Mutex<Option<Settings>>> = Arc::new(Mutex::new(None));
        let got: Arc<Mutex<Option<Arc<Figures>>>> = Arc::new(Mutex::new(None));
        let busy = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let (w, g, b, st) = (want.clone(), got.clone(), busy.clone(), stop.clone());
        let thread = std::thread::Builder::new()
            .name("tayp-measure".into())
            .spawn(move || {
                let mut last: Option<Settings> = None;
                while !st.load(Ordering::Acquire) {
                    let next = w.lock().ok().and_then(|mut x| x.take());
                    match next {
                        Some(s) if last.as_ref() != Some(&s) => {
                            b.store(true, Ordering::Release);
                            if let Some(f) = measure(&s, &st) {
                                if let Ok(mut out) = g.lock() {
                                    *out = Some(Arc::new(f));
                                }
                            }
                            b.store(false, Ordering::Release);
                            last = Some(s);
                        }
                        _ => std::thread::sleep(POLL),
                    }
                }
            })
            .ok();
        Self { want, got, busy, stop, thread }
    }

    /// Ask for the figures of `s` (the latest request wins).
    pub fn request(&self, s: &Settings) {
        if let Ok(mut w) = self.want.lock() {
            *w = Some(machine(s));
        }
    }

    pub fn latest(&self) -> Option<Arc<Figures>> {
        self.got.lock().ok().and_then(|g| g.clone())
    }

    /// Whether the figures shown are for other settings than `s`, or a measurement is running.
    pub fn stale(&self, s: &Settings) -> bool {
        self.busy.load(Ordering::Acquire) || self.latest().is_none_or(|f| f.settings != machine(s))
    }
}

impl Drop for Measurer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Play `x` (mono, sent to both inputs) through the path from programme position `AT`; the
/// left output after the latency.
fn play(chain: &mut Chain, x: &[f32]) -> Vec<f32> {
    chain.restart();
    let lat = chain.latency();
    let n = x.len() + lat;
    let mut out = Vec::with_capacity(n);
    let (mut ol, mut or) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
    let mut buf = vec![0.0f32; BLOCK];
    let mut i = 0;
    while i < n {
        let m = BLOCK.min(n - i);
        for (j, b) in buf[..m].iter_mut().enumerate() {
            *b = x.get(i + j).copied().unwrap_or(0.0);
        }
        chain.process(&buf[..m], &buf[..m], &mut ol[..m], &mut or[..m], AT + i as i64, 1.0, 1.0);
        out.extend_from_slice(&ol[..m]);
        i += m;
    }
    out[lat..].to_vec()
}

fn tone(f: f64, dbfs: f64, secs: f64) -> Vec<f32> {
    let a = 10f64.powf(dbfs / 20.0) * 2f64.sqrt();
    (0..(secs * RATE) as usize).map(|i| (a * (2.0 * PI * f * i as f64 / RATE).sin()) as f32).collect()
}

/// Amplitude of the component at `f`, averaged over short windows (so a wobbling tone still reads its level).
fn amp(y: &[f32], f: f64) -> f64 {
    let w = (WINDOW_S * RATE) as usize;
    let windows: Vec<f64> = y
        .chunks_exact(w)
        .map(|c| {
            let (mut re, mut im) = (0.0, 0.0);
            for (i, v) in c.iter().enumerate() {
                let p = 2.0 * PI * f * i as f64 / RATE;
                re += *v as f64 * p.cos();
                im += *v as f64 * p.sin();
            }
            2.0 * (re * re + im * im).sqrt() / w as f64
        })
        .collect();
    windows.iter().sum::<f64>() / windows.len().max(1) as f64
}

fn band_rms(y: &[f32]) -> f64 {
    let q = [0.5412, 1.3066];
    let mut fs: Vec<Biquad> = q.iter().map(|q| Biquad::highpass(20.0, *q, RATE)).chain(q.iter().map(|q| Biquad::lowpass(20_000.0, *q, RATE))).collect();
    let skip = (0.1 * RATE) as usize;
    let mut acc = 0.0;
    for (i, v) in y.iter().enumerate() {
        let mut z = *v as f64;
        for f in fs.iter_mut() {
            z = f.tick(z);
        }
        if i >= skip {
            acc += z * z;
        }
    }
    (acc / (y.len().saturating_sub(skip)).max(1) as f64).sqrt()
}

fn measure(s: &Settings, stop: &AtomicBool) -> Option<Figures> {
    let mut chain = Chain::new(s, RATE, BLOCK).ok()?;
    let settle = (0.03 * RATE) as usize;
    let level = REF_DBFS + RESPONSE_DB;
    let input = 10f64.powf(level / 20.0) * 2f64.sqrt();
    let mut response = Vec::with_capacity(POINTS);
    for i in 0..POINTS {
        if stop.load(Ordering::Acquire) {
            return None;
        }
        let f = 25.0 * (20_000.0f64 / 25.0).powf(i as f64 / (POINTS - 1) as f64);
        let y = play(&mut chain, &tone(f, level, TONE_S));
        response.push((f, 20.0 * (amp(&y[settle..], f) / input).max(1e-6).log10()));
    }
    let mut mol_db = None;
    let mut l = MOL_FROM;
    while l <= MOL_TO {
        if stop.load(Ordering::Acquire) {
            return None;
        }
        let y = play(&mut chain, &tone(315.0, REF_DBFS + l, MOL_TONE_S));
        let (a1, a3) = (amp(&y[settle..], 315.0), amp(&y[settle..], 945.0));
        if a1 > 0.0 && a3 / a1 > 0.03 {
            mol_db = Some(l);
            break;
        }
        l += MOL_STEP;
    }
    let y = play(&mut chain, &vec![0.0; (HISS_S * RATE) as usize]);
    let hiss_db = 20.0 * (10f64.powf(REF_DBFS / 20.0) / band_rms(&y).max(1e-9)).log10();
    // the upper -3 dB point, from 1 kHz up
    let at = |f: f64| {
        let i = response.iter().position(|(g, _)| *g >= f).unwrap_or(response.len() - 1);
        response[i].1
    };
    let g1k = at(1000.0);
    let mut bandwidth_hz = None;
    let start = response.iter().position(|(f, _)| *f >= 1000.0).unwrap_or(0);
    for w in response[start..].windows(2) {
        if w[0].1 >= g1k - 3.0 && w[1].1 < g1k - 3.0 {
            let t = (w[0].1 - (g1k - 3.0)) / (w[0].1 - w[1].1);
            bandwidth_hz = Some(w[0].0 * (w[1].0 / w[0].0).powf(t));
            break;
        }
    }
    Some(Figures { settings: *s, response, mol_db, hiss_db, bandwidth_hz, latency_ms: chain.latency() as f64 / RATE * 1e3 })
}
