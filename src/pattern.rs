//! The pattern: what each step of the loop plays, for a chord and a set of records.
//!
//! [`Settings`] are the parameters, [`Pool`] the held chord across octaves, and [`View`] the
//! pattern as the owner's mockup computes it. The kernel (audio thread) and the one-shot
//! actions (off it) both read a [`View`], so an edit and the sound agree on what a step plays.

use crate::records::Records;

/// Steps in a loop, at most (the strip and the graph stay aligned up to this).
pub const MAX_STEPS: usize = 64;
/// Points in a drawn contour, at most (the mockup's sketch keeps 128).
pub const MAX_POINTS: usize = 128;
/// Keys the arpeggiator holds.
pub const MAX_KEYS: usize = 64;
/// Octaves the chord is repeated over, at most.
pub const MAX_OCTAVES: usize = 4;
/// Tones in a pool, at most (every MIDI key).
pub const MAX_POOL: usize = 128;
/// How early, in beats, a step or a note's end is taken to be due, so rounding never puts
/// it a frame late.
pub(crate) const EPS: f64 = 1e-9;

pub const SHAPES: [&str; 8] = [
    "up",
    "down",
    "up_down",
    "converge",
    "diverge",
    "low_up",
    "random_once",
    "drawn",
];
pub const RATES: [&str; 9] = ["4", "8d", "8", "8t", "16d", "16", "16t", "32", "32t"];
/// A step's length in beats (quarter notes), as a fraction.
pub const RATE_BEATS: [(u32, u32); 9] = [
    (1, 1),
    (3, 4),
    (1, 2),
    (1, 3),
    (3, 8),
    (1, 4),
    (1, 6),
    (1, 8),
    (1, 12),
];
/// The drawn presets (source coordinates), as in the mockup.
pub const PRESETS: [(&str, &[(f64, f64)]); 5] = [
    (
        "tide",
        &[
            (0.0, 0.08),
            (0.17, 0.34),
            (0.29, 0.12),
            (0.52, 0.92),
            (0.68, 0.57),
            (0.82, 0.78),
            (1.0, 0.16),
        ],
    ),
    ("rise", &[(0.0, 0.0), (1.0, 1.0)]),
    ("fall", &[(0.0, 1.0), (1.0, 0.0)]),
    ("arch", &[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)]),
    (
        "zigzag",
        &[(0.0, 0.0), (0.25, 1.0), (0.5, 0.0), (0.75, 1.0), (1.0, 0.0)],
    ),
];

// Kernel parameter indexes (the order of Ohr's `note.contour` in its parts.toml), for
// [`Settings::from_params`].
pub const P_SHAPE: usize = 0;
pub const P_RATE: usize = 1;
pub const P_STEPS: usize = 2;
pub const P_AUTO: usize = 3;
pub const P_OCTAVES: usize = 4;
pub const P_GATE: usize = 5;
pub const P_SWING: usize = 6;
pub const P_RESTS: usize = 7;
pub const P_HOLD: usize = 8;
pub const P_PITCH_INVERT: usize = 9;
pub const P_PITCH_REVERSE: usize = 10;
pub const P_VEL_INVERT: usize = 11;
pub const P_VEL_REVERSE: usize = 12;
/// How many parameters [`Settings::from_params`] reads.
pub const PARAMS: usize = 13;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Up,
    Down,
    UpDown,
    Converge,
    Diverge,
    LowUp,
    RandomOnce,
    Drawn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepKind {
    Note,
    Rest,
    Tie,
}

impl StepKind {
    pub fn name(self) -> &'static str {
        match self {
            StepKind::Note => "note",
            StepKind::Rest => "rest",
            StepKind::Tie => "tie",
        }
    }
    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "note" => Some(StepKind::Note),
            "rest" => Some(StepKind::Rest),
            "tie" => Some(StepKind::Tie),
            _ => None,
        }
    }
}

/// The arpeggiator's parameters, plain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub shape: Shape,
    pub rate: usize,
    pub steps: usize,
    pub auto_steps: bool,
    pub octaves: usize,
    pub gate: f64,
    pub swing: f64,
    pub wait: bool,
    pub hold: bool,
    pub pitch_invert: bool,
    pub pitch_reverse: bool,
    pub velocity_invert: bool,
    pub velocity_reverse: bool,
}

