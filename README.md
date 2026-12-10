# arp-contour

Ohr's arpeggiator as a small Rust crate of its own, so that everything that plays it runs
the same code and plays the same notes.

The held chord, repeated over octaves, is a sorted pool of tones. Each step of a loop of 1
to 64 steps picks one tone: by an algorithmic order (up, down, up and down, converge,
diverge, low and up, a fixed shuffle) or by a drawn contour sampled on the even grid and
quantised to the pool. Steps can rest or tie, a second contour scales velocity, and there
are gate, swing, octaves and hold. A sequence starts at its chord's first note and runs on
its own clock, which needs only the tempo.

No run-time dependencies. Nothing the audio thread calls allocates.

## Who uses it

- **Ohr** (the DAW): its `note.contour` kernel, the Arpeggiator device, is a thin wrapper
  over this crate (`crates/daw-patch/src/library/contour.rs`), and its
  `arpeggiator.*` commands apply this crate's edit rules.
- **Olifant** (the synth plug-in): its arpeggiator.

Both pin one commit:

```toml
arp-contour = { git = "https://github.com/idlefoundry/arp-contour.git", rev = "<commit>" }
```

Behaviour here is shared behaviour. A change that alters a single note changes both, so it
is made on purpose, recorded in `docs/decisions.md`, and shows as a diff of the golden
fixture.

## What is in it

| | |
|---|---|
| `Settings` | The parameters: shape, rate, steps, automatic length, octaves, gate, swing, rests and ties skipping or waiting, hold, invert and reverse for pitch and for velocity. `Settings::from_params` reads Ohr's kernel values; `Settings::default()` is Ohr's device. |
| `Records` | The durable records: the drawn pitch contour and its preset, the velocity contour, per-step pitch edits, per-step rests and ties. |
| `Arp` | The kernel. `KeyEvent`s in, `Played` notes out, one call a block. |
| `View`, `Pool` | The pattern itself (what step `i` plays for a chord), for an editor's drawing. |
| `apply_repeats` | The one-shot actions: retrigger, tie or mute repeated steps, all notes. |
| `edit_points` | Add, move and remove a contour's points, with the editor's rules. |

### Driving the kernel

```rust
use arp_contour::{Arp, Constant, KeyEvent, Played, Records, Settings};

let mut arp = Arp::new(48_000.0);           // all storage is made here
let settings = Settings::default();
let mut frame = 0i64;                       // frames since the host started

// One block of `n` frames, with the keys that fall in it (frames absolute, in order):
let keys = [KeyEvent { frame: 0, on: true, key: 60, velocity: 0.8, channel: 0, id: 1 }];
let n = 512;
let rejected = arp.process(frame, frame + n, &Constant(120.0), &keys, &settings, &mut |e: Played| {
    // e.on starts a note, !e.on ends the note with the same e.serial
});
frame += n;
```

- **Keys.** A release carries the id its press had. Frames are absolute; each key is given
  once, in the call whose span holds its frame.
- **Tempo.** `Tempo::bpm(cell_start_frame)` is asked once for each cell of `TEMPO_CELL`
  (32) frames. `None` keeps the last tempo; before any, 120. `Constant(bpm)` and any
  `Fn(i64) -> Option<f64>` are tempos.
- **Within one frame** the order is: ends that are due, then the frame's keys, then the
  step's attack.
- **Block sizes do not matter**: the same frames give the same notes however they are cut
  into calls, so long as settings and records change between the same frames.
- **Records** change with `swap_records(Box<Records>)`, which hands back the old box to be
  freed off the audio thread. A host that makes a fresh kernel for an edit moves the
  running state over with `carry_from`.
- **`sequence()`** says what it is doing as of the last call (keys, which are down, whether
  it runs, the loop step, the loop's length), for an editor's highlight.
- **`reset()`** forgets held keys and sounding notes without ending them; the caller
  silences what sounds.

## The records, stored

As key and scalar pairs, with exactly the keys Ohr keeps in a node's properties
(`Records::parse` lenient, `Records::validate` strict, `Records::write`):

| Key | Value |
|---|---|
| `pitch_preset` | `tide`, `rise`, `fall`, `arch` or `zigzag` |
| `pitch_edited` | whether the contour was changed since the preset |
| `pitch_point.<id>.x`, `pitch_point.<id>.y` | 0..1 of the loop, 0..1 of the chord's range |
| `velocity_point.<id>.x`, `velocity_point.<id>.y` | 0..1 of the loop, 0.01..1 of the played velocity |
| `pitch_edit.<step>` | step 0..63, level 0..1 of the chord's range |
| `step_state.<step>` | `rest` or `tie`; a step with none plays a note |

Coordinates are the source's: invert and reverse are settings an editor applies when it
shows them. And as bytes, versioned, for a plug-in's state (`Records::to_bytes`,
`Records::from_bytes`; the layout is in the doc comment).

