// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Running the game's natives: one call through the game's native lock ([`execute`], [`run`]),
//! the memory its pointers use, and a native that faulted ([`faulted`], [`native_fault`]).

mod execute;
mod fault;
mod memory;

pub(crate) use execute::{check_lock, execute, run};
pub(crate) use fault::{described, faulted, native_fault};
