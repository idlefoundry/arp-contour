//! Edits of the records, off the audio thread: the one-shot actions on repeated steps and
//! the keyed edits of a contour's points. Each returns what to store, or why not.

use crate::pattern::sort_points;
use crate::pattern::{MAX_POINTS, MAX_STEPS, Point, Pool, Settings, Shape, StepKind, View};
use crate::records::Records;

/// What a one-shot action does to the steps that repeat the step before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeats {
    /// Retrigger: ties and muted repeats become attacks at the pitch they had.
    Retrigger,
    /// Tie each repeat to the note before it.
    Tie,
    /// Mute each repeat.
    Mute,
    /// Every step a note: clears the loop's step states.
    AllNotes,
}

/// Applies a one-shot action for the held `keys`. Returns the new records and the number
/// of steps changed, or a reason when there is nothing to do.
pub fn apply_repeats(
    s: &Settings,
    records: &Records,
    keys: &[u8],
    action: Repeats,
) -> Result<(Records, usize), String> {
    let mut sorted: Vec<u8> = keys.iter().copied().filter(|k| *k < 128).collect();
    sorted.sort_unstable();
    sorted.dedup();
    let mut pool = Pool::default();
    pool.build(&sorted, s.octaves);
    let mut r = records.clone();
    let view = View::new(s, records, &pool);
    let total = view.total();
    if action == Repeats::AllNotes {
        let mut changed = 0;
        for k in r.step_states.iter_mut().take(total) {
            if *k != StepKind::Note {
                *k = StepKind::Note;
                changed += 1;
            }
        }
        if changed == 0 {
            return Err("every step already plays a note".into());
        }
        return Ok((r, changed));
    }
    if pool.len == 0 {
        return Err("hold or name a chord first (keys)".into());
    }
    match action {
        Repeats::Tie | Repeats::Mute => {
            let mut previous = -1;
            let mut changed = 0;
            for i in 0..total as i64 {
                let candidate = view.rank_for(i);
                if i > 0 && candidate >= 0 && candidate == previous {
                    r.step_states[view.source_step(i)] = if action == Repeats::Tie {
                        StepKind::Tie
                    } else {
                        StepKind::Rest
                    };
                    changed += 1;
                }
                previous = candidate;
            }
            if changed == 0 {
                return Err("no step repeats the one before it".into());
            }
            Ok((r, changed))
        }
        Repeats::Retrigger => {
            let mut want: [Option<i32>; MAX_STEPS] = [None; MAX_STEPS];
            let mut changed = 0;
            for (i, want) in want.iter_mut().enumerate().take(total) {
                let g = i as i64;
                let source = view.source_step(g);
                match view.kind(g) {
                    StepKind::Note => *want = Some(view.rank_for(g)),
                    StepKind::Tie => {
                        *want = Some(view.effective_rank(g));
                        r.step_states[source] = StepKind::Note;
                        changed += 1;
                    }
                    StepKind::Rest => {
                        if i > 0
                            && view.rank_for(g) >= 0
                            && view.rank_for(g) == view.rank_for(g - 1)
                        {
                            *want = Some(view.rank_for(g));
                            r.step_states[source] = StepKind::Note;
                            changed += 1;
                        }
                    }
                }
            }
            if changed == 0 {
                return Err("nothing tied or muted to retrigger".into());
            }
            // Where the order or curve now gives another pitch, move it to match, pinning
            // any step the change disturbs (three passes, as the mockup).
            let mut serial = r.pitch_points.iter().map(|p| p.id).max().unwrap_or(0);
            for _ in 0..3 {
                let mut moved = false;
                for (i, w) in want.iter().enumerate().take(total) {
                    let Some(w) = *w else { continue };
                    let current = View::new(s, &r, &pool);
                    if w < 0 || current.rank_for(i as i64) == w {
                        continue;
                    }
                    moved = true;
                    let level = current.level(w);
                    if s.shape == Shape::Drawn {
                        let g = current.grid(i);
                        let x = if s.pitch_reverse { 1.0 - g } else { g };
                        let y = if s.pitch_invert { 1.0 - level } else { level };
                        if let Some(p) = r.pitch_points.iter_mut().find(|p| (p.x - x).abs() < 0.004)
                        {
                            p.y = y;
                        } else if r.pitch_points.len() < MAX_POINTS {
                            serial += 1;
                            r.pitch_points.push(Point { id: serial, x, y });
                            sort_points(&mut r.pitch_points);
                        }
                    } else {
                        let source = current.source_step(i as i64);
                        let v = if s.pitch_invert { 1.0 - level } else { level };
                        r.pitch_edits[source] = Some(v.clamp(0.0, 1.0));
                    }
                }
                if !moved {
                    break;
                }
            }
            if s.shape == Shape::Drawn && r.pitch_points != records.pitch_points {
                r.pitch_edited = true;
            }
            Ok((r, changed))
        }
        Repeats::AllNotes => unreachable!(),
    }
}

