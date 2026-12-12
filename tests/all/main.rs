//! The crate's tests, one binary (a test that needs a process of its own, the counting
//! allocator's, is a file beside this directory).
#![allow(clippy::unwrap_used)]
// Tests set up records field by field, which reads better than one long initialiser.
#![allow(clippy::field_reassign_with_default)]

mod actions;
mod blocks;
mod golden;
mod host;
mod kernel;
mod mockup;
mod points;
mod records;

use arp_contour::{
    Arp, Constant, KeyEvent, P_AUTO, P_GATE, P_HOLD, P_OCTAVES, P_PITCH_INVERT, P_PITCH_REVERSE,
    P_RATE, P_RESTS, P_SHAPE, P_STEPS, P_SWING, P_VEL_INVERT, P_VEL_REVERSE, Played, RATES,
    Records, SHAPES, Scalar, Settings,
};

const SR: f32 = 48_000.0;
/// 1/16 at 120 BPM and 48 kHz.
const SIXTEENTH: i64 = 6000;

fn key(frame: i64, on: bool, key: u8, velocity: f32, id: u128) -> KeyEvent {
    KeyEvent {
        frame,
        on,
        key,
        velocity,
        channel: 0,
        id,
    }
}

/// The parameter values for `set`, by the names and stored values of Ohr's Arpeggiator
/// (choices by name, `on` and `off`, plain numbers), over its defaults.
fn params(set: &[(&str, &str)]) -> Vec<f32> {
    let mut p = Settings::default().to_params().to_vec();
    let choice = |v: &str, names: &[&str]| names.iter().position(|n| *n == v).unwrap() as f32;
    for (name, v) in set {
        let (i, value) = match *name {
            "shape" => (P_SHAPE, choice(v, &SHAPES)),
            "rate" => (P_RATE, choice(v, &RATES)),
            "steps" => (P_STEPS, v.parse().unwrap()),
            "auto_steps" => (P_AUTO, choice(v, &["off", "on"])),
            "octaves" => (P_OCTAVES, v.parse().unwrap()),
            "gate" => (P_GATE, v.parse().unwrap()),
            "swing" => (P_SWING, v.parse().unwrap()),
            "rests_ties" => (P_RESTS, choice(v, &["skip", "wait"])),
            "hold" => (P_HOLD, choice(v, &["off", "on"])),
            "pitch_invert" => (P_PITCH_INVERT, choice(v, &["off", "on"])),
            "pitch_reverse" => (P_PITCH_REVERSE, choice(v, &["off", "on"])),
            "velocity_invert" => (P_VEL_INVERT, choice(v, &["off", "on"])),
            "velocity_reverse" => (P_VEL_REVERSE, choice(v, &["off", "on"])),
            other => panic!("no parameter `{other}`"),
        };
        p[i] = value;
    }
    p
}

fn settings(set: &[(&str, &str)]) -> Settings {
    Settings::from_params(&params(set))
}

/// A stored value that owns its text, for a test's store of key and scalar pairs.
#[derive(Debug, Clone, PartialEq)]
enum Stored {
    Number(f64),
    Bool(bool),
    Text(String),
}

/// A store as Ohr's is: keys in order, each once.
type Table = std::collections::BTreeMap<String, Stored>;

fn write(r: &Records, t: &mut Table) {
    t.retain(|k, _| !arp_contour::record_key(k));
    r.write(&mut |k, v| {
        let v = match v {
            Scalar::Number(n) => Stored::Number(n),
            Scalar::Bool(b) => Stored::Bool(b),
            Scalar::Text(s) => Stored::Text(s.into()),
            Scalar::Other => unreachable!(),
        };
        t.insert(k.into(), v);
    });
}

fn pairs(t: &Table) -> Vec<(&str, Scalar<'_>)> {
    t.iter()
        .map(|(k, v)| {
            let v = match v {
                Stored::Number(n) => Scalar::Number(*n),
                Stored::Bool(b) => Scalar::Bool(*b),
                Stored::Text(s) => Scalar::Text(s),
            };
            (k.as_str(), v)
        })
        .collect()
}

/// The default records changed by `f`, as a store holds them.
fn props(f: impl FnOnce(&mut Records)) -> Table {
    let mut r = Records::default();
    f(&mut r);
    let mut t = Table::new();
    write(&r, &mut t);
    t
}

struct Run<'a> {
    set: Vec<(&'a str, &'a str)>,
    props: Option<Table>,
    input: Vec<KeyEvent>,
    frames: i64,
    step: i64,
    bpm: f64,
}

impl<'a> Run<'a> {
    fn new(set: &[(&'a str, &'a str)], mut input: Vec<KeyEvent>) -> Self {
        input.sort_by_key(|e| (e.frame, e.on));
        Run {
            set: set.to_vec(),
            props: None,
            input,
            frames: 16 * SIXTEENTH,
            step: 32,
            bpm: 120.0,
        }
    }
    fn play(&self) -> Vec<Played> {
        self.play_with(|_| {})
    }
    fn play_with(&self, mut seen: impl FnMut(&Arp)) -> Vec<Played> {
        let mut m = Arp::new(SR);
        m.set_tag((4 << 16) | 1);
        if let Some(t) = &self.props {
            drop(m.swap_records(Box::new(Records::parse(&pairs(t)))));
        }
        let s = settings(&self.set);
        let mut all = Vec::new();
        let mut from = 0;
        while from < self.frames {
            let to = (from + self.step).min(self.frames);
            let chunk: Vec<KeyEvent> = self
                .input
                .iter()
                .filter(|e| e.frame >= from && e.frame < to)
                .copied()
                .collect();
            let mut out = Vec::new();
            m.process(from, to, &Constant(self.bpm), &chunk, &s, &mut |e| {
                out.push(e)
            });
            assert!(out.iter().all(|e| e.frame >= from && e.frame < to));
            assert!(out.windows(2).all(|w| w[0].frame <= w[1].frame));
            all.extend_from_slice(&out);
            seen(&m);
            from = to;
        }
        all
    }
}

fn chord(keys: &[u8], until: i64) -> Vec<KeyEvent> {
    let mut v: Vec<KeyEvent> = keys
        .iter()
        .enumerate()
        .map(|(i, &k)| key(0, true, k, 0.8, i as u128 + 1))
        .collect();
    v.extend(
        keys.iter()
            .enumerate()
            .map(|(i, &k)| key(until, false, k, 0.0, i as u128 + 1)),
    );
    v
}

fn ons(v: &[Played]) -> Vec<(i64, u8)> {
    v.iter()
        .filter(|e| e.on)
        .map(|e| (e.frame, e.key))
        .collect()
}

fn keys_of(v: &[Played]) -> Vec<u8> {
    v.iter().filter(|e| e.on).map(|e| e.key).collect()
}
