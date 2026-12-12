//! A single-frame call always takes the original path. Compare larger calls at the
//! same boundaries, including what the editor sees and what the tempo provider reads.

use arp_contour::{
    Arp, KeyEvent, Played, Records, Sequence, Settings, Shape, StepKind, TEMPO_CELL,
};
use std::cell::RefCell;

#[derive(Default)]
struct Trace {
    notes: Vec<(Played, u32)>,
    reads: Vec<i64>,
    blocks: Vec<(Sequence, Vec<u128>, u64, u64)>,
}

fn play(rate: f32, single_frames: bool) -> Trace {
    let mut arp = Arp::new(rate);
    let mut trace = Trace::default();
    let reads = RefCell::new(Vec::new());
    let tempo = |frame: i64| {
        reads.borrow_mut().push(frame);
        let cell = frame.div_euclid(TEMPO_CELL as i64);
        match cell.rem_euclid(53) {
            0 => None,
            1 => Some(f64::NAN),
            2 => Some(f64::INFINITY),
            3 => Some(0.0),
            _ => Some(80.0 + cell.rem_euclid(577) as f64 * 0.3),
        }
    };
    let mut records = Records::default();
    records.step_states[2] = StepKind::Tie;
    records.step_states[4] = StepKind::Rest;
    records.velocity_points.clone_from(&records.pitch_points);
    drop(arp.swap_records(Box::new(records)));

    let mut from = -17;
    for b in 0..512 {
        let phase = b % 64;
        let len = [512, 128, 64, 256, 7, 31, 65, 511][b % 8];
        let to = from + len;
        let mut s = Settings {
            rate: 8,
            steps: 7,
            auto_steps: false,
            gate: 10.0 + (b % 141) as f64,
            swing: (b % 61) as f64,
            shape: if b % 2 == 0 {
                Shape::Drawn
            } else {
                Shape::UpDown
            },
            ..Settings::default()
        };
        arp.set_tag(b as u64);
        let mut keys = Vec::new();
        if phase < 2 {
            // Retrigger every other frame, past the limit of pending ends.
            s.rate = 0;
            s.gate = 150.0;
            for frame in from..to {
                let i = (frame - from) as usize;
                keys.push(KeyEvent {
                    frame,
                    on: i.is_multiple_of(2),
                    key: 60,
                    velocity: [0.75, f32::NAN, f32::from_bits(1)][i / 2 % 3],
                    channel: 1,
                    id: ((b as u128) << 96) + (i / 2) as u128,
                });
            }
        } else if matches!(phase, 2 | 32 | 63) {
            if phase == 2 {
                arp.reset();
            }
            let at = from + len / 2;
            if phase != 2 {
                keys.push(super::key(at, false, 64, 0.0, 1));
            }
            if phase != 63 {
                keys.push(super::key(at, true, 64, 0.8, 1));
            }
        }
        let mut refused = 0;
        let mut start = from;
        let mut input = keys.as_slice();
        while start < to {
            let end = if single_frames { start + 1 } else { to };
            let (here, later) = input.split_at(input.partition_point(|k| k.frame < end));
            refused += arp.process(start, end, &tempo, here, &s, &mut |e| {
                assert!(e.velocity == 0.0 || e.velocity.is_normal());
                trace.notes.push((e, e.velocity.to_bits()));
            });
            input = later;
            start = end;
        }
        trace.blocks.push((
            arp.sequence(),
            arp.held_ids().collect(),
            refused,
            arp.rejected(),
        ));
        from = to;
    }
    trace.reads = reads.into_inner();
    trace
}

#[track_caller]
fn compare<T: PartialEq + std::fmt::Debug>(actual: &[T], expected: &[T]) {
    assert_eq!(actual.len(), expected.len());
    for (i, (a, e)) in actual.iter().zip(expected).enumerate() {
        assert_eq!(a, e, "entry {i}");
    }
}

#[test]
fn changing_controls_and_bursts_match_one_frame_at_a_time() {
    for rate in [44_100.0, 48_000.0] {
        let expected = play(rate, true);
        assert!(expected.notes.iter().any(|(e, _)| !e.on));
        assert!(expected.blocks.iter().any(|b| b.2 > 0));
        let actual = play(rate, false);
        compare(&actual.notes, &expected.notes);
        compare(&actual.reads, &expected.reads);
        compare(&actual.blocks, &expected.blocks);
    }
}
