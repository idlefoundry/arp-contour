//! The golden fixture (`fixtures/golden/*.json`, format in the README): what the kernel
//! plays for a set of cases, committed, so that Ohr's wrapper and Olifant replay the same
//! cases and prove they play the same notes.
//!
//! Two tests. One replays every committed case from its JSON alone, at each of its block
//! sizes, as another crate would. The other holds the cases' definitions and checks that
//! the committed files are exactly what they give; with `ARP_CONTOUR_BLESS=1` it writes
//! them (and `src/golden.rs`) instead:
//!
//! ```text
//! ARP_CONTOUR_BLESS=1 cargo test --test all golden::the_committed_fixture
//! cargo test
//! ```
use super::*;
use arp_contour::{Point, StepKind};
use serde_json::Value as J;
use std::fmt::Write as _;
use std::path::PathBuf;

const FORMAT: u64 = 1;
const BLOCKS: [i64; 6] = [1, 7, 31, 32, 1000, 96_000];

#[derive(Debug, Clone, PartialEq)]
struct Change {
    frame: i64,
    settings: Option<Settings>,
    records: Option<Records>,
}

#[derive(Debug, Clone, PartialEq)]
struct Case {
    name: String,
    about: String,
    sample_rate: f32,
    frames: i64,
    blocks: Vec<i64>,
    /// (from this frame on, BPM); the first at frame 0.
    tempo: Vec<(i64, f64)>,
    settings: Settings,
    records: Records,
    changes: Vec<Change>,
    keys: Vec<KeyEvent>,
}

#[derive(Debug, Clone, PartialEq)]
struct Outcome {
    events: Vec<Played>,
    rejected: u64,
}

/// Plays a case in blocks of `block` frames. A block never spans a change: it ends at the
/// change's frame, and the change applies before that frame is processed. `carry` makes a
/// fresh kernel for a change of records and carries the running state into it (as Ohr's
/// prepared edit does) instead of swapping the records in place.
fn run(case: &Case, block: i64, carry: bool) -> Outcome {
    let mut m = Arp::new(case.sample_rate);
    drop(m.swap_records(Box::new(case.records.clone())));
    let mut s = case.settings;
    let tempo = |frame: i64| {
        case.tempo
            .iter()
            .rev()
            .find(|(from, _)| *from <= frame)
            .map(|(_, bpm)| *bpm)
    };
    let mut out = Outcome {
        events: Vec::new(),
        rejected: 0,
    };
    let (mut from, mut next) = (0, 0);
    while from < case.frames {
        while let Some(c) = case.changes.get(next).filter(|c| c.frame <= from) {
            if let Some(settings) = c.settings {
                s = settings;
            }
            if let Some(records) = &c.records {
                if carry {
                    let mut fresh = Arp::new(case.sample_rate);
                    drop(fresh.swap_records(Box::new(records.clone())));
                    fresh.carry_from(&mut m);
                    m = fresh;
                } else {
                    drop(m.swap_records(Box::new(records.clone())));
                }
            }
            next += 1;
        }
        let mut to = (from + block).min(case.frames);
        if let Some(c) = case.changes.get(next) {
            to = to.min(c.frame);
        }
        let chunk: Vec<KeyEvent> = case
            .keys
            .iter()
            .filter(|e| e.frame >= from && e.frame < to)
            .copied()
            .collect();
        out.rejected += m.process(from, to, &tempo, &chunk, &s, &mut |e| {
            assert!(e.frame >= from && e.frame < to);
            assert_eq!(e.tag, 0);
            out.events.push(e);
        });
        from = to;
    }
    assert_eq!(out.rejected, m.rejected());
    out
}

// ---------------------------------------------------------------------------------------
// Writing.

/// A float as JSON: the shortest text that reads back as the same f64.
fn num(x: f64) -> String {
    serde_json::to_string(&x).unwrap()
}

fn text(s: &str) -> String {
    serde_json::to_string(s).unwrap()
}

fn params_json(s: &Settings) -> String {
    let p: Vec<String> = s.to_params().iter().map(|v| num(f64::from(*v))).collect();
    format!("[{}]", p.join(", "))
}

fn settings_json(s: &Settings) -> String {
    format!(
        "{{\"shape\": {}, \"rate\": {}, \"steps\": {}, \"auto_steps\": {}, \"octaves\": {}, \
         \"gate\": {}, \"swing\": {}, \"rests_ties\": {}, \"hold\": {}, \"pitch_invert\": {}, \
         \"pitch_reverse\": {}, \"velocity_invert\": {}, \"velocity_reverse\": {}}}",
        text(SHAPES[s.shape as usize]),
        text(RATES[s.rate]),
        s.steps,
        s.auto_steps,
        s.octaves,
        num(s.gate),
        num(s.swing),
        text(if s.wait { "wait" } else { "skip" }),
        s.hold,
        s.pitch_invert,
        s.pitch_reverse,
        s.velocity_invert,
        s.velocity_reverse,
    )
}

