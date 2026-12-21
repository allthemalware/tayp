//! The plugin's processing: a chain of decks on the audio thread, and a worker thread that
//! builds new decks when a setting changes and computes the Hi-Fi tracks ahead of the playhead.
//!
//! The tape follows the host's timeline: sample `k` of the programme is always the same stretch
//! of the same tape, so a bounce is the same sound as playback and as the command line. When the
//! host jumps (a seek, a loop), the decks are primed with the input that came just before, as if
//! the programme had run on into the new place: the output stays continuous and the filters and
//! the variable delay start in their running state rather than from silence.
//!
//! On the audio thread nothing is allocated or freed in the steady state: old decks and spent
//! Hi-Fi fields go back to the worker to be dropped there.

use crate::chain::{AnyField, Chain, FieldSource, Windows};
use crate::params::{self, Settings, COUNT, OUTPUT_LEVEL, RECORD_LEVEL, TIMELINE};
use std::collections::BTreeSet;
use std::sync::atomic::{fence, AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Input kept for priming the decks after a jump or a rebuild, seconds: the VHS deck's variable
/// delay and loss filter fill in 2 ms and the 80 Hz high-pass of its head amplifier settles within
/// it (its time constant is 2 ms). A chain whose latency is longer is primed for its latency and
/// `PRIME_SETTLE_S` more, so the tape is full where the output starts.
const PRIME_S: f64 = 0.015;
const PRIME_SETTLE_S: f64 = 0.005;
/// Crossfade from the old decks to new ones after a change of setting, seconds.
const XFADE_S: f64 = 0.03;
/// A host position this many samples from where the tape would be is taken as the same place
/// (timelines that convert from beats can be a sample off).
const JITTER: i64 = 3;
/// The worker waits this long after the last change of a setting before building new decks,
/// and builds at least this often while settings keep changing (automation).
const DEBOUNCE: Duration = Duration::from_millis(25);
const MAX_WAIT: Duration = Duration::from_millis(120);
/// How far ahead of the playhead (and of the loop start) the worker keeps the Hi-Fi fields, s.
const LOOKAHEAD_S: f64 = 0.5;
/// Hi-Fi fields each deck keeps: the switching window behind and the look-ahead past the
/// playhead, the loop start and the place the stopped transport is parked at, with room to spare.
const FIELD_CACHE: usize = 256;
/// The decks keep fields this far outside the windows; the worker forgets having sent them a
/// little nearer, so it sends again whatever the decks may have given up.
const KEEP_MARGIN: i64 = 6;
const FORGET_MARGIN: i64 = 3;
/// Fields the worker computes before it looks at its messages again.
const FIELDS_PER_ROUND: usize = 6;
/// Worker sleep when idle.
const IDLE: Duration = Duration::from_millis(3);
/// Marks the epoch of a spare chain: the same decks as the chain of the epoch without it,
/// built to be fed the end of the host's loop ahead of the jump back (see `Engine::feed_spare`).
const SPARE: u64 = 1 << 62;
/// Capacity of the channels between the threads.
const TO_AUDIO: usize = 1024;
const TO_WORKER: usize = 4096;

/// Parameter values and the playhead, shared by the host's threads and the worker.
pub struct Shared {
    values: [AtomicU64; COUNT],
    /// Bumped whenever a setting that shapes the decks changes.
    version: AtomicU64,
    /// Programme position of the block being played, the loop start, and where the host's
    /// transport was last parked while stopped (`i64::MIN`: none). Play starts from the parked
    /// place, so the worker keeps the Hi-Fi fields there ready too.
    position: AtomicI64,
    loop_start: AtomicI64,
    cue: AtomicI64,
    /// The host renders offline: settings take effect at the block they arrive in, decks are
    /// built on the audio thread and the worker builds nothing, so a bounce is reproducible.
    offline: AtomicBool,
    stop: AtomicBool,
    /// Largest input and output sample since the editor last looked (f32 bits of a positive
    /// value, so their order is the values' order), and the running latency in samples and rate.
    peaks: [AtomicU32; 2],
    latency: AtomicU32,
    rate: AtomicU64,
    /// Loop wraps taken by a spare chain fed ahead of the jump, and wraps that primed the decks
    /// in the block of the jump (for the tests and the bench).
    spare_wraps: AtomicU64,
    primed_wraps: AtomicU64,
    /// The epoch of the chain playing (with `SPARE` when a spare took over at a wrap): the worker
    /// fills that chain's fields first, and the other's of the pair only at the loop start.
    playing: AtomicU64,
}

impl Shared {
    pub fn new(s: &Settings) -> Self {
        Self {
            values: std::array::from_fn(|i| AtomicU64::new(s.v[i].to_bits())),
            version: AtomicU64::new(0),
            position: AtomicI64::new(0),
            loop_start: AtomicI64::new(i64::MIN),
            cue: AtomicI64::new(i64::MIN),
            offline: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            peaks: [AtomicU32::new(0), AtomicU32::new(0)],
            latency: AtomicU32::new(0),
            rate: AtomicU64::new(0),
            spare_wraps: AtomicU64::new(0),
            primed_wraps: AtomicU64::new(0),
            playing: AtomicU64::new(0),
        }
    }

    pub fn get(&self, i: usize) -> f64 {
        f64::from_bits(self.values[i].load(Ordering::Relaxed))
    }

    pub fn settings(&self) -> Settings {
        Settings { v: std::array::from_fn(|i| self.get(i)) }
    }

    /// Set parameter `i`; true when the value changed.
    pub fn set(&self, i: usize, x: f64) -> bool {
        let x = params::clamp(i, x);
        let old = self.values[i].swap(x.to_bits(), Ordering::AcqRel);
        let changed = f64::from_bits(old) != x;
        if changed && Settings::shapes_the_decks(i) {
            self.version.fetch_add(1, Ordering::AcqRel);
        }
        changed
    }

    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }

    pub fn set_offline(&self, offline: bool) {
        self.offline.store(offline, Ordering::Release);
    }

    pub fn offline(&self) -> bool {
        self.offline.load(Ordering::Acquire)
    }

    fn note_peaks(&self, input: f32, output: f32) {
        self.peaks[0].fetch_max(input.abs().to_bits(), Ordering::Relaxed);
        self.peaks[1].fetch_max(output.abs().to_bits(), Ordering::Relaxed);
    }

    /// The largest input and output sample since the last call.
    pub fn take_peaks(&self) -> [f32; 2] {
        [f32::from_bits(self.peaks[0].swap(0, Ordering::Relaxed)), f32::from_bits(self.peaks[1].swap(0, Ordering::Relaxed))]
    }

    /// Jumps to the loop start taken by a spare chain fed ahead of them, and jumps that primed
    /// the decks in the block of the jump.
    pub fn wraps(&self) -> (u64, u64) {
        (self.spare_wraps.load(Ordering::Relaxed), self.primed_wraps.load(Ordering::Relaxed))
    }

    /// The latency of the running machines, ms (0 when the plugin is not active).
    pub fn latency_ms(&self) -> f64 {
        let rate = f64::from_bits(self.rate.load(Ordering::Acquire));
        if rate > 0.0 {
            self.latency.load(Ordering::Acquire) as f64 / rate * 1e3
        } else {
            0.0
        }
    }
}

