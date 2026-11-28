//! Tayp's machines against the figures they should reproduce: the formats' bandwidths, the
//! formulations' headroom and noise, the noise reduction, azimuth, equalisation and bias, the
//! transport's speed error, and the telephone line's band.

use std::f64::consts::PI;
use vhsphys_core::dsp::Biquad;
use tayp::machines::dolby::Dolby;
use tayp::machines::*;

const RATE: f64 = 48_000.0;

/// A clean machine for measuring: an ideal transport, no dropouts, no hum.
fn clean(format: Format, formulation: Formulation) -> DeckParams {
    DeckParams { format, formulation, tape_quality: 1.5, deck_age_years: 0.0, wow_scale: 0.0, ..Default::default() }
}

fn play(p: &DeckParams, x: &[f32], channels: usize) -> Vec<f32> {
    let mut d = TapeDeck::new(p, RATE, channels);
    let lat = d.latency() * channels;
    d.process(x, 0)[lat..].to_vec()
}

fn tone(f: f64, dbfs: f64, secs: f64) -> Vec<f32> {
    let a = 10f64.powf(dbfs / 20.0) * 2f64.sqrt();
    (0..(secs * RATE) as usize).map(|i| (a * (2.0 * PI * f * i as f64 / RATE).sin()) as f32).collect()
}

/// Complex amplitude of the component at `f` (single-bin DFT).
fn bin(y: &[f32], f: f64) -> (f64, f64) {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in y.iter().enumerate() {
        let w = 2.0 * PI * f * i as f64 / RATE;
        re += *v as f64 * w.cos();
        im -= *v as f64 * w.sin();
    }
    (2.0 * re / y.len() as f64, 2.0 * im / y.len() as f64)
}

fn amp(y: &[f32], f: f64) -> f64 {
    let (re, im) = bin(y, f);
    re.hypot(im)
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}

/// Gain (dB) at `f` for a tone 20 dB below the reference level.
fn gain(p: &DeckParams, f: f64) -> f64 {
    let level = REF_DBFS - 20.0;
    let y = play(p, &tone(f, level, 1.0), 1);
    db(amp(&y[4800..], f) / (10f64.powf(level / 20.0) * 2f64.sqrt()))
}

fn band_rms(y: &[f32], lo: f64, hi: f64) -> f64 {
    let q = [0.5412, 1.3066];
    let mut fs: Vec<Biquad> = q.iter().map(|q| Biquad::highpass(lo, *q, RATE)).chain(q.iter().map(|q| Biquad::lowpass(hi, *q, RATE))).collect();
    let skip = 4800;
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
    (acc / (y.len() - skip) as f64).sqrt()
}

/// Hiss below the reference level, unweighted 20 Hz to 20 kHz, dB.
fn snr(p: &DeckParams) -> f64 {
    let y = play(p, &vec![0.0; (3.0 * RATE) as usize], 1);
    db(10f64.powf(REF_DBFS / 20.0) / band_rms(&y, 20.0, 20_000.0))
}

/// Level (dB re the reference) at which a 315 Hz tone reaches 3 % third harmonic.
fn mol(p: &DeckParams) -> f64 {
    for step in 0..80 {
        let level = -6.0 + 0.25 * step as f64;
        let y = play(p, &tone(315.0, REF_DBFS + level, 0.5), 1);
        if amp(&y[4800..], 945.0) / amp(&y[4800..], 315.0) > 0.03 {
            return level;
        }
    }
    f64::NAN
}

#[test]
fn each_format_has_its_bandwidth() {
    let within = |p: &DeckParams, lo: f64, hi: f64, tol: f64| {
        let g1k = gain(p, 1000.0);
        for f in [lo, 100.0, 400.0, 3000.0, 6000.0, hi] {
            let g = gain(p, f) - g1k;
            assert!(g.abs() < tol, "{:?} {:?} at {f} Hz: {g:.2} dB re 1 kHz", p.format, p.formulation);
        }
    };
    within(&clean(Format::Cassette, Formulation::Ferric), 40.0, 14_000.0, 3.0);
    within(&clean(Format::Cassette, Formulation::Chrome), 40.0, 14_000.0, 3.0);
    within(&clean(Format::Reel19, Formulation::Ferric), 40.0, 20_000.0, 2.0);
    // the microcassette: the slow tape falls through -3 dB between 5 and 9 kHz
    let m = clean(Format::Microcassette, Formulation::Ferric);
    let g1k = gain(&m, 1000.0);
    assert!(gain(&m, 5000.0) - g1k > -3.0 && gain(&m, 9000.0) - g1k < -3.0);
}

