//! Tayp's decks and the telephone line neither allocate nor free memory while they run, nor
//! when the host jumps elsewhere. The allocator counts only the thread that sets its flag.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use tayp::machines::*;

struct Counting;

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

fn note() {
    let _ = ON.try_with(|on| {
        if on.get() {
            let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        }
    });
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note();
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note();
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note();
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn counted(f: impl FnOnce()) -> usize {
    COUNT.with(|c| c.set(0));
    ON.with(|o| o.set(true));
    f();
    ON.with(|o| o.set(false));
    COUNT.with(|c| c.get())
}

#[test]
fn the_machines_run_without_allocating() {
    let rate = 48_000.0;
    let block = 64;
    let x: Vec<f32> = (0..(8.0 * rate) as usize * 2).map(|i| (0.4 * ((i / 2) as f64 * 0.02).sin()) as f32).collect();
    let mut out = vec![0.0f32; block * 2];
    // a dirty, worn cassette with every stage on, and a microcassette after a digital line
    let p = DeckParams { dolby_record: true, dolby_playback: true, alc: true, tape_quality: 0.0, tape_age_years: 40.0, tape_storage: 1.0, deck_age_years: 40.0, transport_wear: 1.0, azimuth_arcmin: 10.0, ..Default::default() };
    let mut deck = TapeDeck::new(&p, rate, 2);
    let mut line = PhoneLine::new(&PhoneParams { exchange: Exchange::Digital, loaded: true, loop_km: 5.0, ..Default::default() }, rate);
    let mut micro = TapeDeck::new(&DeckParams { format: Format::Microcassette, alc: true, tape_quality: 0.0, ..p.clone() }, rate, 1);
    let mut mono = vec![0.0f32; block];
    let mut mono2 = vec![0.0f32; block];
    let frames = x.len() / 2;
    let run = |deck: &mut TapeDeck, line: &mut PhoneLine, micro: &mut TapeDeck, out: &mut [f32], mono: &mut [f32], mono2: &mut [f32], from: usize, to: usize, at: i64| {
        let mut k = from;
        while k < to {
            let s = at + (k - from) as i64;
            deck.process_into(&x[2 * k..2 * (k + block)], s, out);
            for i in 0..block {
                mono[i] = x[2 * (k + i)];
            }
            line.process_into(mono, s, mono2);
            micro.process_into(mono2, s, mono);
            k += block;
        }
    };
    // warm up, then count over a stretch with a jump in the middle
    run(&mut deck, &mut line, &mut micro, &mut out, &mut mono, &mut mono2, 0, frames / 4, 0);
    let n = counted(|| {
        run(&mut deck, &mut line, &mut micro, &mut out, &mut mono, &mut mono2, frames / 4, frames / 2, (frames / 4) as i64);
        run(&mut deck, &mut line, &mut micro, &mut out, &mut mono, &mut mono2, frames / 2, frames - block, 3_000_000);
    });
    assert_eq!(n, 0, "{n} allocations or frees while running");
}
