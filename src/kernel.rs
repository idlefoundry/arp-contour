//! The kernel: keys in, the pattern's notes out, on the audio thread.
//!
//! A key pressed when none is held starts a sequence: step 1 sounds at that key's frame, and
//! later steps follow at the rate on the tempo, measured from it on the kernel's own clock
//! of beats over the frames it processes. Nothing here allocates after [`Arp::new`].

use crate::pattern::{EPS, MAX_KEYS, Pool, Settings, View};
use crate::records::Records;
use std::borrow::Borrow;
use std::iter::Peekable;

/// Notes sounding at once (ends still due), at most.
pub const MAX_PENDING: usize = 256;
/// The tempo is read once for each cell of this many frames (cells start at multiples of
/// it, counted from frame 0).
pub const TEMPO_CELL: usize = 32;

/// A key pressed or released.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyEvent {
    pub frame: i64,
    pub on: bool,
    pub key: u8,
    /// Normalised velocity (ignored for a release).
    pub velocity: f32,
    pub channel: u8,
    /// Names the key from its press to its release: the release carries the press's id.
    pub id: u128,
}

/// A note the arpeggiator starts or ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Played {
    pub frame: i64,
    pub on: bool,
    pub key: u8,
    /// Normalised velocity: the source key's, scaled by the velocity contour (0 for an end).
    pub velocity: f32,
    /// The source key's channel.
    pub channel: u8,
    /// Names the note from its start to its end. Counts up from 1 (or from where
    /// [`Arp::set_serial`] put it), one for each note started.
    pub serial: u64,
    /// The id of the key the note came from.
    pub source: u128,
    /// The host's stamp when the note started ([`Arp::set_tag`]); its end carries the same.
    pub tag: u64,
}

/// Where the kernel reads the tempo.
pub trait Tempo {
    /// Beats (quarter notes) per minute for the cell of [`TEMPO_CELL`] frames that starts at
    /// `cell_start_frame`. `None`, or a tempo that is not a positive finite number, keeps
    /// the last; before any, 120.
    fn bpm(&self, cell_start_frame: i64) -> Option<f64>;
}

/// One tempo throughout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Constant(pub f64);

impl Tempo for Constant {
    fn bpm(&self, _cell_start_frame: i64) -> Option<f64> {
        Some(self.0)
    }
}

impl<F: Fn(i64) -> Option<f64>> Tempo for F {
    fn bpm(&self, cell_start_frame: i64) -> Option<f64> {
        self(cell_start_frame)
    }
}

/// A set of MIDI keys (0..=127).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeySet(pub [u64; 2]);

impl KeySet {
    pub fn contains(&self, key: u8) -> bool {
        key < 128 && self.0[usize::from(key / 64)] & (1 << (key % 64)) != 0
    }
    pub fn is_empty(&self) -> bool {
        self.0 == [0, 0]
    }
    pub fn len(&self) -> usize {
        (self.0[0].count_ones() + self.0[1].count_ones()) as usize
    }
    /// The keys, lowest first.
    pub fn iter(&self) -> impl Iterator<Item = u8> + '_ {
        (0..128u8).filter(|k| self.contains(*k))
    }
    fn insert(&mut self, key: u8) {
        if key < 128 {
            self.0[usize::from(key / 64)] |= 1 << (key % 64);
        }
    }
}

/// What the arpeggiator is doing, as of the end of the last [`Arp::process`] (for an
/// editor's highlight).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sequence {
    /// The keys its pattern uses: those held, or latched by Hold.
    pub keys: KeySet,
    /// The keys physically held now (a subset of `keys`).
    pub down: KeySet,
    /// Whether a sequence is running (keys held or latched).
    pub running: bool,
    /// The loop step (0-based) the sequence is on, once its first step has sounded.
    pub step: Option<u32>,
    /// Steps in its loop now.
    pub total: u32,
}

#[derive(Clone, Copy)]
struct Key {
    note: u128,
    key: u8,
    velocity: f32,
    channel: u8,
    order: u64,
    down: bool,
}

#[derive(Clone, Copy)]
struct Off {
    beat: f64,
    event: Played,
}

/// The order of ends due at the same beat: Ohr's order of note ids, which are the top 32
/// bits of the source key's id, then the producer and branch (the tag), then the serial.
fn end_order(e: &Played) -> (u32, u64, u64) {
    ((e.source >> 96) as u32, e.tag, e.serial)
}

/// The sequence's own clock: beats at the tempo, counted over the frames the kernel
/// processes, so nothing a host's transport does stops or moves it. The tempo is read once
/// per cell; between changes `beats = base + (n - base_n) × per_frame`.
struct Clock {
    /// Frames processed.
    n: i64,
    base_n: i64,
    base: f64,
    per_frame: f64,
    cell: Option<i64>,
    /// The beat of the previous frame.
    prev: f64,
}

