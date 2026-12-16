//! The records' two stored forms: keyed scalars (lenient and strict) and bytes.
use super::*;
use arp_contour::{BYTES_VERSION, MAX_POINTS, Point, StepKind, preset_points};

fn sample() -> Records {
    let mut r = Records::default();
    r.pitch_edits[3] = Some(0.25);
    r.pitch_edits[63] = Some(1.0);
    r.step_states[5] = StepKind::Tie;
    r.step_states[62] = StepKind::Rest;
    r.velocity_points = vec![
        Point {
            id: 4,
            x: 0.5,
            y: 0.3,
        },
        Point {
            id: 9,
            x: 0.75,
            y: 0.01,
        },
    ];
    r
}

#[test]
fn records_round_trip_and_strict_validation_refuses_bad_rows() {
    let r = sample();
    let mut t = Table::new();
    write(&r, &mut t);
    assert_eq!(Records::validate(&pairs(&t)).unwrap(), r);
    assert_eq!(Records::parse(&pairs(&t)), r);
    let mut bad = t.clone();
    bad.insert("step_state.64".into(), Stored::Text("rest".into()));
    assert!(Records::validate(&pairs(&bad)).is_err());
}

#[test]
fn stored_record_keys_and_values_are_stable() {
    let mut t = Table::new();
    write(&sample(), &mut t);
    let keys: Vec<&str> = t.keys().map(String::as_str).collect();
    let mut want = vec![
        "pitch_edit.3",
        "pitch_edit.63",
        "pitch_edited",
        "pitch_preset",
        "step_state.5",
        "step_state.62",
        "velocity_point.4.x",
        "velocity_point.4.y",
        "velocity_point.9.x",
        "velocity_point.9.y",
    ];
    for id in 1..=7 {
        want.push(Box::leak(format!("pitch_point.{id}.x").into_boxed_str()));
        want.push(Box::leak(format!("pitch_point.{id}.y").into_boxed_str()));
    }
    want.sort_unstable();
    assert_eq!(keys, want);
    assert_eq!(t["pitch_preset"], Stored::Text("tide".into()));
    assert_eq!(t["pitch_edited"], Stored::Bool(false));
    assert_eq!(t["step_state.5"], Stored::Text("tie".into()));
    assert_eq!(t["step_state.62"], Stored::Text("rest".into()));
    assert_eq!(t["pitch_edit.3"], Stored::Number(0.25));
    assert_eq!(t["pitch_point.2.x"], Stored::Number(0.17));
    // Writing again replaces the families: a point, an edit or a state that is gone goes.
    t.insert("other".into(), Stored::Bool(true));
    write(&Records::default(), &mut t);
    assert!(t.contains_key("other"));
    assert!(!t.keys().any(|k| k.starts_with("velocity_point.")
        || k.starts_with("pitch_edit.")
        || k.starts_with("step_state.")));
    assert!(arp_contour::record_key("pitch_point.1.x"));
    assert!(!arp_contour::record_key("pitch_preset"));
}

