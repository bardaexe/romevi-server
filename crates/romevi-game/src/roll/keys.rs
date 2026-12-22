// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 7f158665:
// `mods/sixm/src/tumble.rs` (`SECONDS`, `BACKWARD`, `FORWARD`, `BACK`, `curve`, `wrap`, `fade`,
// `Shape`). Changed by the ROME VI contributors, 2026: the keys' channels are named; named
// constants; tests of our own.

//! The roll's shape over its second: how far the body has turned over, how it bends, where its
//! legs and hands are, as keys a smooth curve passes through.

use std::f32::consts::{PI, TAU};

use super::vector::{V, smooth};

/// How long a roll lasts, seconds.
pub const SECONDS: f32 = 1.0;
/// A roll whose way is more than this far (radians) from where the body faces goes backward.
pub const BACKWARD: f32 = 2.1;
/// How long the body takes to come in (seconds of the roll)...
const FADE_IN: f32 = 0.10;
/// ...and to go back to the game's own pose at the end.
const FADE_OUT: f32 = 0.14;
/// How many numbers each key holds ([`Shape`]'s channels).
const CHANNELS: usize = 14;

/// A moment of the roll (0 to 1) and the shape's numbers then: the angle turned over, the twist,
/// the back's bend, the chin's, the leading and trailing thigh, the leading and trailing knee,
/// then each hand's place (right, ahead, up), as a share of the arm's reach.
type Key = (f32, [f32; CHANNELS]);

#[rustfmt::skip]
const FORWARD: [Key; 8] = [
    (0.00, [0.00, 0.00, 0.12, 0.00, 0.15, 0.25, -0.10, 0.20, -0.05, 0.30, -0.28, -0.08, 0.30, -0.28]),
    (0.14, [0.60, 0.30, 0.75, 0.30, 1.20, 1.55, 0.10, 0.70, 0.05, 0.42, 0.10, 0.00, 0.36, -0.10]),
    (0.30, [2.35, 0.55, 1.05, 0.70, 1.60, 1.95, 1.00, 1.30, 0.06, 0.28, -0.08, -0.05, 0.24, -0.18]),
    (0.46, [3.95, 0.45, 1.05, 0.65, 1.85, 2.25, 1.50, 1.85, -0.02, 0.25, -0.20, -0.06, 0.24, -0.20]),
    (0.62, [5.40, 0.25, 0.88, 0.35, 1.75, 2.30, 1.25, 2.05, -0.04, 0.27, -0.20, -0.06, 0.25, -0.20]),
    (0.76, [6.10, 0.10, 0.65, 0.10, 1.40, 1.95, 0.55, 1.65, -0.05, 0.30, -0.18, -0.08, 0.28, -0.20]),
    (0.88, [TAU, 0.00, 0.35, 0.00, 0.80, 1.20, 0.15, 0.80, -0.05, 0.31, -0.22, -0.08, 0.30, -0.24]),
    (1.00, [TAU, 0.00, 0.12, 0.00, 0.15, 0.25, -0.10, 0.20, -0.05, 0.30, -0.28, -0.08, 0.30, -0.28]),
];

#[rustfmt::skip]
const BACK: [Key; 8] = [
    (0.00, [0.00, 0.00, 0.12, 0.00, 0.15, 0.25, -0.10, 0.20, -0.05, 0.30, -0.28, -0.08, 0.30, -0.28]),
    (0.15, [0.40, 0.05, 0.70, 0.35, 1.50, 2.05, 1.20, 1.95, -0.02, 0.32, -0.10, -0.06, 0.28, -0.18]),
    (0.31, [1.75, 0.25, 1.05, 0.75, 1.95, 2.15, 1.70, 2.05, 0.02, 0.26, -0.10, -0.05, 0.24, -0.18]),
    (0.47, [3.25, 0.35, 1.10, 0.75, 2.00, 2.00, 1.75, 1.90, 0.06, 0.26, 0.05, -0.04, 0.24, -0.12]),
    (0.63, [4.80, 0.20, 1.00, 0.45, 1.85, 2.15, 1.45, 2.05, 0.02, 0.30, -0.10, -0.06, 0.26, -0.18]),
    (0.78, [5.95, 0.05, 0.72, 0.15, 1.45, 2.05, 0.85, 1.90, -0.04, 0.30, -0.18, -0.08, 0.28, -0.20]),
    (0.89, [TAU, 0.00, 0.35, 0.00, 0.80, 1.20, 0.20, 0.85, -0.05, 0.31, -0.22, -0.08, 0.30, -0.24]),
    (1.00, [TAU, 0.00, 0.12, 0.00, 0.15, 0.25, -0.10, 0.20, -0.05, 0.30, -0.28, -0.08, 0.30, -0.28]),
];

