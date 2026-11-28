//! The audio thread neither allocates nor frees memory: not while playing Hi-Fi, not when a
//! setting changes and new decks are faded in, not when the loop jumps back. The worker thread
//! may; the allocator below counts only the thread that processes.

mod common;

use common::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tayp::params::*;
use tayp::presets::PRESETS;

struct Counting;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
}
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static FREES: AtomicUsize = AtomicUsize::new(0);

fn counting() -> bool {
    COUNTING.try_with(|c| c.get()).unwrap_or(false)
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if counting() {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if counting() {
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if counting() {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

#[test]
fn the_audio_thread_does_not_allocate() {
    let rate = 48_000.0;
    let block = 128usize;
    for (name, gens) in [("Hi-Fi Worn", 2.0), ("Answering Machine: Digital Exchange", 1.0), ("Reel Master To Cassette", 1.0)] {
        ALLOCS.store(0, Ordering::Relaxed);
        FREES.store(0, Ordering::Relaxed);
        run(name, gens, rate, block);
    }
}

fn run(name: &str, gens: f64, rate: f64, block: usize) {
    let mut inst = Instance::new();
    let k = PRESETS.iter().position(|p| p.name == name).unwrap();
    inst.flush(&[(PRESET, (k + 1) as f64), (GENERATIONS, gens)]);
    inst.activate(rate, block);
    let loop_start = 5 * rate as i64;
    let loop_len = 2 * rate as usize / block * block;
    let (l, r) = programme(loop_start, loop_len, rate);
    let blocks = loop_len / block;
    // the counter does count on this thread
    COUNTING.with(|c| c.set(true));
    drop(std::hint::black_box(vec![1u8; 16]));
    COUNTING.with(|c| c.set(false));
    assert!(ALLOCS.swap(0, Ordering::Relaxed) > 0 && FREES.swap(0, Ordering::Relaxed) > 0);
    // three passes round a two-second loop at about the real pace, so the worker keeps up; the
    // first pass warms up, the later ones are counted, and the third changes a setting
    let mut counted = 0;
    for pass in 0..3 {
        for b in 0..blocks {
            let kk = loop_start + (b * block) as i64;
            let change: &[(usize, f64)] = if pass == 2 && b == blocks / 3 { &[(TAPE_AGE, 30.0)] } else { &[] };
            let counting_now = pass > 0;
            drop(process_counted(&inst, &l[b * block..(b + 1) * block], &r[b * block..(b + 1) * block], kk, loop_start, change, counting_now));
            counted += counting_now as usize;
            std::thread::sleep(Duration::from_micros(1500));
        }
    }
    let (a, f) = (ALLOCS.load(Ordering::Relaxed), FREES.load(Ordering::Relaxed));
    assert!(counted > 1000);
    assert_eq!((a, f), (0, 0), "{name}: {a} allocations and {f} frees on the audio thread over {counted} blocks");
    inst.deactivate();
}

/// One `process` call with every buffer and event list made beforehand, so that only the
/// plugin runs while the allocator counts (when `count`).
fn process_counted(inst: &Instance, left: &[f32], right: &[f32], k: i64, loop_start: i64, changes: &[(usize, f64)], count: bool) -> (Vec<f32>, Vec<f32>) {
    use clap_sys::audio_buffer::clap_audio_buffer;
    use clap_sys::process::clap_process;
    use std::ptr::null_mut;
    let n = left.len();
    let (mut il, mut ir) = (left.to_vec(), right.to_vec());
    let (mut ol, mut or) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut in_ptrs = [il.as_mut_ptr(), ir.as_mut_ptr()];
    let mut out_ptrs = [ol.as_mut_ptr(), or.as_mut_ptr()];
    let inb = clap_audio_buffer { data32: in_ptrs.as_mut_ptr(), data64: null_mut(), channel_count: 2, latency: 0, constant_mask: 0 };
    let mut outb = clap_audio_buffer { data32: out_ptrs.as_mut_ptr(), data64: null_mut(), channel_count: 2, latency: 0, constant_mask: 0 };
    let tr = transport(k, Some(loop_start), inst.rate);
    let input = InEvents::new(changes);
    let mut out = OutEvents::default();
    out.events.reserve(64);
    let out_list = out.list();
    let in_list = input.list();
    let pr = clap_process {
        steady_time: -1,
        frames_count: n as u32,
        transport: &tr,
        audio_inputs: &inb,
        audio_outputs: &mut outb,
        audio_inputs_count: 1,
        audio_outputs_count: 1,
        in_events: &in_list,
        out_events: &out_list,
    };
    COUNTING.with(|c| c.set(count));
    unsafe { (*inst.plugin).process.unwrap()(inst.plugin, &pr) };
    COUNTING.with(|c| c.set(false));
    drop((il, ir));
    (ol, or)
}