/// The recent input, as the decks take it (times the record level), with each frame's
/// programme position: written by the audio thread, read by the worker to prime new decks.
/// A ring of atomics: the worker checks that what it read was not overwritten meanwhile.
struct InputRing {
    l: Vec<AtomicU32>,
    r: Vec<AtomicU32>,
    pos: Vec<AtomicI64>,
    /// Frames written so far.
    written: AtomicU64,
}

impl InputRing {
    fn new(frames: usize) -> Self {
        let n = frames.next_power_of_two();
        Self {
            l: (0..n).map(|_| AtomicU32::new(0)).collect(),
            r: (0..n).map(|_| AtomicU32::new(0)).collect(),
            pos: (0..n).map(|_| AtomicI64::new(i64::MIN)).collect(),
            written: AtomicU64::new(0),
        }
    }

    /// Append frames `k ..` (audio thread).
    fn push(&self, l: &[f32], r: &[f32], k: i64, rec0: f32, rec1: f32) {
        let mask = self.l.len() - 1;
        let mut w = self.written.load(Ordering::Relaxed);
        // a reader that sees any of this block also sees the count it starts from (`latest`)
        fence(Ordering::Release);
        // the gain as `Chain::process` ramps it
        let step = (rec1 - rec0) / l.len().max(1) as f32;
        for (i, (a, b)) in l.iter().zip(r).enumerate() {
            let g = rec0 + step * i as f32;
            let j = w as usize & mask;
            self.l[j].store((a * g).to_bits(), Ordering::Relaxed);
            self.r[j].store((b * g).to_bits(), Ordering::Relaxed);
            self.pos[j].store(k + i as i64, Ordering::Relaxed);
            w += 1;
        }
        self.written.store(w, Ordering::Release);
    }

    /// The last `n` frames, if they are one unbroken stretch of the programme: their first
    /// position (worker).
    fn latest(&self, n: usize, l: &mut Vec<f32>, r: &mut Vec<f32>) -> Option<i64> {
        let mask = self.l.len() - 1;
        let w = self.written.load(Ordering::Acquire);
        if n == 0 || w < n as u64 || n > self.l.len() / 2 {
            return None;
        }
        l.clear();
        r.clear();
        let first = w - n as u64;
        let p0 = self.pos[first as usize & mask].load(Ordering::Relaxed);
        for (i, f) in (first..w).enumerate() {
            let j = f as usize & mask;
            if self.pos[j].load(Ordering::Relaxed) != p0 + i as i64 {
                return None;
            }
            l.push(f32::from_bits(self.l[j].load(Ordering::Relaxed)));
            r.push(f32::from_bits(self.r[j].load(Ordering::Relaxed)));
        }
        // nothing read may have been overwritten while it was read, by what has been written since
        // or by a block being written now (a quarter of the ring is more than one block)
        fence(Ordering::Acquire);
        let after = self.written.load(Ordering::Relaxed);
        (after - first <= (self.l.len() - self.l.len() / 4) as u64).then_some(p0)
    }
}

/// The host's transport for one block.
#[derive(Clone, Copy, Debug, Default)]
pub struct Transport {
    pub playing: bool,
    /// Song position, loop start and loop end, seconds, when the host gives them.
    pub seconds: Option<f64>,
    pub loop_start: Option<f64>,
    pub loop_end: Option<f64>,
}

enum ToAudio {
    /// New decks, and a spare copy of them for loop wraps (epoch `epoch | SPARE`). The worker
    /// has primed the decks with the input up to programme position `primed_to`, when it could.
    Chain { epoch: u64, version: u64, chain: Box<Chain>, spare: Option<Box<Chain>>, primed_to: Option<i64> },
    Field { epoch: u64, gen: usize, field: AnyField },
}

enum ToWorker {
    /// The audio thread has built decks itself (offline), from the settings' `version`: keep their
    /// fields ready.
    Track { version: u64, tracked: Tracked },
    /// Something to drop off the audio thread.
    Dispose(Garbage),
}

#[allow(dead_code)] // held only to be dropped on the worker
enum Garbage {
    Chain(Box<Chain>),
    Field(AnyField),
}

