//! The records: the drawn contours, the per-step pitch edits and the rests and ties.
//!
//! Stored two ways. As key and scalar pairs with exactly the keys Ohr keeps in a node's
//! properties ([`Records::parse`], [`Records::validate`], [`Records::write`]), and as a
//! compact versioned block of bytes for a plug-in's state ([`Records::to_bytes`],
//! [`Records::from_bytes`]).

use crate::pattern::{MAX_POINTS, MAX_STEPS, Point, StepKind, preset_points, sort_points};

/// The arpeggiator's durable records, parsed. Made off the audio thread.
#[derive(Debug, Clone, PartialEq)]
pub struct Records {
    pub pitch_preset: String,
    pub pitch_edited: bool,
    /// Sorted by x (then id).
    pub pitch_points: Vec<Point>,
    pub velocity_points: Vec<Point>,
    pub pitch_edits: [Option<f64>; MAX_STEPS],
    pub step_states: [StepKind; MAX_STEPS],
}

impl Default for Records {
    fn default() -> Self {
        Records {
            pitch_preset: "tide".into(),
            pitch_edited: false,
            pitch_points: preset_points("tide").unwrap_or_default(),
            velocity_points: Vec::new(),
            pitch_edits: [None; MAX_STEPS],
            step_states: [StepKind::Note; MAX_STEPS],
        }
    }
}

/// The record families, stored as keyed scalar fields (Ohr's document keeps a node's
/// properties scalar): `pitch_point.<id>.x`, `pitch_point.<id>.y`,
/// `velocity_point.<id>.x|y`, `pitch_edit.<step>`, `step_state.<step>`. One record, one
/// set of keys: edits of different records touch different fields.
const PITCH_POINT: &str = "pitch_point.";
const VELOCITY_POINT: &str = "velocity_point.";
const PITCH_EDIT: &str = "pitch_edit.";
const STEP_STATE: &str = "step_state.";

/// Whether `key` is one of a record family's keys (those [`Records::write`] replaces;
/// `pitch_preset` and `pitch_edited` are single fields it overwrites).
pub fn record_key(key: &str) -> bool {
    [PITCH_POINT, VELOCITY_POINT, PITCH_EDIT, STEP_STATE]
        .iter()
        .any(|p| key.starts_with(p))
}

/// A stored value. `Other` is anything a store may hold that the arpeggiator never writes
/// (a list, a table): the lenient parser skips it and the strict one refuses it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Scalar<'a> {
    Number(f64),
    Bool(bool),
    Text(&'a str),
    Other,
}

