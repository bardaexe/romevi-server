// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/carinput.rs` (`available`, `resolve_road_comp`, `read_inputs`, `waiting_value`,
// `write_forced`, `clamp_inputs`). FasterMP's file says of these: "Portions ported from
// GotTwoApples (https://github.com/TideOPL/GotTwoApples),
// crates/gottwoapples-game/src/vehicle/{read,apply}.rs & docs/research/carinput/NOTES.md, by
// TideOPL, GPL-3.0-or-later." Changed by the ROME VI contributors, 2026: the vehicle is found
// with ROME VI's own lookup and its fields read with the runtime's guarded read; the title's
// functions are called through ROME VI's guard under the game's native lock, a fault ending the
// game as any native's does; the waiting writes are read with the runtime's guarded read; the
// readback checks, the key ranges, the enable fallback and the release retries are not taken.
// The drivetrain reading (`drivetrain.rs`, `drivetrain_tests.rs`, `GEARBOX_OF` in `sites.rs`) is
// ported from FasterMP's pull request 212, as those files' headers say.

//! A driver's controls (steering, throttle, brake, handbrake) as the game resolved them, read
//! from a car's control component, and written to another car's so its wheels steer and spin as
//! the driver's do, standing still too. Only for motor vehicles of the road (cars, quads,
//! motorbikes); never aircraft, boats, bicycles or trains.
//!
//! A forced write ([`sites::FORCED`]) wins over the AI's and the player's own for one update of
//! the component; it is written every frame while a copy is driven, and once more, all neutral,
//! when that stops. A forced write that is still waiting for its update refuses a newer one, and a
//! car at rest is updated about once a second: so a write still waiting is given the newer value
//! where it waits.
//!
//! Every function is used only when its first bytes are this build's ([`available`]). Whether the
//! copies' wheels follow as they should needs checking in game.
//!
//! The same vehicles' engine speed and gears are read from their gearbox component
//! ([`drivetrain`]).

mod calls;
pub mod drivetrain;
pub mod sites;

#[cfg(test)]
mod drivetrain_tests;
#[cfg(test)]
mod tests;

use std::sync::OnceLock;

use crate::image::{HEAP, Image};

/// A driver's controls, as the game resolved them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Controls {
    /// -1 to 1, a share of full lock, left positive.
    pub steering: f32,
    /// -1 to 1.
    pub throttle: f32,
    /// 0 to 1.
    pub brake: f32,
    pub handbrake: bool,
}

impl Controls {
    /// Within their ranges; what is not a number is 0.
    pub fn clamped(self) -> Self {
        let within = |value: f32, low: f32, high: f32| {
            if value.is_finite() {
                value.clamp(low, high)
            } else {
                0.0
            }
        };
        Self {
            steering: within(self.steering, -1.0, 1.0),
            throttle: within(self.throttle, -1.0, 1.0),
            brake: within(self.brake, 0.0, 1.0),
            handbrake: self.handbrake,
        }
    }

    /// The four values in the order of [`sites::KEYS`].
    pub fn values(self) -> [f32; 4] {
        [
            self.steering,
            self.throttle,
            self.brake,
            if self.handbrake { 1.0 } else { 0.0 },
        ]
    }
}

/// Whether every function used starts with this build's bytes. Checked once.
pub fn available(image: &Image) -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        sites::ALL
            .iter()
            .all(|(offset, bytes)| image.read::<16>(image.at(*offset)).as_ref() == Some(bytes))
    })
}

/// The id the component's functions take of the vehicle whose script value is `vehicle`, when
/// it is a motor vehicle of the road; none for anything else, or when a field does not read.
///
/// # Safety
/// On the game's main thread, from the frame tick (the lookup takes the game's entity lock).
unsafe fn road_vehicle(image: &Image, vehicle: u128) -> Option<u32> {
    use sites::entity;
    // SAFETY: the caller's promise.
    let address = unsafe { crate::hooks::entity_address(image, vehicle) }?;
    let byte = |at: u64| image.read::<1>(at).map(|bytes| bytes[0]);
    if byte(address + entity::TYPE)? != entity::VEHICLE {
        return None;
    }
    let model_info = image
        .read_u64(address + entity::MODEL_INFO)
        .filter(|info| HEAP.contains(info))?;
    let model_type = byte(model_info + entity::MODEL_TYPE)?;
    let class = byte(address + entity::CLASS)?;
    if !sites::on_the_road(model_type, class) {
        return None;
    }
    image
        .read_u32(address + entity::ID)
        .filter(|id| id & entity::ID_KIND_MASK == entity::ID_VEHICLE)
}

/// The controls of the vehicle whose script value is `vehicle`, as its driver (or its AI) has
/// them this frame; none when it is not a motor vehicle of the road, or this build's functions
/// are not there.
///
/// # Safety
/// On the game's main thread, from the frame tick.
pub unsafe fn read(image: &Image, vehicle: u128) -> Option<Controls> {
    if !available(image) {
        return None;
    }
    // SAFETY: the caller's promise.
    let id = unsafe { road_vehicle(image, vehicle) }?;
    // SAFETY: the caller's promise; every function was checked by `available`.
    unsafe { calls::read(image, id) }.map(Controls::clamped)
}

/// Write `controls` to the vehicle whose script value is `vehicle` for its component's next
/// update, over its driver's and its AI's own; whether they were written (none for what is not a
/// motor vehicle of the road, or when this build's functions are not there).
///
/// # Safety
/// On the game's main thread, from the frame tick.
pub unsafe fn write(image: &Image, vehicle: u128, controls: Controls) -> bool {
    if !available(image) {
        return false;
    }
    // SAFETY: the caller's promise.
    let Some(id) = (unsafe { road_vehicle(image, vehicle) }) else {
        return false;
    };
    // SAFETY: the caller's promise; every function was checked by `available`.
    unsafe { calls::write(image, id, controls.clamped().values()) }
}