/// A chain in use on the audio thread.
struct Live {
    chain: Box<Chain>,
    epoch: u64,
    version: u64,
    /// Samples since it took over (the crossfade position for an incoming chain).
    run: usize,
    /// Programme position the worker primed it to.
    primed_to: Option<i64>,
}

pub struct Engine {
    shared: Arc<Shared>,
    rate: f64,
    max_frames: usize,
    /// Frames a chain takes in one call: the host's largest block or the prime, whichever is more.
    chain_frames: usize,
    /// What the decks were built for; the latency follows it, so a change needs a restart.
    layout: [usize; 4],
    cur: Live,
    next: Option<Live>,
    /// Spare copies of `cur` and `next`, fed the end of the host's loop so that, at the jump back
    /// to its start, the spare takes over already primed instead of priming in that one block.
    spare: Option<Live>,
    next_spare: Option<Live>,
    /// Where the spare has been fed up to (its programme position), while it is being fed.
    fed: Option<i64>,
    /// The input for the worker's priming, and where the present unbroken stretch of the
    /// programme began (the last jump).
    ring: Arc<InputRing>,
    run_start: i64,
    /// The host's loop, samples (`i64::MIN`: none).
    loop_start: i64,
    loop_end: i64,
    /// Output of the incoming chain during a crossfade.
    xl: Vec<f32>,
    xr: Vec<f32>,
    /// The last `prime` frames of input, a ring ending at `hist_pos`.
    hist_l: Vec<f32>,
    hist_r: Vec<f32>,
    hist_pos: usize,
    /// Primed input laid out in order, and where the primed output goes.
    prime_l: Vec<f32>,
    prime_r: Vec<f32>,
    junk_l: Vec<f32>,
    junk_r: Vec<f32>,
    xfade: usize,
    /// Programme position the tape is at (the next block's first sample).
    expected: Option<i64>,
    /// Whether the last block was a dropout because the worker had not yet prepared its Hi-Fi
    /// fields; the decks are primed again when the fields arrive.
    stalled: bool,
    rec_gain: f32,
    out_gain: f32,
    next_epoch: u64,
    tx: SyncSender<ToWorker>,
    rx: Receiver<ToAudio>,
    worker: Option<JoinHandle<()>>,
}