impl<'a> Scalar<'a> {
    pub fn as_number(&self) -> Option<f64> {
        match self {
            Scalar::Number(n) => Some(*n),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Scalar::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&'a str> {
        match self {
            Scalar::Text(s) => Some(s),
            _ => None,
        }
    }
}

impl Records {
    fn read(t: &[(&str, Scalar<'_>)], strict: bool) -> Result<Self, String> {
        let get = |name: &str| t.iter().find(|(k, _)| *k == name).map(|(_, v)| v);
        let mut r = Records {
            pitch_preset: get("pitch_preset")
                .and_then(Scalar::as_str)
                .unwrap_or("tide")
                .to_owned(),
            pitch_edited: get("pitch_edited")
                .and_then(Scalar::as_bool)
                .unwrap_or(false),
            pitch_points: Vec::new(),
            velocity_points: Vec::new(),
            pitch_edits: [None; MAX_STEPS],
            step_states: [StepKind::Note; MAX_STEPS],
        };
        if strict && preset_points(&r.pitch_preset).is_none() {
            return Err(format!("unknown pitch preset `{}`", r.pitch_preset));
        }
        let mut pitch: std::collections::BTreeMap<i64, (Option<f64>, Option<f64>)> =
            Default::default();
        let mut velocity = pitch.clone();
        for (key, value) in t {
            let bad = |what: &str| format!("`{key}`: {what}");
            let num = value.as_number().filter(|x| x.is_finite());
            if let Some(rest) = key
                .strip_prefix(PITCH_POINT)
                .map(|r| (r, &mut pitch))
                .or_else(|| key.strip_prefix(VELOCITY_POINT).map(|r| (r, &mut velocity)))
            {
                let (rest, points) = rest;
                let parsed = rest.split_once('.').and_then(|(id, field)| {
                    Some((id.parse::<i64>().ok().filter(|i| *i >= 1)?, field))
                });
                match (parsed, num) {
                    (Some((id, "x")), Some(x)) => points.entry(id).or_default().0 = Some(x),
                    (Some((id, "y")), Some(y)) => points.entry(id).or_default().1 = Some(y),
                    _ if strict => return Err(bad("a point's key is <id>.x or <id>.y, a number")),
                    _ => {}
                }
            } else if let Some(step) = key.strip_prefix(PITCH_EDIT) {
                match (step.parse::<usize>().ok().filter(|s| *s < MAX_STEPS), num) {
                    (Some(s), Some(l)) => {
                        if strict && !(0.0..=1.0).contains(&l) {
                            return Err(bad("a pitch edit's level is 0..1"));
                        }
                        r.pitch_edits[s] = Some(l.clamp(0.0, 1.0));
                    }
                    _ if strict => return Err(bad("a pitch edit is step 0..63 = level 0..1")),
                    _ => {}
                }
            } else if let Some(step) = key.strip_prefix(STEP_STATE) {
                let state = value
                    .as_str()
                    .and_then(StepKind::from_name)
                    .filter(|k| *k != StepKind::Note);
                match (step.parse::<usize>().ok().filter(|s| *s < MAX_STEPS), state) {
                    (Some(s), Some(k)) => r.step_states[s] = k,
                    _ if strict => return Err(bad("a step state is step 0..63 = rest or tie")),
                    _ => {}
                }
            } else if strict && *key != "pitch_preset" && *key != "pitch_edited" {
                return Err(bad("not an Arpeggiator property"));
            }
        }
        for (points, out, lo, what) in [
            (pitch, &mut r.pitch_points, PITCH_MIN_Y, "pitch_point"),
            (
                velocity,
                &mut r.velocity_points,
                VELOCITY_MIN_Y,
                "velocity_point",
            ),
        ] {
            if strict && points.len() > MAX_POINTS {
                return Err(format!("{what}: at most {MAX_POINTS} points"));
            }
            for (id, xy) in points.into_iter().take(MAX_POINTS) {
                match xy {
                    (Some(x), Some(y)) => {
                        if strict && (!(0.0..=1.0).contains(&x) || !(lo..=1.0).contains(&y)) {
                            return Err(format!("{what}.{id}: x is 0..1 and y {lo}..1"));
                        }
                        out.push(Point {
                            id,
                            x: x.clamp(0.0, 1.0),
                            y: y.clamp(lo, 1.0),
                        });
                    }
                    _ if strict => return Err(format!("{what}.{id}: needs x and y")),
                    _ => {}
                }
            }
            sort_points(out);
        }
        Ok(r)
    }

    /// Lenient: what the kernel plays from (invalid rows are skipped, values clamped).
    /// `pairs` are a store's keys and values, each key once, in the store's order.
    pub fn parse(pairs: &[(&str, Scalar<'_>)]) -> Self {
        Self::read(pairs, false).unwrap_or_default()
    }

    /// Strict: what a command accepts. The first fault, in the order of `pairs`, is the
    /// reason.
    pub fn validate(pairs: &[(&str, Scalar<'_>)]) -> Result<Self, String> {
        Self::read(pairs, true)
    }

    /// Gives every key and value of the records to `put`. A store keeps them by first
    /// dropping its keys for which [`record_key`] holds (a point, an edit or a state that
    /// is gone must not stay) and then setting each pair.
    pub fn write(&self, put: &mut impl FnMut(&str, Scalar<'_>)) {
        put("pitch_preset", Scalar::Text(&self.pitch_preset));
        put("pitch_edited", Scalar::Bool(self.pitch_edited));
        for (prefix, points) in [
            (PITCH_POINT, &self.pitch_points),
            (VELOCITY_POINT, &self.velocity_points),
        ] {
            for p in points {
                put(&format!("{prefix}{}.x", p.id), Scalar::Number(p.x));
                put(&format!("{prefix}{}.y", p.id), Scalar::Number(p.y));
            }
        }
        for (s, l) in self.pitch_edits.iter().enumerate() {
            if let Some(l) = l {
                put(&format!("{PITCH_EDIT}{s}"), Scalar::Number(*l));
            }
        }
        for (s, k) in self.step_states.iter().enumerate() {
            if *k != StepKind::Note {
                put(&format!("{STEP_STATE}{s}"), Scalar::Text(k.name()));
            }
        }
    }

    pub(crate) fn non_note_states(&self) -> usize {
        self.step_states
            .iter()
            .filter(|k| **k != StepKind::Note)
            .count()
    }

    /// Replaces the drawn pitch contour with a named preset, as Ohr's
    /// `arpeggiator.pitch_preset` does: its points, its name, and no longer "edited".
    pub fn set_pitch_preset(&mut self, name: &str) -> Result<(), String> {
        self.pitch_points = preset_points(name).ok_or_else(|| format!("no preset `{name}`"))?;
        self.pitch_preset = name.into();
        self.pitch_edited = false;
        Ok(())
    }
}

/// The lowest y of a pitch point.
pub const PITCH_MIN_Y: f64 = 0.0;
/// The lowest y of a velocity point (1 % of the played velocity).
pub const VELOCITY_MIN_Y: f64 = 0.01;

// ---------------------------------------------------------------------------------------
// The bytes form, for a plug-in's state.

const MAGIC: &[u8; 4] = b"arpc";
/// The version [`Records::to_bytes`] writes.
pub const BYTES_VERSION: u8 = 1;

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.0.len() < n {
            return Err("arpeggiator records: the bytes end early".into());
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let mut a = [0; N];
        a.copy_from_slice(self.take(N)?);
        Ok(a)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.array::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.array()?))
    }
}

impl Records {
    /// The records as bytes (version [`BYTES_VERSION`], little-endian):
    ///
    /// - `arpc`, then the version (one byte);
    /// - the preset's name: its length in bytes (u16), then UTF-8;
    /// - `pitch_edited` (one byte, 0 or 1);
    /// - the pitch points, then the velocity points: a count (u16), then for each its id
    ///   (i64), x and y (f64);
    /// - the pitch edits: a mask of the steps that have one (u64, bit `s` for step `s`),
    ///   then each level (f64) in step order;
    /// - the step states: 16 bytes, two bits a step from the low bits of the first byte
    ///   (0 a note, 1 a rest, 2 a tie).
    ///
    /// A preset name longer than 65 535 bytes is cut at a character; no preset is.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(
            64 + self.pitch_preset.len()
                + 24 * (self.pitch_points.len() + self.velocity_points.len())
                + 8 * MAX_STEPS,
        );
        out.extend_from_slice(MAGIC);
        out.push(BYTES_VERSION);
        let mut name = self.pitch_preset.as_str();
        while name.len() > usize::from(u16::MAX) {
            let mut end = usize::from(u16::MAX);
            while !name.is_char_boundary(end) {
                end -= 1;
            }
            name = &name[..end];
        }
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.push(u8::from(self.pitch_edited));
        for points in [&self.pitch_points, &self.velocity_points] {
            let n = points.len().min(usize::from(u16::MAX));
            out.extend_from_slice(&(n as u16).to_le_bytes());
            for p in &points[..n] {
                out.extend_from_slice(&p.id.to_le_bytes());
                out.extend_from_slice(&p.x.to_le_bytes());
                out.extend_from_slice(&p.y.to_le_bytes());
            }
        }
        let mut mask = 0u64;
        for (s, l) in self.pitch_edits.iter().enumerate() {
            if l.is_some() {
                mask |= 1 << s;
            }
        }
        out.extend_from_slice(&mask.to_le_bytes());
        for l in self.pitch_edits.iter().flatten() {
            out.extend_from_slice(&l.to_le_bytes());
        }
        let mut states = [0u8; MAX_STEPS / 4];
        for (s, k) in self.step_states.iter().enumerate() {
            let code = match k {
                StepKind::Note => 0u8,
                StepKind::Rest => 1,
                StepKind::Tie => 2,
            };
            states[s / 4] |= code << (2 * (s % 4));
        }
        out.extend_from_slice(&states);
        out
    }

    /// Reads [`Records::to_bytes`]. Bytes that are not that (another magic or version, cut
    /// short, something after the end, a name that is not UTF-8, a state that is none of
    /// the three) are an error; values are then taken as the lenient parser takes them
    /// (clamped, a point without a whole positive id or with a number that is not finite
    /// skipped, at most [`MAX_POINTS`] a layer), so what comes back is safe to play.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let mut r = Reader(bytes);
        if r.take(4)? != MAGIC {
            return Err("arpeggiator records: not this format".into());
        }
        let version = r.u8()?;
        if version != BYTES_VERSION {
            return Err(format!(
                "arpeggiator records: version {version}, this reads {BYTES_VERSION}"
            ));
        }
        let n = usize::from(r.u16()?);
        let preset = std::str::from_utf8(r.take(n)?)
            .map_err(|_| "arpeggiator records: the preset's name is not UTF-8")?;
        let edited = match r.u8()? {
            0 => false,
            1 => true,
            _ => return Err("arpeggiator records: `pitch_edited` is 0 or 1".into()),
        };
        // The same rows the keyed form has, through the same parser.
        let mut rows: Vec<(String, Result<f64, StepKind>)> = Vec::new();
        for prefix in [PITCH_POINT, VELOCITY_POINT] {
            for _ in 0..r.u16()? {
                let id = i64::from_le_bytes(r.array()?);
                rows.push((format!("{prefix}{id}.x"), Ok(r.f64()?)));
                rows.push((format!("{prefix}{id}.y"), Ok(r.f64()?)));
            }
        }
        let mask = u64::from_le_bytes(r.array()?);
        for s in 0..MAX_STEPS {
            if mask & (1 << s) != 0 {
                rows.push((format!("{PITCH_EDIT}{s}"), Ok(r.f64()?)));
            }
        }
        let states: [u8; MAX_STEPS / 4] = r.array()?;
        for s in 0..MAX_STEPS {
            match (states[s / 4] >> (2 * (s % 4))) & 3 {
                0 => {}
                1 => rows.push((format!("{STEP_STATE}{s}"), Err(StepKind::Rest))),
                2 => rows.push((format!("{STEP_STATE}{s}"), Err(StepKind::Tie))),
                _ => return Err(format!("arpeggiator records: step {s} has no such state")),
            }
        }
        if !r.0.is_empty() {
            return Err("arpeggiator records: bytes after the end".into());
        }
        let mut pairs: Vec<(&str, Scalar<'_>)> = vec![
            ("pitch_preset", Scalar::Text(preset)),
            ("pitch_edited", Scalar::Bool(edited)),
        ];
        pairs.extend(rows.iter().map(|(k, v)| {
            let v = match v {
                Ok(n) => Scalar::Number(*n),
                Err(k) => Scalar::Text(k.name()),
            };
            (k.as_str(), v)
        }));
        Ok(Self::parse(&pairs))
    }
}
