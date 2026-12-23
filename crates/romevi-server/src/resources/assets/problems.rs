// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Why a resource's assets keep it from starting, in words for whoever wrote or hosts it.

use romevi_session::assets::header::HeaderProblem;
use romevi_session::assets::name::NameProblem;

/// Bytes in a MiB, for the sizes an owner is told.
const BYTES_IN_MIB: f64 = 1024.0 * 1024.0;

/// `bytes` in MiB, one decimal.
pub(crate) fn mebibytes(bytes: u64) -> String {
    format!("{:.1} MiB", bytes as f64 / BYTES_IN_MIB)
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ScanProblem {
    #[error(
        "it streams assets, but this server does not allow them (enabled = false under [assets] in server.toml)"
    )]
    Off,
    #[error(
        "it lists `replace`, but this server forbids replacing the game's own assets \
         (replace = false under [assets] in server.toml)"
    )]
    ReplaceOff,
    #[error("{path}: {why}")]
    Name { path: String, why: NameProblem },
    #[error("{path} is refused: {why}")]
    Header { path: String, why: HeaderProblem },
    #[error("{path} is not well-formed XML: {why}")]
    Xml { path: String, why: String },
    #[error("{0} is a link or leads outside the resource; assets must be plain files inside it")]
    Link(String),
    #[error("`data_files` names {0}, which does not exist in the resource")]
    Missing(String),
    #[error(
        "`data_files` names {0}, inside stream/; a data file is kept elsewhere in the resource"
    )]
    DataInStream(String),
    #[error("{path} could not be read: {error}")]
    Unreadable { path: String, error: String },
    #[error("{path} is {}; an asset file can be at most {} on this server", mebibytes(*.size), mebibytes(*.max))]
    TooBig { path: String, size: u64, max: u64 },
    #[error("its assets weigh {}; a resource streams at most {} on this server", mebibytes(*.size), mebibytes(*.max))]
    ResourceTooBig { size: u64, max: u64 },
    #[error("it streams more than {0} asset files, the most this server allows")]
    TooMany(usize),
    #[error("`replace` names {0}, which is not a file of its stream/ folder")]
    NotStreamed(String),
    #[error("{one} and {two} would both be the same game asset, with different content")]
    Clash { one: String, two: String },
    #[error(
        "its stream/ folder or `data_files` need the resource on disk; the portal's copy \
         cannot stream assets"
    )]
    Memory,
}

impl ScanProblem {
    pub(crate) fn name(path: &str, why: NameProblem) -> Self {
        Self::Name {
            path: path.into(),
            why,
        }
    }

    pub(crate) fn header(path: &str, why: HeaderProblem) -> Self {
        Self::Header {
            path: path.into(),
            why,
        }
    }
}
