// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a server's owner allows of streamed assets: the `assets*` settings, never above the
//! ceilings every game enforces too (`romevi_session::assets::limits`).

use crate::config::{Place, Setting, Takes, Value, place};
use romevi_session::assets::limits::{
    GIB, MAX_ASSET_FILE, MAX_ASSET_FILES, MAX_ASSET_RESOURCE, MAX_ASSET_TOTAL, MIB,
};
use std::collections::BTreeMap;

/// `assets`: whether resources may stream assets at all.
pub(crate) const ASSETS: &str = "assets";
/// `assets_replace`: whether a resource may list `replace`.
pub(crate) const ASSETS_REPLACE: &str = "assets_replace";
/// `assets_max_file_mb`: the largest asset file, in MiB.
pub(crate) const MAX_FILE_MB: &str = "assets_max_file_mb";
/// `assets_max_resource_mb`: the most one resource streams, in MiB.
pub(crate) const MAX_RESOURCE_MB: &str = "assets_max_resource_mb";
/// `assets_max_total_mb`: the most every running resource streams together, in MiB.
pub(crate) const MAX_TOTAL_MB: &str = "assets_max_total_mb";
/// `assets_max_files`: the most asset files every running resource streams together.
pub(crate) const MAX_FILES: &str = "assets_max_files";
/// `assets_download_kib_player`: each player's download rate in KiB a second; 0 no limit.
pub(crate) const RATE_PLAYER: &str = "assets_download_kib_player";
/// `assets_download_kib_total`: every player's downloads together, KiB a second; 0 no limit.
pub(crate) const RATE_TOTAL: &str = "assets_download_kib_total";

/// The default largest asset file, in MiB.
const DEFAULT_FILE_MB: u64 = 256;
/// The default most one resource streams, in MiB.
const DEFAULT_RESOURCE_MB: u64 = 2048;
/// The default most every resource streams together, in MiB.
const DEFAULT_TOTAL_MB: u64 = 8192;
/// The default most asset files of a server.
const DEFAULT_FILES: u64 = 4096;
/// Bytes in a KiB.
const KIB: u64 = 1024;

/// A size setting in MiB, from 1 to the ceiling.
const fn mebibytes(name: &'static str, place: Place, ceiling: u64, default: u64) -> Setting {
    Setting::live(
        name,
        place,
        Takes::Whole(1, ceiling / MIB, " MiB"),
        Value::Whole(default),
        module_path!(),
    )
}

/// A download rate in KiB a second; 0 means no limit.
const fn rate(name: &'static str, place: Place) -> Setting {
    Setting::live(
        name,
        place,
        Takes::Whole(0, GIB / KIB, " KiB a second"),
        Value::Whole(0),
        module_path!(),
    )
}

/// The settings of streamed assets.
pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        ASSETS,
        place("assets", "enabled"),
        Takes::Switch,
        Value::Switch(true),
        module_path!(),
    ),
    Setting::live(
        ASSETS_REPLACE,
        place("assets", "replace"),
        Takes::Switch,
        Value::Switch(true),
        module_path!(),
    ),
    mebibytes(
        MAX_FILE_MB,
        place("assets", "max_file_mb"),
        MAX_ASSET_FILE,
        DEFAULT_FILE_MB,
    ),
    mebibytes(
        MAX_RESOURCE_MB,
        place("assets", "max_resource_mb"),
        MAX_ASSET_RESOURCE,
        DEFAULT_RESOURCE_MB,
    ),
    mebibytes(
        MAX_TOTAL_MB,
        place("assets", "max_total_mb"),
        MAX_ASSET_TOTAL,
        DEFAULT_TOTAL_MB,
    ),
    Setting::live(
        MAX_FILES,
        place("assets", "max_files"),
        Takes::Whole(1, MAX_ASSET_FILES as u64, " files"),
        Value::Whole(DEFAULT_FILES),
        module_path!(),
    ),
    rate(RATE_PLAYER, place("assets", "download_kib_player")),
    rate(RATE_TOTAL, place("assets", "download_kib_total")),
];

/// The rules a resource's assets are checked against when it starts, as the owner set them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rules {
    pub enabled: bool,
    pub replace: bool,
    /// Bytes.
    pub max_file: u64,
    pub max_resource: u64,
    pub max_total: u64,
    pub max_files: usize,
    /// Bytes a second; 0 no limit.
    pub rate_player: u64,
    pub rate_total: u64,
}

impl Default for Rules {
    fn default() -> Self {
        Self::from_convars(&BTreeMap::new())
    }
}

impl Rules {
    /// The rules the server variables `convars` set, each within its ceiling.
    pub(crate) fn from_convars(convars: &BTreeMap<String, String>) -> Self {
        let switch = |name: &str| {
            convars
                .get(name)
                .and_then(|value| crate::config::switch(value))
                .unwrap_or(true)
        };
        let whole = |name: &str, default: u64| {
            convars
                .get(name)
                .and_then(|value| value.trim().parse::<u64>().ok())
                .unwrap_or(default)
        };
        let bytes = |name: &str, default: u64, ceiling: u64| {
            whole(name, default).saturating_mul(MIB).min(ceiling)
        };
        Self {
            enabled: switch(ASSETS),
            replace: switch(ASSETS_REPLACE),
            max_file: bytes(MAX_FILE_MB, DEFAULT_FILE_MB, MAX_ASSET_FILE),
            max_resource: bytes(MAX_RESOURCE_MB, DEFAULT_RESOURCE_MB, MAX_ASSET_RESOURCE),
            max_total: bytes(MAX_TOTAL_MB, DEFAULT_TOTAL_MB, MAX_ASSET_TOTAL),
            max_files: usize::try_from(whole(MAX_FILES, DEFAULT_FILES))
                .unwrap_or(MAX_ASSET_FILES)
                .min(MAX_ASSET_FILES),
            rate_player: whole(RATE_PLAYER, 0).saturating_mul(KIB),
            rate_total: whole(RATE_TOTAL, 0).saturating_mul(KIB),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_and_the_ceilings_hold() {
        let rules = Rules::default();
        assert!(rules.enabled && rules.replace);
        assert_eq!(rules.max_file, 256 * MIB);
        assert_eq!(rules.max_files, 4096);
        assert_eq!((rules.rate_player, rules.rate_total), (0, 0));
        let convars: BTreeMap<String, String> = [
            ("assets", "off"),
            ("assets_replace", "0"),
            ("assets_max_file_mb", "999999"),
            ("assets_max_files", "99999999"),
            ("assets_download_kib_player", "512"),
        ]
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
        let rules = Rules::from_convars(&convars);
        assert!(!rules.enabled && !rules.replace);
        assert_eq!(rules.max_file, MAX_ASSET_FILE);
        assert_eq!(rules.max_files, MAX_ASSET_FILES);
        assert_eq!(rules.rate_player, 512 * 1024);
    }
}
