// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a server's owner allows of resources' files: the `files_*` settings, each within a
//! ceiling the server keeps.

use super::Limits;
use crate::config::{Place, Setting, Takes, Value, place};
use std::collections::BTreeMap;

/// `files_max_file_mb`: the largest file a resource keeps, in MiB.
pub(crate) const MAX_FILE_MB: &str = "files_max_file_mb";
/// `files_max_resource_mb`: the most one resource keeps, every file together, in MiB.
pub(crate) const MAX_RESOURCE_MB: &str = "files_max_resource_mb";
/// `files_max_count`: the most files one resource keeps.
pub(crate) const MAX_COUNT: &str = "files_max_count";

/// The default largest file, in MiB.
const DEFAULT_FILE_MB: u64 = 4;
/// The most the largest file may be set to, in MiB: a file is read whole into a script, whose
/// resource has 16 MiB of memory in all (`romevi-script`'s sandbox).
const CEILING_FILE_MB: u64 = 8;
/// The default most one resource keeps, in MiB.
const DEFAULT_RESOURCE_MB: u64 = 256;
/// The most one resource's files may be set to, in MiB.
const CEILING_RESOURCE_MB: u64 = 65_536;
/// The default most files of one resource.
const DEFAULT_COUNT: u64 = 1000;
/// The most files one resource may be set to keep: each write counts them all.
const CEILING_COUNT: u64 = 10_000;
/// Bytes in a MiB.
const MIB: u64 = 1024 * 1024;

/// The settings of resources' files.
pub(crate) const SETTINGS: &[Setting] = &[
    mebibytes(
        MAX_FILE_MB,
        place("files", "max_file_mb"),
        CEILING_FILE_MB,
        DEFAULT_FILE_MB,
    ),
    mebibytes(
        MAX_RESOURCE_MB,
        place("files", "max_resource_mb"),
        CEILING_RESOURCE_MB,
        DEFAULT_RESOURCE_MB,
    ),
    Setting::live(
        MAX_COUNT,
        place("files", "max_count"),
        Takes::Whole(1, CEILING_COUNT, " files"),
        Value::Whole(DEFAULT_COUNT),
        module_path!(),
    ),
];

/// A size setting in MiB, from 1 to `ceiling`.
const fn mebibytes(name: &'static str, place: Place, ceiling: u64, default: u64) -> Setting {
    Setting::live(
        name,
        place,
        Takes::Whole(1, ceiling, " MiB"),
        Value::Whole(default),
        module_path!(),
    )
}

/// The limits the server variables `convars` set, each within its ceiling.
pub(crate) fn limits(convars: &BTreeMap<String, String>) -> Limits {
    let whole = |name: &str, default: u64, ceiling: u64| {
        convars
            .get(name)
            .and_then(|value| value.trim().parse::<u64>().ok())
            .filter(|value| *value >= 1)
            .unwrap_or(default)
            .min(ceiling)
    };
    Limits {
        file: whole(MAX_FILE_MB, DEFAULT_FILE_MB, CEILING_FILE_MB) * MIB,
        resource: whole(MAX_RESOURCE_MB, DEFAULT_RESOURCE_MB, CEILING_RESOURCE_MB) * MIB,
        count: usize::try_from(whole(MAX_COUNT, DEFAULT_COUNT, CEILING_COUNT))
            .unwrap_or(usize::MAX),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn convars(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn the_defaults_and_the_ceilings_hold() {
        let limits = limits(&BTreeMap::new());
        assert_eq!(
            (limits.file, limits.resource, limits.count),
            (4 * MIB, 256 * MIB, 1000)
        );
        let limits = limits_of(&[
            (MAX_FILE_MB, "999999"),
            (MAX_RESOURCE_MB, "2"),
            (MAX_COUNT, "0"),
        ]);
        assert_eq!(
            (limits.file, limits.resource, limits.count),
            (CEILING_FILE_MB * MIB, 2 * MIB, 1000)
        );
    }

    fn limits_of(pairs: &[(&str, &str)]) -> Limits {
        limits(&convars(pairs))
    }
}
