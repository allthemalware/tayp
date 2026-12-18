//! The realtime table of `docs/TAYP.md`: each path played through the engine at real pace on
//! one thread, in blocks of 64 and 256 frames, over a 3 s loop, with one change of setting
//! halfway. Prints the mean and the worst block as a share of the block's duration, and the
//! worst loop wrap and change of setting separately.
//!
//! Times are the audio thread's CPU time (on Unix), so a machine busy with other work does not
//! show as spikes. `BENCH_TRACE=1` lists the blocks over 100 %.
//!
//! `cargo run --release --example bench [-- --seconds 8 --filter Cassette]`

use std::sync::Arc;
use std::time::{Duration, Instant};
use tayp::engine::{Engine, Shared, Transport};
use tayp::params::*;
use tayp::presets::PRESETS;

const RATE: f64 = 48_000.0;
const LOOP_START_S: f64 = 10.0;
const LOOP_S: f64 = 3.0;

struct Path {
    name: &'static str,
    preset: &'static str,
    extra: &'static [(usize, f64)],
}

const PATHS: &[Path] = &[
    Path { name: "VHS linear, 1 generation", preset: "Studio Master SP", extra: &[] },
    Path { name: "VHS Hi-Fi, 1 generation", preset: "Hi-Fi Master", extra: &[] },
    Path { name: "VHS linear, 5 generations", preset: "Studio Master SP", extra: &[(GENERATIONS, 5.0)] },
    Path { name: "Cassette (Mixtape, 1991)", preset: "Cassette: Mixtape, 1991", extra: &[] },
    Path { name: "Microcassette dictation", preset: "Microcassette: Dictation", extra: &[] },
    Path { name: "VHS Hi-Fi copied to cassette", preset: "VHS Hi-Fi To Cassette", extra: &[] },
    Path { name: "Reel copied to cassette", preset: "Reel Master To Cassette", extra: &[] },
    Path { name: "Digital answering machine", preset: "Answering Machine: Digital Exchange", extra: &[] },
    Path { name: "Cassette, 3 generations, Dolby B", preset: "Cassette: Mixtape, 1991", extra: &[(GENERATIONS, 3.0)] },
];

/// CPU time of the calling thread, seconds: unlike wall time it leaves out the time the thread
/// was descheduled, which on a busy machine is most of the noise.
#[cfg(unix)]
fn cpu_time() -> f64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) };
    ts.tv_sec as f64 + ts.tv_nsec as f64 * 1e-9
}

#[cfg(not(unix))]
fn cpu_time() -> f64 {
    use std::sync::OnceLock;
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_secs_f64()
}

fn input(k: i64) -> (f32, f32) {
    let t = k as f64 / RATE;
    let l = 0.12 * (2.0 * std::f64::consts::PI * 440.0 * t).sin();
    let r = 0.12 * (2.0 * std::f64::consts::PI * 1234.5 * t).sin();
    (l as f32, r as f32)
}

struct Stats {
    mean: f64,
    worst: f64,
    worst_wrap: f64,
    worst_change: f64,
    /// Loop wraps taken by the spare chain, and wraps primed in the block of the jump.
    spare: u64,
    primed: u64,
}

fn run(p: &Path, block: usize, seconds: f64) -> Stats {
    let mut s = Settings::default();
    PRESETS.iter().find(|x| x.name == p.preset).expect("preset").apply(&mut s);
    for &(i, v) in p.extra {
        s.set(i, v);
    }
    let shared = Arc::new(Shared::new(&s));
    let mut engine = Engine::new(shared.clone(), RATE, block).expect("engine");
    let (mut l, mut r, mut ol, mut or) = (vec![0.0; block], vec![0.0; block], vec![0.0; block], vec![0.0; block]);
    let dur = block as f64 / RATE;
    let blocks = (seconds / dur) as usize;
    let loop_start = (LOOP_START_S * RATE) as i64;
    // a whole number of blocks, so the jump falls at the loop end (hosts split a block there)
    let loop_len = (LOOP_S * RATE) as i64 / block as i64 * block as i64;
    let mut k = loop_start;
    let (mut sum, mut worst, mut worst_wrap, mut worst_change) = (0.0, 0.0f64, 0.0f64, 0.0f64);
    let t_start = Instant::now();
    let change_at = blocks / 2;
    let mut since_change = usize::MAX;
    for b in 0..blocks {
        let wrapped = k >= loop_start + loop_len;
        if wrapped {
            k = loop_start;
        }
        if b == change_at {
            shared.set(HEAD_WEAR, (s.get(HEAD_WEAR) + 0.1).min(1.0));
            since_change = 0;
        }
        for i in 0..block {
            (l[i], r[i]) = input(k + i as i64);
        }
        let t = Transport { playing: true, seconds: Some(k as f64 / RATE), loop_start: Some(LOOP_START_S), loop_end: Some((loop_start + loop_len) as f64 / RATE) };
        let t0 = cpu_time();
        engine.process(&l, &r, &mut ol, &mut or, t);
        let share = (cpu_time() - t0) / dur;
        // the first blocks warm the caches and the decks
        if b > 8 {
            if std::env::var("BENCH_TRACE").is_ok() && share > 1.0 {
                eprintln!("  block {b} k {} share {:.0}% wrapped {wrapped} since_change {since_change}", k, 100.0 * share);
            }
            sum += share;
            worst = worst.max(share);
            if wrapped {
                worst_wrap = worst_wrap.max(share);
            }
            // the rebuilt decks arrive within ~150 ms of the change
            if since_change < (0.4 / dur) as usize && !wrapped {
                worst_change = worst_change.max(share);
            }
        }
        since_change = since_change.saturating_add(1);
        k += block as i64;
        // real pace, so the worker has its time
        let due = t_start + Duration::from_secs_f64((b + 1) as f64 * dur);
        let now = Instant::now();
        if due > now {
            std::thread::sleep(due - now);
        }
    }
    let (spare, primed) = shared.wraps();
    Stats { mean: sum / (blocks - 9) as f64, worst, worst_wrap, worst_change, spare, primed }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let seconds: f64 = arg("--seconds").and_then(|v| v.parse().ok()).unwrap_or(8.0);
    let filter = arg("--filter");
    println!("{:<34} {:>6}  {:>8} {:>8} {:>8} {:>8}  {}", "path", "block", "mean", "worst", "wrap", "change", "wraps spare/primed");
    for p in PATHS.iter().filter(|p| filter.as_ref().is_none_or(|f| p.name.contains(f.as_str()))) {
        for block in [64, 256] {
            let st = run(p, block, seconds);
            println!(
                "{:<34} {:>6}  {:>7.0}% {:>7.0}% {:>7.0}% {:>7.0}%  {}/{}",
                p.name,
                block,
                100.0 * st.mean,
                100.0 * st.worst,
                100.0 * st.worst_wrap,
                100.0 * st.worst_change,
                st.spare,
                st.primed
            );
        }
    }
}
