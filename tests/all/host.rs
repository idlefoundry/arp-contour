//! What a host does to the kernel besides playing it: resets, serials, tags, a carry into
//! a fresh instance, a swap of records, and the limits of its room.
use super::*;
use arp_contour::{MAX_KEYS, MAX_PENDING, Sequence, StepKind};

fn play(m: &mut Arp, from: i64, to: i64, input: &[KeyEvent], s: &Settings) -> (Vec<Played>, u64) {
    let mut out = Vec::new();
    let rejected = m.process(from, to, &Constant(120.0), input, s, &mut |e| out.push(e));
    (out, rejected)
}

#[test]
fn reset_forgets_the_keys_and_the_ends_and_keeps_the_serial() {
    let s = settings(&[("octaves", "1")]);
    let mut m = Arp::new(SR);
    let (out, _) = play(&mut m, 0, 1000, &[key(0, true, 60, 0.8, 1)], &s);
    assert_eq!(out.len(), 1);
    m.reset();
    // Nothing more: no end for the sounding note (the caller silences it), no step.
    let (out, _) = play(&mut m, 1000, 20_000, &[], &s);
    assert!(out.is_empty());
    assert_eq!(
        m.sequence(),
        Sequence {
            total: 1,
            ..Sequence::default()
        }
    );
    // The key's release is nothing now; a new key starts a sequence, the serial going on.
    let input = [
        key(20_000, false, 60, 0.0, 1),
        key(20_500, true, 62, 0.8, 2),
    ];
    let (out, _) = play(&mut m, 20_000, 21_000, &input, &s);
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].frame, out[0].key, out[0].serial), (20_500, 62, 2));
}

#[test]
fn serials_start_after_the_one_set_and_stop_at_the_limit() {
    let s = settings(&[("octaves", "1")]);
    let mut m = Arp::new(SR);
    m.set_serial(10, 13);
    let input = [key(0, true, 60, 0.8, 1)];
    let (out, rejected) = play(&mut m, 0, 4 * SIXTEENTH, &input, &s);
    let serials: Vec<u64> = out.iter().filter(|e| e.on).map(|e| e.serial).collect();
    assert_eq!(serials, [11, 12]);
    // Steps 2 and 3 found no serial: counted, and nothing started.
    assert_eq!((rejected, m.rejected()), (2, 2));
    let (out, rejected) = play(&mut m, 4 * SIXTEENTH, 5 * SIXTEENTH, &[], &s);
    assert!(out.is_empty());
    assert_eq!((rejected, m.rejected()), (1, 3));
}

#[test]
fn a_note_keeps_the_tag_it_started_with_and_tags_order_ends_at_one_beat() {
    // A gate of 150 % for step 0 and of 50 % for step 1: both end at 0.375 beats.
    let long = settings(&[("octaves", "1"), ("gate", "150")]);
    let short = settings(&[("octaves", "1"), ("gate", "50")]);
    let input = [key(0, true, 60, 0.8, 1), key(0, true, 64, 0.8, 2)];
    for (first, second, order) in [(5, 5, [1, 2]), (5, 3, [2, 1]), (3, 5, [1, 2])] {
        let mut m = Arp::new(SR);
        m.set_tag(first);
        let (mut out, _) = play(&mut m, 0, 3000, &input, &long);
        m.set_tag(second);
        out.extend(play(&mut m, 3000, 12_000, &[], &short).0);
        let ends: Vec<&Played> = out.iter().filter(|e| !e.on).take(2).collect();
        assert_eq!((ends[0].frame, ends[1].frame), (9000, 9000));
        assert_eq!([ends[0].serial, ends[1].serial], order, "{first}, {second}");
        for e in out.iter().filter(|e| e.serial <= 2) {
            assert_eq!(e.tag, if e.serial == 1 { first } else { second });
        }
    }
}

#[test]
fn a_fresh_kernel_carries_the_running_state_and_keeps_its_own_records_and_tag() {
    let s = settings(&[("octaves", "1"), ("auto_steps", "off"), ("steps", "4")]);
    let input = [key(0, true, 60, 0.8, 1), key(0, true, 64, 0.8, 2)];
    let mut old = Arp::new(SR);
    old.set_tag(1);
    let (out, _) = play(&mut old, 0, 1000, &input, &s);
    assert_eq!(out.len(), 1);
    let mut rests = Records::default();
    rests.step_states[1] = StepKind::Rest;
    let mut new = Arp::new(SR);
    new.set_tag(2);
    drop(new.swap_records(Box::new(rests.clone())));
    new.carry_from(&mut old);
    assert_eq!(new.records(), &rests);
    assert_eq!(old.records(), &Records::default());
    let (out, _) = play(&mut new, 1000, 3 * SIXTEENTH, &[], &s);
    // The carried note ends by its own serial and tag; step 1 rests; step 2 is new.
    let seen: Vec<(i64, bool, u8, u64, u64)> = out
        .iter()
        .map(|e| (e.frame, e.on, e.key, e.serial, e.tag))
        .collect();
    assert_eq!(
        seen,
        [
            (3900, false, 60, 1, 1),
            (12_000, true, 60, 2, 2),
            (15_900, false, 60, 2, 2)
        ]
    );
    assert_eq!(new.sequence().keys.len(), 2);
    assert_eq!(new.held_ids().collect::<Vec<_>>(), [1, 2]);
    assert_eq!(old.held_ids().count(), 0);
    // The old one is left with nothing.
    let (out, _) = play(&mut old, 1000, 3 * SIXTEENTH, &[], &s);
    assert!(out.is_empty());
    assert!(!old.sequence().running);
}

