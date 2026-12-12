//! The kernel, as Ohr tested it in `library/contour.rs`: the same cases, a constant tempo
//! standing in for the song's tempo map.
use super::*;
use arp_contour::{Point, Sequence, StepKind, Tempo, preset_points};

#[test]
fn each_order_plays_the_mockups_ranks_on_the_sixteenth_grid() {
    let ceg = [60, 64, 67];
    let cases: [(&str, &[u8], &[u8]); 8] = [
        ("up", &ceg, &[60, 64, 67]),
        ("down", &ceg, &[67, 64, 60]),
        ("up_down", &ceg, &[60, 64, 67, 64]),
        ("converge", &ceg, &[60, 67, 64]),
        ("diverge", &ceg, &[64, 67, 60]),
        ("low_up", &ceg, &[60, 64, 60, 67]),
        // The mockup's fixed shuffle of four: [2, 3, 1, 0].
        ("random_once", &[48, 52, 55, 59], &[55, 59, 52, 48]),
        ("up_down", &[60, 64], &[60, 64]),
    ];
    for (shape, held, want) in cases {
        let run = Run::new(
            &[("shape", shape), ("octaves", "1")],
            chord(held, 16 * SIXTEENTH),
        );
        let out = run.play();
        let on = ons(&out);
        assert_eq!(on.len(), 16, "{shape}: {on:?}");
        for (g, (frame, k)) in on.iter().enumerate() {
            assert_eq!(*frame, g as i64 * SIXTEENTH, "{shape}");
            assert_eq!(*k, want[g % want.len()], "{shape} step {g}");
        }
    }
}

#[test]
fn octaves_extend_the_pool_and_auto_length_follows_it() {
    let run = Run::new(&[("octaves", "2")], chord(&[60, 64, 67], 16 * SIXTEENTH));
    let keys = keys_of(&run.play());
    assert_eq!(&keys[..7], &[60, 64, 67, 72, 76, 79, 60]);
    // Manual length 4 loops the first four of the order.
    let run = Run::new(
        &[("octaves", "2"), ("auto_steps", "off"), ("steps", "4")],
        chord(&[60, 64, 67], 16 * SIXTEENTH),
    );
    assert_eq!(
        &keys_of(&run.play())[..8],
        &[60, 64, 67, 72, 60, 64, 67, 72]
    );
    // Pitch invert mirrors the order.
    let run = Run::new(
        &[("octaves", "1"), ("pitch_invert", "on")],
        chord(&[60, 64, 67], 16 * SIXTEENTH),
    );
    assert_eq!(&keys_of(&run.play())[..3], &[67, 64, 60]);
}

#[test]
fn a_drawn_contour_is_sampled_on_the_even_grid_and_quantised_to_the_pool() {
    let mut run = Run::new(
        &[("shape", "drawn"), ("octaves", "1"), ("steps", "8")],
        chord(&[60, 64, 67], 16 * SIXTEENTH),
    );
    run.props = Some(props(|r| r.pitch_points = preset_points("rise").unwrap()));
    let keys = keys_of(&run.play());
    assert_eq!(&keys[..8], &[60, 60, 64, 64, 64, 64, 67, 67]);
    // Reverse plays it backwards; invert mirrors it.
    let mut rev = Run::new(
        &[
            ("shape", "drawn"),
            ("octaves", "1"),
            ("steps", "8"),
            ("pitch_reverse", "on"),
        ],
        chord(&[60, 64, 67], 16 * SIXTEENTH),
    );
    rev.props = run.props.clone();
    assert_eq!(
        &keys_of(&rev.play())[..8],
        &[67, 67, 67, 64, 64, 64, 64, 60]
    );
    // Swing moves odd steps late and samples the same contour.
    let mut swung = Run::new(
        &[
            ("shape", "drawn"),
            ("octaves", "1"),
            ("steps", "8"),
            ("swing", "50"),
        ],
        chord(&[60, 64, 67], 16 * SIXTEENTH),
    );
    swung.props = run.props.clone();
    let out = swung.play();
    assert_eq!(&keys_of(&out)[..8], &keys[..8]);
    let frames: Vec<i64> = ons(&out).iter().map(|x| x.0).take(4).collect();
    assert_eq!(frames, [0, 9000, 12000, 21000]);
}

