//! Nothing the audio thread calls allocates or frees: a counting allocator around key
//! traffic, hold, ties, a gate over 100 %, a swap of records, a carry into a fresh kernel
//! and a reset. In a test binary of its own, for the global allocator.
#![allow(clippy::unwrap_used)]

use arp_contour::{
    Arp, KeyEvent, MAX_KEYS, P_GATE, P_HOLD, P_OCTAVES, P_RATE, P_RESTS, P_SHAPE, P_SWING, Played,
    Records, Settings, StepKind,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static CALLS: Cell<u64> = const { Cell::new(0) };
}

/// Counts this thread's calls to the allocator (allocations, frees and resizes) while
/// `COUNTING` is set.
struct Counting;

fn count() {
    if COUNTING.with(Cell::get) {
        CALLS.with(|c| c.set(c.get() + 1));
    }
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count();
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count();
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn counted<T>(f: impl FnOnce() -> T) -> (T, u64) {
    CALLS.with(|c| c.set(0));
    COUNTING.with(|c| c.set(true));
    let value = f();
    COUNTING.with(|c| c.set(false));
    (value, CALLS.with(Cell::get))
}

fn key(frame: i64, on: bool, key: u8, id: u128) -> KeyEvent {
    KeyEvent {
        frame,
        on,
        key,
        velocity: 0.7,
        channel: 0,
        id,
    }
}

#[test]
fn the_allocator_is_counted() {
    let (_, calls) = counted(|| drop(std::hint::black_box(vec![1u8; 64])));
    assert_eq!(calls, 2);
}

#[test]
fn process_and_what_goes_with_it_allocate_nothing() {
    // Everything made before the count starts.
    let settings = |set: &[(usize, f32)]| {
        let mut p = Settings::default().to_params();
        for (i, v) in set {
            p[*i] = *v;
        }
        Settings::from_params(&p)
    };
    let plain = settings(&[(P_RATE, 8.0)]);
    let long = settings(&[
        (P_GATE, 150.0),
        (P_OCTAVES, 1.0),
        (P_SWING, 40.0),
        (P_RATE, 7.0),
    ]);
    let hold = settings(&[(P_HOLD, 1.0), (P_RESTS, 1.0), (P_RATE, 7.0)]);
    let drawn = settings(&[(P_SHAPE, 7.0), (P_OCTAVES, 4.0), (P_RATE, 8.0)]);
    let mut ties = Records::default();
    for s in [1, 2, 5] {
        ties.step_states[s] = StepKind::Tie;
    }
    ties.step_states[3] = StepKind::Rest;
    ties.pitch_edits[4] = Some(0.5);
    ties.velocity_points = Records::default().pitch_points;
    let mut spare = Some(Box::new(ties.clone()));
    let mut m = Arp::new(48_000.0);
    let mut fresh = Arp::new(48_000.0);
    let mut out: Vec<Played> = Vec::with_capacity(1 << 16);

    // The keys, eight rounds of: a chord, a key joining and leaving, far more keys than it
    // holds, a chord latched by Hold and replaced. Each block's keys in its own slice.
    let block = 512;
    let (rounds, blocks) = (8, 400);
    let mut input: Vec<Vec<KeyEvent>> = vec![Vec::new(); rounds * blocks];
    let mut press = |frame: i64, on: bool, k: u8, id: u128| {
        input[(frame / block) as usize].push(key(frame, on, k, id));
    };
    for round in 0..rounds {
        let at = (round * blocks) as i64 * block;
        let id = round as u128 * 1000;
        for (i, k) in [48u8, 52, 55, 59].into_iter().enumerate() {
            press(at + 100, true, k, id + i as u128 + 1);
            press(at + 60_000 + i as i64 * 700, false, k, id + i as u128 + 1);
        }
        press(at + 20_000, true, 64, id + 9);
        press(at + 31_000, false, 64, id + 9);
        for i in 0..MAX_KEYS as u8 + 8 {
            let n = id + 100 + u128::from(i);
            press(at + 70_000 + i64::from(i), true, 20 + i, n);
            press(at + 90_000 + i64::from(i) * 3, false, 20 + i, n);
        }
        for (i, k) in [50u8, 57, 62].into_iter().enumerate() {
            press(at + 100_000, true, k, id + 300 + i as u128);
            press(at + 101_000, false, k, id + 300 + i as u128);
            press(at + 150_000, true, k + 1, id + 400 + i as u128);
            press(at + 150_500, false, k + 1, id + 400 + i as u128);
        }
    }
    for v in &mut input {
        v.sort_by_key(|e| e.frame);
    }
    let tempo = |frame: i64| {
        (frame % 4096 != 0).then_some(if frame % 300_000 < 80_000 {
            120.0
        } else {
            93.5
        })
    };

    let (rejected, calls) = counted(|| {
        let mut rejected = 0;
        for (b, keys) in input.iter().enumerate() {
            let from = b as i64 * block;
            let s = match b % blocks {
                0..40 => &plain,
                40..130 => &long,
                130..190 => &drawn,
                190..330 => &hold,
                _ => &plain,
            };
            match b % blocks {
                // A swap of records while a chord is held and notes sound; the old ones
                // are kept for the next round's swap.
                60 => spare = Some(m.swap_records(spare.take().unwrap())),
                // A carry into a fresh kernel, and back.
                100 => fresh.carry_from(&mut m),
                101 => m.carry_from(&mut fresh),
                120 => m.set_tag(7),
                // A reset with keys held.
                180 => m.reset(),
                _ => {}
            }
            let arp = if b % blocks == 100 {
                &mut fresh
            } else {
                &mut m
            };
            rejected += arp.process(from, from + block, &tempo, keys, s, &mut |e| out.push(e));
            std::hint::black_box(arp.sequence());
            std::hint::black_box(arp.rejected());
        }
        rejected
    });
    assert_eq!(calls, 0, "calls to the allocator on the audio path");
    // It did play: all of it. The records were swapped an even number of times.
    assert_eq!(*spare.unwrap(), ties);
    assert_eq!(m.records(), &Records::default());
    assert_eq!(rejected, 8 * 8);
    assert!(out.len() < out.capacity());
    let ons = out.iter().filter(|e| e.on).count();
    assert!(ons > 250, "{ons} notes");
    assert!(out.iter().any(|e| e.tag == 7));
    // Overlaps from the long gate: a note starts while another of its pitch still sounds.
    let overlapped = out.iter().enumerate().any(|(i, e)| {
        e.on && out[..i].iter().any(|a| {
            a.on && a.key == e.key && !out[..i].iter().any(|x| !x.on && x.serial == a.serial)
        })
    });
    assert!(overlapped);
}
