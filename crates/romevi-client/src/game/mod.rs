// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game as the framework reads and changes it: the `Game` facade over the game's natives,
//! the local player's reading, and the census of the game's own population.

pub(crate) mod angles;
pub(crate) mod arming;
pub(crate) mod boarding;
pub(crate) mod calls;
pub(crate) mod census;
pub(crate) mod disarm;
pub(crate) mod dress;
pub(crate) mod driving;
pub(crate) mod dropped;
pub(crate) mod every_style;
pub(crate) mod height;
pub(crate) mod limp;
pub(crate) mod local;
pub(crate) mod making;
pub(crate) mod model_hold;
pub(crate) mod motion;
pub(crate) mod natives;
pub(crate) mod ped_flags;
pub(crate) mod settling;
pub(crate) mod take_up;

pub(crate) use calls::{Game, entity};
pub(crate) use natives::{NamedNative, native};
