//! The factory presets: 128 of them (88 for the VHS deck, 40 for the cassette, microcassette,
//! open reel and telephone line), each a different, playable path; the VHS base ones are the
//! command line's presets.

use std::collections::HashSet;
use tayp::chain::Chain;
use tayp::params::*;
use tayp::presets::{COUNT, PRESETS};
use vhsphys_core::ntsc;

const RATE: f64 = 48_000.0;
const BLOCK: usize = 512;

fn settings(k: usize) -> Settings {
    let mut s = Settings::default();
    PRESETS[k].apply(&mut s);
    s
}

/// A sweep from 100 to 900 Hz and a quiet tone per channel, `n` samples from programme sample `k0`.
fn input(k0: i64, n: usize) -> (Vec<f32>, Vec<f32>) {
    let at = |i: usize, f: f64| {
        let t = i as f64 / RATE;
        (0.5 * (2.0 * std::f64::consts::PI * (100.0 * t + 400.0 * t * t)).sin() + 0.1 * (2.0 * std::f64::consts::PI * f * (k0 as f64 / RATE + t)).sin()) as f32
    };
    ((0..n).map(|i| at(i, 1000.0)).collect(), (0..n).map(|i| at(i, 1500.0)).collect())
}

const K0: i64 = 480_000;

/// `secs` of `input` through the decks of `s`, from programme time 10 s.
fn play(s: &Settings, secs: f64) -> (Vec<f32>, Vec<f32>) {
    let mut chain = Chain::new(s, RATE, BLOCK).unwrap();
    let n = (secs * RATE) as usize;
    let (left, right) = input(K0, n);
    let (mut ol, mut or) = (vec![0.0; n], vec![0.0; n]);
    let mut i = 0;
    while i < n {
        let m = BLOCK.min(n - i);
        chain.process(&left[i..i + m], &right[i..i + m], &mut ol[i..i + m], &mut or[i..i + m], K0 + i as i64, 1.0, 1.0);
        i += m;
    }
    (ol, or)
}

#[test]
fn there_are_128_presets_with_distinct_names_and_descriptions() {
    assert_eq!(COUNT, 128);
    let names: HashSet<_> = PRESETS.iter().map(|p| p.name).collect();
    assert_eq!(names.len(), 128, "preset names repeat");
    for p in PRESETS.iter() {
        assert!(!p.description.is_empty() && !p.category.is_empty(), "{}", p.name);
    }
}

#[test]
fn every_preset_plays_its_own_sound() {
    let mut seen = std::collections::HashMap::new();
    let mut same = Vec::new();
    for (k, p) in PRESETS.iter().enumerate() {
        let s = settings(k);
        let (l, r) = play(&s, 1.0);
        assert!(l.iter().chain(&r).all(|v| v.is_finite()), "{}", p.name);
        let lat = Chain::new(&s, RATE, BLOCK).unwrap().latency();
        let level = (l[lat..].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / (l.len() - lat) as f64).sqrt();
        assert!(level > 0.02 && level < 0.9, "{}: output level {level:.3}", p.name);
        let bits: Vec<u32> = l.iter().chain(&r).map(|v| v.to_bits()).collect();
        if let Some(other) = seen.insert(bits, p.name) {
            same.push(format!("{} = {}", p.name, other));
        }
    }
    assert!(same.is_empty(), "presets that sound exactly alike: {same:?}");
}

const BASES: [(&str, &str); 13] = [
    ("Studio Master SP", "pristine"),
    ("Good Home Recording", "good"),
    ("Worn Family Tape", "worn"),
    ("Thrift Store Find", "bad"),
    ("Ruined", "ruined"),
    ("Dry Capacitors", "dry-caps"),
    ("Dirty Heads", "dirty-heads"),
    ("Stretched", "stretched"),
    ("Humid Attic", "humid-attic"),
    ("Ground Loop To The TV", "ground-loop"),
    ("Neodymium Near The Heads", "magnet-head"),
    ("Light Dimmer", "dimmer"),
    ("AM Station Nearby", "am-station"),
];

#[test]
fn the_base_presets_build_the_command_lines_decks_field_for_field() {
    for (name, cli) in BASES {
        let k = PRESETS.iter().position(|p| p.name == name).unwrap();
        let ours = ntsc::config::build(None, &tayp::chain::ntsc_deck::config_text(&settings(k)).unwrap(), 1).unwrap();
        let theirs = ntsc::config::build(Some(cli), "", 1).unwrap();
        assert_eq!(serde_json::to_value(&ours).unwrap(), serde_json::to_value(&theirs).unwrap(), "{name} is not the command line's '{cli}'");
    }
}

#[test]
fn the_base_presets_are_the_command_lines_presets() {
    for (name, cli) in BASES {
        let k = PRESETS.iter().position(|p| p.name == name).unwrap();
        let s = settings(k);
        let (l, _) = play(&s, 1.0);
        // mono linear track: the left and right inputs summed at half level
        let (a, b) = input(K0, l.len());
        let x: Vec<f32> = a.iter().zip(&b).map(|(a, b)| 0.5 * (a + b) * 1.0f32).collect();
        let p = ntsc::config::build(Some(cli), "", 1).unwrap();
        let y = ntsc::audio::AudioProcessor::new(&p, RATE, 1).process(&x, K0);
        assert!(l == y, "{name} is not the command line's '{cli}'");
    }
}