#[test]
fn rests_and_ties_skip_or_wait_and_ties_end_with_their_run() {
    let rest1 = props(|r| r.step_states[1] = StepKind::Rest);
    let base = [("octaves", "1"), ("auto_steps", "off"), ("steps", "6")];
    let mut skip = Run::new(&base, chord(&[60, 64, 67], 12 * SIXTEENTH));
    skip.props = Some(rest1.clone());
    let on = ons(&skip.play());
    assert_eq!(on[0], (0, 60));
    assert_eq!(on[1], (2 * SIXTEENTH, 67));
    assert_eq!(on[2], (3 * SIXTEENTH, 60));
    assert_eq!(on[3], (4 * SIXTEENTH, 64));
    let mut wait = Run::new(
        &[base[0], base[1], base[2], ("rests_ties", "wait")],
        chord(&[60, 64, 67], 12 * SIXTEENTH),
    );
    wait.props = Some(rest1);
    let keys = keys_of(&wait.play());
    assert_eq!(&keys[..5], &[60, 64, 67, 60, 64]);
    // A tie run of two holds the note to the start of the step after it.
    let mut tie = Run::new(&base, chord(&[60, 64, 67], 12 * SIXTEENTH));
    tie.props = Some(props(|r| {
        r.step_states[1] = StepKind::Tie;
        r.step_states[2] = StepKind::Tie;
    }));
    let out = tie.play();
    let first = out.iter().find(|e| e.on).unwrap();
    let end = out
        .iter()
        .find(|e| !e.on && e.serial == first.serial)
        .unwrap();
    assert_eq!(end.frame, 3 * SIXTEENTH);
    assert_eq!(ons(&out)[1], (3 * SIXTEENTH, 60));
}

#[test]
fn gate_sets_the_length_and_a_long_gate_overlaps_as_two_occurrences() {
    let run = Run::new(&[("octaves", "1")], chord(&[60, 64, 67], 4 * SIXTEENTH));
    let out = run.play();
    let first = out.iter().find(|e| e.on).unwrap();
    let off = out
        .iter()
        .find(|e| !e.on && e.serial == first.serial)
        .unwrap();
    assert_eq!(off.frame, 3900); // 65 % of 6000
    // One key, gate 150 %: every step the same pitch, each a new note; the first ends
    // after the second starts, by its own ID.
    let run = Run::new(
        &[
            ("octaves", "1"),
            ("gate", "150"),
            ("auto_steps", "off"),
            ("steps", "4"),
        ],
        chord(&[60], 4 * SIXTEENTH),
    );
    let out = run.play();
    let on: Vec<&Played> = out.iter().filter(|e| e.on).collect();
    assert_eq!(on[0].frame, 0);
    assert_eq!(on[1].frame, SIXTEENTH);
    assert_ne!(on[0].serial, on[1].serial);
    let first_off = out
        .iter()
        .find(|e| !e.on && e.serial == on[0].serial)
        .unwrap();
    assert_eq!(first_off.frame, 9000);
    // Before a rest the long gate stops at the rest.
    let mut rest = Run::new(
        &[
            ("octaves", "1"),
            ("gate", "150"),
            ("auto_steps", "off"),
            ("steps", "4"),
        ],
        chord(&[60], 4 * SIXTEENTH),
    );
    rest.props = Some(props(|r| r.step_states[1] = StepKind::Rest));
    let out = rest.play();
    let first = out.iter().find(|e| e.on).unwrap();
    let off = out
        .iter()
        .find(|e| !e.on && e.serial == first.serial)
        .unwrap();
    assert_eq!(off.frame, SIXTEENTH);
}

#[test]
fn releasing_every_key_stops_new_attacks_and_hold_latches_the_chord() {
    // Released at 1.5 steps: steps 0 and 1 play; step 1's note finishes its gate.
    let run = Run::new(&[("octaves", "1")], chord(&[60, 64, 67], 9000));
    let out = run.play();
    assert_eq!(ons(&out), [(0, 60), (SIXTEENTH, 64)]);
    assert_eq!(out.iter().filter(|e| !e.on).count(), 2);
    assert_eq!(out.last().unwrap().frame, SIXTEENTH + 3900);
    // Hold: the chord plays on; a new chord after release replaces it.
    let mut input = chord(&[60, 64, 67], 9000);
    input.push(key(6 * SIXTEENTH, true, 62, 0.5, 10));
    input.push(key(6 * SIXTEENTH + 100, false, 62, 0.0, 10));
    let mut run = Run::new(&[("octaves", "1"), ("hold", "on")], input);
    run.frames = 8 * SIXTEENTH;
    let keys = keys_of(&run.play());
    assert_eq!(keys, [60, 64, 67, 60, 64, 67, 62, 62]);
}

