// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The Pluto state every resource runs in, and what it is built from: the allowlists of its
//! libraries, metered string patterns, ROME VI's own string and table functions, a resource's `print` and
//! warnings, failures in words, a tokenizer of Pluto, and the time its scripts ran.

mod allowed;
mod busy;
mod closest;
pub(crate) mod failure;
#[doc(hidden)]
pub mod lex;
mod library;
pub(crate) mod output;
pub(crate) mod pattern;
mod strings;
mod warnings;
#[cfg(test)]
mod watchdog;
pub(crate) use warnings::Warnings;
// The folder is named after its main file.
#[allow(clippy::module_inception)]
mod sandbox;

pub use self::sandbox::*;