#[test]
fn swapped_records_play_from_the_next_frame_and_the_old_ones_come_back() {
    let s = settings(&[("octaves", "1"), ("auto_steps", "off"), ("steps", "4")]);
    let input = [key(0, true, 60, 0.8, 1), key(0, true, 64, 0.8, 2)];
    let mut m = Arp::new(SR);
    let (out, _) = play(&mut m, 0, SIXTEENTH, &input, &s);
    assert_eq!(out.iter().filter(|e| e.on).count(), 1);
    let mut rests = Records::default();
    rests.step_states[1] = StepKind::Rest;
    let old = m.swap_records(Box::new(rests));
    assert_eq!(*old, Records::default());
    let (out, _) = play(&mut m, SIXTEENTH, 3 * SIXTEENTH, &[], &s);
    assert_eq!(ons(&out), [(2 * SIXTEENTH, 60)]);
}

#[test]
fn a_key_past_the_sixty_four_it_holds_is_refused_and_counted() {
    let s = settings(&[("octaves", "1")]);
    let mut m = Arp::new(SR);
    let input: Vec<KeyEvent> = (0..MAX_KEYS as u8 + 3)
        .map(|i| key(0, true, 20 + i, 0.8, u128::from(i) + 1))
        .collect();
    let (_, rejected) = play(&mut m, 0, 100, &input, &s);
    assert_eq!((rejected, m.rejected()), (3, 3));
    assert_eq!(m.sequence().keys.len(), MAX_KEYS);
}

#[test]
fn a_note_past_the_most_sounding_at_once_is_refused_and_counted() {
    // A loop of 64 quarter notes, all tied to the first: each note lasts 64 beats. A key
    // pressed at one frame and released at the next starts a sequence, and so such a note,
    // each time.
    let s = settings(&[
        ("octaves", "1"),
        ("auto_steps", "off"),
        ("steps", "64"),
        ("rate", "4"),
    ]);
    let mut ties = Records::default();
    for state in &mut ties.step_states[1..] {
        *state = StepKind::Tie;
    }
    let mut m = Arp::new(SR);
    drop(m.swap_records(Box::new(ties)));
    let frames = 2 * (MAX_PENDING as i64 + 5);
    let mut input = Vec::new();
    for f in 0..frames / 2 {
        input.push(key(2 * f, true, 60, 0.8, f as u128 + 1));
        input.push(key(2 * f + 1, false, 60, 0.0, f as u128 + 1));
    }
    let (out, rejected) = play(&mut m, 0, frames, &input, &s);
    assert_eq!(out.len(), MAX_PENDING);
    assert!(out.iter().all(|e| e.on));
    assert_eq!((rejected, m.rejected()), (5, 5));
    // A refused note took no serial.
    assert_eq!(out.last().unwrap().serial, MAX_PENDING as u64);
}

#[test]
fn a_key_outside_midi_is_held_and_plays_nothing() {
    let s = settings(&[("octaves", "1")]);
    let mut m = Arp::new(SR);
    let (out, rejected) = play(&mut m, 0, 20_000, &[key(0, true, 200, 0.8, 1)], &s);
    assert!(out.is_empty());
    assert_eq!(rejected, 0);
    let seq = m.sequence();
    assert!(seq.running && seq.keys.is_empty() && seq.down.is_empty());
}

#[test]
fn the_settings_round_trip_through_the_parameter_values() {
    let all = [
        Settings::default(),
        settings(&[
            ("shape", "drawn"),
            ("rate", "32t"),
            ("steps", "64"),
            ("auto_steps", "off"),
            ("octaves", "4"),
            ("gate", "150"),
            ("swing", "60"),
            ("rests_ties", "wait"),
            ("hold", "on"),
            ("pitch_invert", "on"),
            ("pitch_reverse", "on"),
            ("velocity_invert", "on"),
            ("velocity_reverse", "on"),
        ]),
        settings(&[("shape", "low_up"), ("gate", "37.5"), ("swing", "12.25")]),
    ];
    for s in all {
        assert_eq!(Settings::from_params(&s.to_params()), s);
    }
    // Check the initial parameter values independently of the round trip.
    let d = Settings::default();
    assert_eq!((SHAPES[d.shape as usize], RATES[d.rate]), ("up", "16"));
    assert_eq!((d.steps, d.auto_steps, d.octaves), (8, true, 2));
    assert_eq!((d.gate, d.swing, d.wait, d.hold), (65.0, 0.0, false, false));
    // Values out of range are brought in; missing ones take the kernel's fallbacks.
    let wild = Settings::from_params(&[99.0, -3.0, 1000.0, 0.4, 0.0, f32::NAN, 61.0]);
    assert_eq!((SHAPES[wild.shape as usize], wild.rate), ("drawn", 0));
    assert_eq!((wild.steps, wild.auto_steps, wild.octaves), (64, false, 1));
    assert_eq!((wild.gate, wild.swing), (65.0, 60.0));
}