// ---------------------------------------------------------------------------------------
// Keyed point edits (the mockup's: interior points keep their order, the ends their x).

/// The nearest a moved point comes to its neighbours, in x.
pub const POINT_GAP: f64 = 0.006;

/// One edit of a contour's points. Coordinates are the source's (un-mirrored): Invert and
/// Reverse are settings an editor applies when it shows them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PointEdit {
    /// A new point; its id is the largest there is plus one.
    Add { x: f64, y: f64 },
    /// Moves a point. An interior point's x stays `POINT_GAP` clear of its neighbours
    /// (and where it is, when they leave no room); an end point keeps its x.
    Move {
        id: i64,
        x: Option<f64>,
        y: Option<f64>,
    },
    /// Removes an interior point; the first and last stay.
    Remove { id: i64 },
}

/// Applies `edit` to `points` (sorted by x, as [`Records`] keeps them). `min_y` is the
/// layer's lowest y: [`PITCH_MIN_Y`](crate::PITCH_MIN_Y) or
/// [`VELOCITY_MIN_Y`](crate::VELOCITY_MIN_Y). Returns the new point's id for an add. On an
/// error nothing has changed.
///
/// An edit of the pitch contour also makes it "edited" (`Records::pitch_edited`); that is
/// the caller's to set, as Ohr's command does.
pub fn edit_points(
    points: &mut Vec<Point>,
    edit: PointEdit,
    min_y: f64,
) -> Result<Option<i64>, String> {
    let unit = |key: &str, v: f64, lo: f64| {
        if (lo..=1.0).contains(&v) {
            Ok(v)
        } else {
            Err(format!("`{key}` must be {lo}..1"))
        }
    };
    match edit {
        PointEdit::Add { x, y } => {
            let (x, y) = (unit("x", x, 0.0)?, unit("y", y, min_y)?);
            if points.len() >= MAX_POINTS {
                return Err(format!("at most {MAX_POINTS} points"));
            }
            let id = points.iter().map(|p| p.id).max().unwrap_or(0) + 1;
            points.push(Point { id, x, y });
            points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.id.cmp(&b.id)));
            Ok(Some(id))
        }
        PointEdit::Move { id, x, y } => {
            let x = x.map(|x| unit("x", x, 0.0)).transpose()?;
            let y = y.map(|y| unit("y", y, min_y)).transpose()?;
            if x.is_none() && y.is_none() {
                return Err("move needs x or y".into());
            }
            let i = points
                .iter()
                .position(|p| p.id == id)
                .ok_or_else(|| format!("no point {id}"))?;
            if let Some(y) = y {
                points[i].y = y;
            }
            if let Some(x) = x
                && i > 0
                && i + 1 < points.len()
            {
                let (lo, hi) = (points[i - 1].x + POINT_GAP, points[i + 1].x - POINT_GAP);
                points[i].x = if lo <= hi {
                    x.clamp(lo, hi)
                } else {
                    points[i].x
                };
            }
            Ok(None)
        }
        PointEdit::Remove { id } => {
            let i = points
                .iter()
                .position(|p| p.id == id)
                .ok_or_else(|| format!("no point {id}"))?;
            if i == 0 || i + 1 == points.len() {
                return Err("the first and last points stay".into());
            }
            points.remove(i);
            Ok(None)
        }
    }
}
