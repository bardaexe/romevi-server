// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a package holds, decided by its bytes. Names, manifests and what anybody says of it never
//! make it more harmless than it is: one program inside makes the whole package a program, and
//! what cannot be looked into counts as one.

mod found;
mod look;
pub mod names;
mod zip;

use found::Found;
use look::Look;
pub use names::NameProblem;

/// The most entries of a package, those of packages inside it counted too.
pub const MAX_ENTRIES: usize = 4096;
/// The largest package read, packed.
pub const MAX_PACKAGE: u64 = 256 << 20;
/// The most a package unpacks to, all entries together.
pub const MAX_UNPACKED: u64 = 2 << 30;

/// What a package is, worst last.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    /// Only files the game takes from ROME VI.
    Files,
    /// Only files of the game's, and some that ROME VI does not give to the game yet: which.
    Unsupported(String),
    /// Something that runs, or that nobody can look into: what.
    Program(String),
    /// Dishonest, broken or empty: why.
    Refused(String),
}

/// Why a package cannot be read at all.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("{0}")]
    Package(String),
    #[error("{0}")]
    Name(#[from] NameProblem),
    #[error("it holds more than {MAX_ENTRIES} files")]
    TooMany,
    #[error("it unpacks to more than a mod may be")]
    TooLarge,
}

/// What may still be unpacked.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    entries: usize,
    bytes: u64,
}

impl Budget {
    /// Room for a package that unpacks to at most `bytes` ([`MAX_UNPACKED`] whatever is asked).
    pub fn of(bytes: u64) -> Self {
        Self {
            entries: MAX_ENTRIES,
            bytes: bytes.min(MAX_UNPACKED),
        }
    }

    fn entries(&mut self, count: usize) -> Result<(), Refusal> {
        self.entries = self.entries.checked_sub(count).ok_or(Refusal::TooMany)?;
        Ok(())
    }

    fn bytes(&mut self, count: u64) -> Result<(), Refusal> {
        self.bytes = self.bytes.checked_sub(count).ok_or(Refusal::TooLarge)?;
        Ok(())
    }
}

/// One file of a package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// `/`-separated, checked ([`names`]).
    pub path: String,
    pub bytes: Vec<u8>,
}

/// A package's verdict and what the server and the launcher go on with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Judged {
    pub verdict: Verdict,
    /// The game's files, those of packages inside it too. The only ones ever written to a
    /// player's PC of a package that is files.
    pub files: Vec<Entry>,
    /// The manifests at its top or in its only folder.
    pub manifests: Vec<Entry>,
    /// Every path of its own, in its order; of a single file its name.
    pub paths: Vec<String>,
}

/// Judge the package `bytes`, called `name` where it came from. `room` is the most it may unpack
/// to.
pub fn judge(name: &str, bytes: &[u8], room: u64) -> Judged {
    let mut found = Found::default();
    let mut budget = Budget::of(room);
    let read = if bytes.len() as u64 > MAX_PACKAGE {
        Err(Refusal::TooLarge)
    } else {
        found.file(name, bytes.to_vec(), 0, &mut budget)
    };
    let verdict = match read {
        Err(why) => Verdict::Refused(why.to_string()),
        Ok(()) => found.verdict(),
    };
    let keep = !matches!(verdict, Verdict::Refused(_));
    Judged {
        verdict,
        files: if keep { found.files } else { Vec::new() },
        manifests: if keep { found.manifests } else { Vec::new() },
        paths: found.paths,
    }
}

/// Whether `bytes` are a package with entries, not one file.
pub fn is_package(name: &str, bytes: &[u8]) -> bool {
    look::look(name, bytes) == Look::Zip
}

/// Every file of a program's package, for the folder it runs from: packages inside it stay packed.
/// One file alone is itself.
pub fn unpack(name: &str, bytes: &[u8], room: u64) -> Result<Vec<Entry>, Refusal> {
    if bytes.len() as u64 > MAX_PACKAGE {
        return Err(Refusal::TooLarge);
    }
    if !is_package(name, bytes) {
        names::check(name)?;
        return Ok(vec![Entry {
            path: name.to_owned(),
            bytes: bytes.to_vec(),
        }]);
    }
    let mut budget = Budget::of(room);
    let mut unpacked = Vec::new();
    for listed in zip::entries(bytes, &mut budget)? {
        if !listed.folder {
            unpacked.push(Entry {
                bytes: zip::read(bytes, &listed, &mut budget)?,
                path: listed.path,
            });
        }
    }
    Ok(unpacked)
}

#[cfg(test)]
mod tests;