/// The defaults of Ohr's Arpeggiator: up, sixteenths, an automatic length (eight steps when
/// it is not), two octaves, a gate of 65 %, no swing, rests and ties skipping, no hold.
impl Default for Settings {
    fn default() -> Self {
        Settings {
            shape: Shape::Up,
            rate: 5,
            steps: 8,
            auto_steps: true,
            octaves: 2,
            gate: 65.0,
            swing: 0.0,
            wait: false,
            hold: false,
            pitch_invert: false,
            pitch_reverse: false,
            velocity_invert: false,
            velocity_reverse: false,
        }
    }
}

fn choice(p: &[f32], i: usize, n: usize) -> usize {
    (p.get(i).copied().unwrap_or(0.0).round().max(0.0) as usize).min(n - 1)
}
fn on(p: &[f32], i: usize) -> bool {
    p.get(i).is_some_and(|v| *v >= 0.5)
}

impl Settings {
    /// From the kernel's mapped parameter values (choices by index).
    pub fn from_params(p: &[f32]) -> Self {
        let shape = [
            Shape::Up,
            Shape::Down,
            Shape::UpDown,
            Shape::Converge,
            Shape::Diverge,
            Shape::LowUp,
            Shape::RandomOnce,
            Shape::Drawn,
        ][choice(p, P_SHAPE, SHAPES.len())];
        let num = |i: usize, lo: f32, hi: f32, d: f32| {
            p.get(i)
                .copied()
                .filter(|v| v.is_finite())
                .unwrap_or(d)
                .clamp(lo, hi)
        };
        Settings {
            shape,
            rate: choice(p, P_RATE, RATES.len()),
            steps: num(P_STEPS, 1.0, MAX_STEPS as f32, 8.0).round() as usize,
            auto_steps: on(p, P_AUTO),
            octaves: num(P_OCTAVES, 1.0, MAX_OCTAVES as f32, 2.0).round() as usize,
            gate: f64::from(num(P_GATE, 10.0, 150.0, 65.0)),
            swing: f64::from(num(P_SWING, 0.0, 60.0, 0.0)),
            wait: on(p, P_RESTS),
            hold: on(p, P_HOLD),
            pitch_invert: on(p, P_PITCH_INVERT),
            pitch_reverse: on(p, P_PITCH_REVERSE),
            velocity_invert: on(p, P_VEL_INVERT),
            velocity_reverse: on(p, P_VEL_REVERSE),
        }
    }

    /// The values [`Settings::from_params`] reads these settings back from.
    pub fn to_params(&self) -> [f32; PARAMS] {
        let flag = |b: bool| if b { 1.0 } else { 0.0 };
        let mut p = [0.0; PARAMS];
        p[P_SHAPE] = self.shape as usize as f32;
        p[P_RATE] = self.rate as f32;
        p[P_STEPS] = self.steps as f32;
        p[P_AUTO] = flag(self.auto_steps);
        p[P_OCTAVES] = self.octaves as f32;
        p[P_GATE] = self.gate as f32;
        p[P_SWING] = self.swing as f32;
        p[P_RESTS] = flag(self.wait);
        p[P_HOLD] = flag(self.hold);
        p[P_PITCH_INVERT] = flag(self.pitch_invert);
        p[P_PITCH_REVERSE] = flag(self.pitch_reverse);
        p[P_VEL_INVERT] = flag(self.velocity_invert);
        p[P_VEL_REVERSE] = flag(self.velocity_reverse);
        p
    }

    /// A step's length in beats.
    pub fn step_beats(&self) -> f64 {
        let (n, d) = RATE_BEATS[self.rate];
        f64::from(n) / f64::from(d)
    }
}

/// A contour point, in source coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub id: i64,
    pub x: f64,
    pub y: f64,
}

/// A preset's points, ids from 1.
pub fn preset_points(name: &str) -> Option<Vec<Point>> {
    PRESETS.iter().find(|(n, _)| *n == name).map(|(_, pts)| {
        pts.iter()
            .enumerate()
            .map(|(i, &(x, y))| Point {
                id: i as i64 + 1,
                x,
                y,
            })
            .collect()
    })
}

pub(crate) fn sort_points(points: &mut [Point]) {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.id.cmp(&b.id)));
}

/// Linear interpolation through sorted points (the mockup's `curve`).
fn curve(points: &[Point], x: f64, empty: f64) -> f64 {
    let Some(last) = points.last() else {
        return empty;
    };
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        if x <= b.x {
            let dx = b.x - a.x;
            return if dx.abs() < 1e-12 {
                b.y
            } else {
                a.y + (b.y - a.y) * (x - a.x) / dx
            };
        }
    }
    last.y
}