impl Clock {
    fn beats_at(&self, n: i64) -> f64 {
        self.base + (n - self.base_n) as f64 * self.per_frame
    }

    fn beats(&self) -> f64 {
        self.beats_at(self.n)
    }
}

/// Running state; moves whole into a fresh instance with [`Arp::carry_from`].
struct Run {
    keys: Vec<Key>,
    order: u64,
    /// Note ends due, in the clock's beats.
    pending: Vec<Off>,
    clock: Clock,
    /// The step last reached (0 = the first note's), while a sequence runs.
    step: Option<i64>,
    dirty: bool,
    id: u64,
    rejected: u64,
}

/// The arpeggiator's kernel. All its storage is made in [`Arp::new`].
pub struct Arp {
    run: Run,
    records: Box<Records>,
    pool: Pool,
    /// The held keys' indexes into `run.keys`, by pitch then arrival.
    sorted: [u8; MAX_KEYS],
    sorted_keys: [u8; MAX_KEYS],
    octaves: usize,
    sample_rate: f32,
    tag: u64,
    serial_limit: u64,
    sequence: Sequence,
}

impl Arp {
    /// A kernel with the default records, at 120 BPM until a tempo is read.
    pub fn new(sample_rate: f32) -> Self {
        Arp {
            run: Run {
                keys: Vec::with_capacity(MAX_KEYS),
                order: 0,
                pending: Vec::with_capacity(MAX_PENDING),
                clock: Clock {
                    n: 0,
                    base_n: 0,
                    base: 0.0,
                    per_frame: 2.0 / f64::from(sample_rate.max(1.0)),
                    cell: None,
                    prev: -1.0,
                },
                step: None,
                dirty: true,
                id: 0,
                rejected: 0,
            },
            records: Box::default(),
            pool: Pool::default(),
            sorted: [0; MAX_KEYS],
            sorted_keys: [0; MAX_KEYS],
            octaves: 0,
            sample_rate,
            tag: 0,
            serial_limit: u64::MAX,
            sequence: Sequence::default(),
        }
    }

