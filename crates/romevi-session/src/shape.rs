// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player's build and size, as a resource set it (`player:SetShape`): fat and muscle by part
//! of the body, as offsets on the player's character's own values, and the whole body's size.
//! The server keeps it with the player and tells every game ([`PlayerShapes`]); each game puts
//! it on the player's own character or on its stand-in for them.
//!
//! A body control is named by one of [`NAMES`] or by its id in the game, as 1 to 8 hex digits
//! (`"0x"` before them is taken too). Which game values a name stands for is the game's
//! knowledge, kept where the games apply it.

use serde::{Deserialize, Serialize};

/// The body controls a shape may name. A name with a "more" and a "less" control in the game
/// takes a negative offset as "less".
pub const NAMES: [&str; 32] = [
    "chest_fat",
    "chest_muscle",
    "breast_size",
    "chest_height",
    "belly_fat",
    "belly_muscle",
    "belly_round",
    "love_handles",
    "love_handles_muscle",
    "hip_fat",
    "hip_muscle",
    "hip_width",
    "hip_height",
    "butt_fat",
    "butt_muscle",
    "butt_size",
    "thigh_fat",
    "thigh_muscle",
    "calf_fat",
    "calf_muscle",
    "shoulder_fat",
    "shoulder_muscle",
    "upper_arm_fat",
    "upper_arm_muscle",
    "biceps",
    "triceps",
    "forearm_fat",
    "forearm_muscle",
    "back_fat",
    "back_muscle",
    "neck_fat",
    "neck_muscle",
];

/// The most controls one shape names.
pub const MAX_CONTROLS: usize = 64;
/// The largest offset on a control, either way. The game keeps the result within its own
/// limits.
pub const MAX_OFFSET: f32 = 2.0;
/// The smallest and the largest size a shape may ask, as a factor on the character's own. The
/// game keeps the result within the sizes its own characters have.
pub const SIZE: (f32, f32) = (0.5, 1.5);
/// The most hex digits a control's id has.
const MAX_ID_DIGITS: usize = 8;
/// The prefix a control's id may have.
const HEX_PREFIX: &str = "0x";

/// What is wrong with a shape.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ShapeError {
    #[error("{0} is no body control")]
    Control(String),
    #[error("{0} is named twice")]
    Twice(String),
    #[error("the offset of {0} is not a number from -2 to 2")]
    Offset(String),
    #[error("the size is not a number from 0.5 to 1.5")]
    Size,
    #[error("a shape names at most 64 controls")]
    TooMany,
}

/// A player's build and size: `(control, offset)` pairs and a size factor. Empty (no control,
/// no size): the character's own build and size.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub controls: Vec<(String, f32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
}

/// Whether `key` names a body control: one of [`NAMES`], or a nonzero id of 1 to 8 hex digits.
pub fn is_control(key: &str) -> bool {
    if NAMES.contains(&key) {
        return true;
    }
    let digits = key.strip_prefix(HEX_PREFIX).unwrap_or(key);
    (1..=MAX_ID_DIGITS).contains(&digits.len())
        && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
        && u32::from_str_radix(digits, 16).is_ok_and(|id| id != 0)
}

impl Shape {
    /// The character's own build and size.
    pub fn is_empty(&self) -> bool {
        self.controls.is_empty() && self.size.is_none()
    }

    /// Whether every control is one, named once, with an offset in range, and the size is in
    /// range.
    pub fn check(&self) -> Result<(), ShapeError> {
        if self.controls.len() > MAX_CONTROLS {
            return Err(ShapeError::TooMany);
        }
        for (index, (key, offset)) in self.controls.iter().enumerate() {
            if !is_control(key) {
                return Err(ShapeError::Control(key.clone()));
            }
            if self.controls[..index].iter().any(|(other, _)| other == key) {
                return Err(ShapeError::Twice(key.clone()));
            }
            if !offset.is_finite() || offset.abs() > MAX_OFFSET {
                return Err(ShapeError::Offset(key.clone()));
            }
        }
        match self.size {
            Some(size) if !(SIZE.0..=SIZE.1).contains(&size) => Err(ShapeError::Size),
            _ => Ok(()),
        }
    }
}

/// The build and size of these players (protocol 29): `(player, shape)`, each shape checked by
/// [`Shape::check`]. An empty shape: that player has their character's own again (it was
/// cleared, its resource stopped, or the player left). Every player's when a push stream opens,
/// one player's when it changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayerShapes {
    pub players: Vec<(u64, Shape)>,
}

impl PlayerShapes {
    /// These entries into `table` (player to shape): an empty shape, or one that does not
    /// check, removes that player's.
    pub fn apply(&self, table: &mut std::collections::BTreeMap<u64, Shape>) {
        for (player, shape) in &self.players {
            if shape.is_empty() || shape.check().is_err() {
                table.remove(player);
            } else {
                table.insert(*player, shape.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(controls: &[(&str, f32)], size: Option<f32>) -> Shape {
        Shape {
            controls: controls
                .iter()
                .map(|(k, v)| ((*k).to_owned(), *v))
                .collect(),
            size,
        }
    }

    #[test]
    fn names_and_ids_are_controls() {
        for good in ["neck_fat", "biceps", "12ab", "0xEFC858C0", "1"] {
            assert!(is_control(good), "{good}");
        }
        for bad in ["", "0x", "nose", "0", "123456789", "+12", "0x0", "Neck_fat"] {
            assert!(!is_control(bad), "{bad}");
        }
    }

    #[test]
    fn a_shape_is_checked_whole() {
        assert_eq!(shape(&[("neck_fat", 0.4)], Some(1.04)).check(), Ok(()));
        assert_eq!(shape(&[], None).check(), Ok(()));
        assert!(shape(&[], None).is_empty());
        assert_eq!(
            shape(&[("nose", 0.1)], None).check(),
            Err(ShapeError::Control("nose".into()))
        );
        assert_eq!(
            shape(&[("biceps", 0.1), ("biceps", 0.2)], None).check(),
            Err(ShapeError::Twice("biceps".into()))
        );
        for offset in [f32::NAN, 2.5, -2.01] {
            assert!(shape(&[("biceps", offset)], None).check().is_err());
        }
        for size in [0.4, 1.6, f32::INFINITY] {
            assert_eq!(shape(&[], Some(size)).check(), Err(ShapeError::Size));
        }
        let many: Vec<(String, f32)> = (1..=MAX_CONTROLS + 1)
            .map(|n| (format!("{n:x}"), 0.1))
            .collect();
        let too_many = Shape {
            controls: many,
            size: None,
        };
        assert_eq!(too_many.check(), Err(ShapeError::TooMany));
    }

    #[test]
    fn an_order_sets_and_clears_players_shapes() {
        let mut table = std::collections::BTreeMap::new();
        PlayerShapes {
            players: vec![
                (3, shape(&[("biceps", 0.3)], None)),
                (4, shape(&[], Some(1.1))),
            ],
        }
        .apply(&mut table);
        assert_eq!(table.len(), 2);
        PlayerShapes {
            players: vec![(3, Shape::default()), (4, shape(&[("nose", 1.0)], None))],
        }
        .apply(&mut table);
        assert!(table.is_empty());
    }
}
