// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A resource's own files on the server (`Files`): one folder per resource under the server's
//! data folder, never the resource's own folder. Names are checked ([`names`]), nothing outside
//! the folder is reached (a link inside it is refused), and the owner's limits hold: the largest
//! file, every file of the resource together, and how many files it keeps.
//!
//! A write is whole or not at all: the bytes go to a file made new beside the target
//! (`.<name>.tmp`, numbered when that name is taken), which then takes the target's place. A name
//! already taken there, by a file or a link, is never opened or removed. Every call is done when
//! it returns.

mod area;
pub(crate) mod names;
mod settings;
mod walk;

pub(crate) use area::Area;
pub(crate) use settings::{SETTINGS, limits};
pub(crate) use walk::Kept;

/// What the owner allows one resource to keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    /// The largest file, in bytes.
    pub file: u64,
    /// Every file of the resource together, in bytes.
    pub resource: u64,
    /// How many files the resource keeps.
    pub count: usize,
}

#[cfg(test)]
mod tests;