    /// The sample rate a tempo read from now on is turned into beats per frame with.
    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
    }

    /// The serials of the notes to come: the next takes `last + 1`, and a note whose serial
    /// would reach `limit` is not started (it counts as rejected). A host that packs
    /// serials into ids of fewer bits sets the limit; otherwise there is none to speak of.
    pub fn set_serial(&mut self, last: u64, limit: u64) {
        self.run.id = last;
        self.serial_limit = limit;
    }

    /// The stamp on the notes started from now on ([`Played::tag`]). Ohr's is its note
    /// namespace, producer and branch; a host with no use for one leaves it 0.
    pub fn set_tag(&mut self, tag: u64) {
        self.tag = tag;
    }

    /// The records the kernel plays from.
    pub fn records(&self) -> &Records {
        &self.records
    }

    /// Plays from `records` from the next frame on, and gives back the old ones for the
    /// caller to free off the audio thread. The held chord, the sounding notes and the
    /// clock stay.
    pub fn swap_records(&mut self, records: Box<Records>) -> Box<Records> {
        std::mem::replace(&mut self.records, records)
    }

    /// Takes `old`'s running state (held keys, notes still to end, the clock, the serial
    /// and the count of rejections), leaving `old` this kernel's. Records, tag and serial
    /// limit stay each instance's own. For a host that makes a fresh instance for an edit.
    pub fn carry_from(&mut self, old: &mut Arp) {
        std::mem::swap(&mut self.run, &mut old.run);
        self.run.dirty = true;
    }

    /// Forgets the held keys and the notes still to end, without ending them: the caller
    /// silences what sounds. The clock, the serial and the count of rejections stay.
    pub fn reset(&mut self) {
        self.run.keys.clear();
        self.run.pending.clear();
        self.run.step = None;
        self.run.dirty = true;
    }

    /// Notes and keys refused for lack of room since the kernel was made: a key beyond
    /// [`MAX_KEYS`], a note beyond [`MAX_PENDING`] sounding at once, or a serial at the
    /// limit.
    pub fn rejected(&self) -> u64 {
        self.run.rejected
    }

    /// What it is doing, as of the end of the last [`Arp::process`].
    pub fn sequence(&self) -> Sequence {
        self.sequence
    }

    /// The ids of the keys it holds now (down, or latched by Hold), in its own order.
    pub fn held_ids(&self) -> impl Iterator<Item = u128> + '_ {
        self.run.keys.iter().map(|k| k.note)
    }

    fn rebuild(&mut self, octaves: usize) {
        if !self.run.dirty && octaves == self.octaves {
            return;
        }
        let n = self.run.keys.len();
        for (i, s) in self.sorted.iter_mut().enumerate().take(n) {
            *s = i as u8;
        }
        let keys = &self.run.keys;
        self.sorted[..n].sort_unstable_by_key(|&i| {
            let k = &keys[usize::from(i)];
            (k.key, k.order)
        });
        for i in 0..n {
            self.sorted_keys[i] = self.run.keys[usize::from(self.sorted[i])].key;
        }
        self.pool.build(&self.sorted_keys[..n], octaves);
        self.octaves = octaves;
        self.run.dirty = false;
    }

    fn emit_due(&mut self, frame: i64, beat: f64, out: &mut impl FnMut(Played)) {
        loop {
            let next = self
                .run
                .pending
                .iter()
                .enumerate()
                .filter(|(_, o)| o.beat - EPS <= beat)
                .min_by(|a, b| {
                    a.1.beat
                        .total_cmp(&b.1.beat)
                        .then(end_order(&a.1.event).cmp(&end_order(&b.1.event)))
                })
                .map(|(i, _)| i);
            let Some(i) = next else { break };
            let off = self.run.pending.swap_remove(i);
            out(Played { frame, ..off.event });
        }
    }

    /// A key; true when it starts a new sequence (no key was held, and no chord latched
    /// but by Hold, whose latch it replaces).
    fn key(&mut self, e: &KeyEvent, hold: bool) -> bool {
        let mut fresh = false;
        if e.on {
            if !self.run.keys.iter().any(|k| k.down) {
                // A new chord: Hold's latch goes; the sequence starts again.
                self.run.keys.clear();
                fresh = true;
            }
            if let Some(k) = self.run.keys.iter_mut().find(|k| k.note == e.id) {
                k.down = true;
            } else if self.run.keys.len() < MAX_KEYS {
                self.run.order += 1;
                self.run.keys.push(Key {
                    note: e.id,
                    key: e.key,
                    velocity: e.velocity,
                    channel: e.channel,
                    order: self.run.order,
                    down: true,
                });
            } else {
                self.run.rejected = self.run.rejected.saturating_add(1);
                fresh = false;
            }
        } else if let Some(i) = self.run.keys.iter().position(|k| k.note == e.id) {
            if hold {
                self.run.keys[i].down = false;
            } else {
                self.run.keys.swap_remove(i);
            }
        }
        self.run.dirty = true;
        if self.run.keys.is_empty() {
            self.run.step = None;
        }
        fresh
    }

    fn attack(&mut self, g: i64, frame: i64, s: &Settings, out: &mut impl FnMut(Played)) {
        self.rebuild(s.octaves);
        let view = View::new(s, &self.records, &self.pool);
        let Some((rank, end)) = view.attack(g) else {
            return;
        };
        let velocity_pct = view.velocity_at(g);
        let held = self.run.keys[usize::from(self.sorted[usize::from(self.pool.source[rank])])];
        let key = self.pool.pitch[rank];
        let Some(serial) = self
            .run
            .id
            .checked_add(1)
            .filter(|s| *s < self.serial_limit)
        else {
            self.run.rejected = self.run.rejected.saturating_add(1);
            return;
        };
        if self.run.pending.len() >= self.run.pending.capacity() {
            self.run.rejected = self.run.rejected.saturating_add(1);
            return;
        }
        self.run.id = serial;
        let velocity = (held.velocity * velocity_pct as f32 / 100.0).max(1.0 / 127.0);
        let on = Played {
            frame,
            on: true,
            key,
            velocity,
            channel: held.channel,
            serial,
            source: held.note,
            tag: self.tag,
        };
        out(on);
        self.run.pending.push(Off {
            beat: end,
            event: Played {
                on: false,
                velocity: 0.0,
                ..on
            },
        });
    }

    /// Beats per frame at the tempo for the cell starting at `cell_frame`. None keeps the
    /// last tempo.
    fn per_frame(&self, tempo: &impl Tempo, cell_frame: i64) -> Option<f64> {
        let bpm = tempo.bpm(cell_frame)?;
        (bpm.is_finite() && bpm > 0.0).then(|| bpm / 60.0 / f64::from(self.sample_rate.max(1.0)))
    }

    fn read_tempo(&mut self, frame: i64, tempo: &impl Tempo) {
        let step = TEMPO_CELL as i64;
        let cell = frame.div_euclid(step);
        if self.run.clock.cell != Some(cell) {
            self.run.clock.cell = Some(cell);
            if let Some(per) = self.per_frame(tempo, cell * step)
                && per != self.run.clock.per_frame
            {
                let c = &mut self.run.clock;
                c.base = c.beats();
                c.base_n = c.n;
                c.per_frame = per;
            }
        }
    }

    fn frame<I>(
        &mut self,
        frame: i64,
        input: &mut Peekable<I>,
        s: &Settings,
        out: &mut impl FnMut(Played),
    ) where
        I: Iterator,
        I::Item: Borrow<KeyEvent>,
    {
        let mut beat = self.run.clock.beats();
        let mut after = self.run.clock.prev;
        // At one frame: ends, then the keys, then the step (which sees them).
        if !self.run.pending.is_empty() {
            self.emit_due(frame, beat, out);
        }
        while let Some(e) = input.next_if(|e| e.borrow().frame <= frame) {
            if self.key(e.borrow(), s.hold) {
                // Step 1 sounds now: the clock reads 0 here; ends still due keep their
                // distance.
                for o in &mut self.run.pending {
                    o.beat -= beat;
                }
                self.run.clock.base -= beat;
                beat = 0.0;
                after = -1.0;
                self.run.step = None;
            }
        }
        if !self.run.keys.is_empty() {
            self.rebuild(s.octaves);
            let view = View::new(s, &self.records, &self.pool);
            if let Some(g) = view.crossing(after, beat) {
                self.run.step = Some(g);
                self.attack(g, frame, s, out);
            }
        }
        self.run.clock.prev = beat;
        self.run.clock.n += 1;
    }

    /// Within one tempo cell, advance just the clock if no frame can do other work.
    fn skip_quiet<I>(&mut self, start: i64, end: i64, input: &mut Peekable<I>, s: &Settings) -> bool
    where
        I: Iterator,
        I::Item: Borrow<KeyEvent>,
    {
        let c = &self.run.clock;
        let frames = end - start;
        let last = c.beats_at(c.n + frames - 1);
        // Check ends before looking at a lazy input iterator, just as frame does.
        if !last.is_finite()
            || self.run.pending.iter().any(|o| o.beat - EPS <= last)
            || input.peek().is_some_and(|e| e.borrow().frame < end)
        {
            return false;
        }
        if !self.run.keys.is_empty() {
            self.rebuild(s.octaves);
            let c = &self.run.clock;
            // Within one straight grid interval, crossing considers the same three
            // step starts at every frame. With a non-decreasing clock, checking the
            // whole interval therefore catches even a swung step in its interior.
            // After a restart prev is exactly zero, so check for rounding back too.
            let step = s.step_beats();
            if c.beats() < c.prev
                || (c.prev / step).floor() != (last / step).floor()
                || View::new(s, &self.records, &self.pool)
                    .crossing(c.prev, last)
                    .is_some()
            {
                return false;
            }
        }
        self.run.clock.prev = last;
        self.run.clock.n += frames;
        true
    }

    fn publish(&mut self, s: &Settings) {
        let mut keys = KeySet::default();
        let mut down = KeySet::default();
        for k in &self.run.keys {
            keys.insert(k.key);
            if k.down {
                down.insert(k.key);
            }
        }
        self.rebuild(s.octaves);
        let view = View::new(s, &self.records, &self.pool);
        self.sequence = Sequence {
            keys,
            down,
            running: !self.run.keys.is_empty(),
            step: self
                .run
                .step
                .filter(|_| !self.run.keys.is_empty())
                .map(|g| g.rem_euclid(view.total() as i64) as u32),
            total: view.total() as u32,
        };
    }

    /// The notes of the frames `from..to`. `input` gives those frames' keys in frame
    /// order: a slice of [`KeyEvent`]s, or an iterator making them from a host's own
    /// events (a key at or past `to` is not this span's and is not taken; give each
    /// frame's keys once). The notes go to `out` in frame order, and within a frame as
    /// ends that are due, then (the keys taken in) the step's attack. `s` holds for the
    /// whole span. Returns how many keys and notes this call refused for lack of room.
    ///
    /// The result does not depend on how a stretch of frames is cut into calls, so long
    /// as the settings and records change only between the same frames. Does not
    /// allocate.
    pub fn process<I>(
        &mut self,
        from: i64,
        to: i64,
        tempo: &impl Tempo,
        input: I,
        s: &Settings,
        out: &mut impl FnMut(Played),
    ) -> u64
    where
        I: IntoIterator,
        I::Item: Borrow<KeyEvent>,
    {
        let before = self.run.rejected;
        if !s.hold && self.run.keys.iter().any(|k| !k.down) {
            self.run.keys.retain(|k| k.down);
            self.run.dirty = true;
            if self.run.keys.is_empty() {
                self.run.step = None;
            }
        }
        let mut input = input.into_iter().peekable();
        let cell = TEMPO_CELL as i64;
        let mut start = from;
        while start < to {
            let end = start.saturating_add(cell - start.rem_euclid(cell)).min(to);
            self.read_tempo(start, tempo);
            if end - start == 1 || !self.skip_quiet(start, end, &mut input, s) {
                for frame in start..end {
                    self.frame(frame, &mut input, s, out);
                }
            }
            start = end;
        }
        // Keys at or past `to` are not this span's; the caller gives each frame's once.
        self.publish(s);
        self.run.rejected.saturating_sub(before)
    }
}
