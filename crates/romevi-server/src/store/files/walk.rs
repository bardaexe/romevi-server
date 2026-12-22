// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The files a folder of a resource's files holds, walked to a bound: a write sums them all, so
//! a folder full of entries cannot hold the resources' thread.

use super::{Limits, names};
use anyhow::bail;
use std::{io::ErrorKind, path::Path};

/// One file kept: its whole name and its size in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Kept {
    pub name: String,
    pub size: u64,
}

/// The most entries, files and folders, a walk looks at: each file of the most a resource keeps,
/// with as many folders above it as a name has.
pub(super) fn bound(limits: &Limits) -> usize {
    limits.count.saturating_mul(names::MAX_PARTS)
}

/// The files in `folder` and the folders inside it, each named `prefix` and its path from
/// there. What no name could be (the files being written, hidden files, links) is left out. An
/// error once more than `bound` entries are seen; a folder that is not there holds nothing.
pub(super) fn files(folder: &Path, prefix: &str, bound: usize) -> anyhow::Result<Vec<Kept>> {
    let mut walk = Walk {
        kept: Vec::new(),
        seen: 0,
        bound,
    };
    walk.folder(folder, prefix, prefix.matches('/').count())?;
    Ok(walk.kept)
}

/// A walk under way.
struct Walk {
    kept: Vec<Kept>,
    /// The entries seen so far.
    seen: usize,
    bound: usize,
}

impl Walk {
    /// Walks `folder`, `depth` parts below the area.
    fn folder(&mut self, folder: &Path, prefix: &str, depth: usize) -> anyhow::Result<()> {
        let entries = match std::fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
            {
                return Ok(());
            }
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            let entry = entry?;
            self.seen += 1;
            if self.seen > self.bound {
                bail!(
                    "the folder holds more than {} files and folders",
                    self.bound
                );
            }
            let Some(part) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !names::valid_part(&part) {
                continue;
            }
            // Not followed: a link is neither a file nor a folder here.
            let kind = entry.file_type()?;
            let name = format!("{prefix}{part}");
            if kind.is_file() && depth < names::MAX_PARTS {
                let size = entry.metadata()?.len();
                self.kept.push(Kept { name, size });
            } else if kind.is_dir() && depth + 1 < names::MAX_PARTS {
                self.folder(&entry.path(), &format!("{name}/"), depth + 1)?;
            }
        }
        Ok(())
    }
}
