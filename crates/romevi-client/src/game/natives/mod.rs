// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Running the game's natives: one call through the game's native lock ([`execute`], [`run`]),
//! the memory its pointers use, a native that faulted ([`faulted`], [`native_fault`]), the
//! natives the framework names itself, each found once ([`native!`], [`NamedNative`]), the
//! screen fades resources left asked for ([`fades`]), what they left changed of the player's own person
//! ([`own_ped`]), the pool handles a call carries, held to the game's pools before it runs (`pool_handles`), the vehicle a seat native is given,
//! held to having seats (`seat_checks`), the vehicle a door or window native is given, held to its
//! model's bones being loaded (`window_checks`), the entity a few natives are given first,
//! held to their kind (`kind_checks`), and what a resource may give at all (`given`).

mod execute;
pub(crate) mod faces;
pub(crate) mod fades;
mod fault;
mod given;
mod kind_checks;
mod memory;
mod named;
#[cfg(test)]
mod named_tests;
pub(crate) mod own_ped;
mod pool_handles;
pub(crate) mod script_camera;
mod seat_checks;
mod window_checks;

pub(crate) use execute::{FRAMEWORK, check_lock, execute, run};
pub(crate) use fault::{described, faulted, native_fault};
pub(crate) use given::{forget_handles, hand_out, keeps_handles, moved};
pub(crate) use named::{NamedNative, NativeName, native};
pub(crate) use window_checks::vehicle_bones;
