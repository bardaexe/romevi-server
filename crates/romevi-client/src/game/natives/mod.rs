// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Running the game's natives: one call through the game's native lock ([`execute`], [`run`]),
//! the memory its pointers use, a native that faulted ([`faulted`], [`native_fault`]), the
//! natives the framework names itself, each found once ([`native!`], [`NamedNative`]), and the
//! screen fades resources left asked for ([`fades`]).

mod execute;
pub(crate) mod fades;
mod fault;
mod memory;
mod named;
#[cfg(test)]
mod named_tests;

pub(crate) use execute::{check_lock, execute, run};
pub(crate) use fault::{described, faulted, native_fault};
pub(crate) use named::{NamedNative, NativeName, native};
