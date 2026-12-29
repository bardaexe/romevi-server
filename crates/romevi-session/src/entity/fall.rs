// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared peds in a fight: a fall on a resource's request (`ped:KnockDown`) and the way a ped
//! fights hand to hand (`ped:SetFightStyle`).
//!
//! No older game or server hears of them, so the protocol's number stays: a server that has them
//! names [`FIGHTS_ANNOUNCED`] among the features' systems, which older games keep and never read;
//! only a game that finds it there answers `ped.support`, and only a game that answered is sent the
//! order [`crate::order::PedFights`].

use serde::{Deserialize, Serialize};

/// The name a server that has them adds to the features' systems.
pub const FIGHTS_ANNOUNCED: &str = "ped_fights";

/// The shortest fall a resource may ask for, in milliseconds.
pub const KNOCK_DOWN_MIN_MS: u16 = 250;

/// The longest fall a resource may ask for, in milliseconds.
pub const KNOCK_DOWN_MAX_MS: u16 = 10_000;

/// What a game can do with shared peds, from its own checks: sent once a session. Where it says
/// no, the server answers a resource `false, 'unsupported'`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PedSupport {
    /// It can make a ped it simulates fall and get up by itself (`ped:KnockDown`).
    #[serde(default)]
    pub knock_down: bool,
}
