//! The plugin as a host sees it: its parameters, state and presets, and its sound, which is the
//! command line's sound for the same tape and decks.

mod common;

use clap_sys::factory::preset_discovery::*;
use clap_sys::ext::params::*;
use clap_sys::universal_plugin_id::clap_universal_plugin_id;
use clap_sys::version::CLAP_VERSION;
use common::*;
use std::ffi::{c_char, c_void, CStr};
use std::ptr::null_mut;
use std::sync::atomic::Ordering;
use tayp::params::{self, *};
use tayp::presets::{PRESETS, COUNT as PRESET_COUNT};
use vhsphys_core::ntsc;

const RATE: f64 = 48_000.0;

/// What `vhsphys --preset <cli> --generations <gens>` plays for this input: each generation
/// at its own place on the timeline, behind the latency of the ones before it.
fn command_line(cli: &str, hifi: bool, gens: usize, channels: usize, left: &[f32], right: &[f32], k0: i64) -> (Vec<f32>, Vec<f32>) {
    let text = format!("[audio]\nhifi = {hifi}\n");
    let ps = ntsc::config::generation_params(Some(cli), &text, 1, gens).unwrap();
    let mut x: Vec<f32> = if channels == 1 {
        left.iter().zip(right).map(|(l, r)| 0.5 * (l + r) * 1.0f32).collect()
    } else {
        left.iter().zip(right).flat_map(|(l, r)| [*l, *r]).collect()
    };
    let mut off = 0i64;
    for p in &ps {
        let mut ap = ntsc::audio::AudioProcessor::new(p, RATE, channels);
        x = ap.process(&x, k0 - off);
        off += ap.latency() as i64;
    }
    if channels == 1 {
        (x.clone(), x)
    } else {
        (x.iter().step_by(2).cloned().collect(), x.iter().skip(1).step_by(2).cloned().collect())
    }
}

/// Play `secs` of the programme from `k0` in blocks of uneven sizes.
fn play(inst: &Instance, k0: i64, secs: f64) -> (Vec<f32>, Vec<f32>, Vec<f32>, Vec<f32>) {
    let n = (secs * inst.rate) as usize;
    let (left, right) = programme(k0, n, inst.rate);
    let (mut ol, mut or) = (Vec::new(), Vec::new());
    let sizes = [256usize, 100, 37, 256, 1, 200];
    let mut i = 0;
    let mut s = 0;
    while i < n {
        let m = sizes[s % sizes.len()].min(n - i).min(inst.max_frames);
        let (l, r) = inst.process(&left[i..i + m], &right[i..i + m], Some(k0 + i as i64), None, &[]);
        ol.extend(l);
        or.extend(r);
        i += m;
        s += 1;
    }
    (left, right, ol, or)
}

fn preset_index(name: &str) -> usize {
    PRESETS.iter().position(|p| p.name == name).unwrap_or_else(|| panic!("no preset {name}"))
}

/// An offline render (a bounce) computes everything it needs on the audio thread, however much
/// faster than real time it runs, so it plays exactly what the command line plays. Live, a block
/// whose Hi-Fi fields the worker has not prepared is a dropout instead
/// (`tests/no_alloc.rs`), which the test would take for a difference.
#[test]
fn the_plugin_plays_what_the_command_line_plays() {
    for (preset, cli, track, gens) in [
        ("Worn Family Tape", "worn", TRACK_STEREO, 2usize),
        ("Thrift Store Find", "bad", TRACK_HIFI, 1),
        ("Thrift Store Find", "bad", TRACK_STEREO, 1),
        ("Worn Family Tape", "worn", TRACK_HIFI, 1),
        ("Good Home Recording", "good", TRACK_MONO, 3),
        ("Ground Loop To The TV", "ground-loop", TRACK_MONO, 1),
    ] {
        let mut inst = Instance::new();
        inst.flush(&[(PRESET, (preset_index(preset) + 1) as f64)]);
        inst.flush(&[(TRACK, track as f64), (GENERATIONS, gens as f64)]);
        inst.activate(RATE, 256);
        inst.set_offline(true);
        let k0 = 480_000;
        let (left, right, ol, or) = play(&inst, k0, 2.0);
        let channels = if track == TRACK_MONO { 1 } else { 2 };
        let (rl, rr) = command_line(cli, track == TRACK_HIFI, gens, channels, &left, &right, k0);
        let first = ol.iter().zip(&rl).position(|(a, b)| a != b);
        assert!(ol == rl && or == rr, "{preset}, track {track}: the plugin and the command line differ from sample {first:?} of {}", ol.len());
        assert_eq!(inst.latency(), gens * 98, "{preset}: latency of {gens} generations at 48 kHz");
        inst.deactivate();
    }
}