#[test]
fn attacks_are_new_notes_whose_source_is_the_key_they_came_from() {
    let run = Run::new(&[("octaves", "2")], chord(&[60, 64], 8 * SIXTEENTH));
    let out = run.play();
    let on: Vec<&Played> = out.iter().filter(|e| e.on).collect();
    for e in &on {
        let source = if e.key % 12 == 0 { 1 } else { 2 };
        assert_eq!(e.source, source, "{e:?}");
        assert_eq!(e.tag, (4 << 16) | 1);
    }
    // Serials count up from 1, one a note.
    let ids: Vec<u64> = on.iter().map(|e| e.serial).collect();
    assert_eq!(ids, (1..=on.len() as u64).collect::<Vec<_>>());
    // Every attack ends once, by its own serial, carrying its source and tag.
    for e in &on {
        let ends: Vec<&Played> = out
            .iter()
            .filter(|x| !x.on && x.serial == e.serial)
            .collect();
        assert_eq!(ends.len(), 1);
        assert_eq!(
            (ends[0].key, ends[0].source, ends[0].tag, ends[0].velocity),
            (e.key, e.source, e.tag, 0.0)
        );
    }
}

#[test]
fn the_velocity_contour_scales_the_played_velocity() {
    let mut run = Run::new(
        &[("octaves", "1"), ("auto_steps", "off"), ("steps", "4")],
        chord(&[60], 4 * SIXTEENTH),
    );
    run.props = Some(props(|r| {
        r.velocity_points = vec![
            Point {
                id: 1,
                x: 0.0,
                y: 1.0,
            },
            Point {
                id: 2,
                x: 1.0,
                y: 0.2,
            },
        ];
    }));
    let v: Vec<f32> = run
        .play()
        .iter()
        .filter(|e| e.on)
        .map(|e| e.velocity)
        .collect();
    // 100, 80, 60, 40 % of 0.8.
    for (got, pct) in v.iter().zip([1.0, 0.8, 0.6, 0.4]) {
        assert!((got - 0.8 * pct).abs() < 1e-6, "{v:?}");
    }
}

#[test]
fn the_same_notes_at_any_block_size() {
    let mut input = chord(&[48, 55, 63], 13 * SIXTEENTH + 17);
    input.push(key(5 * SIXTEENTH + 123, true, 70, 0.4, 9));
    input.push(key(9 * SIXTEENTH + 7, false, 70, 0.0, 9));
    let set = [
        ("shape", "converge"),
        ("swing", "33"),
        ("gate", "120"),
        ("rate", "16t"),
    ];
    let mut run = Run::new(&set, input);
    run.props = Some(props(|r| {
        r.step_states[2] = StepKind::Tie;
        r.step_states[4] = StepKind::Rest;
    }));
    let reference = run.play();
    assert!(reference.iter().filter(|e| e.on).count() > 10);
    for step in [1, 7, 31, 32, 1000, 96_000] {
        run.step = step;
        assert_eq!(run.play(), reference, "block {step}");
    }
}

#[test]
fn the_first_note_starts_step_one_at_its_frame_and_steps_follow_the_tempo() {
    // Pressed off any grid, at 137 BPM: step 1 at the key's frame, then sixteenths at
    // 137 BPM measured from it.
    let origin = 12_345;
    let input = vec![
        key(origin, true, 60, 0.8, 1),
        key(origin, true, 64, 0.8, 2),
        key(origin, true, 67, 0.8, 3),
    ];
    let mut run = Run::new(&[("octaves", "1")], input);
    run.bpm = 137.0;
    run.frames = 120_000;
    let on = ons(&run.play());
    let per = 137.0 / 60.0 / 48_000.0;
    assert!(on.len() > 18);
    for (g, (frame, k)) in on.iter().enumerate() {
        let want = origin + ((g as f64 * 0.25 - 1e-9) / per).ceil() as i64;
        assert_eq!(*frame, want, "step {g}");
        assert_eq!(*k, [60, 64, 67][g % 3], "step {g}");
    }
}