/// The slope at a key between two segments: none at the ends or where the curve turns back,
/// else the harmonic mean of the two, so the curve never overshoots a key.
fn tangent<const N: usize>(keys: &[(f32, [f32; N])], key: usize, channel: usize) -> f32 {
    let slope =
        |at: usize| (keys[at + 1].1[channel] - keys[at].1[channel]) / (keys[at + 1].0 - keys[at].0);
    if key == 0 || key == keys.len() - 1 {
        return 0.0;
    }
    let (before, after) = (slope(key - 1), slope(key));
    if before * after <= 0.0 {
        0.0
    } else {
        2.0 * before * after / (before + after)
    }
}

/// The keys' numbers at `at` (held at the first and the last): a smooth curve through every key.
pub fn curve<const N: usize>(keys: &[(f32, [f32; N])], at: f32) -> [f32; N] {
    let last = keys.len() - 1;
    let at = at.clamp(keys[0].0, keys[last].0);
    let key = keys
        .iter()
        .rposition(|k| k.0 <= at)
        .unwrap_or(0)
        .min(last - 1);
    let width = keys[key + 1].0 - keys[key].0;
    let x = (at - keys[key].0) / width;
    let (square, cube) = (x * x, x * x * x);
    std::array::from_fn(|channel| {
        let (a, b) = (keys[key].1[channel], keys[key + 1].1[channel]);
        a * (2.0 * cube - 3.0 * square + 1.0)
            + b * (3.0 * square - 2.0 * cube)
            + width
                * (tangent(keys, key, channel) * (cube - 2.0 * square + x)
                    + tangent(keys, key + 1, channel) * (cube - square))
    })
}

/// An angle brought within half a turn either way.
pub fn wrap(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

/// How much of the roll's pose shows `t` seconds in: it comes in and goes out smoothly.
pub fn fade(t: f32) -> f32 {
    smooth(t / FADE_IN) * smooth((SECONDS - t) / FADE_OUT)
}

/// The body's shape at one moment.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    /// How far the body has turned over, radians.
    pub angle: f32,
    /// How far it twists about its way, radians (toward the leading side).
    pub twist: f32,
    /// How far the back bends forward, radians.
    pub bend: f32,
    /// How far the chin goes down, radians.
    pub chin: f32,
    /// Each thigh's angle from hanging down, radians (left, right).
    pub thigh: [f32; 2],
    /// Each knee's bend, radians (left, right).
    pub knee: [f32; 2],
    /// Each hand's place (right, ahead, up) as a share of the arm's reach (left, right).
    pub hand: [V; 2],
}

impl Shape {
    /// The shape `t` seconds in, for a roll backward or forward, leading with the right side or
    /// the left.
    pub fn at(t: f32, back: bool, right: bool) -> Shape {
        let k = curve(if back { &BACK } else { &FORWARD }, t / SECONDS);
        let side = if right { 1.0 } else { -1.0 };
        let pair = |lead: f32, trail: f32| if right { [trail, lead] } else { [lead, trail] };
        let hands = [[k[8], k[9], k[10]], [k[11], k[12], k[13]]];
        Shape {
            angle: k[0],
            twist: side * k[1],
            bend: k[2],
            chin: k[3],
            thigh: pair(k[4], k[6]),
            knee: pair(k[5], k[7]),
            hand: if right { [hands[1], hands[0]] } else { hands },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curve_passes_every_key_and_never_overshoots() {
        for keys in [&FORWARD, &BACK] {
            for key in keys {
                let at = curve(keys, key.0);
                assert!(at.iter().zip(key.1).all(|(a, b)| (a - b).abs() < 1e-4));
            }
            for step in 0..=200 {
                let angle = curve(keys, step as f32 / 200.0)[0];
                assert!((-1e-4..=TAU + 1e-4).contains(&angle), "{angle}");
            }
        }
    }

    #[test]
    fn a_roll_starts_and_ends_as_the_game_has_the_body() {
        assert_eq!(fade(0.0), 0.0);
        assert_eq!(fade(SECONDS), 0.0);
        assert_eq!(fade(SECONDS * 0.5), 1.0);
        let (start, end) = (Shape::at(0.0, false, true), Shape::at(SECONDS, false, true));
        assert_eq!(start.angle, 0.0);
        assert!((end.angle - TAU).abs() < 1e-5);
    }

    #[test]
    fn angles_wrap_to_half_a_turn() {
        assert!((wrap(3.0 * PI / 2.0) + PI / 2.0).abs() < 1e-5);
        assert!((wrap(-0.3) + 0.3).abs() < 1e-6);
    }
}
