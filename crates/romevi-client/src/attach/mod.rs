// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The DLL's entry points, called by the game runtime before the game starts.

pub mod exports;
mod input;
mod lost;
mod parts;
mod setup;
mod tick;

pub(crate) use exports::{attach_from, attached};
pub use exports::{
    romevi_attach_host_v1, romevi_input_v1, romevi_present_v1, romevi_present_world_v1,
    romevi_storage_context_v1,
};
pub(crate) use setup::linked;
