// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The shared world in this game: the server's orders for the local player and its world
//! settings ([`spawn`]), and the shared entities' copies by feature.

pub(crate) mod indoors;
pub(crate) mod objects;
pub(crate) mod others;
pub(crate) mod peds;
pub(crate) mod places;
pub(crate) mod registry;
pub(crate) mod spawn;
pub(crate) mod streets;
pub(crate) mod vehicles;

// The frame's steps keep their names (`frame/schedule.rs`, pinned).
pub(crate) use spawn::{environment, tick};
