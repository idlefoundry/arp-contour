//! The keyed point edits, as Ohr's `arpeggiator.pitch_point` and `velocity_point` make them.
use arp_contour::{
    MAX_POINTS, PITCH_MIN_Y, POINT_GAP, Point, PointEdit, VELOCITY_MIN_Y, edit_points,
    preset_points,
};

fn xs(points: &[Point]) -> Vec<(i64, f64)> {
    points.iter().map(|p| (p.id, p.x)).collect()
}

#[test]
fn an_added_point_takes_the_largest_id_plus_one_and_its_place_by_x() {
    let mut points = preset_points("arch").unwrap();
    let edit = PointEdit::Add { x: 0.25, y: 0.4 };
    assert_eq!(edit_points(&mut points, edit, PITCH_MIN_Y), Ok(Some(4)));
    assert_eq!(xs(&points), [(1, 0.0), (4, 0.25), (2, 0.5), (3, 1.0)]);
    // Ids are not reused: with 2 gone the next is still the largest plus one.
    edit_points(&mut points, PointEdit::Remove { id: 2 }, PITCH_MIN_Y).unwrap();
    let edit = PointEdit::Add { x: 0.25, y: 0.9 };
    assert_eq!(edit_points(&mut points, edit, PITCH_MIN_Y), Ok(Some(5)));
    // The same x: by id.
    assert_eq!(xs(&points), [(1, 0.0), (4, 0.25), (5, 0.25), (3, 1.0)]);
    // The first of an empty layer is 1.
    let mut empty = Vec::new();
    let edit = PointEdit::Add { x: 0.0, y: 1.0 };
    assert_eq!(edit_points(&mut empty, edit, VELOCITY_MIN_Y), Ok(Some(1)));
}

#[test]
fn a_moved_interior_point_stays_between_its_neighbours_and_the_ends_keep_their_x() {
    let mut points = preset_points("arch").unwrap();
    let mv = |id, x, y| PointEdit::Move { id, x, y };
    assert_eq!(
        edit_points(&mut points, mv(2, Some(0.9999), Some(0.3)), PITCH_MIN_Y),
        Ok(None)
    );
    assert_eq!(points[1].x, 1.0 - POINT_GAP);
    assert_eq!(points[1].y, 0.3);
    edit_points(&mut points, mv(2, Some(0.0), None), PITCH_MIN_Y).unwrap();
    assert_eq!(points[1].x, 0.0 + POINT_GAP);
    assert_eq!(POINT_GAP, 0.006);
    // An end takes the y and keeps its x.
    edit_points(&mut points, mv(1, Some(0.5), Some(0.7)), PITCH_MIN_Y).unwrap();
    edit_points(&mut points, mv(3, Some(0.5), None), PITCH_MIN_Y).unwrap();
    assert_eq!(xs(&points), [(1, 0.0), (2, 0.006), (3, 1.0)]);
    assert_eq!(points[0].y, 0.7);
    // Neighbours too close to leave room: it stays where it is.
    let mut tight = vec![
        Point {
            id: 1,
            x: 0.5,
            y: 0.0,
        },
        Point {
            id: 2,
            x: 0.505,
            y: 0.5,
        },
        Point {
            id: 3,
            x: 0.51,
            y: 1.0,
        },
    ];
    edit_points(&mut tight, mv(2, Some(0.9), Some(0.25)), PITCH_MIN_Y).unwrap();
    assert_eq!((tight[1].x, tight[1].y), (0.505, 0.25));
}

#[test]
fn the_first_and_last_points_stay() {
    let mut points = preset_points("arch").unwrap();
    for id in [1, 3] {
        assert_eq!(
            edit_points(&mut points, PointEdit::Remove { id }, PITCH_MIN_Y).unwrap_err(),
            "the first and last points stay"
        );
    }
    assert_eq!(
        edit_points(&mut points, PointEdit::Remove { id: 2 }, PITCH_MIN_Y),
        Ok(None)
    );
    assert_eq!(xs(&points), [(1, 0.0), (3, 1.0)]);
}

#[test]
fn a_refused_edit_changes_nothing() {
    let before = preset_points("tide").unwrap();
    let cases: [(PointEdit, f64, &str); 9] = [
        (
            PointEdit::Add { x: 1.5, y: 0.5 },
            PITCH_MIN_Y,
            "`x` must be 0..1",
        ),
        (
            PointEdit::Add { x: 0.5, y: -0.1 },
            PITCH_MIN_Y,
            "`y` must be 0..1",
        ),
        (
            PointEdit::Add { x: 0.5, y: 0.0 },
            VELOCITY_MIN_Y,
            "`y` must be 0.01..1",
        ),
        (
            PointEdit::Add {
                x: f64::NAN,
                y: 0.5,
            },
            PITCH_MIN_Y,
            "`x` must be 0..1",
        ),
        (
            PointEdit::Move {
                id: 3,
                x: None,
                y: None,
            },
            PITCH_MIN_Y,
            "move needs x or y",
        ),
        (
            PointEdit::Move {
                id: 3,
                x: Some(2.0),
                y: Some(0.5),
            },
            PITCH_MIN_Y,
            "`x` must be 0..1",
        ),
        (
            PointEdit::Move {
                id: 99,
                x: Some(0.5),
                y: Some(0.5),
            },
            PITCH_MIN_Y,
            "no point 99",
        ),
        (PointEdit::Remove { id: 99 }, PITCH_MIN_Y, "no point 99"),
        (
            PointEdit::Remove { id: 7 },
            PITCH_MIN_Y,
            "the first and last points stay",
        ),
    ];
    for (edit, lo, why) in cases {
        let mut points = before.clone();
        assert_eq!(
            edit_points(&mut points, edit, lo).unwrap_err(),
            why,
            "{edit:?}"
        );
        assert_eq!(points, before, "{edit:?}");
    }
    // No more than the most.
    let mut full: Vec<Point> = (1..=MAX_POINTS as i64)
        .map(|id| Point {
            id,
            x: id as f64 / 200.0,
            y: 0.5,
        })
        .collect();
    let edit = PointEdit::Add { x: 0.9, y: 0.5 };
    assert_eq!(
        edit_points(&mut full, edit, PITCH_MIN_Y).unwrap_err(),
        "at most 128 points"
    );
    assert_eq!(full.len(), MAX_POINTS);
}
