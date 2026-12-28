// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The assets assigned to this server: fetched, checked and unpacked in memory.
use std::{collections::BTreeMap, io::Read};

use anyhow::{Context, bail};

use super::client::{MAX_PACKAGE, Portal};
use romevi_script::manifest;

/// A resource's files, by path inside it.
pub type Files = BTreeMap<String, Vec<u8>>;

const MAX_ASSET_FILES: usize = 2000;

/// Fetches every asset assigned to this server: each resource's files, by resource name (what
/// the resources take as `resources::Assets`).
pub fn load_assets(portal: &Portal) -> anyhow::Result<BTreeMap<String, Files>> {
    let mut assets = BTreeMap::new();
    for asset in portal.assets()? {
        romevi_session::resource::validate_name(&asset.name)
            .with_context(|| format!("asset name {}", asset.name))?;
        let files = portal
            .fetch(&asset)
            .with_context(|| format!("asset {}", asset.name))?;
        info!(
            "portal",
            "asset {} v{} · {} files",
            asset.name,
            asset.version,
            files.len()
        );
        assets.insert(asset.name, files);
    }
    Ok(assets)
}

/// The resource's files from the package zip, with the same limits the resource loader applies.
pub(super) fn unpack(zip: &[u8]) -> anyhow::Result<Files> {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(zip)).context("reading the asset package")?;
    if archive.len() > MAX_ASSET_FILES {
        bail!("the asset has too many files");
    }
    let mut files = BTreeMap::new();
    let mut total = 0usize;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        if entry.is_dir() {
            continue;
        }
        let path = entry
            .enclosed_name()
            .context("an asset path leaves its folder")?;
        let path = path
            .to_str()
            .context("asset path is not UTF-8")?
            .replace('\\', "/");
        if !manifest::is_manifest(&path) {
            romevi_session::resource::check_path(&path)
                .with_context(|| format!("asset file {path}"))?;
        }
        let mut bytes = Vec::new();
        let limit = romevi_session::resource::MAX_FILE as u64 + 1;
        (&mut entry).take(limit).read_to_end(&mut bytes)?;
        if bytes.len() > romevi_session::resource::MAX_FILE {
            bail!("asset file {path} exceeds 1 MiB");
        }
        total += bytes.len();
        if total > MAX_PACKAGE as usize {
            bail!("the asset is too large");
        }
        files.insert(path, bytes);
    }
    match manifest::find(|name| files.contains_key(name)) {
        Ok(Some(_)) => {}
        Ok(None) => bail!("the asset has no {}", manifest::FILE),
        Err(wrong) => bail!("the asset {wrong}"),
    }
    Ok(files)
}
