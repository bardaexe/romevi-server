// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The occlusion map ROME VI publishes: what the portal says of it (its version, format, the
//! game build it was baked from and its SHA-256), and the file, checked against both. An owner's
//! own bake wins over it (`crate::app::occlusion`).
use anyhow::{Context, bail};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::client::{Portal, PortalError, hex};

/// Where the portal says what map it publishes (no content: none).
const MANIFEST: &str = "/api/v1/game/occlusion-map";
/// The largest map taken from the portal, in bytes.
pub(crate) const MAX_MAP: u64 = 512 << 20;
/// A SHA-256 in hex, in characters.
const SHA256_HEX: usize = 64;

/// What the portal says of the map it publishes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedMap {
    /// It rises with every map the portal publishes.
    pub version: u64,
    /// The file's format (`romevi_session::occlusion::FORMAT`).
    pub format: u16,
    /// The game build it was baked from, as its header says it, in hex.
    pub build: String,
    /// The file's SHA-256, in hex.
    pub sha256: String,
}

impl PublishedMap {
    /// Read from the portal's answer; none for a missing or malformed field.
    pub fn from_json(value: &Value) -> Option<Self> {
        let text = |key: &str| value.get(key)?.as_str().map(str::to_ascii_lowercase);
        let map = Self {
            version: value.get("version")?.as_u64()?,
            format: u16::try_from(value.get("format")?.as_u64()?).ok()?,
            build: text("build")?,
            sha256: text("sha256")?,
        };
        let hex_of = |text: &str, length: usize| {
            text.len() == length && text.bytes().all(|b| b.is_ascii_hexdigit())
        };
        let build_hex = romevi_session::occlusion::BUILD_BYTES * 2;
        (hex_of(&map.sha256, SHA256_HEX) && hex_of(&map.build, build_hex)).then_some(map)
    }

    /// Whether `bytes` are this map's file: its SHA-256.
    pub fn matches(&self, bytes: &[u8]) -> bool {
        hex(&Sha256::digest(bytes)) == self.sha256
    }
}

impl Portal {
    /// The map the portal publishes; none when it publishes none.
    pub fn published_occlusion_map(&self) -> anyhow::Result<Option<PublishedMap>> {
        let answer = match self.get_json(MANIFEST) {
            Ok(Value::Null) => return Ok(None),
            Ok(answer) => answer,
            Err(PortalError::Refused { status, .. }) if status == NOT_FOUND => return Ok(None),
            Err(error) => bail!("{error}"),
        };
        PublishedMap::from_json(&answer)
            .map(Some)
            .context("the portal's occlusion map answer is malformed")
    }

    /// The published map's file, checked against its SHA-256.
    pub fn fetch_occlusion_map(&self, map: &PublishedMap) -> anyhow::Result<Vec<u8>> {
        let bytes = self.download(&format!("{MANIFEST}/{}/file", map.version), MAX_MAP)?;
        if !map.matches(&bytes) {
            bail!("the published occlusion map does not match its checksum");
        }
        Ok(bytes)
    }
}

/// The status of a route the portal does not have (yet).
const NOT_FOUND: u16 = 404;