impl Engine {
    /// Build the decks for the current settings and start the worker. Called by `activate`, on
    /// the main thread, where allocating and waiting are allowed.
    pub fn new(shared: Arc<Shared>, rate: f64, max_frames: usize) -> Result<Self, String> {
        let settings = shared.settings();
        let layout = settings.layout();
        let version = shared.version();
        // the latency depends on the layout only, so a chain built now tells the prime's length
        let latency = Chain::new(&settings, rate, 1)?.latency();
        let prime = ((PRIME_S * rate).ceil() as usize).max(latency + (PRIME_SETTLE_S * rate).ceil() as usize);
        let chain_frames = max_frames.max(prime);
        let mut chain = Box::new(Chain::new(&settings, rate, chain_frames)?);
        chain.set_field_cache_capacity(FIELD_CACHE);
        let mut spare = Box::new(Chain::new(&settings, rate, chain_frames)?);
        spare.set_field_cache_capacity(FIELD_CACHE);
        let sources = chain.field_sources();
        let offsets: Vec<i64> = (0..chain.stages()).map(|g| chain.offset(g)).collect();
        // the fields around where the playhead was last time and where the transport is parked,
        // so the first block finds them
        let mut sent = vec![BTreeSet::new(); sources.len()];
        let mut spare_sent = vec![BTreeSet::new(); sources.len()];
        for place in [&shared.position, &shared.cue, &shared.loop_start] {
            let at = place.load(Ordering::Acquire);
            if at != i64::MIN {
                warm(&chain, &sources, &offsets, at, prime, LOOKAHEAD_S * rate, &mut sent);
                warm(&spare, &sources, &offsets, at, prime, LOOKAHEAD_S * rate, &mut spare_sent);
            }
        }

        // `shared` may have served an engine before, with epochs of its own
        shared.playing.store(0, Ordering::Release);
        let ring = Arc::new(InputRing::new(4 * (prime + max_frames)));
        let (tx_w, rx_w) = sync_channel(TO_WORKER);
        let (tx_a, rx_a) = sync_channel(TO_AUDIO);
        let worker = Worker {
            shared: shared.clone(),
            rx: rx_w,
            tx: tx_a,
            rate,
            chain_frames,
            layout,
            prime,
            next_epoch: 1,
            tracked: [
                Some(Tracked { epoch: 0, sources: sources.clone(), offsets: offsets.clone(), sent }),
                Some(Tracked { epoch: SPARE, sources, offsets, sent: spare_sent }),
            ],
            ring: ring.clone(),
            prime_l: Vec::with_capacity(prime),
            prime_r: Vec::with_capacity(prime),
            junk_l: vec![0.0; chain_frames],
            junk_r: vec![0.0; chain_frames],
            seen_version: version,
            seen_at: Instant::now(),
            built_version: version,
            last_build: Instant::now(),
        };
        let handle = std::thread::Builder::new().name("vhsphys-worker".into()).spawn(move || worker.run()).map_err(|e| e.to_string())?;
        shared.latency.store(chain.latency() as u32, Ordering::Release);
        shared.rate.store(rate.to_bits(), Ordering::Release);
        let gain = |i: usize| params::gain(shared.get(i));
        Ok(Self {
            rate,
            max_frames,
            chain_frames,
            layout,
            cur: Live { chain, epoch: 0, version, run: 0, primed_to: None },
            next: None,
            spare: Some(Live { chain: spare, epoch: SPARE, version, run: 0, primed_to: None }),
            next_spare: None,
            fed: None,
            ring,
            run_start: i64::MIN,
            loop_start: i64::MIN,
            loop_end: i64::MIN,
            xl: vec![0.0; max_frames],
            xr: vec![0.0; max_frames],
            hist_l: vec![0.0; prime],
            hist_r: vec![0.0; prime],
            hist_pos: 0,
            prime_l: vec![0.0; prime],
            prime_r: vec![0.0; prime],
            junk_l: vec![0.0; chain_frames],
            junk_r: vec![0.0; chain_frames],
            xfade: ((XFADE_S * rate).ceil() as usize).max(1),
            expected: None,
            stalled: false,
            rec_gain: gain(RECORD_LEVEL),
            out_gain: gain(OUTPUT_LEVEL),
            next_epoch: 1 << 32,
            tx: tx_w,
            rx: rx_a,
            worker: Some(handle),
            shared,
        })
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// Samples from input to output, as reported to the host.
    pub fn latency(&self) -> usize {
        self.cur.chain.latency()
    }

    /// The layout of the decks in use (see `Settings::layout`); a different one needs the host
    /// to restart the plugin.
    pub fn layout(&self) -> [usize; 4] {
        self.layout
    }

    /// Start from empty tape on the next block (the host's `reset`).
    pub fn reset(&mut self) {
        self.cur.chain.restart();
        if let Some(n) = self.next.as_mut() {
            n.chain.restart();
        }
        self.fed = None;
        self.run_start = i64::MIN;
        self.hist_l.iter_mut().for_each(|v| *v = 0.0);
        self.hist_r.iter_mut().for_each(|v| *v = 0.0);
        self.expected = None;
        self.stalled = false;
    }

    /// Process one block of the host (any length; split into blocks of at most `max_frames`).
    pub fn process(&mut self, left: &[f32], right: &[f32], out_l: &mut [f32], out_r: &mut [f32], transport: Transport) {
        let n = left.len();
        let k = self.position(transport);
        self.shared.position.store(k, Ordering::Release);
        if !transport.playing {
            if let Some(s) = transport.seconds {
                self.shared.cue.store((s * self.rate).round() as i64, Ordering::Release);
            }
        }
        let loop_start = transport.loop_start.map_or(i64::MIN, |s| (s * self.rate).round() as i64);
        let loop_end = match (loop_start, transport.loop_end) {
            (i64::MIN, _) | (_, None) => i64::MIN,
            (_, Some(e)) => (e * self.rate).round() as i64,
        };
        if (loop_start, loop_end) != (self.loop_start, self.loop_end) {
            self.fed = None;
        }
        (self.loop_start, self.loop_end) = (loop_start, loop_end);
        self.shared.loop_start.store(loop_start, Ordering::Release);
        self.receive();
        self.release_fields(k, loop_start);
        if self.shared.offline() {
            self.rebuild_here();
        }
        if self.expected != Some(k) {
            self.run_start = k;
        }
        if self.expected.is_some_and(|e| e != k) {
            // a jump: the tape is now elsewhere, and the input before it is the run-up. At the
            // end of the host's loop a spare fed that run-up ahead of time takes over; otherwise
            // the decks are primed here. If the fields there are not ready the blocks wait for
            // them (see `block`).
            if self.spare_ready_for(k) {
                let spare = self.spare.as_mut().unwrap();
                std::mem::swap(&mut self.cur, spare);
                self.shared.playing.store(self.cur.epoch, Ordering::Release);
                self.stalled = false;
                self.shared.spare_wraps.fetch_add(1, Ordering::Relaxed);
            } else {
                if k == loop_start && loop_start != i64::MIN {
                    self.shared.primed_wraps.fetch_add(1, Ordering::Relaxed);
                }
                if !self.prime(k) {
                    self.stalled = true;
                }
            }
            self.fed = None;
        }
        let mut done = 0;
        while done < n {
            let m = (n - done).min(self.max_frames);
            let r = done..done + m;
            self.block(&left[r.clone()], &right[r.clone()], &mut out_l[r.clone()], &mut out_r[r.clone()], k + done as i64);
            done += m;
        }
        self.expected = Some(k + n as i64);
    }

    /// Where on the tape this block plays. With the tape on the timeline and the host playing,
    /// the host's song position; otherwise the tape runs on from where it was.
    fn position(&self, t: Transport) -> i64 {
        if self.shared.get(TIMELINE) >= 0.5 && t.playing {
            if let Some(s) = t.seconds {
                let host = (s * self.rate).round() as i64;
                return match self.expected {
                    Some(e) if (host - e).abs() <= JITTER => e,
                    _ => host,
                };
            }
        }
        self.expected.unwrap_or(0)
    }

    fn block(&mut self, left: &[f32], right: &[f32], out_l: &mut [f32], out_r: &mut [f32], k: i64) {
        let n = left.len();
        let (rec0, out0) = (self.rec_gain, self.out_gain);
        let (rec1, out1) = (params::gain(self.shared.get(RECORD_LEVEL)), params::gain(self.shared.get(OUTPUT_LEVEL)));
        self.feed_spare(left, right, k, rec0, rec1);
        self.ring.push(left, right, k, rec0, rec1);
        // The worker keeps the Hi-Fi fields ready around the playhead. Where it has not (a jump
        // to a place it was not watching, or a machine too busy to run it), computing them here
        // would allocate and take tens of milliseconds, so the block is a dropout and the decks
        // are primed again once the fields are there. An offline render computes them here, so a
        // bounce is exact.
        let enforce = !self.shared.offline();
        if enforce {
            // The worker keeps the fields of the newest decks only: if the old ones miss theirs
            // while new ones are fading in, they would wait for good. The block is a dropout
            // already, so the new decks take over at once.
            if self.next.is_some() && (self.stalled || !self.cur.chain.ready(k, n)) {
                self.take_over();
                self.stalled = true;
            }
            let ready = self.cur.chain.ready(k, n);
            if ready && self.stalled && self.prime(k) {
                self.stalled = false;
            }
            if !ready || self.stalled {
                self.stalled = true;
                out_l.fill(0.0);
                out_r.fill(0.0);
                self.rec_gain = rec1;
                self.out_gain = out1;
                self.shared.note_peaks(left.iter().chain(right).fold(0.0f32, |m, v| m.max(v.abs())), 0.0);
                self.remember(left, right);
                return;
            }
        }
        self.cur.chain.process(left, right, out_l, out_r, k, rec0, rec1);
        if let Some(next) = self.next.as_mut().filter(|nx| !enforce || nx.chain.ready(k, n)) {
            let (xl, xr) = (&mut self.xl[..n], &mut self.xr[..n]);
            next.chain.process(left, right, xl, xr, k, rec0, rec1);
            for i in 0..n {
                let g = ((next.run + i) as f32 / self.xfade as f32).min(1.0);
                out_l[i] += g * (xl[i] - out_l[i]);
                out_r[i] += g * (xr[i] - out_r[i]);
            }
            next.run += n;
            if next.run >= self.xfade {
                self.take_over();
            }
        }
        let step = (out1 - out0) / n.max(1) as f32;
        for i in 0..n {
            let g = out0 + step * i as f32;
            out_l[i] *= g;
            out_r[i] *= g;
        }
        self.rec_gain = rec1;
        self.out_gain = out1;
        let peak = |a: &[f32], b: &[f32]| a.iter().chain(b).fold(0.0f32, |m, v| m.max(v.abs()));
        self.shared.note_peaks(peak(left, right), peak(out_l, out_r));
        self.remember(left, right);
    }

    /// The new decks take the place of the old ones, whose spare goes with them.
    fn take_over(&mut self) {
        let Some(next) = self.next.take() else { return };
        let old = std::mem::replace(&mut self.cur, next);
        self.dispose(Garbage::Chain(old.chain));
        if let Some(old) = std::mem::replace(&mut self.spare, self.next_spare.take()) {
            self.dispose(Garbage::Chain(old.chain));
        }
        self.shared.playing.store(self.cur.epoch, Ordering::Release);
        self.fed = None;
    }

    /// Keep the input for priming.
    fn remember(&mut self, left: &[f32], right: &[f32]) {
        let p = self.hist_l.len();
        for (l, r) in left.iter().zip(right) {
            self.hist_l[self.hist_pos] = *l;
            self.hist_r[self.hist_pos] = *r;
            self.hist_pos = (self.hist_pos + 1) % p;
        }
    }

    /// Whether the spare has been fed exactly the run-up a jump from the loop end to `k` would
    /// prime the decks with: the last `prime` samples before the loop end, played at the
    /// `prime` samples before the loop start. Any split of the stream gives the same output,
    /// so the spare is then in the state `prime` would leave the decks in, bit for bit.
    fn spare_ready_for(&self, k: i64) -> bool {
        self.loop_end != i64::MIN
            && k == self.loop_start
            && self.expected == Some(self.loop_end)
            && self.fed == Some(self.loop_start)
            && self.next.is_none()
            && self.spare.as_ref().is_some_and(|s| s.version == self.cur.version)
    }

    /// Feed the spare the part of this block (programme position `k`) that lies in the last
    /// `prime` samples before the loop end, at the place before the loop start it would be
    /// primed with. Feeding starts at the start of that stretch and must run on without a gap.
    /// It stops while new decks fade in (the spare is of the old ones), for loops shorter than
    /// the prime, and where the Hi-Fi fields it reads are not ready (the jump then primes as
    /// before).
    fn feed_spare(&mut self, left: &[f32], right: &[f32], k: i64, rec0: f32, rec1: f32) {
        let p = self.hist_l.len() as i64;
        let (l0, l1) = (self.loop_start, self.loop_end);
        if l1 == i64::MIN || l1 - l0 < p || self.next.is_some() {
            self.fed = None;
            return;
        }
        let n = left.len() as i64;
        let (a, b) = (k.max(l1 - p), (k + n).min(l1));
        if a >= b {
            return;
        }
        let Some(spare) = self.spare.as_mut().filter(|s| s.version == self.cur.version) else {
            self.fed = None;
            return;
        };
        let at = a - l1 + l0;
        if a == l1 - p {
            spare.chain.restart();
            self.fed = Some(at);
        }
        if self.fed != Some(at) || (!self.shared.offline() && !spare.chain.ready(at, (b - a) as usize)) {
            self.fed = None;
            return;
        }
        let (i0, i1) = ((a - k) as usize, (b - k) as usize);
        // the record level over this part of the block's ramp
        let step = (rec1 - rec0) / n.max(1) as f32;
        let (g0, g1) = (rec0 + step * i0 as f32, rec0 + step * i1 as f32);
        let m = i1 - i0;
        spare.chain.process(&left[i0..i1], &right[i0..i1], &mut self.junk_l[..m], &mut self.junk_r[..m], at, g0, if rec0 == rec1 { g0 } else { g1 });
        self.fed = Some(at + m as i64);
    }

    /// Run the remembered input through `chain` as the programme just before `k`. With `enforce`,
    /// nothing is run unless the Hi-Fi fields it reads are ready (see `Chain::ready`); returns
    /// whether it was run.
    #[allow(clippy::too_many_arguments)]
    fn prime_chain(chain: &mut Chain, hist: (&[f32], &[f32]), at: usize, k: i64, bufs: (&mut [f32], &mut [f32], &mut [f32], &mut [f32]), rec: f32, enforce: bool) -> bool {
        let (pl, pr, jl, jr) = bufs;
        let p = hist.0.len();
        let start = k - p as i64;
        if enforce && !chain.ready(start, p) {
            return false;
        }
        for i in 0..p {
            pl[i] = hist.0[(at + i) % p];
            pr[i] = hist.1[(at + i) % p];
        }
        let m = chain.max_frames();
        let mut done = 0;
        while done < p {
            let n = (p - done).min(m);
            chain.process(&pl[done..done + n], &pr[done..done + n], &mut jl[..n], &mut jr[..n], start + done as i64, rec, rec);
            done += n;
        }
        true
    }

    /// Prime the decks for a block at `k`; whether the one playing was primed.
    fn prime(&mut self, k: i64) -> bool {
        let rec = self.rec_gain;
        let enforce = !self.shared.offline();
        let hist = (&self.hist_l[..], &self.hist_r[..]);
        let primed = Self::prime_chain(&mut self.cur.chain, hist, self.hist_pos, k, (&mut self.prime_l, &mut self.prime_r, &mut self.junk_l, &mut self.junk_r), rec, enforce);
        if let Some(n) = self.next.as_mut() {
            Self::prime_chain(&mut n.chain, hist, self.hist_pos, k, (&mut self.prime_l, &mut self.prime_r, &mut self.junk_l, &mut self.junk_r), rec, enforce);
        }
        primed
    }

    /// Take what the worker has sent: new decks (primed, then faded in) and Hi-Fi fields.
    fn receive(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                ToAudio::Chain { epoch, version, chain, spare, primed_to } => {
                    // The worker may have been building these while an offline render built its own
                    // from the same settings or later ones; those are the ones it then tracks.
                    let latest = self.next.as_ref().map_or(self.cur.version, |n| n.version);
                    if self.shared.offline() || version <= latest || chain.layout() != self.layout || chain.max_frames() != self.chain_frames {
                        self.dispose(Garbage::Chain(chain));
                        if let Some(s) = spare {
                            self.dispose(Garbage::Chain(s));
                        }
                        continue;
                    }
                    let spare = spare.map(|chain| Live { chain, epoch: epoch | SPARE, version, run: 0, primed_to: None });
                    self.adopt(Live { chain, epoch, version, run: 0, primed_to }, spare);
                }
                ToAudio::Field { epoch, gen, field } => {
                    let target = [Some(&self.cur), self.next.as_ref(), self.spare.as_ref(), self.next_spare.as_ref()]
                        .into_iter()
                        .flatten()
                        .find(|l| l.epoch == epoch)
                        .map(|l| &l.chain);
                    let spent = match target {
                        Some(c) => c.offer(gen, field),
                        None => Some(field),
                    };
                    if let Some(f) = spent {
                        self.dispose(Garbage::Field(f));
                    }
                }
            }
        }
    }

    /// Let the decks give up the Hi-Fi fields outside the windows the worker keeps filled, so
    /// their caches hold what the playhead and the loop start need.
    fn release_fields(&mut self, k: i64, loop_start: i64) {
        let (prime, ahead) = (self.hist_l.len(), (LOOKAHEAD_S * self.rate) as usize);
        let cue = self.shared.cue.load(Ordering::Acquire);
        let window = |src: &FieldSource, off: i64| windows(src, off, [k, loop_start, cue], prime, ahead, KEEP_MARGIN);
        let tx = &self.tx;
        let mut spent = |f: AnyField| dispose_via(tx, Garbage::Field(f));
        self.cur.chain.release_fields(&window, &mut spent);
        for l in [self.next.as_ref(), self.spare.as_ref(), self.next_spare.as_ref()].into_iter().flatten() {
            l.chain.release_fields(&window, &mut spent);
        }
    }

    /// Bring in new decks: primed with the recent input at the tape's position, then crossfaded.
    fn adopt(&mut self, mut live: Live, spare: Option<Live>) {
        if let Some(k) = self.expected {
            let rec = self.rec_gain;
            let enforce = !self.shared.offline();
            let p = self.hist_l.len() as i64;
            // The worker primed the decks with the input up to `q`: they only need the input
            // since, if the programme has run on unbroken from before the worker's stretch.
            let caught_up = match live.primed_to {
                Some(q) if q <= k && k - q <= p && self.run_start != i64::MIN && q - p >= self.run_start => {
                    let m = (k - q) as usize;
                    if m == 0 {
                        true
                    } else if enforce && !live.chain.ready(q, m) {
                        false
                    } else {
                        let at = (self.hist_pos + self.hist_l.len() - m) % self.hist_l.len();
                        for i in 0..m {
                            let j = (at + i) % self.hist_l.len();
                            self.prime_l[i] = self.hist_l[j];
                            self.prime_r[i] = self.hist_r[j];
                        }
                        let step = live.chain.max_frames();
                        let mut done = 0;
                        while done < m {
                            let n = (m - done).min(step);
                            live.chain.process(&self.prime_l[done..done + n], &self.prime_r[done..done + n], &mut self.junk_l[..n], &mut self.junk_r[..n], q + done as i64, rec, rec);
                            done += n;
                        }
                        true
                    }
                }
                _ => false,
            };
            if !caught_up {
                let hist = (&self.hist_l[..], &self.hist_r[..]);
                // the worker filled this chain's fields around where the tape was; if it has moved
                // beyond them (a worker starved of time) the new decks start unprimed, which is a
                // brief blemish in the crossfade
                Self::prime_chain(&mut live.chain, hist, self.hist_pos, k, (&mut self.prime_l, &mut self.prime_r, &mut self.junk_l, &mut self.junk_r), rec, enforce);
            }
        }
        if let Some(old) = self.next.replace(live) {
            self.dispose(Garbage::Chain(old.chain));
        }
        if let Some(old) = std::mem::replace(&mut self.next_spare, spare) {
            self.dispose(Garbage::Chain(old.chain));
        }
        self.fed = None;
    }

    /// Offline: build new decks here, at the block where the setting changed. They get no spare (a
    /// render does not loop; if one did, or playing went on with them, a wrap primes the decks).
    fn rebuild_here(&mut self) {
        let v = self.shared.version();
        let latest = self.next.as_ref().map_or(self.cur.version, |n| n.version);
        if v == latest {
            return;
        }
        let s = force_layout(self.shared.settings(), self.layout);
        if let Ok(mut chain) = Chain::new(&s, self.rate, self.chain_frames) {
            chain.set_field_cache_capacity(FIELD_CACHE);
            let epoch = self.next_epoch;
            self.next_epoch += 1;
            // the worker keeps these decks' fields from here on: the host may go back to playing
            // without restarting the plugin
            let sources = chain.field_sources();
            let offsets = (0..chain.stages()).map(|g| chain.offset(g)).collect();
            let sent = vec![BTreeSet::new(); sources.len()];
            let _ = self.tx.send(ToWorker::Track { version: v, tracked: Tracked { epoch, sources, offsets, sent } });
            self.adopt(Live { chain: Box::new(chain), epoch, version: v, run: 0, primed_to: None }, None);
        }
    }

    /// Send something to the worker to be dropped there.
    fn dispose(&self, g: Garbage) {
        dispose_via(&self.tx, g);
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.latency.store(0, Ordering::Release);
        self.shared.rate.store(0, Ordering::Release);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
        self.shared.stop.store(false, Ordering::Release);
    }
}

