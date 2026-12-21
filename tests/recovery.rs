//! The sound comes back. Hi-Fi blocks are a dropout until the worker has the fields they read;
//! these tests move the tape, change settings and switch the render mode while that goes on, at
//! the real pace, and wait for the output to return.

mod common;

use common::programme;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tayp::engine::{Engine, Shared, Transport};
use tayp::params::*;
use tayp::presets::PRESETS;

const RATE: f64 = 48_000.0;
const BLOCK: usize = 256;
const START: i64 = 480_000;
/// A place on the tape no test has been near.
const ELSEWHERE: i64 = 48_000 * 600;
/// How long the sound may take to return. The worker needs about 0.1 s; a busy machine more.
const PATIENCE: Duration = Duration::from_secs(20);
/// One test at a time: each already plays several engines at the real pace.
static ALONE: Mutex<()> = Mutex::new(());

struct Player {
    shared: Arc<Shared>,
    engine: Engine,
    k: i64,
    /// The host's loop, when it has one.
    loop_at: Option<(i64, i64)>,
    due: Instant,
}

impl Player {
    fn new() -> Self {
        let mut s = Settings::default();
        PRESETS.iter().find(|p| p.name == "Hi-Fi Worn").unwrap().apply(&mut s);
        let shared = Arc::new(Shared::new(&s));
        let engine = Engine::new(shared.clone(), RATE, BLOCK).unwrap();
        Self { shared, engine, k: START, loop_at: None, due: Instant::now() }
    }

    /// Play one block at the real pace; whether anything came out.
    fn block(&mut self) -> bool {
        if let Some((a, b)) = self.loop_at {
            if self.k == b {
                self.k = a;
            }
        }
        let (l, r) = programme(self.k, BLOCK, RATE);
        let (mut ol, mut or) = (vec![0.0; BLOCK], vec![0.0; BLOCK]);
        let secs = |k: i64| k as f64 / RATE;
        let t = Transport { playing: true, seconds: Some(secs(self.k)), loop_start: self.loop_at.map(|l| secs(l.0)), loop_end: self.loop_at.map(|l| secs(l.1)) };
        self.engine.process(&l, &r, &mut ol, &mut or, t);
        self.k += BLOCK as i64;
        // (a block that came late is not caught up: that would leave the worker no time)
        self.due = self.due.max(Instant::now()) + Duration::from_secs_f64(BLOCK as f64 / RATE);
        std::thread::sleep(self.due.saturating_duration_since(Instant::now()));
        ol.iter().any(|v| *v != 0.0)
    }

    fn play(&mut self, ms: usize) {
        for _ in 0..ms * RATE as usize / 1000 / BLOCK {
            self.block();
        }
    }

    fn change(&mut self, wear: f64) {
        self.shared.set(HEAD_WEAR, wear);
    }

    fn sound_returns(&mut self) -> bool {
        let t0 = Instant::now();
        while t0.elapsed() < PATIENCE {
            if self.block() {
                return true;
            }
        }
        false
    }

    /// Play round the loop until a spare has taken over at a wrap and is the chain playing.
    fn play_until_a_spare_plays(&mut self) {
        let t0 = Instant::now();
        while self.shared.wraps().0 % 2 == 0 {
            assert!(t0.elapsed() < PATIENCE, "no wrap was taken by the spare: {:?}", self.shared.wraps());
            self.block();
        }
    }
}

/// Run `trial` for every delay at once; the delays after which the sound stayed away.
fn silent_after(delays: &[usize], trial: impl Fn(usize) -> bool + Sync) -> Vec<usize> {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    std::thread::scope(|s| {
        let runs: Vec<_> = delays.iter().map(|&ms| (ms, s.spawn({
            let trial = &trial;
            move || trial(ms)
        }))).collect();
        runs.into_iter().filter_map(|(ms, h)| (!h.join().unwrap()).then_some(ms)).collect()
    })
}

/// The worker keeps the fields of the newest decks only, so the old ones must not be waited for
/// when the tape is moved before the new ones have faded in.
#[test]
fn the_sound_returns_after_a_jump_during_a_change_of_setting() {
    let silent = silent_after(&[10, 40, 80, 130], |ms| {
        let mut p = Player::new();
        p.play(200);
        p.change(0.9);
        p.play(ms);
        p.k = ELSEWHERE;
        p.sound_returns()
    });
    assert!(silent.is_empty(), "silent for good after a jump {silent:?} ms after a change");
}

/// The same when a spare has taken over at a loop wrap before the change.
#[test]
fn the_sound_returns_after_a_jump_during_a_change_in_a_loop() {
    let silent = silent_after(&[10, 40, 80, 130], |ms| {
        let mut p = Player::new();
        p.loop_at = Some((START, START + 100 * BLOCK as i64));
        p.play_until_a_spare_plays();
        p.change(0.9);
        p.play(ms);
        p.loop_at = None;
        p.k = ELSEWHERE;
        p.sound_returns()
    });
    assert!(silent.is_empty(), "silent for good after a jump {silent:?} ms after a change in a loop");
}

/// The settings and places outlive an engine; which of its chains was playing must not.
#[test]
fn the_sound_returns_after_a_restart_from_a_loop() {
    let silent = silent_after(&[0], |_| {
        let mut p = Player::new();
        p.loop_at = Some((START, START + 100 * BLOCK as i64));
        p.play_until_a_spare_plays();
        let Player { shared, engine, .. } = p;
        drop(engine);
        let engine = Engine::new(shared.clone(), RATE, BLOCK).unwrap();
        let mut p = Player { shared, engine, k: START, loop_at: None, due: Instant::now() };
        p.play(200);
        p.k = ELSEWHERE;
        p.sound_returns()
    });
    assert!(silent.is_empty(), "silent for good after a restart");
}

/// A host may switch to offline rendering and back without restarting the plugin, at any moment
/// of a change of setting: new decks the worker had under way are then dropped.
#[test]
fn the_sound_returns_after_an_offline_render() {
    let silent = silent_after(&[5, 20, 30, 40, 50, 60, 80, 120], |ms| {
        let mut p = Player::new();
        p.play(200);
        p.change(0.9);
        p.play(ms);
        p.shared.set_offline(true);
        // give the worker the time to finish what it was building
        std::thread::sleep(Duration::from_millis(60));
        p.play(30);
        p.shared.set_offline(false);
        p.play(800);
        p.k = ELSEWHERE;
        p.sound_returns()
    });
    assert!(silent.is_empty(), "silent for good after an offline render {silent:?} ms after a change");
}