## The golden fixture

`fixtures/golden/*.json` is what the kernel plays for a set of cases. Ohr's wrapper and
Olifant each replay every case through their own code and compare the events, which is how
they prove they play the same notes. With the `golden` feature the crate carries the text,
so a pinned commit brings its own fixture:

```toml
[dev-dependencies]
arp-contour = { git = "...", rev = "<commit>", features = ["golden"] }
```

```rust
for (name, json) in arp_contour::golden::CASES { /* replay and compare */ }
```

One case, one file:

```json
{
  "format": 1,
  "name": "hold",
  "about": "what the case shows",
  "sample_rate": 48000.0,
  "frames": 96000,
  "blocks": [1, 7, 31, 32, 1000, 96000],
  "tempo": [[0, 120.0]],
  "params": [0.0, 5.0, 8.0, 1.0, 1.0, 65.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0],
  "settings": {"shape": "up", "rate": "16", "...": "the same, by name"},
  "records": {"pitch_preset": "tide", "pitch_point.1.x": 0.0, "...": "the stored keys"},
  "changes": [{"frame": 70016, "params": [], "settings": {}, "records": {}}],
  "keys": [{"frame": 0, "on": true, "key": 60, "velocity": 0.800000011920929, "channel": 0, "id": "1"}],
  "events": [{"frame": 0, "on": true, "key": 60, "velocity": 0.800000011920929, "channel": 0, "serial": 1, "source": "1"}],
  "rejected": 0
}
```

To replay a case:

1. Make a kernel at `sample_rate` with `Records::validate` of `records` (an object of the
   stored keys above) and `Settings::from_params(params)`. `settings` says the same by name
   and is there to be read; `params` is what to use.
2. Process frames `0..frames` in blocks of each size in `blocks` in turn (a fresh kernel for
   each size). Every size must give exactly `events`, in order.
3. `tempo` is a list of `[frame, bpm]`: the tempo from that frame on (the first is at 0).
   Asked for a cell, answer with the last entry whose frame is not after the cell's start.
4. `keys` are in frame order, and in the order to give them within a frame. A key goes in
   the block whose span holds its frame.
5. A change applies before its frame is processed, and no block spans one: a block that
   would cross a change's frame ends there. A change has `params` (with `settings`),
   `records`, or both. Changes are in frame order, after frame 0 and before `frames`.
6. `events` are the `Played` notes. `id` and `source` are 128-bit numbers written as decimal
   strings. Velocities are 32-bit floats written exactly (as the 64-bit number equal to
   them): read the number and narrow it. The tag is left out: the fixture runs with none.
7. `rejected` is the sum of what `process` returned.

A test (`tests/all/golden.rs`) checks that the fixture covers every shape and rate, one to
four octaves, rests and ties under skip and wait, swing, gates under and over 100 %, hold,
invert and reverse on both layers and on both kinds of shape, the velocity contour, drawn
presets and a contour drawn by hand, pitch edits, tempo changes, another sample rate, keys
joining and leaving, changes of settings and of records while a chord is held, ends due at
one beat, and refusals for lack of room.

### Changing it

The cases are defined in `tests/all/golden.rs`. After a change that is meant to change
what is played, or a new case:

```sh
ARP_CONTOUR_BLESS=1 cargo test --test all golden::the_committed_fixture
cargo test
git diff fixtures/golden    # read every changed event before committing
```

The first command writes the files and `src/golden.rs`; the second checks them. Then both
users move their pinned commit and replay.

`fixtures/mockup/arpeggiator-mockup.json` is something else: the owner's mockup's own
functions, run in Node, against which the pattern logic was ported (600 cases). It is
regenerated in Ohr's repository, where the mockup lives:

```sh
node fixtures/mockup/arpeggiator-mockup.mjs <Ohr>/docs/mockups/arpeggiator/source.html \
  > fixtures/mockup/arpeggiator-mockup.json
```

## Checks

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
```

Integration tests are modules of `tests/all/`. `tests/no_alloc.rs` is a binary of its own
because it replaces the global allocator to count what the kernel allocates (nothing).

## Rules

- Stored keys, the bytes format's version 1, the shape and rate names and the parameter
  order of `Settings::from_params` are forever: projects and plug-in states hold them. New
  things are added at the end.
- `docs/decisions.md` records where the code came from and every decision since. Read it
  before changing anything.
- British spelling in prose and comments.

## Licence

Dual-licensed under `MIT OR Apache-2.0`. See `LICENSE-MIT`, `LICENSE-APACHE`, and `TRADEMARKS.md`.