#[test]
fn a_joined_key_continues_and_a_new_chord_restarts_from_step_one() {
    // C alone from 1000; E joins at 9000: no restart, the sixteenths stay on 1000's.
    let mut input = vec![key(1000, true, 60, 0.8, 1), key(9000, true, 64, 0.8, 2)];
    input.push(key(20_000, false, 60, 0.0, 1));
    input.push(key(20_000, false, 64, 0.0, 2));
    // Released; a new key at 30 000 starts again from step 1 there.
    input.push(key(30_000, true, 67, 0.8, 3));
    input.push(key(40_000, false, 67, 0.0, 3));
    let run = Run::new(&[("octaves", "1")], input);
    let on = ons(&run.play());
    assert_eq!(
        on,
        [
            (1000, 60),
            (7000, 60),
            (13_000, 60), // a loop of two (C, E) now: step 3 is C, step 4 E
            (19_000, 64),
            (30_000, 67),
            (36_000, 67),
        ]
    );
    // Hold: the chord plays on past its release; a new chord restarts and replaces it.
    let mut input = chord(&[60, 64, 67], 9000);
    input.push(key(20_000, true, 62, 0.5, 10));
    input.push(key(20_100, false, 62, 0.0, 10));
    let mut run = Run::new(&[("octaves", "1"), ("hold", "on")], input);
    run.frames = 34_000;
    assert_eq!(
        ons(&run.play()),
        [
            (0, 60),
            (6000, 64),
            (12_000, 67),
            (18_000, 60),
            (20_000, 62),
            (26_000, 62),
            (32_000, 62)
        ]
    );
}

/// One run of `input` in blocks of `step` frames, the tempo read from `tempo`.
fn play_at(
    set: &[(&str, &str)],
    input: &[KeyEvent],
    frames: i64,
    step: i64,
    tempo: &impl Tempo,
) -> Vec<Played> {
    let mut m = Arp::new(SR);
    let s = settings(set);
    let mut all = Vec::new();
    let mut from = 0;
    while from < frames {
        let to = (from + step).min(frames);
        let chunk: Vec<KeyEvent> = input
            .iter()
            .filter(|e| e.frame >= from && e.frame < to)
            .copied()
            .collect();
        m.process(from, to, tempo, &chunk, &s, &mut |e| all.push(e));
        from = to;
    }
    all
}

#[test]
fn it_runs_at_120_until_a_tempo_is_read_and_keeps_the_last_through_none() {
    let set = [("shape", "converge"), ("swing", "25"), ("rate", "8t")];
    let mut input = chord(&[48, 55, 60, 63], 15 * SIXTEENTH);
    input.sort_by_key(|e| (e.frame, e.on));
    let frames = 16 * SIXTEENTH;
    let reference = play_at(&set, &input, frames, 32, &Constant(120.0));
    assert!(reference.iter().filter(|e| e.on).count() > 8);
    // No tempo at all: 120.
    let none = |_: i64| None;
    assert_eq!(play_at(&set, &input, frames, 32, &none), reference);
    // A tempo that is not a positive finite number is no tempo.
    for bad in [0.0, -120.0, f64::NAN, f64::INFINITY] {
        assert_eq!(
            play_at(&set, &input, frames, 32, &Constant(bad)),
            reference,
            "{bad}"
        );
    }
    // Read at the start, then none: the last holds, at any block size.
    let slow = play_at(&set, &input, frames, 32, &Constant(90.0));
    assert_ne!(slow, reference);
    let once = |frame: i64| (frame < 64).then_some(90.0);
    for step in [7, 32, 1000] {
        assert_eq!(play_at(&set, &input, frames, step, &once), slow, "{step}");
    }
}

#[test]
fn a_tempo_change_takes_effect_at_its_cell_and_the_clock_carries_on() {
    // 120 BPM for 1.5 sixteenths, then 60: the step due at 6000 comes when the remaining
    // half sixteenth has passed at half speed, 6000 frames after the change.
    let change = 9024; // a cell's start, 9000 rounded up
    let tempo = |frame: i64| Some(if frame < change { 120.0 } else { 60.0 });
    let mut input = chord(&[60, 64, 67], 40 * SIXTEENTH);
    input.sort_by_key(|e| (e.frame, e.on));
    let reference = play_at(&[("octaves", "1")], &input, 60_000, 32, &tempo);
    let on = ons(&reference);
    let beats = |frame: i64| {
        let fast = frame.min(change) as f64 * 120.0 / 60.0 / 48_000.0;
        fast + (frame - change).max(0) as f64 * 60.0 / 60.0 / 48_000.0
    };
    assert_eq!(&on[..2], &[(0, 60), (6000, 64)]);
    for (g, (frame, _)) in on.iter().enumerate() {
        // The first frame whose beat reaches the step's.
        let want = g as f64 * 0.25 - 1e-9;
        assert!(
            beats(*frame) >= want && beats(*frame - 1) < want,
            "step {g}"
        );
    }
    assert_eq!(on[2].0, change + (12_000 - change) * 2);
    for step in [1, 7, 31, 1000, 96_000] {
        assert_eq!(
            play_at(&[("octaves", "1")], &input, 60_000, step, &tempo),
            reference,
            "block {step}"
        );
    }
}