/// The settings with the layout of the decks in use (generations, machine, line, copy).
fn force_layout(mut s: Settings, layout: [usize; 4]) -> Settings {
    s.v[params::GENERATIONS] = layout[0] as f64;
    s.v[params::FORMAT] = layout[1] as f64;
    s.v[params::PHONE_LINE] = layout[2] as f64;
    s.v[params::COPY_ONTO] = layout[3] as f64;
    s
}

/// Send `g` to the worker to be dropped there; if its queue is full, drop it here.
fn dispose_via(tx: &SyncSender<ToWorker>, g: Garbage) {
    if let Err(TrySendError::Full(ToWorker::Dispose(g))) = tx.try_send(ToWorker::Dispose(g)) {
        drop(g);
    }
}

/// The fields a generation (`off` samples behind) reads from the prime before each of `places`
/// (the playhead, the loop start, the parked position; `i64::MIN` for none) to `ahead` samples
/// past it, widened by `margin` fields.
fn windows(src: &FieldSource, off: i64, places: [i64; 3], prime: usize, ahead: usize, margin: i64) -> Windows {
    places.map(|p| {
        (p != i64::MIN).then(|| {
            let r = src.fields_for(p - off - prime as i64, prime + ahead);
            *r.start() - margin..=*r.end() + margin
        })
    })
}

