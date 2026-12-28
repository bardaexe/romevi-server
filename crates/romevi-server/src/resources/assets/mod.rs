// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Streamed assets: the files of the game's own formats a resource keeps in its `stream/` folder
//! or lists in `data_files`. Read and checked when the resource starts ([`scan`]), hashed with a
//! cache kept between starts ([`hash_cache`]), published for the connections when the running
//! resources change ([`Published`]), served from disk a piece at a time and paced
//! ([`pacing`]), within what the owner allows ([`settings`]).

pub(crate) mod hash_cache;
pub(crate) mod pacing;
pub mod patch;
pub(crate) mod problems;
mod published;
pub(crate) mod scan;
pub(crate) mod settings;
mod states;
pub mod tools;

pub(crate) use published::{Extra, Published, Served};
pub(crate) use settings::{Rules, SETTINGS};
pub(crate) use states::{Heard, States};

#[cfg(test)]
mod tests;