#[test]
fn the_live_state_reports_the_keys_and_the_step() {
    let mut input = chord(&[60, 64], 3 * SIXTEENTH + 10);
    input.retain(|e| e.on);
    input.push(key(3 * SIXTEENTH + 10, false, 64, 0.0, 2));
    let mut run = Run::new(
        &[("octaves", "1"), ("auto_steps", "off"), ("steps", "4")],
        input,
    );
    run.frames = 4 * SIXTEENTH;
    run.step = 1000;
    let mut views = Vec::new();
    run.play_with(|m| views.push(m.sequence()));
    // After the first block: both keys, step 0 of 4.
    assert_eq!(views[0].keys.iter().collect::<Vec<_>>(), [60, 64]);
    assert_eq!(views[0].down.iter().collect::<Vec<_>>(), [60, 64]);
    assert_eq!(
        (views[0].running, views[0].step, views[0].total),
        (true, Some(0), 4)
    );
    // In step 3, E released: C alone, step index 3.
    let last = views.last().unwrap();
    assert_eq!(
        (last.keys.iter().collect::<Vec<_>>(), last.step),
        (vec![60u8], Some(3))
    );
    // Hold latches: keys stay, none down.
    let mut held = Run::new(&[("octaves", "1"), ("hold", "on")], chord(&[60], 100));
    held.frames = 2 * SIXTEENTH;
    let mut last = None;
    held.play_with(|m| last = Some(m.sequence()));
    let last = last.unwrap();
    assert_eq!(
        (
            last.keys.iter().collect::<Vec<_>>(),
            last.down.len(),
            last.running
        ),
        (vec![60u8], 0, true)
    );
    // Before anything is processed: nothing.
    assert_eq!(Arp::new(SR).sequence(), Sequence::default());
}

#[test]
fn cell_interiors_keep_the_swung_step_note_ends_and_same_frame_order() {
    // At 1024 Hz the straight grid is 128 frames. Step 1 falls 64 frames late,
    // inside one grid interval. Its end, two key changes and step 2 coincide.
    let s = settings(&[
        ("gate", "50"),
        ("swing", "50"),
        ("octaves", "1"),
        ("auto_steps", "off"),
    ]);
    for origin in [i64::MIN, -160, i64::MAX - 511] {
        let keys = [
            key(origin + 5, true, 60, 0.75, 1),
            key(origin + 261, false, 60, 0.0, 1),
            key(origin + 261, true, 67, 0.5, 2),
            key(origin + 279, false, 67, 0.0, 2),
        ];
        let mut arp = Arp::new(1024.0);
        let mut notes = Vec::new();
        let reads = std::cell::RefCell::new(Vec::new());
        let tempo = |frame| {
            reads.borrow_mut().push(frame);
            Some(120.0)
        };
        // Split the first cell and the cell with the swung step. The last call can
        // end at i64::MAX, one frame short of the next cell.
        let mut start = origin;
        for end in [3, 193, 219, 511] {
            let to = origin + end;
            let input = keys.iter().filter(|e| (start..to).contains(&e.frame));
            let refused = arp.process(start, to, &tempo, input, &s, &mut |e| {
                notes.push((e.frame - origin, e.on, e.key, e.serial));
            });
            assert_eq!(refused, 0);
            start = to;
        }
        assert_eq!(
            notes,
            [
                (5, true, 60, 1),
                (69, false, 60, 1),
                (197, true, 60, 2),
                (261, false, 60, 2),
                (261, true, 67, 3),
                (325, false, 67, 3),
            ]
        );
        assert!(!arp.sequence().running);
        assert_eq!(
            reads.into_inner(),
            (0..16).map(|i| origin + i * 32).collect::<Vec<_>>()
        );
    }
}

#[test]
fn a_lazy_key_iterator_sees_the_end_due_on_the_first_frame() {
    let mut arp = Arp::new(1024.0);
    let s = settings(&[("gate", "50")]);
    let press = key(0, true, 60, 0.8, 1);
    arp.process(0, 64, &Constant(120.0), [press], &s, &mut |_| {});

    let order = std::cell::RefCell::new(Vec::new());
    let tempo = |frame| {
        assert_eq!(frame, 64);
        order.borrow_mut().push("tempo");
        Some(120.0)
    };
    let input = std::iter::once_with(|| {
        order.borrow_mut().push("key");
        key(64, false, 60, 0.0, 1)
    });
    arp.process(64, 96, &tempo, input, &s, &mut |e| {
        assert_eq!((e.frame, e.on), (64, false));
        order.borrow_mut().push("end");
    });
    assert_eq!(order.into_inner(), ["tempo", "end", "key"]);
}