/// The records as an object of Ohr's stored keys, a key a line.
fn records_json(r: &Records, indent: &str) -> String {
    let mut t = Table::new();
    write(r, &mut t);
    let rows: Vec<String> = t
        .iter()
        .map(|(k, v)| {
            let v = match v {
                Stored::Number(n) => num(*n),
                Stored::Bool(b) => b.to_string(),
                Stored::Text(s) => text(s),
            };
            format!("{indent}  {}: {v}", text(k))
        })
        .collect();
    format!("{{\n{}\n{indent}}}", rows.join(",\n"))
}

fn to_json(case: &Case, outcome: &Outcome) -> String {
    let mut o = String::new();
    let list = |v: &[i64]| v.iter().map(i64::to_string).collect::<Vec<_>>().join(", ");
    writeln!(o, "{{").unwrap();
    writeln!(o, "  \"format\": {FORMAT},").unwrap();
    writeln!(o, "  \"name\": {},", text(&case.name)).unwrap();
    writeln!(o, "  \"about\": {},", text(&case.about)).unwrap();
    writeln!(
        o,
        "  \"sample_rate\": {},",
        num(f64::from(case.sample_rate))
    )
    .unwrap();
    writeln!(o, "  \"frames\": {},", case.frames).unwrap();
    writeln!(o, "  \"blocks\": [{}],", list(&case.blocks)).unwrap();
    let tempo: Vec<String> = case
        .tempo
        .iter()
        .map(|(f, b)| format!("[{f}, {}]", num(*b)))
        .collect();
    writeln!(o, "  \"tempo\": [{}],", tempo.join(", ")).unwrap();
    writeln!(o, "  \"params\": {},", params_json(&case.settings)).unwrap();
    writeln!(o, "  \"settings\": {},", settings_json(&case.settings)).unwrap();
    writeln!(o, "  \"records\": {},", records_json(&case.records, "  ")).unwrap();
    if case.changes.is_empty() {
        writeln!(o, "  \"changes\": [],").unwrap();
    } else {
        writeln!(o, "  \"changes\": [").unwrap();
        for (i, c) in case.changes.iter().enumerate() {
            write!(o, "    {{\n      \"frame\": {}", c.frame).unwrap();
            if let Some(s) = &c.settings {
                write!(o, ",\n      \"params\": {}", params_json(s)).unwrap();
                write!(o, ",\n      \"settings\": {}", settings_json(s)).unwrap();
            }
            if let Some(r) = &c.records {
                write!(o, ",\n      \"records\": {}", records_json(r, "      ")).unwrap();
            }
            let comma = if i + 1 < case.changes.len() { "," } else { "" };
            writeln!(o, "\n    }}{comma}").unwrap();
        }
        writeln!(o, "  ],").unwrap();
    }
    writeln!(o, "  \"keys\": [").unwrap();
    for (i, k) in case.keys.iter().enumerate() {
        let comma = if i + 1 < case.keys.len() { "," } else { "" };
        writeln!(
            o,
            "    {{\"frame\": {}, \"on\": {}, \"key\": {}, \"velocity\": {}, \"channel\": {}, \
             \"id\": \"{}\"}}{comma}",
            k.frame,
            k.on,
            k.key,
            num(f64::from(k.velocity)),
            k.channel,
            k.id
        )
        .unwrap();
    }
    writeln!(o, "  ],").unwrap();
    writeln!(o, "  \"events\": [").unwrap();
    for (i, e) in outcome.events.iter().enumerate() {
        let comma = if i + 1 < outcome.events.len() {
            ","
        } else {
            ""
        };
        writeln!(
            o,
            "    {{\"frame\": {}, \"on\": {}, \"key\": {}, \"velocity\": {}, \"channel\": {}, \
             \"serial\": {}, \"source\": \"{}\"}}{comma}",
            e.frame,
            e.on,
            e.key,
            num(f64::from(e.velocity)),
            e.channel,
            e.serial,
            e.source
        )
        .unwrap();
    }
    writeln!(o, "  ],").unwrap();
    writeln!(o, "  \"rejected\": {}", outcome.rejected).unwrap();
    writeln!(o, "}}").unwrap();
    o
}

// ---------------------------------------------------------------------------------------
// Reading, from the JSON alone (what another crate's replay does).