/// Offer `chain` the fields around programme position `at` (and the prime before it), and note
/// in `sent` which ones it now has.
fn warm(chain: &Chain, sources: &[Option<FieldSource>], offsets: &[i64], at: i64, prime: usize, ahead: f64, sent: &mut [BTreeSet<i64>]) {
    for (g, src) in sources.iter().enumerate() {
        if let Some(src) = src {
            for n in src.fields_for(at - offsets[g] - prime as i64, prime + ahead as usize) {
                if sent[g].insert(n) {
                    drop(chain.offer(g, src.compute(n)));
                }
            }
        }
    }
}

/// The fields one chain needs, and which ones have been sent.
struct Tracked {
    epoch: u64,
    sources: Vec<Option<FieldSource>>,
    offsets: Vec<i64>,
    sent: Vec<BTreeSet<i64>>,
}

struct Worker {
    shared: Arc<Shared>,
    rx: Receiver<ToWorker>,
    tx: SyncSender<ToAudio>,
    rate: f64,
    chain_frames: usize,
    layout: [usize; 4],
    prime: usize,
    next_epoch: u64,
    /// The chain whose fields the worker keeps ready, and its spare.
    tracked: [Option<Tracked>; 2],
    /// The audio thread's recent input, and buffers to prime new decks with it.
    ring: Arc<InputRing>,
    prime_l: Vec<f32>,
    prime_r: Vec<f32>,
    junk_l: Vec<f32>,
    junk_r: Vec<f32>,
    seen_version: u64,
    seen_at: Instant,
    built_version: u64,
    last_build: Instant,
}