#[test]
fn parameters_describe_themselves_and_read_back_their_text() {
    let inst = Instance::new();
    let p: &clap_plugin_params = inst.ext(CLAP_EXT_PARAMS);
    unsafe {
        assert_eq!(p.count.unwrap()(inst.plugin), params::COUNT as u32);
        for (i, spec) in SPECS.iter().enumerate() {
            let mut info: clap_param_info = std::mem::zeroed();
            assert!(p.get_info.unwrap()(inst.plugin, i as u32, &mut info));
            assert_eq!(info.id, i as u32);
            let name = CStr::from_ptr(info.name.as_ptr()).to_str().unwrap();
            assert!(!name.is_empty());
            assert!(info.min_value <= info.default_value && info.default_value <= info.max_value, "{name}");
            // a value written as text reads back as the same value
            for x in [info.min_value, info.default_value, info.max_value] {
                let mut buf = [0 as c_char; 256];
                assert!(p.value_to_text.unwrap()(inst.plugin, i as u32, x, buf.as_mut_ptr(), 256));
                let mut back = f64::NAN;
                assert!(p.text_to_value.unwrap()(inst.plugin, i as u32, buf.as_ptr(), &mut back), "{name}: {:?}", CStr::from_ptr(buf.as_ptr()));
                let digits = match spec.kind {
                    Kind::Float { digits, .. } => digits as i32,
                    _ => 0,
                };
                assert!((back - x).abs() <= 0.5 * 10f64.powi(-digits) + 1e-12, "{name}: {x} -> {back}");
            }
        }
    }
    assert!(params::preset_labels().len() == PRESET_COUNT + 1);
}

#[test]
fn state_saves_and_loads_every_setting() {
    let a = Instance::new();
    a.flush(&[(PRESET, (preset_index("Hi-Fi Rental Copy") + 1) as f64), (TAPE_SEED, 77.0), (RECORD_LEVEL, -3.5), (TIMELINE, 0.0)]);
    let bytes = a.save();
    let b = Instance::new();
    let before = RESCANS.load(Ordering::Relaxed);
    assert!(b.load(&bytes));
    assert!(RESCANS.load(Ordering::Relaxed) > before, "the host is told the values changed");
    for (i, spec) in SPECS.iter().enumerate() {
        assert_eq!(a.value(i), b.value(i), "{}", spec.key);
    }
    assert!(!b.load(b"not a state"));
}

#[test]
fn choosing_a_preset_sets_its_parameters_and_tells_the_host() {
    let inst = Instance::new();
    inst.flush(&[(RECORD_LEVEL, 4.0)]);
    let k = preset_index("EP Worn");
    let reported = inst.flush(&[(PRESET, (k + 1) as f64)]);
    let mut want = Settings::default();
    want.set(RECORD_LEVEL, 4.0);
    PRESETS[k].apply(&mut want);
    for i in 0..params::COUNT {
        if i != PRESET {
            assert_eq!(inst.value(i), want.v[i], "{}", SPECS[i].key);
        }
    }
    assert_eq!(inst.value(RECORD_LEVEL), 4.0, "a preset leaves the levels alone");
    assert!(reported.iter().any(|(id, v)| *id == TAPE_SPEED as u32 && *v == 2.0), "the host hears of the new speed");
    assert!(reported.iter().all(|(id, _)| Settings::set_by_preset(*id as usize)));
}

