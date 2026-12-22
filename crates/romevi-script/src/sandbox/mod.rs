// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The Lua state every resource runs in, and what it is built from: metered string patterns, a
//! resource's `print`, failures in words, a tokenizer of Lua, and the time its scripts ran.

mod busy;
pub(crate) mod failure;
pub(crate) mod lex;
mod loops;
pub(crate) mod output;
pub(crate) mod pattern;
// The folder is named after its main file.
#[allow(clippy::module_inception)]
mod sandbox;

pub use self::sandbox::*;