/// The held chord across octaves: sorted, distinct tones, each with the key it came from.
#[derive(Debug, Clone)]
pub struct Pool {
    pub pitch: [u8; MAX_POOL],
    /// Index of the source among the keys given to [`Pool::build`].
    pub source: [u8; MAX_POOL],
    pub len: usize,
    /// The `random_once` order for this size.
    random: [u8; MAX_POOL],
}

impl Default for Pool {
    fn default() -> Self {
        Pool {
            pitch: [0; MAX_POOL],
            source: [0; MAX_POOL],
            len: 0,
            random: [0; MAX_POOL],
        }
    }
}

impl Pool {
    /// `keys` in the order that decides which key a shared tone comes from (the mockup's:
    /// octave by octave, keys in their order). No allocation.
    pub fn build(&mut self, keys: &[u8], octaves: usize) {
        let mut seen = [0u8; 128];
        for oct in 0..octaves.clamp(1, MAX_OCTAVES) {
            for (k, &key) in keys.iter().enumerate().take(MAX_KEYS) {
                let p = usize::from(key) + 12 * oct;
                if p < 128 && seen[p] == 0 {
                    seen[p] = k as u8 + 1;
                }
            }
        }
        self.len = 0;
        for (p, &s) in seen.iter().enumerate() {
            if s > 0 {
                self.pitch[self.len] = p as u8;
                self.source[self.len] = s - 1;
                self.len += 1;
            }
        }
        // The mockup's fixed shuffle: one order per pool size.
        let n = self.len;
        for (i, r) in self.random.iter_mut().enumerate().take(n) {
            *r = i as u8;
        }
        for i in (1..n).rev() {
            let j = ((i * 7 + 3) % n) % (i + 1);
            self.random.swap(i, j);
        }
    }

    fn random(&self) -> &[u8] {
        &self.random[..self.len]
    }
}

/// The pattern as the mockup computes it, for one pool size.
#[derive(Debug, Clone, Copy)]
pub struct View<'a> {
    pub s: &'a Settings,
    pub r: &'a Records,
    pub n: usize,
    random: &'a [u8],
}

impl<'a> View<'a> {
    pub fn new(s: &'a Settings, r: &'a Records, pool: &'a Pool) -> Self {
        View {
            s,
            r,
            n: pool.len,
            random: pool.random(),
        }
    }

    /// Length of the algorithmic order (`classic().length`).
    fn classic_len(&self) -> usize {
        let n = self.n;
        if n == 0 {
            return 0;
        }
        match self.s.shape {
            Shape::UpDown => {
                if n <= 2 {
                    n
                } else {
                    2 * n - 2
                }
            }
            Shape::LowUp => {
                if n == 1 {
                    1
                } else {
                    2 * (n - 1)
                }
            }
            _ => n,
        }
    }

    /// The algorithmic order's `j`th rank (`classic()[j]`, inversion applied).
    fn classic_at(&self, j: usize) -> usize {
        let n = self.n;
        let conv = |j: usize| {
            if j.is_multiple_of(2) {
                j / 2
            } else {
                n - 1 - (j - 1) / 2
            }
        };
        let a = match self.s.shape {
            Shape::Down => n - 1 - j,
            Shape::UpDown => {
                if j < n {
                    j
                } else {
                    2 * n - 2 - j
                }
            }
            Shape::Converge => conv(j),
            Shape::Diverge => conv(n - 1 - j),
            Shape::LowUp => {
                if n == 1 || j.is_multiple_of(2) {
                    0
                } else {
                    j.div_ceil(2)
                }
            }
            Shape::RandomOnce => usize::from(self.random.get(j).copied().unwrap_or(0)),
            _ => j,
        };
        if self.s.pitch_invert { n - 1 - a } else { a }
    }

    /// Steps in the loop.
    pub fn total(&self) -> usize {
        if self.s.shape != Shape::Drawn && self.s.auto_steps {
            self.classic_len().clamp(1, MAX_STEPS)
        } else {
            self.s.steps.clamp(1, MAX_STEPS)
        }
    }

    fn index(&self, i: i64) -> usize {
        i.rem_euclid(self.total() as i64) as usize
    }

    /// The source step a played step reads (Reverse plays the source backwards).
    pub fn source_step(&self, i: i64) -> usize {
        let index = self.index(i);
        if self.s.pitch_reverse {
            self.total() - 1 - index
        } else {
            index
        }
    }

    pub fn kind(&self, i: i64) -> StepKind {
        self.r.step_states[self.source_step(i)]
    }

    pub fn grid(&self, i: usize) -> f64 {
        i as f64 / self.total() as f64
    }