struct Found {
    locations: usize,
    presets: Vec<(String, String)>,
    plugin_ids: usize,
}

unsafe extern "C" fn idx_location(i: *const clap_preset_discovery_indexer, loc: *const clap_preset_discovery_location) -> bool {
    let f = unsafe { &mut *((*i).indexer_data as *mut Found) };
    assert_eq!(unsafe { (*loc).kind }, CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN);
    f.locations += 1;
    true
}

unsafe extern "C" fn rx_begin(r: *const clap_preset_discovery_metadata_receiver, name: *const c_char, key: *const c_char) -> bool {
    let f = unsafe { &mut *((*r).receiver_data as *mut Found) };
    let s = |p: *const c_char| unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_string();
    f.presets.push((s(name), s(key)));
    true
}

unsafe extern "C" fn rx_plugin_id(r: *const clap_preset_discovery_metadata_receiver, id: *const clap_universal_plugin_id) {
    let f = unsafe { &mut *((*r).receiver_data as *mut Found) };
    assert_eq!(unsafe { CStr::from_ptr((*id).id) }, tayp::PLUGIN_ID);
    f.plugin_ids += 1;
}

#[test]
fn the_presets_are_discovered_and_each_one_loads() {
    let mut found = Found { locations: 0, presets: vec![], plugin_ids: 0 };
    let indexer = clap_preset_discovery_indexer {
        clap_version: CLAP_VERSION,
        name: c"test".as_ptr(),
        vendor: c"test".as_ptr(),
        url: c"".as_ptr(),
        version: c"1".as_ptr(),
        indexer_data: &mut found as *mut Found as *mut c_void,
        declare_filetype: None,
        declare_location: Some(idx_location),
        declare_soundpack: None,
        get_extension: None,
    };
    unsafe {
        let f = entry().get_factory.unwrap()(CLAP_PRESET_DISCOVERY_FACTORY_ID.as_ptr()) as *const clap_preset_discovery_factory;
        assert!(!f.is_null());
        assert_eq!((*f).count.unwrap()(f), 1);
        let d = (*f).get_descriptor.unwrap()(f, 0);
        let provider = (*f).create.unwrap()(f, &indexer, (*d).id);
        assert!(!provider.is_null());
        assert!((*provider).init.unwrap()(provider));
        let receiver = clap_preset_discovery_metadata_receiver {
            receiver_data: &mut found as *mut Found as *mut c_void,
            on_error: None,
            begin_preset: Some(rx_begin),
            add_plugin_id: Some(rx_plugin_id),
            set_soundpack_id: None,
            set_flags: None,
            add_creator: None,
            set_description: None,
            set_timestamps: None,
            add_feature: None,
            add_extra_info: None,
        };
        assert!((*provider).get_metadata.unwrap()(provider, CLAP_PRESET_DISCOVERY_LOCATION_PLUGIN, std::ptr::null(), &receiver));
        (*provider).destroy.unwrap()(provider);
    }
    assert_eq!(found.locations, 1);
    assert_eq!(found.presets.len(), PRESET_COUNT);
    assert_eq!(found.plugin_ids, PRESET_COUNT);
    let inst = Instance::new();
    for (k, (name, key)) in found.presets.iter().enumerate() {
        assert!(inst.load_preset(key), "{name}");
        assert_eq!(inst.value(PRESET), (k + 1) as f64, "{name}");
        let mut want = inst_settings(&inst);
        PRESETS[k].apply(&mut want);
        assert_eq!(inst_settings(&inst), want, "{name}");
    }
    assert!(!inst.load_preset("no such preset"));
    let _ = null_mut::<c_void>();
}

fn inst_settings(inst: &Instance) -> Settings {
    Settings { v: std::array::from_fn(|i| inst.value(i)) }
}