#[test]
fn the_formulations_headroom_follows_their_remanence_and_coating() {
    // 3 % third harmonic at 315 Hz above Dolby level: ferric and chrome a few dB, metal more
    let (fe, cr, me) = (mol(&clean(Format::Cassette, Formulation::Ferric)), mol(&clean(Format::Cassette, Formulation::Chrome)), mol(&clean(Format::Cassette, Formulation::Metal)));
    assert!((2.0..=6.5).contains(&fe), "ferric {fe:.1} dB");
    assert!((1.0..=5.5).contains(&cr), "chrome {cr:.1} dB");
    assert!((5.0..=10.0).contains(&me) && me - fe > 2.5, "metal {me:.1} dB against ferric {fe:.1}");
}

#[test]
fn hiss_follows_the_formulation_the_noise_reduction_and_the_format() {
    let fe = snr(&clean(Format::Cassette, Formulation::Ferric));
    let cr = snr(&clean(Format::Cassette, Formulation::Chrome));
    let mut d = clean(Format::Cassette, Formulation::Ferric);
    d.dolby_record = true;
    d.dolby_playback = true;
    let fe_b = snr(&d);
    let reel = snr(&clean(Format::Reel19, Formulation::Ferric));
    let micro = snr(&clean(Format::Microcassette, Formulation::Ferric));
    assert!((44.0..=52.0).contains(&fe), "ferric cassette {fe:.1} dB below Dolby level");
    assert!(cr - fe > 3.0, "70 us chrome {cr:.1} against ferric {fe:.1}");
    assert!((7.0..=12.0).contains(&(fe_b - fe)), "Dolby B gains {:.1} dB", fe_b - fe);
    assert!(reel - fe > 10.0 && micro < fe - 6.0, "reel {reel:.1}, microcassette {micro:.1}, cassette {fe:.1}");
}

#[test]
fn an_azimuth_error_dulls_the_treble_and_delays_one_track() {
    let p0 = clean(Format::Cassette, Formulation::Ferric);
    let mut p = p0.clone();
    p.azimuth_arcmin = 10.0;
    let f = 10_000.0;
    let stereo = |p: &DeckParams| -> Vec<f32> {
        let x: Vec<f32> = tone(f, REF_DBFS - 20.0, 1.0).into_iter().flat_map(|v| [v, v]).collect();
        play(p, &x, 2)
    };
    let (y0, y) = (stereo(&p0), stereo(&p));
    let left = |y: &[f32]| y.iter().step_by(2).skip(4800).cloned().collect::<Vec<f32>>();
    let right = |y: &[f32]| y.iter().skip(1).step_by(2).skip(4800).cloned().collect::<Vec<f32>>();
    // the loss of a 0.6 mm track tilted by 10 arcmin: sin(z) / z, z = pi w tan(a) / lambda
    let lambda = 0.047625e6 / f;
    let z = PI * 600.0 * (10.0f64 / 60.0).to_radians().tan() / lambda;
    let want = db(z.sin() / z);
    let got = db(amp(&left(&y), f) / amp(&left(&y0), f));
    assert!((got - want).abs() < 1.0, "azimuth loss {got:.2} dB, expected {want:.2}");
    // the tracks 0.9 mm apart: one arrives pitch tan(a) / v later
    let delay = 900.0 * (10.0f64 / 60.0).to_radians().tan() / 0.047625e6;
    let phase = |y: &[f32], g: f64| {
        let (re, im) = bin(y, g);
        im.atan2(re)
    };
    let g = 1000.0;
    let (yl, yr) = (stereo_tone(&p, g), stereo_tone(&p0, g));
    let _ = yr;
    let dphi = (phase(&left(&yl), g) - phase(&right(&yl), g)).rem_euclid(2.0 * PI);
    let dphi = if dphi > PI { dphi - 2.0 * PI } else { dphi };
    let got = dphi.abs() / (2.0 * PI * g);
    assert!((got - delay).abs() < 0.15 * delay, "the tracks are {:.1} us apart, expected {:.1}", got * 1e6, delay * 1e6);
}

fn stereo_tone(p: &DeckParams, f: f64) -> Vec<f32> {
    let x: Vec<f32> = tone(f, REF_DBFS - 20.0, 1.0).into_iter().flat_map(|v| [v, v]).collect();
    play(p, &x, 2)
}