impl Worker {
    fn run(mut self) {
        while !self.shared.stop.load(Ordering::Acquire) {
            let mut busy = false;
            while let Ok(m) = self.rx.try_recv() {
                busy = true;
                match m {
                    // (unless decks of a later version are under way, which the audio thread will
                    // take; of the same version it keeps its own, see `receive`)
                    ToWorker::Track { version, tracked } if version >= self.built_version => {
                        self.tracked = [Some(tracked), None];
                        self.built_version = version;
                    }
                    ToWorker::Track { .. } => {}
                    ToWorker::Dispose(g) => drop(g),
                }
            }
            if !self.shared.offline() {
                busy |= self.maybe_build();
            }
            busy |= self.prefetch();
            if !busy {
                std::thread::sleep(IDLE);
            }
        }
    }

    /// Build new decks once the settings have settled (or have kept changing for a while).
    fn maybe_build(&mut self) -> bool {
        let v = self.shared.version();
        let now = Instant::now();
        if v != self.seen_version {
            self.seen_version = v;
            self.seen_at = now;
        }
        if self.built_version == self.seen_version {
            return false;
        }
        if now - self.seen_at < DEBOUNCE && now - self.last_build < MAX_WAIT {
            return false;
        }
        self.last_build = now;
        let v = self.seen_version;
        // the latency is fixed until the host restarts the plugin
        let s = force_layout(self.shared.settings(), self.layout);
        let mut chain = match Chain::new(&s, self.rate, self.chain_frames) {
            Ok(c) => c,
            Err(_) => {
                self.built_version = v;
                return true;
            }
        };
        chain.set_field_cache_capacity(FIELD_CACHE);
        let mut spare = Chain::new(&s, self.rate, self.chain_frames).ok();
        if let Some(c) = spare.as_mut() {
            c.set_field_cache_capacity(FIELD_CACHE);
        }
        let sources = chain.field_sources();
        let offsets: Vec<i64> = (0..chain.stages()).map(|g| chain.offset(g)).collect();
        let mut sent = vec![BTreeSet::new(); sources.len()];
        let mut spare_sent = vec![BTreeSet::new(); sources.len()];
        for place in [&self.shared.position, &self.shared.cue, &self.shared.loop_start] {
            let at = place.load(Ordering::Acquire);
            if at != i64::MIN {
                warm(&chain, &sources, &offsets, at, self.prime, LOOKAHEAD_S * self.rate, &mut sent);
                if let Some(c) = spare.as_ref() {
                    warm(c, &sources, &offsets, at, self.prime, LOOKAHEAD_S * self.rate, &mut spare_sent);
                }
            }
        }
        // prime the decks here with the latest input, so the audio thread only catches up the
        // few blocks played since
        let primed_to = self.prime_here(&mut chain);
        let epoch = self.next_epoch;
        self.next_epoch += 1;
        let has_spare = spare.is_some();
        if self.tx.try_send(ToAudio::Chain { epoch, version: v, chain: Box::new(chain), spare: spare.map(Box::new), primed_to }).is_ok() {
            self.built_version = v;
            self.tracked[1] = has_spare.then(|| Tracked { epoch: epoch | SPARE, sources: sources.clone(), offsets: offsets.clone(), sent: spare_sent });
            self.tracked[0] = Some(Tracked { epoch, sources, offsets, sent });
        }
        true
    }

