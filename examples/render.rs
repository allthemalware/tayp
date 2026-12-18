//! Renders presets through the signal path offline, for comparing two builds (`scripts/parity.sh`).
//!
//! `cargo run --release --example render -- <out-dir>` writes one file of little-endian f32
//! frames (left, right) per preset and rate. `cargo run --release --example render -- --compare
//! <dir-a> <dir-b>` prints the largest difference of each pair in dBFS and exits non-zero when
//! one passes the threshold (`--limit <dB>`, default -120) or a file is missing.

use std::path::{Path, PathBuf};
use tayp::chain::Chain;
use tayp::params::*;
use tayp::presets::PRESETS;

const SECONDS: f64 = 2.0;
const RATES: [f64; 2] = [44_100.0, 48_000.0];
/// Blocks of uneven length, so the path is driven as a host would.
const BLOCKS: [usize; 5] = [512, 64, 300, 1, 1024];
/// Programme position the renders start at (a place well into the tape).
const START: i64 = 1_234_567;
/// VHS presets included (all the others are cassette, reel, microcassette or the line).
const VHS: [&str; 4] = ["Studio Master SP", "Hi-Fi Master", "Third Generation", "Worn Family Tape"];

/// A deterministic programme: a slow log sweep on the left, filtered noise on the right, both
/// around the reference level, with a louder passage in the middle.
fn programme(k: i64, rate: f64) -> (f32, f32) {
    let t = k as f64 / rate;
    let phase = 2.0 * std::f64::consts::PI * 40.0 * ((16_000.0f64 / 40.0).powf((t * 0.25).fract()) - 1.0) / ((16_000.0f64 / 40.0).ln() * 0.25);
    let loud = if (t % 2.0) > 0.8 && (t % 2.0) < 1.2 { 4.0 } else { 1.0 };
    let l = 0.126 * loud * phase.sin();
    let mut h = (k as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 32;
    let r = 0.1 * loud * ((h >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0);
    (l as f32, r as f32)
}

fn render(settings: &Settings, rate: f64) -> Vec<f32> {
    let max = *BLOCKS.iter().max().unwrap();
    let mut chain = Chain::new(settings, rate, max).expect("the chain builds");
    let n = (SECONDS * rate) as usize;
    let mut out = Vec::with_capacity(2 * n);
    let (mut l, mut r, mut ol, mut or) = (vec![0.0; max], vec![0.0; max], vec![0.0; max], vec![0.0; max]);
    let mut done = 0;
    let mut b = 0;
    while done < n {
        let m = BLOCKS[b % BLOCKS.len()].min(n - done);
        b += 1;
        for i in 0..m {
            (l[i], r[i]) = programme(START + (done + i) as i64, rate);
        }
        chain.process(&l[..m], &r[..m], &mut ol[..m], &mut or[..m], START + done as i64, 1.0, 1.0);
        for i in 0..m {
            out.push(ol[i]);
            out.push(or[i]);
        }
        done += m;
    }
    out
}

fn file_name(name: &str, rate: f64) -> String {
    let clean: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    format!("{clean}@{}.f32", rate as u32)
}

fn write_all(dir: &Path) {
    std::fs::create_dir_all(dir).expect("the output directory");
    for p in PRESETS.iter() {
        let mut s = Settings::default();
        p.apply(&mut s);
        if s.format() == FORMAT_VHS && s.copy_onto().is_none() && !VHS.contains(&p.name) {
            continue;
        }
        for rate in RATES {
            let t0 = std::time::Instant::now();
            let out = render(&s, rate);
            let bytes: Vec<u8> = out.iter().flat_map(|v| v.to_le_bytes()).collect();
            std::fs::write(dir.join(file_name(p.name, rate)), bytes).expect("write");
            eprintln!("{:<48} {:>6} Hz  {:.2} s", p.name, rate, t0.elapsed().as_secs_f64());
        }
    }
}

fn read(path: &Path) -> Option<Vec<f32>> {
    let b = std::fs::read(path).ok()?;
    Some(b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
}

fn compare(a: &Path, b: &Path, limit: f64) -> bool {
    let mut names: Vec<PathBuf> = std::fs::read_dir(a).expect("dir a").flatten().map(|e| e.path()).collect();
    names.sort();
    let mut ok = true;
    let mut worst = f64::NEG_INFINITY;
    for pa in names {
        let name = pa.file_name().unwrap();
        let (Some(x), Some(y)) = (read(&pa), read(&b.join(name))) else {
            println!("MISSING  {}", name.to_string_lossy());
            ok = false;
            continue;
        };
        if x.len() != y.len() {
            println!("LENGTH   {}", name.to_string_lossy());
            ok = false;
            continue;
        }
        let d = x.iter().zip(&y).map(|(p, q)| (p - q).abs() as f64).fold(0.0, f64::max);
        let db = if d == 0.0 { f64::NEG_INFINITY } else { 20.0 * d.log10() };
        worst = worst.max(db);
        let tag = if d == 0.0 { "EXACT" } else if db <= limit { "OK" } else { ok = false; "FAIL" };
        println!("{tag:<8} {:>8.1} dBFS  {}", db, name.to_string_lossy());
    }
    println!("largest difference: {worst:.1} dBFS (limit {limit} dBFS)");
    ok
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--compare") {
        let limit = args.iter().position(|a| a == "--limit").and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok()).unwrap_or(-120.0);
        let ok = compare(Path::new(&args[1]), Path::new(&args[2]), limit);
        std::process::exit(if ok { 0 } else { 1 });
    }
    let dir = args.first().cloned().unwrap_or_else(|| "target/renders".into());
    write_all(Path::new(&dir));
}