#[test]
fn the_equalisation_and_the_bias_act_as_on_a_real_deck() {
    // a 70 us recording played at 120 us: |1 + j w 120 us| / |1 + j w 70 us| at 10 kHz is 4.5 dB
    let cr = clean(Format::Cassette, Formulation::Chrome);
    let mut wrong = cr.clone();
    wrong.playback_tau_us = Some(120.0);
    let lift = gain(&wrong, 10_000.0) - gain(&cr, 10_000.0);
    let w = 2.0 * PI * 10_000.0;
    let want = db((1.0 + (w * 120e-6).powi(2)).sqrt() / (1.0 + (w * 70e-6).powi(2)).sqrt());
    assert!((lift - want).abs() < 0.5, "{lift:.2} dB against {want:.2}");
    // under-biasing: brighter and more distorted; over-biasing: duller and cleaner
    let fe = clean(Format::Cassette, Formulation::Ferric);
    let (mut under, mut over) = (fe.clone(), fe.clone());
    under.bias_trim_db = -3.0;
    over.bias_trim_db = 3.0;
    let tilt = |p: &DeckParams| gain(p, 10_000.0) - gain(p, 1000.0);
    assert!(tilt(&under) > tilt(&fe) && tilt(&fe) > tilt(&over));
    assert!(mol(&under) < mol(&over));
    // a high-coercivity tape at the ferric setting is under-biased: less sensitive, brighter
    let mut mis = cr.clone();
    mis.recorded_as = Some(Formulation::Ferric);
    assert!(gain(&mis, 1000.0) < gain(&fe, 1000.0) && tilt(&mis) > tilt(&fe));
}

#[test]
fn dolby_b_lifts_quiet_treble_and_its_decoder_undoes_it() {
    let r = 10f64.powf(REF_DBFS / 20.0);
    for (level, min_lift, max_lift) in [(-40.0, 8.0, 11.0), (0.0, 0.0, 2.0)] {
        let x = tone(10_000.0, REF_DBFS + level, 0.5);
        let mut e = Dolby::new(RATE);
        let y: Vec<f32> = x.iter().map(|v| e.encode(*v as f64) as f32).collect();
        let lift = db(amp(&y[12_000..], 10_000.0) / amp(&x[12_000..], 10_000.0));
        assert!((min_lift..=max_lift).contains(&lift), "{level} dB: {lift:.1} dB");
        for f in [1000.0, 10_000.0] {
            let x = tone(f, REF_DBFS + level, 0.5);
            let (mut e, mut d) = (Dolby::new(RATE), Dolby::new(RATE));
            let z: Vec<f32> = x.iter().map(|v| d.decode(e.encode(*v as f64)) as f32).collect();
            let err = db(amp(&z[12_000..], f) / amp(&x[12_000..], f));
            assert!(err.abs() < 0.5, "{level} dB, {f} Hz: round trip {err:.2} dB");
        }
    }
    let _ = r;
}

#[test]
fn the_transport_wobbles_by_its_figure() {
    // the rms frequency deviation of a 3 kHz tone, from its phase, against the format's figure;
    // the recorded and the playback speed errors beat slowly, so the power is averaged over tapes
    let spec = Format::Cassette.spec();
    let want = spec.wow_new + 0.5 * (spec.wow_worn - spec.wow_new);
    let f = 3000.0;
    let x = tone(f, REF_DBFS - 10.0, 12.0);
    let win = 480;
    let mut power = 0.0;
    let seeds = 1..7u64;
    for seed in seeds.clone() {
        let mut p = clean(Format::Cassette, Formulation::Ferric);
        p.wow_scale = 1.0;
        p.transport_wear = 0.5;
        p.seed = seed;
        let y = play(&p, &x, 1);
        let phases: Vec<f64> = y[4800..].chunks_exact(win).map(|c| {
            let (re, im) = bin(c, f);
            im.atan2(re)
        }).collect();
        let dev: Vec<f64> = phases.windows(2).map(|w| {
            let mut d = w[1] - w[0];
            while d > PI {
                d -= 2.0 * PI;
            }
            while d < -PI {
                d += 2.0 * PI;
            }
            d / (2.0 * PI * win as f64 / RATE) / f
        }).collect();
        let mean = dev.iter().sum::<f64>() / dev.len() as f64;
        power += dev.iter().map(|d| (d - mean).powi(2)).sum::<f64>() / dev.len() as f64;
    }
    let rms = (power / seeds.count() as f64).sqrt();
    // the 10 ms windows miss most of the scrape flutter (a tenth of the variance)
    assert!(rms > 0.7 * want && rms < 1.2 * want, "speed deviation {:.3} % rms against {:.3} %", rms * 100.0, want * 100.0);
}

