// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A recorded path a headless player replays: a CSV file of points, one a line.
//!
//! ```text
//! seconds,x,y,z,heading
//! 0.0,215.3,-810.2,30.7,90
//! 0.5,214.6,-810.2,30.7,90
//! ```
//!
//! `seconds` is the time from the path's start (each later than the one before), `x`, `y` and
//! `z` the place in the game's world in metres, `heading` the way it faces in degrees (the
//! game's: 0 north, 90 west). Blank lines and lines starting with `#` are skipped, and so is a
//! first line of column names. Between two points the place is drawn on a straight line, the
//! heading turns the short way, and the speed is the one between them.

use super::route::{Place, wrap};
use std::fmt;
use std::time::Duration;

/// The most points a path may have.
pub const MAX_POINTS: usize = 100_000;
/// The columns of a line.
const COLUMNS: usize = 5;

/// One point of a path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// Seconds from the path's start.
    pub seconds: f64,
    pub position: [f32; 3],
    /// Degrees, the game's heading.
    pub heading: f32,
}

/// A path: at least one point, in time order.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    points: Vec<Point>,
}

/// Why a path file was not taken: the line (counted from 1) and what is wrong with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathError {
    pub line: usize,
    pub reason: &'static str,
}

impl fmt::Display for PathError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line == 0 {
            write!(formatter, "{}", self.reason)
        } else {
            write!(formatter, "line {}: {}", self.line, self.reason)
        }
    }
}

impl std::error::Error for PathError {}

impl Path {
    /// The path written in `text` (see the module's description).
    pub fn parse(text: &str) -> Result<Self, PathError> {
        let mut points: Vec<Point> = Vec::new();
        let mut first = true;
        for (index, line) in text.lines().enumerate() {
            let number = index + 1;
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let point = match parse_point(line) {
                Ok(point) => point,
                // A first line that starts with a letter names the columns.
                Err(_) if first && line.starts_with(|c: char| c.is_ascii_alphabetic()) => {
                    first = false;
                    continue;
                }
                Err(reason) => {
                    return Err(PathError {
                        line: number,
                        reason,
                    });
                }
            };
            first = false;
            if points
                .last()
                .is_some_and(|last| point.seconds <= last.seconds)
            {
                return Err(PathError {
                    line: number,
                    reason: "each time must be later than the one before",
                });
            }
            if points.len() == MAX_POINTS {
                return Err(PathError {
                    line: number,
                    reason: "a path has at most 100000 points",
                });
            }
            points.push(point);
        }
        if points.is_empty() {
            return Err(PathError {
                line: 0,
                reason: "the path has no points",
            });
        }
        Ok(Self { points })
    }

    /// Its first point's place.
    pub fn start(&self) -> [f32; 3] {
        self.points[0].position
    }

    /// How long it takes, from its first point to its last.
    pub fn length(&self) -> Duration {
        let (first, last) = (self.points[0], self.points[self.points.len() - 1]);
        Duration::from_secs_f64((last.seconds - first.seconds).max(0.0))
    }

    /// Where it is `elapsed` after its start, played again from its start each time it ends,
    /// shifted by `offset`.
    pub fn at(&self, elapsed: Duration, offset: [f32; 3]) -> Place {
        let first = self.points[0].seconds;
        let length = self.length().as_secs_f64();
        let into = if length > 0.0 {
            elapsed.as_secs_f64() % length
        } else {
            0.0
        };
        let time = first + into;
        // The last point at or before `time`, and the one after it.
        let after = self.points.partition_point(|point| point.seconds <= time);
        let before = after.saturating_sub(1);
        let one = self.points[before];
        let place = match self.points.get(after) {
            Some(two) => between(one, *two, time),
            None => Place::standing(one.position, one.heading.to_radians()),
        };
        Place {
            position: [
                place.position[0] + offset[0],
                place.position[1] + offset[1],
                place.position[2] + offset[2],
            ],
            ..place
        }
    }
}

/// The place at `time` on the straight line from `one` to `two`.
fn between(one: Point, two: Point, time: f64) -> Place {
    let span = (two.seconds - one.seconds) as f32;
    let share = ((time - one.seconds) as f32 / span).clamp(0.0, 1.0);
    let delta = [
        two.position[0] - one.position[0],
        two.position[1] - one.position[1],
        two.position[2] - one.position[2],
    ];
    let turn = wrap((two.heading - one.heading).to_radians());
    let heading = wrap(one.heading.to_radians() + turn * share);
    Place {
        position: [
            one.position[0] + delta[0] * share,
            one.position[1] + delta[1] * share,
            one.position[2] + delta[2] * share,
        ],
        heading,
        velocity: [delta[0] / span, delta[1] / span, delta[2] / span],
    }
}

