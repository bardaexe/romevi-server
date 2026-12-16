// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! LuaLS definition files (`---@meta`) for the editor extension: one for each place scripts run,
//! and one for the natives.

mod class;
mod natives;
mod side;
mod write;

pub(crate) use class::*;
pub use natives::*;
pub use side::*;
use write::*;