fn settings_from(j: &J) -> Settings {
    let p: Vec<f32> = j["params"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap() as f32)
        .collect();
    let s = Settings::from_params(&p);
    // The named settings say the same as the parameter values.
    let named = &j["settings"];
    let flag = |k: &str| named[k].as_bool().unwrap();
    let whole = |k: &str| named[k].as_u64().unwrap() as usize;
    let want = Settings {
        shape: s.shape,
        rate: RATES
            .iter()
            .position(|r| *r == named["rate"].as_str().unwrap())
            .unwrap(),
        steps: whole("steps"),
        auto_steps: flag("auto_steps"),
        octaves: whole("octaves"),
        gate: named["gate"].as_f64().unwrap(),
        swing: named["swing"].as_f64().unwrap(),
        wait: named["rests_ties"].as_str().unwrap() == "wait",
        hold: flag("hold"),
        pitch_invert: flag("pitch_invert"),
        pitch_reverse: flag("pitch_reverse"),
        velocity_invert: flag("velocity_invert"),
        velocity_reverse: flag("velocity_reverse"),
    };
    assert_eq!(s, want);
    assert_eq!(SHAPES[s.shape as usize], named["shape"].as_str().unwrap());
    s
}

fn records_from(j: &J) -> Records {
    let rows: Vec<(&str, Scalar<'_>)> = j
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| {
            let v = match v {
                J::Number(n) => Scalar::Number(n.as_f64().unwrap()),
                J::Bool(b) => Scalar::Bool(*b),
                J::String(s) => Scalar::Text(s),
                _ => Scalar::Other,
            };
            (k.as_str(), v)
        })
        .collect();
    Records::validate(&rows).unwrap()
}

fn id(j: &J) -> u128 {
    j.as_str().unwrap().parse().unwrap()
}

fn parse(text: &str) -> (Case, Outcome) {
    let j: J = serde_json::from_str(text).unwrap();
    assert_eq!(j["format"].as_u64(), Some(FORMAT));
    let whole = |v: &J| v.as_i64().unwrap();
    let case = Case {
        name: j["name"].as_str().unwrap().into(),
        about: j["about"].as_str().unwrap().into(),
        sample_rate: j["sample_rate"].as_f64().unwrap() as f32,
        frames: whole(&j["frames"]),
        blocks: j["blocks"].as_array().unwrap().iter().map(whole).collect(),
        tempo: j["tempo"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| (whole(&t[0]), t[1].as_f64().unwrap()))
            .collect(),
        settings: settings_from(&j),
        records: records_from(&j["records"]),
        changes: j["changes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| Change {
                frame: whole(&c["frame"]),
                settings: c.get("params").map(|_| settings_from(c)),
                records: c.get("records").map(records_from),
            })
            .collect(),
        keys: j["keys"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| KeyEvent {
                frame: whole(&k["frame"]),
                on: k["on"].as_bool().unwrap(),
                key: k["key"].as_u64().unwrap() as u8,
                velocity: k["velocity"].as_f64().unwrap() as f32,
                channel: k["channel"].as_u64().unwrap() as u8,
                id: id(&k["id"]),
            })
            .collect(),
    };
    let outcome = Outcome {
        events: j["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| Played {
                frame: whole(&e["frame"]),
                on: e["on"].as_bool().unwrap(),
                key: e["key"].as_u64().unwrap() as u8,
                velocity: e["velocity"].as_f64().unwrap() as f32,
                channel: e["channel"].as_u64().unwrap() as u8,
                serial: e["serial"].as_u64().unwrap(),
                source: id(&e["source"]),
                tag: 0,
            })
            .collect(),
        rejected: j["rejected"].as_u64().unwrap(),
    };
    (case, outcome)
}