#[test]
fn the_lenient_parser_skips_and_clamps_what_the_strict_one_refuses() {
    let refused = |rows: &[(&str, Scalar<'_>)]| Records::validate(rows).unwrap_err();
    // An unknown preset: refused; played with its name kept and no points.
    let rows = [("pitch_preset", Scalar::Text("spiral"))];
    assert_eq!(refused(&rows), "unknown pitch preset `spiral`");
    assert_eq!(Records::parse(&rows).pitch_preset, "spiral");
    assert!(Records::parse(&rows).pitch_points.is_empty());
    // No rows at all: the tide's name and no points (a store's defaults carry the points).
    assert!(Records::parse(&[]).pitch_points.is_empty());
    assert_eq!(Records::parse(&[]).pitch_preset, "tide");
    assert_eq!(Records::validate(&[]).unwrap(), Records::parse(&[]));
    // A property that is none of the arpeggiator's.
    let rows = [("colour", Scalar::Number(1.0))];
    assert_eq!(refused(&rows), "`colour`: not an Arpeggiator property");
    assert_eq!(Records::parse(&rows), Records::parse(&[]));
    // A point with half its coordinates, out of range, or keyed wrongly.
    let rows = [("pitch_point.3.x", Scalar::Number(0.5))];
    assert_eq!(refused(&rows), "pitch_point.3: needs x and y");
    assert!(Records::parse(&rows).pitch_points.is_empty());
    let rows = [
        ("velocity_point.2.x", Scalar::Number(1.5)),
        ("velocity_point.2.y", Scalar::Number(0.0)),
    ];
    assert_eq!(refused(&rows), "velocity_point.2: x is 0..1 and y 0.01..1");
    assert_eq!(
        Records::parse(&rows).velocity_points,
        [Point {
            id: 2,
            x: 1.0,
            y: 0.01
        }]
    );
    for key in [
        "pitch_point.0.x",
        "pitch_point.-1.y",
        "pitch_point.a.x",
        "pitch_point.1.z",
        "pitch_point.1",
    ] {
        let rows = [(key, Scalar::Number(0.5))];
        assert_eq!(
            refused(&rows),
            format!("`{key}`: a point's key is <id>.x or <id>.y, a number")
        );
        assert_eq!(Records::parse(&rows), Records::parse(&[]));
    }
    for value in [
        Scalar::Number(f64::NAN),
        Scalar::Number(f64::INFINITY),
        Scalar::Text("0.5"),
        Scalar::Bool(true),
        Scalar::Other,
    ] {
        let rows = [("pitch_point.1.x", value)];
        assert!(Records::validate(&rows).is_err());
        assert_eq!(Records::parse(&rows), Records::parse(&[]));
    }
    // Pitch edits and step states.
    let rows = [("pitch_edit.2", Scalar::Number(1.5))];
    assert_eq!(
        refused(&rows),
        "`pitch_edit.2`: a pitch edit's level is 0..1"
    );
    assert_eq!(Records::parse(&rows).pitch_edits[2], Some(1.0));
    let rows = [("pitch_edit.64", Scalar::Number(0.5))];
    assert_eq!(
        refused(&rows),
        "`pitch_edit.64`: a pitch edit is step 0..63 = level 0..1"
    );
    assert_eq!(Records::parse(&rows), Records::parse(&[]));
    for (key, value) in [
        ("step_state.3", Scalar::Text("note")),
        ("step_state.3", Scalar::Text("held")),
        ("step_state.3", Scalar::Number(1.0)),
        ("step_state.x", Scalar::Text("rest")),
    ] {
        let rows = [(key, value)];
        assert_eq!(
            refused(&rows),
            format!("`{key}`: a step state is step 0..63 = rest or tie")
        );
        assert_eq!(Records::parse(&rows), Records::parse(&[]));
    }
    // The first fault in the store's order is the reason; an unknown preset comes first.
    let rows = [
        ("colour", Scalar::Number(1.0)),
        ("pitch_edit.64", Scalar::Number(0.5)),
    ];
    assert_eq!(
        Records::validate(&rows).unwrap_err(),
        "`colour`: not an Arpeggiator property"
    );
    let rows = [
        ("colour", Scalar::Number(1.0)),
        ("pitch_preset", Scalar::Text("spiral")),
    ];
    assert_eq!(
        Records::validate(&rows).unwrap_err(),
        "unknown pitch preset `spiral`"
    );
}

#[test]
fn more_points_than_the_most_are_refused_or_cut() {
    let mut t = Table::new();
    for id in 1..=MAX_POINTS as i64 + 3 {
        t.insert(
            format!("pitch_point.{id}.x"),
            Stored::Number(id as f64 / 200.0),
        );
        t.insert(format!("pitch_point.{id}.y"), Stored::Number(0.5));
    }
    assert_eq!(
        Records::validate(&pairs(&t)).unwrap_err(),
        "pitch_point: at most 128 points"
    );
    // The lenient parser keeps the lowest ids.
    let r = Records::parse(&pairs(&t));
    assert_eq!(r.pitch_points.len(), MAX_POINTS);
    assert_eq!(r.pitch_points.iter().map(|p| p.id).max(), Some(128));
}

#[test]
fn points_come_back_sorted_by_x_then_id() {
    let rows = [
        ("pitch_point.5.x", Scalar::Number(0.5)),
        ("pitch_point.5.y", Scalar::Number(0.1)),
        ("pitch_point.2.x", Scalar::Number(0.5)),
        ("pitch_point.2.y", Scalar::Number(0.2)),
        ("pitch_point.9.x", Scalar::Number(0.0)),
        ("pitch_point.9.y", Scalar::Number(0.3)),
    ];
    let r = Records::validate(&rows).unwrap();
    let ids: Vec<i64> = r.pitch_points.iter().map(|p| p.id).collect();
    assert_eq!(ids, [9, 2, 5]);
}

#[test]
fn a_preset_replaces_the_contour_and_clears_edited() {
    let mut r = Records::default();
    r.pitch_edited = true;
    r.set_pitch_preset("arch").unwrap();
    assert_eq!(r.pitch_points, preset_points("arch").unwrap());
    assert_eq!((r.pitch_preset.as_str(), r.pitch_edited), ("arch", false));
    assert_eq!(
        r.set_pitch_preset("spiral").unwrap_err(),
        "no preset `spiral`"
    );
    assert_eq!(r.pitch_preset, "arch");
}

#[test]
fn bytes_round_trip() {
    for r in [Records::default(), sample(), Records::parse(&[])] {
        let bytes = r.to_bytes();
        assert_eq!(&bytes[..5], [b'a', b'r', b'p', b'c', BYTES_VERSION]);
        assert_eq!(Records::from_bytes(&bytes).unwrap(), r);
    }
    // The full size: every point, edit and state.
    let mut full = Records::default();
    full.pitch_points = (1..=MAX_POINTS as i64)
        .map(|id| Point {
            id,
            x: (id - 1) as f64 / 127.0,
            y: 1.0 / id as f64,
        })
        .collect();
    full.velocity_points = full
        .pitch_points
        .iter()
        .map(|p| Point {
            y: p.y.max(0.01),
            ..*p
        })
        .collect();
    for s in 0..64 {
        full.pitch_edits[s] = Some(s as f64 / 63.0);
        full.step_states[s] = [StepKind::Note, StepKind::Rest, StepKind::Tie][s % 3];
    }
    full.pitch_preset = "zigzag".into();
    full.pitch_edited = true;
    assert_eq!(Records::from_bytes(&full.to_bytes()).unwrap(), full);
}

#[test]
fn bytes_that_are_not_records_are_refused_and_values_are_made_safe() {
    let good = sample().to_bytes();
    assert!(Records::from_bytes(&[]).is_err());
    for cut in 0..good.len() {
        assert!(Records::from_bytes(&good[..cut]).is_err(), "cut at {cut}");
    }
    let mut longer = good.clone();
    longer.push(0);
    assert_eq!(
        Records::from_bytes(&longer).unwrap_err(),
        "arpeggiator records: bytes after the end"
    );
    let mut magic = good.clone();
    magic[0] = b'x';
    assert!(Records::from_bytes(&magic).is_err());
    let mut version = good.clone();
    version[4] = BYTES_VERSION + 1;
    assert_eq!(
        Records::from_bytes(&version).unwrap_err(),
        "arpeggiator records: version 2, this reads 1"
    );
    // A state that is none of the three (the last byte holds steps 60..63).
    let mut state = good.clone();
    *state.last_mut().unwrap() = 0b1100_0000;
    assert!(Records::from_bytes(&state).is_err());
    // Values out of range come back as the lenient parser gives them.
    let mut wild = Records::default();
    wild.pitch_points = vec![
        Point {
            id: 1,
            x: -3.0,
            y: 7.0,
        },
        Point {
            id: 0,
            x: 0.5,
            y: 0.5,
        },
        Point {
            id: 2,
            x: f64::NAN,
            y: 0.5,
        },
    ];
    wild.pitch_edits[1] = Some(9.0);
    let back = Records::from_bytes(&wild.to_bytes()).unwrap();
    assert_eq!(
        back.pitch_points,
        [Point {
            id: 1,
            x: 0.0,
            y: 1.0
        }]
    );
    assert_eq!(back.pitch_edits[1], Some(1.0));
}
