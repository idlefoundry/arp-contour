# Arpeggiator design decisions

## Playback and editing

A sequence starts on the first key press of a chord. The kernel measures beats from
that frame using the supplied tempo, so a host can play the arpeggiator independently
of its transport. A missing or invalid tempo keeps the last valid value, with 120 BPM
as the initial fallback.

The kernel and the editor use the same `Pool` and `View`. The pool collects the held
keys across octaves. The view selects each step's pitch and velocity. Swing delays
odd steps without moving the points where the contours are sampled.

`edit_points` gives each new point the largest current id plus one. A move keeps an
interior point between its neighbours, leaving `POINT_GAP` on each side when possible.
The first and last points keep their x coordinates and cannot be removed. The caller
marks a manually edited pitch contour with `pitch_edited`. Loading a preset through
`Records::set_pitch_preset` clears that flag.

## The audio thread

`Arp::process` accepts an iterator so a host can convert its own input events to
`KeyEvent` values as needed, without allocating a conversion buffer. The output
callback receives a `Played` event for each note start and end. On a single frame,
pending ends come first, then key events in input order, then the step's attack.

A 150 % gate followed by a 50 % gate can make two adjacent notes end together.
To keep their order deterministic, the kernel compares the high 32 bits of the
source key id, then the tag, then the serial. A note keeps the tag it started
with, even if `Arp::set_tag` changes the tag for later notes.

A host that reserves a fixed number of bits for serials can use `set_serial` to
set an exclusive limit. If a note would reach the limit, the kernel rejects the
attack without scheduling an end. `process` returns the rejection count for that
call and `rejected` reports the running total.

Prepare new records off the audio thread. `swap_records` returns the old allocation
for disposal off that thread. A host that prepares a whole new kernel can instead
use `carry_from` to exchange held keys, pending ends, the clock, the serial and the
rejection count. Each instance keeps its own records, tag and serial limit.

## Saved state

`Settings::from_params` and `Settings::to_params` use a stable parameter order.
Hosts storing keyed scalars can use `Records::parse` for lenient loading or
`Records::validate` for strict checks. Validation checks the preset first, then
reads fields in the order supplied. Before writing a replacement, remove the old
record families with `record_key` so deleted points and steps do not reappear.

For plug-in state, `Records::to_bytes` writes the `arpc` signature, version byte,
preset name, edited flag, two point lists, pitch edit mask and levels, and two bits
per step for the step states. Version 1 uses little-endian encoding. A new layout
needs a new version while keeping version 1 readable.

`Records::from_bytes` rejects malformed data, including an unknown version,
truncation, trailing bytes, invalid UTF-8 or an invalid step state. It passes the
decoded values through the lenient parser to keep them in range. See the round-trip
and malformed-input tests in `tests/all/records.rs`.

## Playback fixtures

Each file in `fixtures/golden/` defines one playback case in the [README format](../README.md#the-golden-fixture).
The `golden` feature exposes the JSON as `arp_contour::golden::CASES` so a host
can replay the cases that match its library revision.

The tests compare named settings with the numeric parameters, encode 128-bit ids
as decimal strings and preserve the exact value of each 32-bit velocity. Blocks
end at settings or record changes so each change takes effect at the same frame
for every block size.

`tests/all/golden.rs` checks the committed files against the case definitions and
independently replays the JSON at block sizes of 1, 7, 31, 32, 1000 and 96000 frames.
It checks that each note ends once and exercises both ways of replacing records.
The fixtures use the default tag and serial seed. Separate tests in `tests/all/host.rs`
cover custom tags and serial limits, and `tests/all/kernel.rs` covers missing tempo
readings.

## Advancing the clock over quiet frames (2026-12-12)

A tempo cell lasts 32 frames. While a chord sounds, the old loop looked for a step and
scanned pending ends at every frame. Most cells contain neither. Read the tempo on
entry to the cell and check for pending ends before looking at the input iterator.
Keep the original frame loop for a single frame, any key or end in the span, or a
possible step. That preserves the order of ends, keys and attacks.

With the same straight grid index throughout, `View::crossing` checks the same three
candidates throughout. A single check from the previous beat to the last therefore
also finds a delayed step inside the span. Compute that last beat from the clock's
original base and frame count, with the same rounding as a single frame. Recheck on
every call so changes of settings and records need no cache invalidation.

- `kernel::cell_interiors_keep_the_swung_step_note_ends_and_same_frame_order` checks
  split cells, negative frames, both limits of frame numbering and coincident events.
  Dropping the crossing check lost the note at frame 197. Ignoring pending ends moved
  the first end from 69 to 128.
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