/// One line's point.
fn parse_point(line: &str) -> Result<Point, &'static str> {
    let fields: Vec<&str> = line.split(',').map(str::trim).collect();
    if fields.len() != COLUMNS {
        return Err("a line has 5 columns: seconds,x,y,z,heading");
    }
    let number = |field: &str| field.parse::<f64>().ok().filter(|value| value.is_finite());
    let values: Option<Vec<f64>> = fields.iter().map(|field| number(field)).collect();
    let values = values.ok_or("every column is a number")?;
    if values[0] < 0.0 {
        return Err("a time is 0 or more seconds");
    }
    let small = |value: f64| (value.abs() <= f64::from(f32::MAX)).then_some(value as f32);
    let place = [small(values[1]), small(values[2]), small(values[3])];
    let [Some(x), Some(y), Some(z)] = place else {
        return Err("a place is out of range");
    };
    Ok(Point {
        seconds: values[0],
        position: [x, y, z],
        heading: small(values[4]).ok_or("a heading is out of range")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    const SQUARE: &str = "seconds,x,y,z,heading\n\
        # a square of 10 m, walked in 20 s\n\
        0,0,0,5,0\n\
        5,0,10,5,90\n\
        \n\
        10,-10,10,5,180\n\
        15,-10,0,5,270\n\
        20,0,0,5,360\n";

    #[test]
    fn a_path_is_read_with_its_names_comments_and_blank_lines() {
        let path = Path::parse(SQUARE).unwrap();
        assert_eq!(path.start(), [0.0, 0.0, 5.0]);
        assert_eq!(path.length(), Duration::from_secs(20));
        // Halfway along the first side: moving north at 2 m/s, turned half way.
        let place = path.at(Duration::from_millis(2500), [0.0; 3]);
        assert_eq!(place.position, [0.0, 5.0, 5.0]);
        assert_eq!(place.velocity, [0.0, 2.0, 0.0]);
        assert!((place.heading - PI / 4.0).abs() < 1e-5);
        // The heading turns the short way from 270 to 360.
        let place = path.at(Duration::from_millis(17_500), [0.0; 3]);
        assert!((place.heading - wrap((315.0f32).to_radians())).abs() < 1e-5);
        // It plays again from the start, shifted by the offset.
        let again = path.at(Duration::from_millis(22_500), [100.0, 0.0, 0.0]);
        assert_eq!(again.position, [100.0, 5.0, 5.0]);
    }

    #[test]
    fn one_point_is_a_place_to_stand() {
        let path = Path::parse("3,1,2,3,180").unwrap();
        assert_eq!(path.length(), Duration::ZERO);
        let place = path.at(Duration::from_secs(9), [0.0; 3]);
        assert_eq!(place.position, [1.0, 2.0, 3.0]);
        assert_eq!(place.velocity, [0.0; 3]);
    }

    #[test]
    fn a_bad_file_names_its_line() {
        let error = |text: &str| Path::parse(text).unwrap_err();
        assert_eq!(error("").reason, "the path has no points");
        assert_eq!(error("# only a comment\n").line, 0);
        assert_eq!(error("0,0,0,0,0\n0,1,0,0,0").line, 2);
        assert_eq!(
            error("0,0,0,0").reason,
            "a line has 5 columns: seconds,x,y,z,heading"
        );
        assert_eq!(error("0,0,x,0,0").reason, "every column is a number");
        assert_eq!(error("-1,0,0,0,0").reason, "a time is 0 or more seconds");
        assert_eq!(error("0,1e300,0,0,0").reason, "a place is out of range");
        assert_eq!(error("0,inf,0,0,0").reason, "every column is a number");
        // Column names only on the first line.
        assert_eq!(error("0,0,0,0,0\nseconds,x,y,z,heading").line, 2);
        assert_eq!(
            error("0,0,0,0,0\n1,0,0,0,0\nnope").to_string(),
            "line 3: a line has 5 columns: seconds,x,y,z,heading"
        );
    }
}
