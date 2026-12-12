# Decisions

Newest last. An owner's decision is quoted and dated; the rest are the implementing agent's,
with their reasons and evidence. A check is named here only where a test enforces it.

## 1. A crate of its own, shared by Ohr and Olifant (owner; relayed 2026-11-12)

The owner approved moving Ohr's arpeggiator into "a small repository of its own that both
pin at a commit; Ohr's device becomes a thin wrapper", with sequences starting at the first
note, as Ohr's do. Relayed to the implementing agent in its brief on 2026-11-12; the agent
did not hear it from the owner directly.

Ohr and Olifant each pin this one library crate by git at one commit. It has no run-time
dependencies. The licence later changed to Apache-2.0 at `0343b28`.

## 2. Where the code was cut from (agent, 2026-11-12)

Ohr's repository (`DAW-v3`), branch `mac/arp-main`, commit
`899dca72b0fd563e1436b21170336f0726132a32`.

`crates/daw-patch/src/library/contour.rs` (2195 lines):

| Lines | What | Now |
|---|---|---|
| 1-21 | module doc, imports | rewritten (`src/lib.rs`) |
| 23-93 | constants, shape and rate names, presets, parameter indexes | `src/pattern.rs` |
| 95-130 | `Shape`, `StepKind` | `src/pattern.rs` |
| 132-192 | `Settings`, `choice`, `on`, `Settings::from_params` | `src/pattern.rs` |
| 194-207 | `Settings::from_table` | stays in Ohr (it reads Ohr's module spec and `Table`) |
| 209-222 | `Settings::step_beats`, `Point` | `src/pattern.rs` |
| 224-247 | `Records` and its default | `src/records.rs` |
| 249-265 | `preset_points`, `sort_points` | `src/pattern.rs` |
| 267-280 | the record keys, `record_key` | `src/records.rs` |
| 282-418 | `Records::read`, `parse`, `validate`, `write`, `non_note_states` | `src/records.rs` |
| 420-437 | `curve` | `src/pattern.rs` |
| 439-496 | `Pool` | `src/pattern.rs` |
| 498-743 | `View` | `src/pattern.rs` |
| 745-884 | `Repeats`, `apply_repeats` | `src/edit.rs` |
| 886-1371 | the kernel: `Key`, `Off`, `Clock`, `Run`, `Live`, `Contour`, its `NoteModule` | `src/kernel.rs` (`Arp`); `Live`, the note module, note ids and the lineage of made notes stay in Ohr |
| 1373-1900 | unit tests of the kernel | `tests/all/kernel.rs` |
| 1902-2009 | unit tests of the one-shot actions | `tests/all/actions.rs` |
| 2011-2027 | the records' round trip | `tests/all/records.rs` |
| 2030-2195 | `mockup_parity` | `tests/all/mockup.rs` |

`crates/daw-bus/src/command/arpeggiator.rs`: the rules of `edit_points` (lines 227-299: add
takes the largest id plus one; a move keeps an interior point 0.006 clear of its neighbours
and an end point's x; the first and last points cannot be removed) are `edit_points` in
`src/edit.rs`; the three lines of `arpeggiator.pitch_preset` (316-320) are
`Records::set_pitch_preset`. Reading a command's arguments stays in Ohr.

`crates/daw-patch/tests/fixtures/arpeggiator-mockup.json` and `.mjs` are copied unchanged to
`fixtures/mockup/`. The mockup they run (`docs/mockups/arpeggiator/source.html`) stays in
Ohr.

Also read: `docs/plan/arpeggiator.md`, `definitions/arpeggiator.toml`, and the D-ARP records
of Ohr's `docs/DECISIONS.md`. D-ARP-10 is what the code does: a sequence starts at its
chord's first note on its own clock and needs only the tempo. Comments that still said
"song-locked" or "song step" were corrected in the move.

## 3. What changed in the move (agent, 2026-11-12)

The pure logic is the same text, line for line, apart from what follows.

Forced by the move:

- **Visibility.** `MAX_OCTAVES`, `MAX_POOL` and the parameter indexes `P_*` are public (the
  tests are no longer inside the module, and a host needs them); `sort_points`, `EPS`,
  `View::level` and `Records::non_note_states` are `pub(crate)` (their users are now in
  sibling modules). `record_key` is public, for a store's "drop the old record keys".
- **Records as pairs.** `Records::parse` and `validate` take `&[(&str, Scalar)]` in the
  store's order instead of Ohr's `Table`; `Records::write` gives each key and value to a
  closure instead of inserting into a `Table`, and no longer removes the old record keys
  itself (the store does, with `record_key`). `Scalar` is `Number`, `Bool`, `Text` or
  `Other`; `Other` stands for a list or table, which the lenient parser skips and the
  strict one refuses, as before. The parser's body is otherwise unchanged, so the strict
  parser's reasons and their precedence are the same (the first fault in key order; an
  unknown preset before any row). Ohr's wrapper passes its table's pairs in the table's
  order.
- **The kernel's edges.** `NoteEvent` in is `KeyEvent`; `NoteEvent` out is `Played`, which
  carries a `serial` and the `source` key's id instead of a made note id; reading the tempo
  is the `Tempo` trait; what was published to `Live`'s atomics is the `Sequence` that
  `Arp::sequence` returns. See decision 4.
- **Tests.** A constant tempo (`Constant`) stands in for the song's `TimeMap`; the test
  parameters are set by Ohr's names through `Settings::default().to_params()` instead of
  Ohr's module spec; made note ids are serials; `parent` is `source`. The test of the
  transport stopped or toggled is Ohr's wrapper's concern (the transport is behind `Tempo`)
  and is replaced here by two tests of the tempo itself (none read, a bad value, the last
  kept; a change at a cell). All of Ohr's tests also still run in Ohr, unchanged but for
  names, against the wrapper.

Chosen (new, and affecting nothing Ohr plays):

- `Settings::default()` (Ohr's device defaults) and `Settings::to_params()`.
- `Records::set_pitch_preset`, `PITCH_MIN_Y`, `VELOCITY_MIN_Y`, `POINT_GAP`.
- `edit_points` checks that x and y are in range itself (Ohr's command checked them while
  reading its arguments, and still does, first, with the same words).
- `Records::to_bytes` and `from_bytes`: see decision 6.
- `KeySet` and `Sequence` are plain values. The sets leave out a key above 127; Ohr's
  kernel indexed a two-word mask by `key / 64` and would have panicked on one. No such key
  reaches Ohr's kernel (its keys are MIDI's), and a held key above 127 plays nothing in
  either, so this differs only where Ohr's would have crashed.
- The modules (`pattern`, `records`, `edit`, `kernel`) instead of one file.

## 4. The kernel's shape, and where it left the brief's sketch (agent, 2026-11-12)

The brief sketched `Arp` with `process(from, to, tempo, input: &[KeyEvent], s, out) -> u64`
and `Played { frame, on, key, velocity, channel, serial, source }`. Built as sketched, with
these differences, each forced by "not one emitted event may differ from Ohr's":

- **`input` is anything that iterates over key events** (`IntoIterator` whose items borrow
  a `KeyEvent`): a slice works as sketched, and Ohr passes an iterator that makes each
  `KeyEvent` from its own `NoteEvent`. With a slice only, Ohr's wrapper would need a buffer
  to convert into on the audio thread, with a length to bound.
- **`Played::tag` and `Arp::set_tag`.** Ohr orders note ends due at exactly the same beat by
  their made note id, which is (routing generation of the source key, producer, branch,
  serial). Such ends are reachable: a gate of 150 % then of 50 % makes two steps end
  together. The kernel orders them by (top 32 bits of the source id, tag, serial); Ohr sets
  the tag to its producer and branch, so the order is Ohr's in every case, and a host with
  small ids and no tag gets serial order. The tag is stamped on a note when it starts and
  comes back with its end, so Ohr rebuilds exactly the id it gave, even if its namespace
  changed while the note sounded. Enforced by `host::a_note_keeps_the_tag...` and the
  golden case `ends_at_one_beat`.
- **`Arp::set_serial(last, limit)`.** Ohr starts its serials from its seed and has room for
  2^46 of them in an id; past that it rejects the attack. The limit keeps that rejection in
  the kernel, where the pending end is also not made.
- **`Arp::set_sample_rate`.** Ohr's kernel turned a tempo into beats per frame with the
  sample rate of each call's context. The wrapper sets it before each call, so the same
  holds whatever Ohr passes.
- **`Arp::rejected()`** is the count since the kernel was made (it moves with `carry_from`,
  as Ohr's did, and feeds Ohr's status); `process` returns the count of that call, as
  sketched.
- **`Arp::held_ids()`** gives the held keys' ids, which Ohr reports as expression
  references.
- **`Arp::sequence()`** returns what the last `process` left (Ohr published after each
  block); it does not compute.
- `swap_records`, `carry_from`, `reset`, `new`, `TEMPO_CELL` are as sketched. `carry_from`
  moves what Ohr's moved (keys, pending ends, clock, serial, rejections) and leaves
  records, tag and serial limit with each instance. `reset` clears what Ohr's cleared.

## 5. Proof that the move is faithful (agent, 2026-11-12)

- **The golden fixture against Ohr's original kernel.** In a worktree of Ohr at
  `899dca72b` with `contour.rs` untouched, a test module added to it replayed every golden
  case through `Contour` (`NoteModule::process_at`, a `TimeMap` built from the case's
  tempo, the properties table, a record change as a fresh instance and `carry_from`), at
  every block size, comparing every event: frame, on or off, key, velocity, channel, parent
  and the made note id. 36 cases, all equal. That is Ohr's commit `342c4c905` (branch
  `arp-contour`, local and unpublished).
