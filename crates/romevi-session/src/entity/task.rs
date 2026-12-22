// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a resource tells a ped to do ([`Task`]), as it travels.

use super::{EntityId, HUNDREDTHS, MAP_LIMIT, centi};

/// The longest animation dictionary or clip name a task carries: the game's longest dictionary
/// name is 120 characters and its longest clip name 108.
pub const MAX_ANIMATION_TEXT: usize = 128;

/// Whether `text` may name an animation: 1 to [`MAX_ANIMATION_TEXT`] printable ASCII characters.
pub fn animation_text(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= MAX_ANIMATION_TEXT
        && text.bytes().all(|b| b.is_ascii_graphic())
}

/// What a resource tells a ped to do, run by its simulating game. Coordinates travel as f32
/// bits, speeds in centimetres a second, so a task compares exactly on both ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Task {
    /// Stand where it is (no task).
    Stand,
    /// Walk about.
    Wander,
    /// Go to a point.
    GoTo { to: [u32; 3], speed: u16 },
    /// Follow a player (their id) or an entity (its id), keeping an offset in centimetres.
    Follow {
        target: u64,
        offset: [i16; 3],
        speed: u16,
    },
    /// Get into a seat of a shared vehicle.
    EnterVehicle { vehicle: EntityId, seat: i8 },
    /// Get out of a shared vehicle.
    LeaveVehicle { vehicle: EntityId },
    /// Play an animation: `duration` in milliseconds (-1: as long as it lasts), the game's three
    /// flag sets as they are: `flags` its animation flags (`eAnimFlags`), `ai_flags` its
    /// animation task's (`eTaskAnimationAiFlags`, the game's `AiFlags`; 0 none) and `ik_flags`
    /// its IK flags (`eIkControlFlags`; 0 none), and how long it blends in and out, in
    /// milliseconds (at most [`crate::clip::MAX_BLEND_MS`]).
    Animation {
        dictionary: String,
        name: String,
        flags: i32,
        duration: i32,
        ai_flags: i32,
        ik_flags: i32,
        blend_in_ms: u16,
        blend_out_ms: u16,
    },
    /// Fight a player (their id) or a ped (its id).
    Combat { target: u64 },
}

impl Task {
    pub const fn code(&self) -> u8 {
        match self {
            Self::Stand => 0,
            Self::Wander => 1,
            Self::GoTo { .. } => 2,
            Self::Follow { .. } => 3,
            Self::EnterVehicle { .. } => 4,
            Self::LeaveVehicle { .. } => 5,
            Self::Animation { .. } => 6,
            Self::Combat { .. } => 7,
        }
    }

    /// The word scripts and the log use.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Stand => "stand",
            Self::Wander => "wander",
            Self::GoTo { .. } => "goTo",
            Self::Follow { .. } => "follow",
            Self::EnterVehicle { .. } => "enterVehicle",
            Self::LeaveVehicle { .. } => "leaveVehicle",
            Self::Animation { .. } => "animation",
            Self::Combat { .. } => "combat",
        }
    }

    /// Go to `to` at `speed` metres a second; `None` for a point off the map.
    pub fn go_to(to: [f32; 3], speed: f32) -> Option<Self> {
        on_map(to).then(|| Self::GoTo {
            to: to.map(f32::to_bits),
            speed: speed_code(speed),
        })
    }

    /// Follow `target` at `offset` metres from it.
    pub fn follow(target: u64, offset: [f32; 3], speed: f32) -> Option<Self> {
        (target != 0 && offset.iter().all(|v| v.is_finite())).then(|| Self::Follow {
            target,
            offset: offset.map(centi),
            speed: speed_code(speed),
        })
    }

    /// Whether every part stands for a real task.
    pub fn valid(&self) -> bool {
        match self {
            Self::GoTo { to, .. } => on_map(to.map(f32::from_bits)),
            Self::Follow { target, .. } | Self::Combat { target } => *target != 0,
            Self::EnterVehicle { seat, .. } => (crate::DRIVER..=crate::MAX_SEAT).contains(seat),
            Self::Animation {
                dictionary,
                name,
                blend_in_ms,
                blend_out_ms,
                ..
            } => {
                animation_text(dictionary)
                    && animation_text(name)
                    && (*blend_in_ms).max(*blend_out_ms) <= crate::clip::MAX_BLEND_MS
            }
            Self::Stand | Self::Wander | Self::LeaveVehicle { .. } => true,
        }
    }
}

fn on_map(at: [f32; 3]) -> bool {
    at.iter().all(|v| v.is_finite() && v.abs() <= MAP_LIMIT)
}

/// The speed code of a speed that is not a number: 1 m/s.
const DEFAULT_SPEED_CODE: u16 = 100;

/// Metres a second as centimetres a second, at most 65 m/s; a speed that is not a number is 1.
fn speed_code(speed: f32) -> u16 {
    if speed.is_finite() {
        (speed * HUNDREDTHS).round().clamp(0.0, f32::from(u16::MAX)) as u16
    } else {
        DEFAULT_SPEED_CODE
    }
}