#[test]
fn every_committed_case_replays_from_its_json_at_every_block_size() {
    let cases = arp_contour::golden::CASES;
    assert!(cases.len() >= 30, "{} cases", cases.len());
    for (name, text) in cases {
        let (case, want) = parse(text);
        assert_eq!(case.name, *name);
        assert_eq!(case.blocks, BLOCKS, "{name}");
        // What a reader may rely on.
        assert_eq!(case.tempo[0].0, 0, "{name}");
        assert!(case.keys.windows(2).all(|w| w[0].frame <= w[1].frame));
        assert!(
            case.keys
                .iter()
                .all(|k| (0..case.frames).contains(&k.frame))
        );
        assert!(case.changes.windows(2).all(|w| w[0].frame < w[1].frame));
        assert!(
            case.changes
                .iter()
                .all(|c| c.frame > 0 && c.frame < case.frames)
        );
        assert!(want.events.windows(2).all(|w| w[0].frame <= w[1].frame));
        for &block in &case.blocks {
            let got = run(&case, block, false);
            assert_eq!(got, want, "{name}, block {block}");
        }
        // A change of records by a fresh kernel and a carry gives the same.
        if case.changes.iter().any(|c| c.records.is_some()) {
            for block in [7, 1000] {
                assert_eq!(run(&case, block, true), want, "{name}, carried, {block}");
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// The cases.

fn k(frame: i64, on: bool, key: u8, velocity: f32, channel: u8, id: u128) -> KeyEvent {
    KeyEvent {
        frame,
        on,
        key,
        velocity,
        channel,
        id,
    }
}

/// `keys` pressed at `from` and released at `until`, ids from 1 in their order.
fn held(keys: &[u8], from: i64, until: i64) -> Vec<KeyEvent> {
    let mut v: Vec<KeyEvent> = keys
        .iter()
        .enumerate()
        .map(|(i, &key)| k(from, true, key, 0.8, 0, i as u128 + 1))
        .collect();
    v.extend(
        keys.iter()
            .enumerate()
            .map(|(i, &key)| k(until, false, key, 0.0, 0, i as u128 + 1)),
    );
    v
}

const CMAJ7: [u8; 4] = [48, 52, 55, 59];

fn case(name: &str, about: &str, set: &[(&str, &str)], mut keys: Vec<KeyEvent>) -> Case {
    // By frame, in the order given within one.
    keys.sort_by_key(|e| e.frame);
    Case {
        name: name.into(),
        about: about.into(),
        sample_rate: 48_000.0,
        frames: 96_000,
        blocks: BLOCKS.to_vec(),
        tempo: vec![(0, 120.0)],
        settings: settings(set),
        records: Records::default(),
        changes: Vec::new(),
        keys,
    }
}

fn point(id: i64, x: f64, y: f64) -> Point {
    Point { id, x, y }
}

fn cases() -> Vec<Case> {
    let mut all = Vec::new();
    let chord = || held(&CMAJ7, 0, 84_000);

    // Every shape, each at another rate.
    all.push(case(
        "shape_up",
        "Up over two octaves at sixteenths, the defaults: an automatic loop of eight.",
        &[],
        chord(),
    ));
    all.push(case(
        "shape_down",
        "Down over one octave at eighths.",
        &[("shape", "down"), ("rate", "8"), ("octaves", "1")],
        chord(),
    ));
    all.push(case(
        "shape_up_down",
        "Up and down over two octaves at sixteenth triplets: a loop of fourteen.",
        &[("shape", "up_down"), ("rate", "16t")],
        chord(),
    ));
    let mut c = case(
        "shape_converge",
        "Converge over one octave at thirty-seconds.",
        &[("shape", "converge"), ("rate", "32"), ("octaves", "1")],
        held(&CMAJ7, 0, 40_000),
    );
    c.frames = 48_000;
    all.push(c);
    all.push(case(
        "shape_diverge",
        "Diverge over three octaves at eighth triplets.",
        &[("shape", "diverge"), ("rate", "8t"), ("octaves", "3")],
        chord(),
    ));
    all.push(case(
        "shape_low_up",
        "The lowest tone between each of the others, at dotted sixteenths.",
        &[("shape", "low_up"), ("rate", "16d")],
        chord(),
    ));
    let mut c = case(
        "shape_random_once",
        "The fixed shuffle of eight tones, at thirty-second triplets.",
        &[("shape", "random_once"), ("rate", "32t")],
        held(&CMAJ7, 0, 40_000),
    );
    c.frames = 48_000;
    all.push(c);
    all.push(case(
        "rate_quarter",
        "Quarter notes: three keys, one octave.",
        &[("rate", "4"), ("octaves", "1")],
        held(&[60, 64, 67], 0, 90_000),
    ));
    all.push(case(
        "rate_dotted_eighth",
        "Dotted eighths, up and down.",
        &[("rate", "8d"), ("shape", "up_down"), ("octaves", "1")],
        chord(),
    ));

    // Drawn contours.
    all.push(case(
        "drawn_tide",
        "The drawn contour as a new device has it: the tide preset over eight steps.",
        &[("shape", "drawn")],
        chord(),
    ));
    let mut c = case(
        "drawn_zigzag",
        "The zigzag preset over sixteen steps at thirty-seconds.",
        &[("shape", "drawn"), ("steps", "16"), ("rate", "32")],
        chord(),
    );
    c.records.set_pitch_preset("zigzag").unwrap();
    all.push(c);
    let mut c = case(
        "drawn_by_hand",
        "A contour drawn by hand (point ids as edits leave them) over twelve steps and three \
         octaves, with a rest and a tie.",
        &[
            ("shape", "drawn"),
            ("steps", "12"),
            ("octaves", "3"),
            ("rate", "16t"),
        ],
        chord(),
    );
    c.records.pitch_points = vec![
        point(1, 0.0, 0.5),
        point(12, 0.1, 0.95),
        point(9, 0.33, 0.2),
        point(15, 0.34, 0.8),
        point(3, 0.6, 0.0),
        point(14, 0.85, 1.0),
        point(7, 1.0, 0.4),
    ];
    c.records.pitch_edited = true;
    c.records.step_states[5] = StepKind::Rest;
    c.records.step_states[9] = StepKind::Tie;
    all.push(c);
    all.push(case(
        "drawn_invert_reverse",
        "The tide mirrored and backwards over eleven steps.",
        &[
            ("shape", "drawn"),
            ("steps", "11"),
            ("pitch_invert", "on"),
            ("pitch_reverse", "on"),
        ],
        chord(),
    ));
    let mut c = case(
        "drawn_64_steps",
        "The longest loop: the arch over sixty-four steps and four octaves, played past its \
         end.",
        &[
            ("shape", "drawn"),
            ("steps", "64"),
            ("octaves", "4"),
            ("rate", "32t"),
        ],
        held(&CMAJ7, 0, 140_000),
    );
    c.frames = 144_000;
    c.records.set_pitch_preset("arch").unwrap();
    all.push(c);

    // Rests, ties and pitch edits.
    let states = |r: &mut Records| {
        r.step_states[1] = StepKind::Rest;
        r.step_states[3] = StepKind::Tie;
        r.step_states[4] = StepKind::Tie;
        r.step_states[6] = StepKind::Rest;
        r.pitch_edits[2] = Some(0.9);
        r.pitch_edits[7] = Some(0.1);
    };
    for (name, about, mode) in [
        (
            "rests_ties_skip",
            "A rest, a run of two ties, a rest and two pitch edits in a loop of eight; rests \
             and ties skip their place in the order.",
            "skip",
        ),
        (
            "rests_ties_wait",
            "The same loop with rests and ties waiting: the order goes on where it stopped.",
            "wait",
        ),
    ] {
        let mut c = case(
            name,
            about,
            &[("auto_steps", "off"), ("steps", "8"), ("rests_ties", mode)],
            chord(),
        );
        states(&mut c.records);
        all.push(c);
    }
    let mut c = case(
        "ties_across_the_loop",
        "Ties on the last and the first step of a loop of four: the note of step 3 sounds on \
         through the loop's end into step 2.",
        &[("auto_steps", "off"), ("steps", "4"), ("octaves", "1")],
        chord(),
    );
    c.records.step_states[3] = StepKind::Tie;
    c.records.step_states[0] = StepKind::Tie;
    all.push(c);
    let mut c = case(
        "order_invert_reverse",
        "Up and down mirrored and backwards in a loop of ten, with rests, ties and edits \
         (reverse plays those backwards too), waiting.",
        &[
            ("shape", "up_down"),
            ("auto_steps", "off"),
            ("steps", "10"),
            ("pitch_invert", "on"),
            ("pitch_reverse", "on"),
            ("rests_ties", "wait"),
        ],
        chord(),
    );
    states(&mut c.records);
    all.push(c);

    // Swing and gate.
    let mut keys = held(&[48, 55, 63], 0, 13 * 6000 + 17);
    keys.push(k(5 * 6000 + 123, true, 70, 0.4, 0, 9));
    keys.push(k(9 * 6000 + 7, false, 70, 0.0, 0, 9));
    let mut c = case(
        "swing_33",
        "Swing of 33 % at sixteenth triplets with a gate of 120 %, a tie and a rest; a key \
         joins and leaves on the way.",
        &[
            ("shape", "converge"),
            ("swing", "33"),
            ("gate", "120"),
            ("rate", "16t"),
        ],
        keys,
    );
    c.records.step_states[2] = StepKind::Tie;
    c.records.step_states[4] = StepKind::Rest;
    all.push(c);
    all.push(case(
        "swing_60_odd_loop",
        "The most swing on a loop of three: which steps are late changes each time round.",
        &[("swing", "60"), ("octaves", "1"), ("gate", "100")],
        held(&[60, 64, 67], 0, 84_000),
    ));
    let mut c = case(
        "swing_drawn",
        "Swing moves a drawn contour's odd steps late and samples it where it always did.",
        &[
            ("shape", "drawn"),
            ("swing", "45"),
            ("steps", "8"),
            ("octaves", "1"),
        ],
        chord(),
    );
    c.records.set_pitch_preset("rise").unwrap();
    all.push(c);
    all.push(case(
        "gate_10",
        "The shortest gate.",
        &[("gate", "10")],
        chord(),
    ));
    let mut c = case(
        "gate_150",
        "The longest gate on one key: each note ends after the next of the same pitch has \
         started, but before a rest it stops at the rest.",
        &[
            ("gate", "150"),
            ("octaves", "1"),
            ("auto_steps", "off"),
            ("steps", "4"),
        ],
        held(&[60], 0, 84_000),
    );
    c.records.step_states[2] = StepKind::Rest;
    all.push(c);
    all.push(case(
        "gate_37_5_swing_20",
        "A gate of 37.5 % with a swing of 20 % at 97.3 BPM and 44.1 kHz: nothing lands on a \
         round frame.",
        &[("gate", "37.5"), ("swing", "20"), ("shape", "up_down")],
        held(&CMAJ7, 441, 80_000),
    ));
    {
        let c = all.last_mut().unwrap();
        c.sample_rate = 44_100.0;
        c.frames = 88_200;
        c.tempo = vec![(0, 97.3)];
    }

    // Octaves.
    all.push(case(
        "octaves_1",
        "One octave: the chord itself.",
        &[("octaves", "1")],
        chord(),
    ));
    all.push(case(
        "octaves_4_top",
        "Four octaves near the top of the range: tones past key 127 are left out, and a tone \
         two keys share comes from the first in the pool's order.",
        &[("octaves", "4"), ("rate", "32")],
        held(&[100, 107, 112, 124], 0, 84_000),
    ));
    all.push(case(
        "one_step",
        "A loop of one step: the lowest tone every sixteenth, never swung.",
        &[("auto_steps", "off"), ("steps", "1"), ("swing", "50")],
        chord(),
    ));

    // Hold.
    let mut keys = held(&[60, 64, 67], 0, 9000);
    // A new chord replaces the latch; its second key joins while the first is down.
    keys.push(k(40_000, true, 62, 0.5, 0, 10));
    keys.push(k(41_000, true, 69, 0.6, 0, 11));
    keys.push(k(42_000, false, 62, 0.0, 0, 10));
    keys.push(k(43_000, false, 69, 0.0, 0, 11));
    let mut c = case(
        "hold",
        "Hold latches the chord past its release; a new chord restarts from step 1 and \
         replaces it; turning Hold off drops the latched keys and the sequence stops.",
        &[("octaves", "1"), ("hold", "on")],
        keys,
    );
    c.changes.push(Change {
        frame: 70_016,
        settings: Some(settings(&[("octaves", "1")])),
        records: None,
    });
    all.push(c);

    // The velocity contour.
    let velocity_keys = || {
        vec![
            k(0, true, 48, 0.8, 0, 1),
            k(0, true, 52, 0.5, 1, 2),
            k(0, true, 55, 1.0, 2, 3),
            // So soft that the contour would take it under the quietest velocity.
            k(0, true, 59, 0.008, 15, 4),
            k(84_000, false, 48, 0.0, 0, 1),
            k(84_000, false, 52, 0.0, 1, 2),
            k(84_000, false, 55, 0.0, 2, 3),
            k(84_000, false, 59, 0.0, 15, 4),
        ]
    };
    let contour = |r: &mut Records| {
        r.velocity_points = vec![point(1, 0.0, 1.0), point(2, 0.4, 0.3), point(3, 1.0, 0.7)];
    };
    let mut c = case(
        "velocity_contour",
        "A velocity contour scales each key's own velocity, never under 1/127; a note takes \
         its key's channel.",
        &[("octaves", "1"), ("auto_steps", "off"), ("steps", "8")],
        velocity_keys(),
    );
    contour(&mut c.records);
    all.push(c);
    let mut c = case(
        "velocity_invert_reverse",
        "The velocity contour mirrored and backwards, the pitch order untouched.",
        &[
            ("octaves", "1"),
            ("auto_steps", "off"),
            ("steps", "8"),
            ("velocity_invert", "on"),
            ("velocity_reverse", "on"),
        ],
        velocity_keys(),
    );
    contour(&mut c.records);
    all.push(c);

    // Keys, tempo and edits while it runs.
    let keys = vec![
        // C alone, off any grid; E joins: no restart.
        k(1000, true, 60, 0.8, 0, 1),
        k(9000, true, 64, 0.7, 0, 2),
        // The same key from another source: one tone, from the first.
        k(15_000, true, 64, 0.2, 3, 3),
        k(20_000, false, 60, 0.0, 0, 1),
        k(20_000, false, 64, 0.0, 0, 2),
        k(26_000, false, 64, 0.0, 3, 3),
        // All released: the next key starts again from step 1 at its frame.
        k(30_001, true, 67, 0.9, 0, 4),
        // Released and pressed again at one frame, the release first: it carries on.
        k(40_000, false, 67, 0.0, 0, 4),
        k(40_000, true, 72, 0.9, 0, 5),
        // Pressed and released at one frame: nothing sounds (the step comes after the
        // frame's keys).
        k(50_000, false, 72, 0.0, 0, 5),
        k(60_007, true, 55, 0.6, 0, 6),
        k(60_007, false, 55, 0.0, 0, 6),
        // A release of a key that is not held is nothing.
        k(61_000, false, 55, 0.0, 0, 6),
        k(70_000, true, 50, 0.6, 0, 7),
        k(70_000, true, 53, 0.6, 0, 8),
        k(90_000, false, 50, 0.0, 0, 7),
        k(90_000, false, 53, 0.0, 0, 8),
    ];
    all.push(case(
        "keys_join_leave_restart",
        "Keys joining a running sequence, leaving it, and starting a new one from step 1 at \
         their own frame.",
        &[("octaves", "1")],
        keys,
    ));
    let mut c = case(
        "tempo_changes",
        "120 BPM, then 90 from frame 24 000 and 174.5 from 48 000: steps and note ends \
         follow the tempo from the cell where it changes.",
        &[("gate", "120")],
        chord(),
    );
    c.tempo = vec![(0, 120.0), (24_000, 90.0), (48_000, 174.5)];
    all.push(c);
    let mut c = case(
        "records_change",
        "The records change twice while a chord is held (rests and ties, then a drawn \
         zigzag), and the settings with the second: the chord, the sounding notes and the \
         clock carry on.",
        &[("auto_steps", "off"), ("steps", "8")],
        chord(),
    );
    let mut first = Records::default();
    states(&mut first);
    let mut second = first.clone();
    second.set_pitch_preset("zigzag").unwrap();
    second.velocity_points = vec![point(1, 0.0, 0.2), point(2, 1.0, 1.0)];
    c.changes = vec![
        Change {
            frame: 27_000,
            settings: None,
            records: Some(first),
        },
        Change {
            frame: 51_017,
            settings: Some(settings(&[
                ("shape", "drawn"),
                ("steps", "6"),
                ("rate", "16t"),
            ])),
            records: Some(second),
        },
    ];
    all.push(c);
    all.push(case(
        "settings_change",
        "Rate, shape, octaves and swing change while a chord is held: the next step is \
         where the new rate puts it on the same clock.",
        &[],
        chord(),
    ));
    all.last_mut().unwrap().changes = vec![
        Change {
            frame: 20_000,
            settings: Some(settings(&[("rate", "8t"), ("shape", "down")])),
            records: None,
        },
        Change {
            frame: 50_000,
            settings: Some(settings(&[
                ("rate", "32"),
                ("octaves", "3"),
                ("swing", "30"),
            ])),
            records: None,
        },
    ];
    // Ends due at exactly the same beat: a gate of 150 % then of 50 % makes steps 0 and 1
    // (and 2 and 3, ...) end together. Their order is by the top 32 bits of the source
    // key's id, then by serial.
    let high = |top: u128, low: u128| (top << 96) | low;
    let ids = [high(9, 1), high(2, 2), high(2, 3), high(2, 4)];
    let mut keys = Vec::new();
    for (i, key) in [60u8, 64, 67, 71].into_iter().enumerate() {
        keys.push(k(0, true, key, 0.8, 0, ids[i]));
        keys.push(k(50_000, false, key, 0.0, 0, ids[i]));
    }
    let mut c = case(
        "ends_at_one_beat",
        "Two notes ending at exactly the same beat (the gate goes from 150 % to 50 % between \
         their steps) leave in the order of the top 32 bits of their source key's id, then \
         of their serial.",
        &[("octaves", "1"), ("gate", "150")],
        keys,
    );
    c.frames = 60_000;
    let gate = |g: &str| Some(settings(&[("octaves", "1"), ("gate", g)]));
    for (i, frame) in [3008, 9024, 15_008, 21_024, 27_008, 33_024, 39_008, 45_024]
        .into_iter()
        .enumerate()
    {
        c.changes.push(Change {
            frame,
            settings: gate(if i % 2 == 0 { "50" } else { "150" }),
            records: None,
        });
    }
    all.push(c);
    // More keys than it holds.
    let mut keys = Vec::new();
    for i in 0..66u8 {
        keys.push(k(i64::from(i) * 3, true, 30 + i, 0.7, 0, u128::from(i) + 1));
    }
    for i in 0..66u8 {
        keys.push(k(20_000, false, 30 + i, 0.0, 0, u128::from(i) + 1));
    }
    let mut c = case(
        "more_keys_than_it_holds",
        "Sixty-six keys: the two past the sixty-four it holds are refused and counted.",
        &[("octaves", "1"), ("rate", "32t")],
        keys,
    );
    c.frames = 24_000;
    all.push(c);
    all
}

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/golden")
}

fn source_listing(names: &[String]) -> String {
    let mut o = String::from(
        "//! The golden fixture's text (feature `golden`): each case's name and its JSON, as\n\
         //! committed in `fixtures/golden/`. The README describes the format. A user of the \
         crate\n\
         //! replays every case through its own wrapper and compares the events.\n\
         //!\n\
         //! Written by the crate's own test (`ARP_CONTOUR_BLESS=1`, see \
         `tests/all/golden.rs`);\n\
         //! not edited by hand.\n\n\
         /// (name, JSON) for every case, in the order of their names.\n\
         #[rustfmt::skip]\n\
         pub const CASES: &[(&str, &str)] = &[\n",
    );
    for n in names {
        writeln!(
            o,
            "    (\"{n}\", include_str!(\"../fixtures/golden/{n}.json\")),"
        )
        .unwrap();
    }
    o.push_str("];\n");
    o
}

#[test]
fn the_committed_fixture_is_what_the_cases_give() {
    let bless = std::env::var_os("ARP_CONTOUR_BLESS").is_some();
    let dir = golden_dir();
    let cases = cases();
    let mut names: Vec<String> = cases.iter().map(|c| c.name.clone()).collect();
    names.sort_unstable();
    assert!(names.windows(2).all(|w| w[0] != w[1]), "a name twice");
    for case in &cases {
        let text = to_json(case, &run(case, 32, false));
        // What is written reads back as the case.
        let (read, _) = parse(&text);
        assert_eq!(&read, case, "{}", case.name);
        let path = dir.join(format!("{}.json", case.name));
        if bless {
            std::fs::write(&path, &text).unwrap();
        } else {
            let committed = std::fs::read_to_string(&path).unwrap_or_default();
            assert!(
                committed == text,
                "{} is not what its case gives; see tests/all/golden.rs for how to write it",
                path.display()
            );
        }
    }
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort_unstable();
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/golden.rs");
    if bless {
        for f in &files {
            if !names.iter().any(|n| format!("{n}.json") == *f) {
                std::fs::remove_file(dir.join(f)).unwrap();
            }
        }
        std::fs::write(&source, source_listing(&names)).unwrap();
        return;
    }
    let want: Vec<String> = names.iter().map(|n| format!("{n}.json")).collect();
    assert_eq!(files, want, "fixtures/golden holds exactly the cases");
    let listed: Vec<&str> = arp_contour::golden::CASES.iter().map(|c| c.0).collect();
    assert_eq!(listed, names, "src/golden.rs lists exactly the cases");
    assert!(
        std::fs::read_to_string(&source).unwrap() == source_listing(&names),
        "src/golden.rs is not as the test writes it"
    );
    for (name, text) in arp_contour::golden::CASES {
        let committed = std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap();
        assert!(committed == *text, "{name}: the library carries the file");
    }
}

/// The fixture covers what the README says it does.
#[test]
fn the_fixture_covers_every_shape_rate_and_feature() {
    let all: Vec<(Case, Outcome)> = arp_contour::golden::CASES
        .iter()
        .map(|(_, text)| parse(text))
        .collect();
    let every = |what: &str, f: &dyn Fn(&Case) -> bool| {
        assert!(all.iter().any(|(c, _)| f(c)), "no case with {what}");
    };
    for (shape, name) in SHAPES.iter().enumerate() {
        every(name, &|c| c.settings.shape as usize == shape);
    }
    for (rate, name) in RATES.iter().enumerate() {
        every(name, &|c| c.settings.rate == rate);
    }
    for octaves in 1..=4 {
        every("octaves", &|c| c.settings.octaves == octaves);
    }
    let has = |c: &Case, kind: StepKind| {
        let total = c.settings.steps;
        c.records.step_states[..total].contains(&kind)
    };
    for wait in [false, true] {
        every("rests and ties", &|c| {
            c.settings.wait == wait
                && !c.settings.auto_steps
                && has(c, StepKind::Rest)
                && has(c, StepKind::Tie)
        });
    }
    every("swing", &|c| c.settings.swing > 0.0);
    every("a gate under 100 %", &|c| c.settings.gate < 100.0);
    every("a gate over 100 %", &|c| c.settings.gate > 100.0);
    every("hold", &|c| c.settings.hold);
    every("pitch invert and reverse, drawn", &|c| {
        c.settings.shape as usize == 7 && c.settings.pitch_invert && c.settings.pitch_reverse
    });
    every("pitch invert and reverse, an order", &|c| {
        c.settings.shape as usize != 7 && c.settings.pitch_invert && c.settings.pitch_reverse
    });
    every("the velocity contour", &|c| {
        !c.records.velocity_points.is_empty()
    });
    every("velocity invert and reverse", &|c| {
        !c.records.velocity_points.is_empty()
            && c.settings.velocity_invert
            && c.settings.velocity_reverse
    });
    every("a drawn preset other than the tide", &|c| {
        c.settings.shape as usize == 7
            && c.records.pitch_preset != "tide"
            && !c.records.pitch_edited
    });
    every("a contour drawn by hand", &|c| c.records.pitch_edited);
    every("pitch edits", &|c| {
        c.records.pitch_edits.iter().any(Option::is_some)
    });
    every("a tempo change", &|c| c.tempo.len() > 1);
    every("another sample rate", &|c| c.sample_rate != 48_000.0);
    every("a change of records", &|c| {
        c.changes.iter().any(|x| x.records.is_some())
    });
    every("a change of settings", &|c| {
        c.changes.iter().any(|x| x.settings.is_some())
    });
    every("channels", &|c| c.keys.iter().any(|k| k.channel != 0));
    assert!(all.iter().any(|(_, o)| o.rejected > 0), "no rejections");
    // Every case but none plays something, and every note that starts ends.
    for (c, o) in &all {
        assert!(o.events.iter().any(|e| e.on), "{} is silent", c.name);
        for e in o.events.iter().filter(|e| e.on) {
            let ends = o
                .events
                .iter()
                .filter(|x| !x.on && x.serial == e.serial)
                .count();
            assert_eq!(ends, 1, "{}: serial {}", c.name, e.serial);
        }
    }
}