    /// Run the last `prime` frames of input through `chain`; the programme position it is then
    /// at, or `None` when the input was not one unbroken stretch (a jump within it).
    fn prime_here(&mut self, chain: &mut Chain) -> Option<i64> {
        let start = self.ring.latest(self.prime, &mut self.prime_l, &mut self.prime_r)?;
        let step = chain.max_frames();
        let mut done = 0;
        while done < self.prime {
            let n = (self.prime - done).min(step);
            // the ring holds the input times the record level already
            chain.process(&self.prime_l[done..done + n], &self.prime_r[done..done + n], &mut self.junk_l[..n], &mut self.junk_r[..n], start + done as i64, 1.0, 1.0);
            done += n;
        }
        Some(start + self.prime as i64)
    }

    /// Compute the next few fields the tracked chains will need, nearest the playhead first. The
    /// chain playing comes first, around the playhead, the loop start and the parked place;
    /// the other of the pair (the spare, or the chain a wrap swapped out) then only around the
    /// loop start, where it is fed and takes over.
    fn prefetch(&mut self) -> bool {
        // new decks that have not taken over yet are the pair's first
        let epoch = self.shared.playing.load(Ordering::Acquire);
        let playing = self.tracked[1].as_ref().is_some_and(|t| t.epoch == epoch) as usize;
        let shared = &self.shared;
        let all = [shared.position.load(Ordering::Acquire), shared.loop_start.load(Ordering::Acquire), shared.cue.load(Ordering::Acquire)];
        if let Some(t) = self.tracked[playing].as_mut() {
            if Self::prefetch_one(&self.tx, self.prime, self.rate, t, all) {
                return true;
            }
        }
        if all[1] == i64::MIN {
            return false;
        }
        match self.tracked[1 - playing].as_mut() {
            Some(t) => Self::prefetch_one(&self.tx, self.prime, self.rate, t, [i64::MIN, all[1], i64::MIN]),
            None => false,
        }
    }

    /// The same for one tracked chain around `places`; true when it did anything.
    fn prefetch_one(tx: &SyncSender<ToAudio>, prime: usize, rate: f64, t: &mut Tracked, places: [i64; 3]) -> bool {
        let ahead = (LOOKAHEAD_S * rate) as usize;
        let mut computed = 0;
        for (g, src) in t.sources.iter().enumerate() {
            let Some(src) = src else { continue };
            let ws = windows(src, t.offsets[g], places, prime, ahead, 0);
            // forget fields the decks have given up (outside the kept margin), so they are computed again on return
            let kept = windows(src, t.offsets[g], places, prime, ahead, FORGET_MARGIN);
            t.sent[g].retain(|n| kept.iter().flatten().any(|r| r.contains(n)));
            for w in ws.iter().flatten() {
                for n in w.clone() {
                    if computed >= FIELDS_PER_ROUND {
                        return true;
                    }
                    if t.sent[g].contains(&n) {
                        continue;
                    }
                    let field = src.compute(n);
                    match tx.try_send(ToAudio::Field { epoch: t.epoch, gen: g, field }) {
                        Ok(()) => {
                            t.sent[g].insert(n);
                            computed += 1;
                        }
                        Err(_) => return true,
                    }
                }
            }
        }
        computed > 0
    }
}