    fn ordinal(&self, i: i64) -> usize {
        let source = self.source_step(i);
        if !self.s.wait {
            return source;
        }
        let used = self.r.step_states[..source]
            .iter()
            .filter(|k| **k != StepKind::Note)
            .count();
        source - used
    }

    fn shape_value(&self, x: f64) -> f64 {
        let y = curve(
            &self.r.pitch_points,
            if self.s.pitch_reverse { 1.0 - x } else { x },
            0.5,
        );
        if self.s.pitch_invert { 1.0 - y } else { y }
    }

    pub fn rank_at(&self, x: f64) -> i32 {
        let n = self.n;
        if n == 0 {
            return -1;
        }
        let r = (self.shape_value(x) * (n - 1) as f64 + 0.5).floor();
        (r.max(0.0) as i64).min(n as i64 - 1) as i32
    }

    /// The rank step `i` plays when it plays a note (`rankFor`).
    pub fn rank_for(&self, i: i64) -> i32 {
        let n = self.n;
        if self.s.shape == Shape::Drawn {
            return self.rank_at(self.grid(self.index(i)));
        }
        if n == 0 {
            return -1;
        }
        if let Some(edit) = self.r.pitch_edits[self.source_step(i)] {
            let e = if self.s.pitch_invert {
                1.0 - edit
            } else {
                edit
            };
            return ((e * (n - 1) as f64 + 0.5).floor().max(0.0) as i64).min(n as i64 - 1) as i32;
        }
        let len = self.classic_len().max(1);
        self.classic_at(self.ordinal(i) % len) as i32
    }

    /// The rank sounding at step `i`: a tie holds the note before it; a rest is silent.
    pub fn effective_rank(&self, i: i64) -> i32 {
        let guard = self.total().min(self.r.non_note_states() + 1);
        let mut j = i;
        for _ in 0..guard {
            match self.kind(j) {
                StepKind::Rest => return -1,
                StepKind::Note => return self.rank_for(j),
                StepKind::Tie => j -= 1,
            }
        }
        -1
    }

    /// Step `i`'s velocity, 1..100 % of the played velocity.
    pub fn velocity_at(&self, i: i64) -> u32 {
        let x = self.grid(self.index(i));
        let y = curve(
            &self.r.velocity_points,
            if self.s.velocity_reverse { 1.0 - x } else { x },
            1.0,
        );
        let v = if self.s.velocity_invert { 1.01 - y } else { y };
        ((v * 100.0 + 0.5).floor().clamp(1.0, 100.0)) as u32
    }

    /// Where step `g` starts, in beats from the sequence's first note (swing delays odd
    /// steps).
    pub fn step_beat(&self, g: i64) -> f64 {
        let (num, den) = RATE_BEATS[self.s.rate];
        let swing = if self.index(g) % 2 == 1 {
            self.s.swing / 100.0
        } else {
            0.0
        };
        (g as f64 + swing) * f64::from(num) / f64::from(den)
    }

    /// The attack of step `g` (counted from the sequence's first note), if it plays one:
    /// (rank, end beat).
    pub fn attack(&self, g: i64) -> Option<(usize, f64)> {
        if self.n == 0 || self.kind(g) != StepKind::Note {
            return None;
        }
        let r = self.rank_for(g);
        if r < 0 {
            return None;
        }
        let total = self.total() as i64;
        let mut next = g + 1;
        while next - g < total && self.kind(next) == StepKind::Tie {
            next += 1;
        }
        let tied = next > g + 1;
        let start = self.step_beat(g);
        let span = self.step_beat(next) - start;
        let mut length = if tied {
            span
        } else {
            self.s.step_beats() * self.s.gate / 100.0
        };
        if tied || self.kind(next) == StepKind::Rest {
            length = length.min(span);
        }
        Some((r as usize, start + length))
    }

    /// The latest step whose start is in `(after, at]` (beats from the sequence's first
    /// note; a hair early, so rounding never puts a step a frame late).
    pub fn crossing(&self, after: f64, at: f64) -> Option<i64> {
        let g0 = (at / self.s.step_beats()).floor() as i64;
        for g in [g0 + 1, g0, g0 - 1] {
            let t = self.step_beat(g) - EPS;
            if t <= at {
                return (t > after).then_some(g);
            }
        }
        None
    }

    pub(crate) fn level(&self, r: i32) -> f64 {
        if self.n < 2 {
            0.5
        } else {
            f64::from(r) / (self.n - 1) as f64
        }
    }
}
