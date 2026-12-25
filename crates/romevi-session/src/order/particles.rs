// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the particle effect orders carry (protocol 41): the game's particle effects resources
//! play. A one-shot plays once where it is sent (`particlePlay`); a looped one runs until it is
//! stopped, and a game is given those near its player (`particlesPut`) and told when one stops or
//! leaves its reach (`particlesStop`). They come only from the server: a game never shares one.

use serde::{Deserialize, Serialize};

/// The most looped effects one `particlesPut` carries.
pub const MAX_LOOPS: usize = 64;
/// The most ids one `particlesStop` carries.
pub const MAX_IDS: usize = 256;
/// The largest scale an effect is drawn at: the game's own size is 1.
pub const MAX_SCALE: f32 = 10.0;

/// How an effect is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Look {
    /// Above 0, at most [`MAX_SCALE`].
    pub scale: f32,
    /// How opaque, 0 to 1.
    pub alpha: f32,
    /// Red, green and blue, each 0 to 1, laid over the effect's own colours; none: its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<[f32; 3]>,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            scale: 1.0,
            alpha: 1.0,
            tint: None,
        }
    }
}

impl Look {
    /// Whether every value is in its range.
    pub fn check(&self) -> bool {
        let part = |value: f32| (0.0..=1.0).contains(&value);
        self.scale > 0.0
            && self.scale <= MAX_SCALE
            && part(self.alpha)
            && self.tint.is_none_or(|tint| tint.into_iter().all(part))
    }
}

/// Whether every number of a place or a rotation is finite.
pub fn finite(values: [f32; 3]) -> bool {
    values.iter().all(|value| value.is_finite())
}

/// Play an effect once, at a place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParticlePlay {
    /// The hash of the effect's asset (its dictionary), loaded before it plays.
    pub asset: u32,
    /// The hash of the effect's name in the asset.
    pub name: u32,
    pub position: [f32; 3],
    /// Turned about x, y and z, in degrees.
    pub rotation: [f32; 3],
    pub look: Look,
}

/// A looped effect as a game is given it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Looped {
    /// The server's id, unique while it runs.
    pub id: u32,
    pub asset: u32,
    pub name: u32,
    /// Where it runs; on an entity, where on it (an offset from its middle).
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    /// The shared entity it runs on, which carries it; none: at its place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity: Option<u32>,
    pub look: Look,
}

/// Start these looped effects, or change how they are drawn when they run already.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParticlesPut {
    pub effects: Vec<Looped>,
}

/// Stop these looped effects: their particles fade out, or go at once (`at_once`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParticlesStop {
    pub ids: Vec<u32>,
    #[serde(default)]
    pub at_once: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_is_in_range_or_refused() {
        assert!(Look::default().check());
        let tinted = Look {
            tint: Some([1.0, 0.0, 0.5]),
            ..Look::default()
        };
        assert!(tinted.check());
        for bad in [
            Look {
                scale: 0.0,
                ..Look::default()
            },
            Look {
                scale: MAX_SCALE + 0.1,
                ..Look::default()
            },
            Look {
                alpha: 1.5,
                ..Look::default()
            },
            Look {
                alpha: f32::NAN,
                ..Look::default()
            },
            Look {
                tint: Some([2.0, 0.0, 0.0]),
                ..Look::default()
            },
        ] {
            assert!(!bad.check(), "{bad:?}");
        }
        assert!(finite([1.0, 2.0, 3.0]) && !finite([f32::INFINITY, 0.0, 0.0]));
    }
}
