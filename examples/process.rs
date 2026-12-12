//! One instance, one thread. Run the release binary once per measurement, for example
//! `cargo run --release --example process -- paced 48000 128`.
//! Continuous times the whole loop. Paced sleeps to absolute deadlines and times only
//! the work of each callback. Neither mode opens an audio device.

use arp_contour::{Arp, KeyEvent, Played, Records, Settings, Shape, StepKind};
use std::hint::black_box;
use std::time::{Duration, Instant};

fn main() {
    let mut args = std::env::args().skip(1);
    let paced = match args.next().as_deref() {
        Some("continuous") => false,
        Some("paced") => true,
        _ => panic!("expected continuous or paced, sample rate and block size"),
    };
    let rate: usize = args.next().expect("sample rate").parse().expect("Hz");
    let block: usize = args.next().expect("block size").parse().expect("frames");
    assert!(matches!(rate, 44100 | 48000) && matches!(block, 64 | 128 | 256 | 512));

    let blocks = if paced {
        (rate * 2).div_ceil(block)
    } else {
        (1 << 23) / block
    };
    let warmup = (rate / 4).div_ceil(block);
    let mut arp = Arp::new(rate as f32);
    let mut records = Records::default();
    records.step_states[2] = StepKind::Tie;
    records.step_states[5] = StepKind::Rest;
    records.velocity_points.clone_from(&records.pitch_points);
    drop(arp.swap_records(Box::new(records)));

    // A new chord four times a second, with joins, releases and overlapping note ends.
    // Offset the changes from the block grid. Prepare the host's input before timing.
    let mut keys = Vec::new();
    let quarter = rate / 4;
    for i in 0..=(blocks + warmup) * block / quarter {
        for (j, interval) in [0, 4, 7, 11].into_iter().enumerate() {
            let at = i * quarter + 13;
            let press = KeyEvent {
                frame: (at + j * 37) as i64,
                on: true,
                key: 48 + (i % 5) as u8 + interval,
                velocity: 0.8,
                channel: 1,
                id: (4 * i + j) as u128,
            };
            keys.push(press);
            keys.push(KeyEvent {
                frame: (at + quarter - 79 - j * 53) as i64,
                on: false,
                ..press
            });
        }
    }
    keys.sort_unstable_by_key(|e| e.frame);
    let tempo = |frame: i64| Some(105.0 + ((frame / 32) % 401) as f64 * 0.1);
    let mut events = 0_usize;
    let mut rejected = 0;
    let mut input = keys.as_slice();
    let mut process = |b: usize| {
        let mut count = 0;
        let from = (b * block) as i64;
        let to = from + block as i64;
        let (here, later) = input.split_at(input.partition_point(|k| k.frame < to));
        input = later;
        let settings = Settings {
            shape: if (from as usize / quarter).is_multiple_of(2) {
                Shape::UpDown
            } else {
                Shape::Drawn
            },
            rate: 8,
            steps: 7,
            swing: 35.0,
            gate: 130.0,
            ..Settings::default()
        };
        rejected += arp.process(
            from,
            to,
            &tempo,
            black_box(here),
            black_box(&settings),
            &mut |e: Played| {
                black_box(e);
                count += 1;
            },
        );
        black_box(arp.sequence());
        count
    };
    for b in 0..warmup {
        process(b);
    }
    let mut elapsed = Duration::ZERO;
    let mut worst = Duration::ZERO;
    let mut late = 0;
    let start = Instant::now();
    if paced {
        let deadline = |b: usize| start + Duration::from_secs_f64((b * block) as f64 / rate as f64);
        for b in 0..blocks {
            std::thread::sleep(deadline(b).saturating_duration_since(Instant::now()));
            let begin = Instant::now();
            events += process(warmup + b);
            let end = Instant::now();
            let work = end - begin;
            elapsed += work;
            worst = worst.max(work);
            late += usize::from(end > deadline(b + 1));
        }
    } else {
        for b in 0..blocks {
            events += process(warmup + b);
        }
        elapsed = start.elapsed();
    }
    assert!(events > 0 && rejected == 0);
    let ns = elapsed.as_nanos() as f64 / (blocks * block) as f64;
    println!(
        "ns/frame={ns:.6} realtime={:.1} blocks={blocks} worst_ns={} late={late} events={events}",
        1e9 / (rate as f64 * ns),
        worst.as_nanos()
    );
}
