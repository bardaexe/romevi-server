// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a resource tells a ped to do ([`Task`]), as it travels.

use super::{ENTITY_BASE, EntityId, FULL_TURN_DEGREES, HUNDREDTHS, MAP_LIMIT, centi};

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
    /// Turn on the spot to face `heading` (degrees, the game's heading, as f32 bits), then stand.
    Turn { heading: u32 },
    /// Go with a player (their id): follow them on foot, ride in a free seat of the vehicle they
    /// are in (the server gives the seat), get out when they do.
    Ride { player: u64 },
    /// Run away from a player (their id) or a ped (its id), on foot, until another task.
    Flee { target: u64 },
    /// Crouch where it stands, afraid, until another task.
    Cower,
    /// Drive about the roads at the wheel of `vehicle` (the server fills it from the ped's seat),
    /// at `speed`, until another task.
    Drive { vehicle: EntityId, speed: u16 },
    /// Drive `vehicle` to `to` at `speed` and stop within `stop` (centimetres) of it.
    DriveTo {
        vehicle: EntityId,
        to: [u32; 3],
        speed: u16,
        stop: u16,
    },
}

/// The slowest and fastest a driving task may go, in metres a second, and how fast it goes when
/// the resource does not say.
pub const MIN_DRIVE_SPEED: f32 = 1.0;
pub const MAX_DRIVE_SPEED: f32 = 60.0;
pub const DEFAULT_DRIVE_SPEED: f32 = 12.0;

/// How near its point a drive to a place stops, in metres: at least, at most, and when the
/// resource does not say.
pub const MIN_STOP_RANGE: f32 = 5.0;
pub const MAX_STOP_RANGE: f32 = 200.0;
pub const DEFAULT_STOP_RANGE: f32 = 15.0;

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
            Self::Turn { .. } => 8,
            Self::Ride { .. } => 9,
            Self::Flee { .. } => 10,
            Self::Cower => 11,
            Self::Drive { .. } => 12,
            Self::DriveTo { .. } => 13,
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
            Self::Turn { .. } => "turn",
            Self::Ride { .. } => "ride",
            Self::Flee { .. } => "flee",
            Self::Cower => "cower",
            Self::Drive { .. } => "drive",
            Self::DriveTo { .. } => "driveTo",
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

    /// Turn to face `heading` degrees; `None` for one that is not a number.
    pub fn turn(heading: f32) -> Option<Self> {
        heading.is_finite().then(|| Self::Turn {
            heading: heading.rem_euclid(FULL_TURN_DEGREES).to_bits(),
        })
    }

    /// Drive `vehicle` about at `speed` metres a second ([`DEFAULT_DRIVE_SPEED`] when none);
    /// `None` for a speed outside [`MIN_DRIVE_SPEED`] to [`MAX_DRIVE_SPEED`].
    pub fn drive(vehicle: EntityId, speed: Option<f32>) -> Option<Self> {
        Some(Self::Drive {
            vehicle,
            speed: drive_speed(speed)?,
        })
    }

    /// Drive `vehicle` to `to` at `speed` metres a second, stopping within `stop` metres of it
    /// (defaults [`DEFAULT_DRIVE_SPEED`] and [`DEFAULT_STOP_RANGE`]); `None` for a point off the
    /// map, a speed outside its bounds or a stop range outside [`MIN_STOP_RANGE`] to
    /// [`MAX_STOP_RANGE`].
    pub fn drive_to(
        vehicle: EntityId,
        to: [f32; 3],
        speed: Option<f32>,
        stop: Option<f32>,
    ) -> Option<Self> {
        let stop = stop.unwrap_or(DEFAULT_STOP_RANGE);
        let stop_fits = (MIN_STOP_RANGE..=MAX_STOP_RANGE).contains(&stop);
        (on_map(to) && stop_fits).then_some(())?;
        Some(Self::DriveTo {
            vehicle,
            to: to.map(f32::to_bits),
            speed: drive_speed(speed)?,
            stop: speed_code(stop),
        })
    }

    /// Whether the task moves the ped about on its own: walking somewhere, after someone, away
    /// from someone, about, or driving. A place a resource gives it ends such a task.
    pub const fn moves(&self) -> bool {
        matches!(
            self,
            Self::Wander
                | Self::GoTo { .. }
                | Self::Follow { .. }
                | Self::Ride { .. }
                | Self::Flee { .. }
                | Self::Drive { .. }
                | Self::DriveTo { .. }
        )
    }

    /// Whether every part stands for a real task.
    pub fn valid(&self) -> bool {
        match self {
            Self::GoTo { to, .. } => on_map(to.map(f32::from_bits)),
            Self::Follow { target, .. } | Self::Combat { target } | Self::Flee { target } => {
                *target != 0
            }
            Self::Turn { heading } => f32::from_bits(*heading).is_finite(),
            // A player's id, never an entity's.
            Self::Ride { player } => *player != 0 && *player < u64::from(ENTITY_BASE),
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
            Self::Drive { speed, .. } => drive_speed_fits(*speed),
            Self::DriveTo {
                to, speed, stop, ..
            } => {
                let stop = f32::from(*stop) / HUNDREDTHS;
                on_map(to.map(f32::from_bits))
                    && drive_speed_fits(*speed)
                    && (MIN_STOP_RANGE..=MAX_STOP_RANGE).contains(&stop)
            }
            Self::Stand | Self::Wander | Self::Cower | Self::LeaveVehicle { .. } => true,
        }
    }
}

fn on_map(at: [f32; 3]) -> bool {
    at.iter().all(|v| v.is_finite() && v.abs() <= MAP_LIMIT)
}

/// A driving speed's code: the default when none, `None` outside its bounds or not a number.
fn drive_speed(speed: Option<f32>) -> Option<u16> {
    let speed = speed.unwrap_or(DEFAULT_DRIVE_SPEED);
    (MIN_DRIVE_SPEED..=MAX_DRIVE_SPEED)
        .contains(&speed)
        .then(|| speed_code(speed))
}

/// Whether a speed code is a driving speed within its bounds.
fn drive_speed_fits(code: u16) -> bool {
    (MIN_DRIVE_SPEED..=MAX_DRIVE_SPEED).contains(&(f32::from(code) / HUNDREDTHS))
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

#[cfg(test)]
#[path = "task_tests.rs"]
mod tests;
