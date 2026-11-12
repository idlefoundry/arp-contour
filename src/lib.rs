//! Ohr's arpeggiator, as one crate that Ohr (its `note.contour` kernel) and Olifant (the
//! synth plug-in) both run, so the two play the same notes.
//!
//! The held chord, repeated over octaves, is a sorted pool of tones. Each step of a loop of
//! `1..=64` steps picks one tone: by an algorithmic order (with rests and ties skipping or
//! waiting) or by a drawn contour sampled on the even grid `i / total`, quantised to the
//! pool. Swing moves odd steps late and never resamples a contour. A sequence starts at its
//! chord's first note: step 1 sounds at that key's frame and step `g` (from 0) starts
//! `(g + swing if g mod total is odd) × step length` beats later, on the kernel's own
//! clock, which needs only the tempo.
//!
//! - [`Settings`], [`Records`]: the parameters and the durable records.
//! - [`Arp`]: the kernel, for the audio thread ([`KeyEvent`] in, [`Played`] out).
//! - [`View`], [`Pool`]: the pattern itself, for an editor's drawing.
//! - [`apply_repeats`], [`edit_points`]: the edits, off the audio thread.
//!
//! The pattern logic is shared by the kernel and the edits, so a command and the sound agree
//! on what a step plays.
//!
//! No dependencies, and no allocation in anything the audio thread calls.
//!
//! ```
//! use arp_contour::{Arp, Constant, KeyEvent, Played, Settings};
//!
//! let mut arp = Arp::new(48_000.0);
//! let settings = Settings::default();
//! // One block of 512 frames at 120 BPM, with the key that falls in it.
//! let keys = [KeyEvent { frame: 0, on: true, key: 60, velocity: 0.8, channel: 0, id: 1 }];
//! let mut played = Vec::new();
//! let rejected = arp.process(0, 512, &Constant(120.0), &keys, &settings, &mut |e: Played| {
//!     played.push(e);
//! });
//! assert_eq!(rejected, 0);
//! assert_eq!((played[0].frame, played[0].on, played[0].key, played[0].serial), (0, true, 60, 1));
//! assert!(arp.sequence().running);
//! ```

mod edit;
#[cfg(feature = "golden")]
pub mod golden;
mod kernel;
mod pattern;
mod records;

pub use edit::{POINT_GAP, PointEdit, Repeats, apply_repeats, edit_points};
pub use kernel::{
    Arp, Constant, KeyEvent, KeySet, MAX_PENDING, Played, Sequence, TEMPO_CELL, Tempo,
};
pub use pattern::{
    MAX_KEYS, MAX_OCTAVES, MAX_POINTS, MAX_POOL, MAX_STEPS, P_AUTO, P_GATE, P_HOLD, P_OCTAVES,
    P_PITCH_INVERT, P_PITCH_REVERSE, P_RATE, P_RESTS, P_SHAPE, P_STEPS, P_SWING, P_VEL_INVERT,
    P_VEL_REVERSE, PARAMS, PRESETS, Point, Pool, RATE_BEATS, RATES, SHAPES, Settings, Shape,
    StepKind, View, preset_points,
};
pub use records::{BYTES_VERSION, PITCH_MIN_Y, Records, Scalar, VELOCITY_MIN_Y, record_key};
