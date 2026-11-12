//! The one-shot actions, as the mockup's checks: same sounding pitches, no ties left,
//! other rests kept, Mute then Retrigger, Tie then Retrigger, All notes.
use super::*;
use arp_contour::{MAX_STEPS, Pool, Repeats, StepKind, View, apply_repeats};

fn sounding(s: &Settings, r: &Records, keys: &[u8]) -> Vec<i32> {
    let mut pool = Pool::default();
    pool.build(keys, s.octaves);
    let v = View::new(s, r, &pool);
    (0..v.total() as i64).map(|i| v.effective_rank(i)).collect()
}

#[test]
fn tie_and_mute_repeats_change_only_repeats_and_retrigger_keeps_the_pitches() {
    for drawn in [false, true] {
        let s = if drawn {
            settings(&[("shape", "drawn"), ("steps", "12"), ("octaves", "1")])
        } else {
            settings(&[("auto_steps", "off"), ("steps", "8"), ("octaves", "1")])
        };
        let keys = [60, 64, 67];
        let mut r = Records::default();
        if !drawn {
            // Edits make repeats in an algorithmic order.
            r.pitch_edits[1] = Some(0.0);
            r.pitch_edits[5] = Some(1.0);
            r.pitch_edits[6] = Some(1.0);
        }
        // An unrelated rest: on a step that does not repeat the one before it.
        let rest = {
            let mut pool = Pool::default();
            pool.build(&keys, s.octaves);
            let v = View::new(&s, &r, &pool);
            (1..v.total() as i64)
                .rev()
                .find(|&i| v.rank_for(i) != v.rank_for(i - 1))
                .unwrap() as usize
        };
        r.step_states[rest] = StepKind::Rest;
        let before = sounding(&s, &r, &keys);
        for (action, kind) in [
            (Repeats::Tie, StepKind::Tie),
            (Repeats::Mute, StepKind::Rest),
        ] {
            let (tied, n) = apply_repeats(&s, &r, &keys, action).unwrap();
            assert!(n > 0, "drawn {drawn}");
            assert_eq!(
                tied.step_states[rest],
                StepKind::Rest,
                "unrelated rest kept"
            );
            assert_eq!(tied.pitch_points, r.pitch_points);
            assert_eq!(tied.pitch_edits, r.pitch_edits);
            assert!(tied.step_states.contains(&kind));
            // Then Retrigger: the pitches that sounded sound again, as attacks.
            let (again, m) = apply_repeats(&s, &tied, &keys, Repeats::Retrigger).unwrap();
            assert_eq!(m, n);
            assert!(!again.step_states.contains(&StepKind::Tie), "no ties left");
            assert_eq!(again.step_states[rest], StepKind::Rest, "other rests stay");
            let after = sounding(&s, &again, &keys);
            for (i, (b, a)) in before.iter().zip(&after).enumerate() {
                if i != rest {
                    assert_eq!(b, a, "drawn {drawn}, step {i}");
                }
            }
        }
        // Nothing to retrigger, nothing repeated: refused.
        let plain = Records {
            step_states: [StepKind::Note; MAX_STEPS],
            ..r.clone()
        };
        assert!(apply_repeats(&s, &plain, &keys, Repeats::Retrigger).is_err());
        assert!(apply_repeats(&s, &r, &[], Repeats::Tie).is_err());
    }
}

#[test]
fn retrigger_in_wait_mode_pins_the_steps_a_removed_rest_would_shift() {
    let s = settings(&[
        ("auto_steps", "off"),
        ("steps", "6"),
        ("octaves", "1"),
        ("rests_ties", "wait"),
    ]);
    let keys = [60, 64, 67];
    let mut r = Records::default();
    r.step_states[2] = StepKind::Tie;
    let before = sounding(&s, &r, &keys);
    let (after, n) = apply_repeats(&s, &r, &keys, Repeats::Retrigger).unwrap();
    assert_eq!(n, 1);
    assert_eq!(sounding(&s, &after, &keys), before);
    assert!(after.pitch_edits.iter().any(Option::is_some));
}

#[test]
fn all_notes_clears_the_loops_states() {
    let s = settings(&[("auto_steps", "off"), ("steps", "4")]);
    let mut r = Records::default();
    r.step_states[1] = StepKind::Rest;
    r.step_states[3] = StepKind::Tie;
    r.step_states[10] = StepKind::Rest; // beyond the loop: kept
    let (after, n) = apply_repeats(&s, &r, &[], Repeats::AllNotes).unwrap();
    assert_eq!(n, 2);
    assert_eq!(after.step_states[10], StepKind::Rest);
    assert!(apply_repeats(&s, &after, &[], Repeats::AllNotes).is_err());
}