#[test]
fn changing_the_number_of_generations_asks_the_host_for_a_restart() {
    let mut inst = Instance::new();
    inst.activate(RATE, 512);
    let single = inst.latency();
    let before = RESTARTS.load(Ordering::Relaxed);
    let (l, r) = programme(0, 256, RATE);
    inst.process(&l, &r, Some(0), None, &[(GENERATIONS, 3.0)]);
    assert!(RESTARTS.load(Ordering::Relaxed) > before, "a restart was requested");
    assert_eq!(inst.latency(), single, "the latency holds until the restart");
    inst.deactivate();
    inst.activate(RATE, 512);
    assert_eq!(inst.latency(), 3 * single);
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

#[test]
fn a_jump_on_the_timeline_keeps_the_sound_running() {
    // a steady tone: after the jump the machine plays on from another place on the tape, with no
    // gap while its delay line refills
    for preset in ["Good Home Recording", "Cassette: Ferric", "Answering Machine: Analog Line", "Reel Master To Cassette"] {
        let mut inst = Instance::new();
        inst.flush(&[(PRESET, (preset_index(preset) + 1) as f64)]);
        inst.activate(RATE, 128);
        let lat = inst.latency();
        let tone = |k0: i64, n: usize| -> Vec<f32> { (0..n).map(|i| (0.25 * (2.0 * std::f64::consts::PI * 1000.0 * (k0 + i as i64) as f64 / RATE).sin()) as f32).collect() };
        let mut out = Vec::new();
        let mut k = 0i64;
        for _ in 0..(2 * RATE as usize / 128) {
            let x = tone(k, 128);
            out.extend(inst.process(&x, &x, Some(k), None, &[]).0);
            k += 128;
        }
        let jump_at = out.len();
        k = 20 * RATE as i64;
        for _ in 0..(lat / 128 + 40) {
            let x = tone(k, 128);
            out.extend(inst.process(&x, &x, Some(k), None, &[]).0);
            k += 128;
        }
        let steady = rms(&out[jump_at - 4800..jump_at]);
        let w = 96;
        let worst = (jump_at - 2 * w..out.len() - w).step_by(w / 2).map(|i| rms(&out[i..i + w])).fold(f64::MAX, f64::min);
        assert!(worst > 0.5 * steady, "{preset}: the sound dips to {:.3} of its level around the jump", worst / steady);
    }
}

/// Level of the component at `f` Hz in `x` (single-bin DFT).
fn level_at(x: &[f32], f: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (n, v) in x.iter().enumerate() {
        let w = 2.0 * std::f64::consts::PI * f * n as f64 / RATE;
        re += *v as f64 * w.cos();
        im += *v as f64 * w.sin();
    }
    2.0 * (re * re + im * im).sqrt() / x.len() as f64
}

#[test]
fn a_change_of_tape_speed_reaches_the_sound_while_it_plays() {
    // realtime: the worker builds the EP decks and they are faded in; a 7 kHz tone, inside
    // the SP band and an octave above the EP corner, falls by about 12 dB
    let mut inst = Instance::new();
    inst.flush(&[(PRESET, (preset_index("Studio Master SP") + 1) as f64)]);
    inst.activate(RATE, 256);
    let tone = |k0: i64| -> Vec<f32> { (0..256).map(|i| (0.2 * (2.0 * std::f64::consts::PI * 7000.0 * (k0 + i) as f64 / RATE).sin()) as f32).collect() };
    let mut out = Vec::new();
    let mut k = 0i64;
    let block = |inst: &Instance, k: &mut i64, out: &mut Vec<f32>, changes: &[(usize, f64)]| {
        let x = tone(*k);
        out.extend(inst.process(&x, &x, Some(*k), None, changes).0);
        *k += 256;
    };
    for _ in 0..100 {
        block(&inst, &mut k, &mut out, &[]);
    }
    let before = level_at(&out[out.len() - 9600..], 7000.0);
    block(&inst, &mut k, &mut out, &[(TAPE_SPEED, 2.0)]);
    let t0 = std::time::Instant::now();
    // keep playing at about the real pace, so the worker has its time
    for _ in 0..200 {
        block(&inst, &mut k, &mut out, &[]);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(t0.elapsed().as_secs_f64() < 30.0);
    let after = level_at(&out[out.len() - 9600..], 7000.0);
    assert!(20.0 * (after / before).log10() < -9.0, "7 kHz went from {before:.4} to {after:.4}");
}

#[test]
fn offline_renders_with_automation_are_reproducible() {
    let render = |change: bool| -> Vec<f32> {
        let mut inst = Instance::new();
        inst.set_offline(true);
        inst.flush(&[(PRESET, (preset_index("Worn Family Tape") + 1) as f64)]);
        inst.activate(RATE, 512);
        let mut out = Vec::new();
        for b in 0..120i64 {
            let k = 1_000_000 + b * 512;
            let (l, r) = programme(k, 512, RATE);
            let changes: &[(usize, f64)] = if change && b == 40 { &[(TAPE_AGE, 40.0), (HEAD_CLOG, 0.9)] } else { &[] };
            out.extend(inst.process(&l, &r, Some(k), None, changes).0);
        }
        out
    };
    let (a, b, plain) = (render(true), render(true), render(false));
    assert!(a == b, "two offline renders of the same automation differ");
    assert!(a[..40 * 512] == plain[..40 * 512], "before the change nothing differs");
    assert!(a[60 * 512..] != plain[60 * 512..], "after it the sound has changed");
}

#[test]
fn the_tape_machines_play_through_the_plugin_as_they_do_on_their_own() {
    use tayp::chain::deck_params;
    use tayp::machines::{Exchange, Format, PhoneLine, PhoneParams, TapeDeck};
    // a caller through a digital exchange onto a microcassette, then copied onto a stereo cassette
    let mut inst = Instance::new();
    inst.flush(&[(PRESET, (preset_index("Answering Machine: Digital Exchange") + 1) as f64)]);
    inst.flush(&[(TRACK, TRACK_STEREO as f64), (COPY_ONTO, 2.0)]);
    inst.activate(RATE, 256);
    let k0 = 96_000;
    let (left, right, ol, or) = play(&inst, k0, 1.5);
    let s = Settings { v: std::array::from_fn(|i| inst.value(i)) };
    let mut line = PhoneLine::new(&PhoneParams { exchange: Exchange::Digital, loop_km: s.get(LINE_KM), loaded: false, mains_hz: 60.0, seed: s.seed() }, RATE);
    let mut micro = TapeDeck::new(&deck_params(&s, Format::Microcassette, s.seed()), RATE, 2);
    let copy_seed = vhsphys_core::rng::mix(s.seed() ^ 0x9E37_79B9_7F4A_7C15);
    let mut copy_p = deck_params(&s, Format::Cassette, copy_seed);
    copy_p.alc = false;
    copy_p.dolby_record = false;
    copy_p.dolby_playback = false;
    copy_p.tape_age_years = 0.0;
    copy_p.tape_storage = 0.0;
    copy_p.tape_quality = 0.8;
    copy_p.tape_passes = 1.0;
    copy_p.tape_stretch = 0.0;
    let mut copy = TapeDeck::new(&copy_p, RATE, 2);
    let mono: Vec<f32> = left.iter().zip(&right).map(|(l, r)| 0.5 * (l * 1.0f32 + r * 1.0f32)).collect();
    let mut a = vec![0.0; mono.len()];
    line.process_into(&mono, k0, &mut a);
    let mut b = vec![0.0; mono.len()];
    micro.process_into(&a, k0 - line.latency() as i64, &mut b);
    let stereo: Vec<f32> = b.iter().flat_map(|v| [*v, *v]).collect();
    let mut c = vec![0.0; stereo.len()];
    copy.process_into(&stereo, k0 - (line.latency() + micro.latency()) as i64, &mut c);
    let (rl, rr): (Vec<f32>, Vec<f32>) = (c.iter().step_by(2).cloned().collect(), c.iter().skip(1).step_by(2).cloned().collect());
    assert!(ol == rl && or == rr, "the plugin's line, microcassette and copy differ from the machines on their own");
    assert_eq!(inst.latency(), line.latency() + micro.latency() + copy.latency());
}

#[test]
fn changing_the_machine_asks_the_host_for_a_restart() {
    let mut inst = Instance::new();
    inst.activate(RATE, 512);
    let vhs = inst.latency();
    let before = RESTARTS.load(Ordering::Relaxed);
    let (l, r) = programme(0, 256, RATE);
    inst.process(&l, &r, Some(0), None, &[(FORMAT, 1.0)]);
    assert!(RESTARTS.load(Ordering::Relaxed) > before, "a restart was requested");
    inst.deactivate();
    inst.activate(RATE, 512);
    assert_ne!(inst.latency(), vhs, "the cassette deck has its own latency");
    let (ol, _) = inst.process(&l, &r, Some(0), None, &[]);
    assert!(ol.iter().all(|v| v.is_finite()));
}

/// Repeatable values in 0..1.
struct Values(u64);

impl Values {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[test]
fn a_loaded_state_saves_to_the_same_bytes() {
    let mut values = Values(0x1234_5678_9abc_def1);
    for _ in 0..50 {
        let mut s = Settings::default();
        for (i, spec) in SPECS.iter().enumerate() {
            s.set(i, spec.min + values.next() * (spec.max - spec.min));
        }
        let bytes = tayp::state_to_bytes(&s);
        let back = tayp::state_from_bytes(&bytes).unwrap();
        assert_eq!(back, s, "a value changed on its way through the saved state");
        assert_eq!(tayp::state_to_bytes(&back), bytes);
    }
}

#[test]
fn every_combination_of_choices_can_be_played() {
    use tayp::chain::Chain;
    let count = |i: usize| SPECS[i].max as usize + 1;
    for format in 0..count(FORMAT) {
        // nothing, a copy onto a VHS deck and one onto a cassette
        for copy in 0..3 {
            for standard in 0..count(STANDARD) {
                for track in 0..count(TRACK) {
                    for speed in 0..count(TAPE_SPEED) {
                        let mut s = Settings::default();
                        for (i, x) in [(FORMAT, format), (COPY_ONTO, copy), (STANDARD, standard), (TRACK, track), (TAPE_SPEED, speed)] {
                            s.set(i, x as f64);
                        }
                        if let Err(e) = Chain::new(&s, RATE, 64) {
                            panic!("machine {format}, copy {copy}, standard {standard}, track {track}, speed {speed}: {e}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_pal_deck_set_to_ep_plays_at_lp() {
    let render = |speed: f64| {
        let mut inst = Instance::new();
        inst.set_offline(true);
        inst.flush(&[(STANDARD, STANDARD_PAL as f64), (TAPE_SPEED, speed)]);
        inst.activate(RATE, 512);
        let mut out = Vec::new();
        for b in 0..40i64 {
            let (l, r) = programme(b * 512, 512, RATE);
            out.extend(inst.process(&l, &r, Some(b * 512), None, &[]).0);
        }
        // the setting itself stays as it was made, so going back to NTSC brings EP back
        assert_eq!(inst.value(TAPE_SPEED), speed);
        out
    };
    let (sp, lp, ep) = (render(0.0), render(1.0), render(2.0));
    assert!(ep == lp, "PAL has no EP: the deck runs at LP");
    assert!(sp != lp);
}

#[test]
fn every_machine_plays_at_any_sample_rate() {
    for rate in [1234.5678, 6000.0, 8000.0, 12_345.678, 16_000.0, 22_050.0, 44_100.0, 192_000.0] {
        for (format, speed, line) in [(0.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 2.0, 0.0), (1.0, 0.0, 0.0), (2.0, 0.0, 1.0), (3.0, 0.0, 0.0), (4.0, 0.0, 0.0), (5.0, 0.0, 2.0)] {
            let mut inst = Instance::new();
            inst.set_offline(true);
            inst.flush(&[(FORMAT, format), (TAPE_SPEED, speed), (PHONE_LINE, line), (DOLBY_RECORD, 1.0), (DOLBY_PLAYBACK, 1.0)]);
            inst.activate(rate, 256);
            let mut out = Vec::new();
            for b in 0..40i64 {
                // a 200 Hz tone: inside every band here
                let x: Vec<f32> = (0..256).map(|i| (0.2 * (2.0 * std::f64::consts::PI * 200.0 * (b * 256 + i) as f64 / rate).sin()) as f32).collect();
                out.extend(inst.process(&x, &x, Some(b * 256), None, &[]).0);
            }
            let what = format!("{} at {rate} Hz, speed {speed}, line {line}", FORMATS[format as usize]);
            assert!(out.iter().all(|v| v.is_finite()), "{what}: the output is not finite");
            let level = rms(&out[out.len() / 2..]);
            assert!(level > 0.005 && level < 0.5, "{what}: the level is {level:.4}");
        }
    }
}

/// At the end of the host's loop a spare chain is fed the last stretch before the loop end at
/// the place before the loop start, so the jump back needs no priming in its block. The output
/// is the same, bit for bit, as priming at the jump (with the record level left alone), and the
/// worker keeps both chains' Hi-Fi fields without the playing one dropping out.
#[test]
fn a_loop_wrap_from_the_spare_chain_is_the_same_as_priming_at_the_jump() {
    use std::sync::Arc;
    use tayp::engine::{Engine, Shared, Transport};
    for (name, gens, block) in [("Cassette: Mixtape, 1991", 3.0, 256usize), ("Answering Machine: Digital Exchange", 1.0, 100), ("Hi-Fi Worn", 2.0, 128)] {
        let play = |with_end: bool| -> (Vec<f32>, (u64, u64)) {
            let mut s = Settings::default();
            PRESETS.iter().find(|p| p.name == name).unwrap().apply(&mut s);
            s.set(GENERATIONS, gens);
            let shared = Arc::new(Shared::new(&s));
            let mut e = Engine::new(shared.clone(), RATE, block).unwrap();
            let (l0, len) = (240_000i64, (0.6 * RATE) as i64 / block as i64 * block as i64);
            let (l, r) = programme(l0, len as usize, RATE);
            let (mut ol, mut or) = (vec![0.0; block], vec![0.0; block]);
            let mut out = Vec::new();
            for _pass in 0..3 {
                for b in 0..(len / block as i64) {
                    let k = l0 + b * block as i64;
                    let t = Transport { playing: true, seconds: Some(k as f64 / RATE), loop_start: Some(l0 as f64 / RATE), loop_end: with_end.then(|| (l0 + len) as f64 / RATE) };
                    let i = (b as usize) * block;
                    e.process(&l[i..i + block], &r[i..i + block], &mut ol, &mut or, t);
                    out.extend_from_slice(&ol);
                    out.extend_from_slice(&or);
                    // at the real pace, so the worker keeps the Hi-Fi fields of both chains ready
                    std::thread::sleep(std::time::Duration::from_secs_f64(block as f64 / RATE));
                }
            }
            (out, shared.wraps())
        };
        let (primed, w0) = play(false);
        let (spare, w1) = play(true);
        assert_eq!(w0, (0, 2), "{name}: without a loop end both wraps prime");
        assert_eq!(w1, (2, 0), "{name}: with the loop end both wraps are the spare's");
        // the first pass waits for the worker's Hi-Fi fields for as long as it takes (a
        // dropout); from the first wrap on, both runs start from the same primed decks
        let from = primed.len() / 3;
        let blocks = |v: &[f32]| v[from..].chunks(2 * block).all(|c| c.iter().any(|x| *x != 0.0));
        assert!(blocks(&primed) && blocks(&spare), "{name}: a block after the first wrap dropped out");
        assert!(primed[from..] == spare[from..], "{name}: the spare's wrap differs from priming at the jump");
    }
}
