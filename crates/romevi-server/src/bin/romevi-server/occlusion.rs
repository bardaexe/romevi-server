// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0
//! `romevi-server occlusion-map <file>`: an occlusion map checked the way the server checks one
//! at start, and, for one to publish, what the portal says of it.
use std::path::Path;

use anyhow::{Context, Result};
use romevi_session::occlusion::{FORMAT, decode};
use sha2::{Digest, Sha256};

/// The bytes of a megabyte, for what is printed.
const MEGABYTE: usize = 1 << 20;

/// Check `file`; with `version`, print the portal's description of it as JSON.
pub(crate) fn occlusion_map(file: &Path, version: Option<u64>) -> Result<()> {
    let bytes = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    let map = decode(&bytes).with_context(|| format!("{} is refused", file.display()))?;
    let build: String = map.build.iter().map(|byte| format!("{byte:02x}")).collect();
    let sha256: String = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let known = map.tiles.iter().flatten().count();
    println!(
        "{}: format {FORMAT}, game build {build}, {} by {} tiles ({known} known) from ({}, {}), {} MB",
        file.display(),
        map.across,
        map.down,
        map.origin[0],
        map.origin[1],
        bytes.len().div_ceil(MEGABYTE)
    );
    if let Some(version) = version {
        let described = serde_json::json!({
            "version": version,
            "format": FORMAT,
            "build": build,
            "sha256": sha256,
        });
        println!("{described}");
    }
    Ok(())
}