#[test]
fn the_telephone_line_has_its_band() {
    let resp = |p: &PhoneParams, f: f64| {
        let mut l = PhoneLine::new(p, RATE);
        let x = tone(f, -20.0, 0.6);
        let mut y = vec![0.0; x.len()];
        l.process_into(&x, 0, &mut y);
        db(amp(&y[l.latency() + 4800..], f) / amp(&x[4800..], f))
    };
    let analog = PhoneParams { loop_km: 2.0, ..Default::default() };
    let a1k = resp(&analog, 1000.0);
    // two 2 km loops of 0.4 mm pair: about 1.6 dB/km at 1 kHz
    assert!((-9.0..=-4.5).contains(&a1k), "4 km of pair at 1 kHz: {a1k:.1} dB");
    assert!(resp(&analog, 100.0) < a1k - 10.0, "the handset and the transformer cut the bass");
    // loaded loops: flat to the coils' cutoff, 1 / (pi sqrt(L C)) = 3.55 kHz, and steeply down above
    let loaded = PhoneParams { loop_km: 5.0, loaded: true, ..Default::default() };
    let l1k = resp(&loaded, 1000.0);
    assert!(resp(&loaded, 3000.0) > l1k - 6.0 && resp(&loaded, 4500.0) < l1k - 25.0);
    let unloaded = PhoneParams { loop_km: 5.0, ..Default::default() };
    assert!(resp(&unloaded, 3000.0) < resp(&loaded, 3000.0) - 6.0, "loading keeps the top of the band");
    // the digital exchange: nothing above 4 kHz passes the codec
    let digital = PhoneParams { exchange: Exchange::Digital, ..Default::default() };
    assert!(resp(&digital, 5000.0) < resp(&digital, 1000.0) - 50.0);
}

#[test]
fn the_codec_quantises_like_mu_law() {
    // a -20 dBm0 tone through a digital exchange with no loops: the error after taking the
    // tone out is the quantisation noise, about 35 dB down for 8-bit mu-law
    let p = PhoneParams { exchange: Exchange::Digital, loop_km: 0.0, ..Default::default() };
    let mut l = PhoneLine::new(&p, RATE);
    let f = 1020.0;
    let x = tone(f, -3.17 - 20.0 - 3.0, 2.0);
    let mut y = vec![0.0; x.len()];
    l.process_into(&x, 0, &mut y);
    let y = &y[l.latency() + 4800..];
    let (re, im) = bin(y, f);
    let resid: Vec<f32> = y.iter().enumerate().map(|(i, v)| {
        let w = 2.0 * PI * f * i as f64 / RATE;
        (*v as f64 - (re * w.cos() - im * w.sin())) as f32
    }).collect();
    let s = re.hypot(im) / 2f64.sqrt();
    let n = band_rms(&resid, 300.0, 3400.0);
    let snr = db(s / n);
    assert!((28.0..=40.0).contains(&snr), "mu-law signal to noise {snr:.1} dB");
}

#[test]
fn any_split_of_the_stream_gives_the_same_sound() {
    let mut p = DeckParams { dolby_record: true, dolby_playback: true, alc: true, tape_quality: 0.1, tape_age_years: 30.0, deck_age_years: 35.0, transport_wear: 0.7, azimuth_arcmin: 5.0, ..Default::default() };
    let x: Vec<f32> = (0..(1.5 * RATE) as usize * 2).map(|i| (0.3 * ((i / 2) as f64 * 0.013).sin() * (1.0 + 0.5 * ((i / 2) as f64 * 1e-4).sin())) as f32).collect();
    for format in [Format::Cassette, Format::Microcassette, Format::Reel95] {
        p.format = format;
        let start = 777_777;
        let whole = TapeDeck::new(&p, RATE, 2).process(&x, start);
        let mut d = TapeDeck::new(&p, RATE, 2);
        let ch = d.channels();
        let x: Vec<f32> = if ch == 1 { x.iter().step_by(2).cloned().collect() } else { x.clone() };
        let whole = if ch == 1 { TapeDeck::new(&p, RATE, 1).process(&x, start) } else { whole };
        for block in [1usize, 64, 1000] {
            let mut d2 = TapeDeck::new(&p, RATE, ch);
            let mut out = vec![0.0; x.len()];
            let frames = x.len() / ch;
            let mut i = 0;
            while i < frames {
                let n = block.min(frames - i);
                d2.process_into(&x[i * ch..(i + n) * ch], start + i as i64, &mut out[i * ch..(i + n) * ch]);
                i += n;
            }
            assert!(out == whole, "{format:?}, blocks of {block}");
        }
        d.restart();
    }
    let phone = PhoneParams { exchange: Exchange::Digital, loaded: true, loop_km: 4.0, ..Default::default() };
    let x: Vec<f32> = x.iter().step_by(2).cloned().collect();
    let whole = {
        let mut l = PhoneLine::new(&phone, 44_100.0);
        let mut y = vec![0.0; x.len()];
        l.process_into(&x, 12_345, &mut y);
        y
    };
    let mut l = PhoneLine::new(&phone, 44_100.0);
    let mut y = vec![0.0; x.len()];
    for (i, c) in x.chunks(333).enumerate() {
        l.process_into(c, 12_345 + (i * 333) as i64, &mut y[i * 333..i * 333 + c.len()]);
    }
    assert!(y == whole, "the telephone line split differently");
}