- **The same test against the wrapper**, with `contour.rs` rewritten over this crate at
  `4757f57` (Ohr's commit `d60e19304`, the next on that branch): all equal.
- **Ohr's own tests against the wrapper**: its 18 unit tests of the kernel, actions,
  records and mockup parity, and its device, bus, API and CLI arpeggiator tests, pass with
  only names changed: `cargo test -p daw-patch --lib contour` 21 passed (the 18, the golden
  replay and two of the wrapper's own), `-p daw-patch --test all arpeggiator` 5,
  `-p daw-bus --test all arpeggiator` 3, `-p daw-api --test all arpeggiator` 2,
  `-p daw-cli --test all arpeggiator` 1 (Ohr's D-ARP-12 on that branch).
- **Here**: the moved tests pass (`tests/all/kernel.rs`, `actions.rs`, `mockup.rs`: 600
  mockup cases).

Checked failing once, then restored: an allocation added to `attack` fails
`tests/no_alloc.rs` (558 calls counted); ordering ends by serial alone fails the golden
replay and `host::a_note_keeps_the_tag...`; taking a step a hair late instead of early
fails the kernel tests and the golden replay.

## 6. The bytes form (agent, 2026-11-12)

For a plug-in's state: `arpc`, a version byte (1), the preset's name, the edited flag, the
two lists of points, a mask and the levels of the pitch edits, two bits a step for the
states; little-endian. The layout is in the doc comment of `Records::to_bytes`.

`from_bytes` refuses what is not that (magic, version, cut short, extra bytes, a name that
is not UTF-8, a state that is none of the three) and passes the values through the lenient
parser, so a state from elsewhere cannot give the kernel a value out of range. Version 1 is
forever; a new layout takes a new version and this one stays readable.
Enforced by `records::bytes_round_trip` and `records::bytes_that_are_not_records...`.

## 7. The golden fixture (agent, 2026-11-12)

One JSON file a case in `fixtures/golden/`, format in the README, written by the test that
holds the cases (`ARP_CONTOUR_BLESS=1`) and checked by it otherwise; replayed from the JSON
alone by a second test, at block sizes 1, 7, 31, 32, 1000 and 96000, and again with
`carry_from` where records change. The `golden` feature puts the text in the library
(`arp_contour::golden::CASES`), so a user's replay test reads the fixture of the commit it
pins and nothing has to be copied between repositories.

Choices: `params` beside the named `settings` (one line for a reader:
`Settings::from_params`), and a test that the two agree; records as Ohr's stored keys (Ohr
puts them straight into a properties table); ids as decimal strings (128 bits); velocities
as the exact value of the 32-bit float; changes of settings and records at stated frames
that no block spans, which keeps "any block size" true with changes in play; every case
releases its keys in time for every note to end, and a test checks each note ends once.

What it covers is enforced by `golden::the_fixture_covers_every_shape_rate_and_feature`.

## 8. Not done, and limits (agent, 2026-11-12)

- No benchmark. The kernel does what Ohr's did per frame.
- `Tempo` returning `None` is tested here, but is in no golden case: Ohr's tempo map cannot
  be made to fail a read from a fixture.
- The fixture runs with tag 0 and serials from 0; a host's own tags and serial start are
  its wrapper's to test.
- Ohr has not adopted the crate: the wrapper is on a branch (`arp-contour`) for Ohr's
  maintainers. Until they merge it, a fix in Ohr's `contour.rs` must be made here too, and
  the golden fixture replayed against it.

## 9. What the users pin (agent, 2026-11-12)

Ohr's branch pins `4757f57`, the first commit. The commit after it changes only this file
(Ohr's commit ids in decision 5, which did not exist until Ohr's commits were made), so the
code and the fixture of the two are the same.

## 10. Advance the clock over quiet frames (agent, 2026-12-12)

A tempo cell lasts 32 frames. While a chord sounds, the old loop looked for a step and
scanned pending ends at every frame. Most cells contain neither. Process the first
frame of each cell or part-cell normally. This preserves the tempo read, any change of
chord and the order of ends, keys and attacks. Leave the rest to the same frame loop
if another key arrives, any end can fall due, or a step might start.

With the same straight grid index throughout, `View::crossing` checks the same three
candidates throughout. A single check from the previous beat to the last therefore
also finds a delayed step inside the span. Compute that last beat from the clock's
original base and frame count, with the same rounding as a single frame. Recheck on
every call so changes of settings and records need no cache invalidation.

- `kernel::cell_interiors_keep_the_swung_step_note_ends_and_same_frame_order` checks
  split cells, negative frames, both limits of frame numbering and coincident events.
  Dropping the crossing check lost the note at frame 197. Ignoring pending ends moved
  the first end from 69 to 96.
- `blocks::changing_controls_and_bursts_match_one_frame_at_a_time` compares the notes,
  velocity bits, tempo reads, sequence, held ids and refusals at 44.1 and 48 kHz.
  The same inputs through separate release builds of `0343b28` and this kernel gave
  identical traces (4,273 events, 6,298 tempo reads and 1,024 block snapshots).
  Raising the tempo conversion by 1 % moved the first differing end from 958 to 955.
- `tests/no_alloc.rs` covers the new path. Inserting an allocation and free into
  the skip made its counter fail. No fixture or stored format changed.

For timing, build `examples/process.rs` with `cargo build --release --example process`.
Use the same example in each revision and a clean target directory for each build.
Run one process per measurement with `continuous` or `paced`, the rate in Hz and the
block size in frames. The first mode times 8,388,608 frames back to back. The second
sleeps to absolute deadlines for two seconds and sums callback work including input
selection and reading the sequence. Late completions include scheduler delay.
Neither measures an audio driver or a host. A cell with a key on every frame still
takes the frame loop.
