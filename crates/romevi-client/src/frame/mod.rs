// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The frame: what runs once per frame inside the framework's script scope, in its order.

pub(crate) mod aim_assist;
mod away;
mod clock;
mod engine_watch;
mod free_roam;
pub(crate) mod game_entry;
pub(crate) mod game_settings;
mod gas_probe;
mod join_hold;
mod photo_camera;
mod player_group;
mod probe;
mod schedule;
pub(crate) mod switch;
pub(crate) mod telemetry;

pub(crate) use schedule::tick;
