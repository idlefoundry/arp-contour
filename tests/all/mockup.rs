//! The mockup's own functions (Ohr's `docs/mockups/arpeggiator/source.html`), run in Node by
//! `fixtures/mockup/arpeggiator-mockup.mjs`, against this port.
use arp_contour::*;

fn check(path: &str) -> usize {
    let text = std::fs::read_to_string(path).unwrap();
    let cases: Vec<serde_json::Value> = serde_json::from_str(&text).unwrap();
    let mut failures = Vec::new();
    for c in &cases {
        let cfg = &c["cfg"];
        let flag = |k: &str| cfg[k].as_bool().unwrap();
        let shape = SHAPES
            .iter()
            .position(|s| *s == cfg["shape"].as_str().unwrap())
            .unwrap();
        let mut p = vec![0.0f32; 13];
        p[P_SHAPE] = shape as f32;
        p[P_RATE] = 5.0;
        p[P_STEPS] = cfg["steps"].as_f64().unwrap() as f32;
        p[P_AUTO] = f32::from(flag("auto"));
        p[P_OCTAVES] = cfg["octaves"].as_f64().unwrap() as f32;
        p[P_GATE] = 65.0;
        p[P_RESTS] = f32::from(flag("wait"));
        p[P_PITCH_INVERT] = f32::from(flag("inv"));
        p[P_PITCH_REVERSE] = f32::from(flag("rev"));
        p[P_VEL_INVERT] = f32::from(flag("vinv"));
        p[P_VEL_REVERSE] = f32::from(flag("vrev"));
        let s = Settings::from_params(&p);
        let points = |k: &str| -> Vec<Point> {
            cfg[k]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(i, v)| Point {
                    id: i as i64 + 1,
                    x: v[0].as_f64().unwrap(),
                    y: v[1].as_f64().unwrap(),
                })
                .collect()
        };
        let mut r = Records {
            pitch_points: points("points"),
            velocity_points: points("vpoints"),
            ..Records::default()
        };
        for e in cfg["edits"].as_array().unwrap() {
            r.pitch_edits[e[0].as_u64().unwrap() as usize] = Some(e[1].as_f64().unwrap());
        }
        for e in cfg["states"].as_array().unwrap() {
            r.step_states[e[0].as_u64().unwrap() as usize] =
                StepKind::from_name(e[1].as_str().unwrap()).unwrap();
        }
        let keys: Vec<u8> = cfg["held"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k.as_u64().unwrap() as u8)
            .collect();
        let observe = |r: &Records| {
            let mut pool = Pool::default();
            pool.build(&keys, s.octaves);
            let v = View::new(&s, r, &pool);
            let n = v.total() as i64;
            serde_json::json!({
                "total": n,
                "ranks": (0..n).map(|i| v.rank_for(i)).collect::<Vec<_>>(),
                "eff": (0..n).map(|i| v.effective_rank(i)).collect::<Vec<_>>(),
                "vel": (0..n).map(|i| v.velocity_at(i)).collect::<Vec<_>>(),
            })
        };
        if observe(&r) != c["before"] {
            failures.push(format!(
                "before {cfg}\n mockup {}\n port {}",
                c["before"],
                observe(&r)
            ));
            continue;
        }
        let Some(action) = cfg["action"].as_str() else {
            continue;
        };
        let action = match action {
            "retrigger" => Repeats::Retrigger,
            "hold" => Repeats::Tie,
            "mute" => Repeats::Mute,
            _ => Repeats::AllNotes,
        };
        // The mockup's refusals leave everything as it was.
        let after = match apply_repeats(&s, &r, &keys, action) {
            Ok((a, _)) => a,
            Err(_) => r.clone(),
        };
        let mut got = observe(&after);
        got["states"] = after
            .step_states
            .iter()
            .enumerate()
            .filter(|(_, k)| **k != StepKind::Note)
            .map(|(i, k)| serde_json::json!([i, k.name()]))
            .collect();
        got["edits"] = after
            .pitch_edits
            .iter()
            .enumerate()
            .filter_map(|(i, l)| l.map(|l| serde_json::json!([i, l])))
            .collect();
        got["points"] = after
            .pitch_points
            .iter()
            .map(|p| serde_json::json!([p.x, p.y]))
            .collect();
        let want = &c["after"];
        let close = |a: &serde_json::Value, b: &serde_json::Value| -> bool {
            match (a, b) {
                (serde_json::Value::Number(x), serde_json::Value::Number(y)) => {
                    (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-9
                }
                (serde_json::Value::Array(x), serde_json::Value::Array(y)) => {
                    x.len() == y.len() && x.iter().zip(y).all(|(a, b)| close_eq(a, b))
                }
                _ => a == b,
            }
        };
        fn close_eq(a: &serde_json::Value, b: &serde_json::Value) -> bool {
            match (a, b) {
                (serde_json::Value::Number(x), serde_json::Value::Number(y)) => {
                    (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-9
                }
                (serde_json::Value::Array(x), serde_json::Value::Array(y)) => {
                    x.len() == y.len() && x.iter().zip(y).all(|(a, b)| close_eq(a, b))
                }
                _ => a == b,
            }
        }
        let ok = ["total", "ranks", "eff", "vel", "states", "edits", "points"]
            .iter()
            .all(|k| close(&got[*k], &want[*k]));
        if !ok {
            failures.push(format!("after {cfg}\n mockup {want}\n port {got}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {}:\n{}",
        failures.len(),
        cases.len(),
        failures[..failures.len().min(3)].join("\n")
    );
    cases.len()
}

#[test]
fn the_port_matches_the_mockups_functions() {
    let path = std::env::var("ARP_MOCKUP_CASES").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/mockup/arpeggiator-mockup.json"
        )
        .into()
    });
    assert!(check(&path) > 100);
}
