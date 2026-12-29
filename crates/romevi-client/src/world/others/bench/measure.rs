// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a run looked like.

use super::path::Path;
use super::run::{Frame, Ran};
use super::walker::turn;

/// The first moments of a run, in milliseconds, are the connection finding its feet.
const SETTLES: f64 = 2500.0;
/// The longest a stand-in is looked for behind its player, in milliseconds, and how finely.
const LONGEST_BEHIND: usize = 1200;
const BEHIND_STEP: usize = 10;
/// A frame's step this much longer (metres) than the player could go in it is a jump.
const JUMP: f32 = 0.35;
/// The player stood for this long, in milliseconds, before the stand-in's rest is judged.
const RESTED: f64 = 1200.0;
/// Millimetres a metre.
const MILLIMETRES: f32 = 1000.0;
/// Slower than this, in metres a second, the player stands.
const STANDS: f32 = 0.05;

/// The numbers of a run.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Measured {
    /// How far behind the true movement the stand-in is best described, in milliseconds.
    pub behind: f64,
    /// How far it is from where the thing truly is at that moment, in metres: the mean. What delay
    /// and prediction leave of desync, in one figure.
    pub from_truth: f32,
    /// How far off the movement that long ago it is: 95 % of the frames, and the most, metres.
    pub off: f32,
    pub worst: f32,
    /// Frames with a jump, and the longest one, in metres past what the player could go.
    pub jumps: usize,
    pub longest_jump: f32,
    /// Placements by force.
    pub puts: usize,
    /// How much the stand-in's speed changes from frame to frame: 95 % of them, metres a second.
    pub jitter: f32,
    /// While the player stands: metres the stand-in goes and degrees it turns.
    pub strays: f32,
    pub sways: f32,
    /// At the end: degrees it faces away from its player.
    pub faces_off: f32,
    /// How much the stand-in goes up and down against the ground from frame to frame: 95 % of
    /// the frames, in millimetres.
    pub bobs: f32,
    /// How far off the ground its feet are: 95 % of the frames, in metres.
    pub floats: f32,
    pub samples: f64,
    pub delay: f64,
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}

/// The value `percent` of `values` are not above.
fn percentile(values: &mut [f32], percent: usize) -> f32 {
    values.sort_by(f32::total_cmp);
    let last = values.len().saturating_sub(1);
    values.get(last * percent / 100).copied().unwrap_or(0.0)
}

/// How long ago the player was where the stand-in is, over all frames: the least mean distance.
fn behind(path: &Path, frames: &[Frame]) -> f64 {
    (0..LONGEST_BEHIND)
        .step_by(BEHIND_STEP)
        .map(|ago| {
            let ago = ago as f64;
            let sum: f32 = frames
                .iter()
                .map(|frame| apart(frame.ped, path.at(frame.ms - ago).at))
                .sum();
            (ago, sum)
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(0.0, |(ago, _)| ago)
}

/// The player's fastest in the last moments the stand-in may be showing.
fn fastest(path: &Path, ms: f64) -> f32 {
    (0..LONGEST_BEHIND)
        .step_by(BEHIND_STEP)
        .map(|ago| {
            let place = path.at(ms - ago as f64);
            place.speed().hypot(place.velocity[2])
        })
        .fold(0.0, f32::max)
}

pub(super) fn measure(path: &Path, ran: &Ran) -> Measured {
    let frames: Vec<Frame> = ran
        .frames
        .iter()
        .copied()
        .filter(|frame| frame.ms >= SETTLES)
        .collect();
    let ago = behind(path, &frames);
    let mut off: Vec<f32> = frames
        .iter()
        .map(|frame| apart(frame.ped, path.at(frame.ms - ago).at))
        .collect();
    let mut measured = Measured {
        behind: ago,
        from_truth: frames
            .iter()
            .map(|frame| apart(frame.ped, path.at(frame.ms).at))
            .sum::<f32>()
            / frames.len().max(1) as f32,
        worst: off.iter().copied().fold(0.0, f32::max),
        off: percentile(&mut off, 95),
        puts: frames.iter().filter(|frame| frame.put).count(),
        samples: ran.samples,
        delay: ran.delay,
        ..Measured::default()
    };
    let above = |frame: &Frame| frame.ped[2] - path.ground(frame.ped);
    let mut bobs: Vec<f32> = frames
        .windows(2)
        .map(|pair| (above(&pair[1]) - above(&pair[0])).abs() * MILLIMETRES)
        .collect();
    measured.bobs = percentile(&mut bobs, 95);
    let mut floats: Vec<f32> = frames.iter().map(|frame| above(frame).abs()).collect();
    measured.floats = percentile(&mut floats, 95);
    let (mut changes, mut last_speed) = (Vec::new(), None::<f32>);
    for pair in frames.windows(2) {
        let dt = ((pair[1].ms - pair[0].ms) / 1000.0) as f32;
        let went = apart(pair[0].ped, pair[1].ped);
        let over = went - fastest(path, pair[1].ms) * dt * 1.6;
        if over > JUMP {
            measured.jumps += 1;
        }
        measured.longest_jump = measured.longest_jump.max(over);
        if let Some(before) = last_speed.replace(went / dt) {
            changes.push((went / dt - before).abs());
        }
        let stood = (0..RESTED as usize)
            .step_by(BEHIND_STEP)
            .all(|ago| path.at(pair[1].ms - ago as f64).speed() < STANDS);
        if stood {
            measured.strays += went;
            measured.sways += turn(pair[0].facing, pair[1].facing).abs().to_degrees();
        }
    }
    measured.jitter = percentile(&mut changes, 95);
    if let Some(frame) = frames.last() {
        measured.faces_off = turn(frame.facing, path.at(frame.ms).heading)
            .abs()
            .to_degrees();
    }
    measured
}
