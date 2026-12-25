// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Resources' recordings of players (`player:RecordVoice`): one folder per resource under the
//! server's data folder (`db/recordings/<resource>/`), apart from the resources' files, with
//! limits of their own.
//!
//! A recording under way is written as `<name>.<extension>.part` ([`Writer`]) and renamed when it
//! ends. Its format is valid at every part written, so a server stopped half way leaves a file
//! that plays: [`Shelf::recover`] renames such files in at the next start. A name already taken,
//! by a recording or one under way, is never written over.

mod shelf;
mod writer;

pub(crate) use shelf::Shelf;
pub(crate) use writer::Writer;

/// The end of a recording under way's file name.
pub(crate) const PART: &str = ".part";
/// The longest name of a recording, without its extension, in bytes.
pub(crate) const MAX_NAME: usize = 64;

/// What a recording is of, by its file's extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    /// Ogg Opus: the player's voice.
    Voice,
}

impl Format {
    /// The extension of its files.
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Format::Voice => "ogg",
        }
    }

    /// The word the script API gives for it.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Format::Voice => "voice",
        }
    }

    pub(super) fn of(name: &str) -> Option<Format> {
        name.strip_suffix(".ogg").map(|_| Format::Voice)
    }
}

/// One recording on the shelf.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Info {
    /// Its name with its extension.
    pub name: String,
    pub format: Format,
    pub bytes: u64,
    /// How long it is, as far as its file says.
    pub seconds: f64,
}

/// Whether `name` may name a recording (without its extension): 1 to [`MAX_NAME`] of A-Z a-z
/// 0-9 `_` `-`.
pub(crate) fn valid_name(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        && crate::store::files::names::valid_part(name)
}

#[cfg(test)]
mod tests;
