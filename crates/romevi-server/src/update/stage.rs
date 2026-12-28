// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A downloaded build checked and unpacked into `updates/staged`, where the next start finds it.
//!
//! The package must match the SHA-256 the portal lists for it; then every file is unpacked
//! inside the folder (no path may leave it) and checked against the package's `manifest.json`
//! (each file's size and SHA-256, the system, and no file it does not list). The work happens in
//! `updates/download`, which becomes `updates/staged` in one rename once all of it is checked:
//! a start never sees half a build.
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, bail};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::program_name;
use super::release::Release;

/// The folder a download is unpacked and checked in.
pub(crate) const DOWNLOAD: &str = "download";
/// The folder of a checked build that the next start puts in place.
pub(crate) const STAGED: &str = "staged";
/// Where the rest of the newest package stays once it is in place.
pub(crate) const PACKAGE: &str = "package";
/// The file in the staged folder that says which build it is.
pub(crate) const MARKER: &str = "update.json";
/// The package's list of its files.
const MANIFEST: &str = "manifest.json";
/// The most files a server package may hold.
const MAX_FILES: usize = 10_000;
/// The most bytes a server package may unpack to.
const MAX_UNPACKED: u64 = 1 << 30;
/// The program's permissions once unpacked on Unix: read and run for all, write for the owner.
#[cfg(unix)]
const PROGRAM_MODE: u32 = 0o755;

/// The build whose files wait in `folder/staged`, if any.
pub(crate) fn staged_in(folder: &Path) -> Option<u64> {
    marker(&folder.join(STAGED))?.get("build")?.as_u64()
}

/// The build whose files were put in place last, if its package is still in `folder`.
pub(crate) fn in_place(folder: &Path) -> Option<u64> {
    marker(&folder.join(PACKAGE))?.get("build")?.as_u64()
}

/// What the marker in the folder `at` says of the build there.
pub(crate) fn marker(at: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(at.join(MARKER)).ok()?).ok()
}

/// The build staged in `folder` that is newer than `this` and may be installed, and its program.
pub fn waiting(folder: &Path, this: Option<u64>) -> Option<(u64, PathBuf)> {
    let build = staged_in(folder)?;
    let newer = this.is_some_and(|this| build > this) && !super::apply::not_again(folder, build);
    newer.then_some((build, staged_program(folder)?))
}

/// The program of the build staged in `folder`.
pub(crate) fn staged_program(folder: &Path) -> Option<PathBuf> {
    let staged = folder.join(STAGED);
    let platform = marker(&staged)?.get("platform")?.as_str()?.to_owned();
    Some(staged.join(program_name(&platform)))
}

/// Checks `zip`, the package of `release`, and unpacks it into `folder/staged`, in place of a
/// build staged before.
pub fn stage(folder: &Path, release: &Release, zip: &[u8]) -> anyhow::Result<()> {
    let digest = hex(&Sha256::digest(zip));
    if digest != release.sha256 || zip.len() as u64 != release.size {
        bail!("the download does not match the size and SHA-256 the portal lists");
    }
    let download = folder.join(DOWNLOAD);
    remove(&download)?;
    fs::create_dir_all(&download).with_context(|| format!("making {}", download.display()))?;
    let unpacked = unpack(zip, &download)?;
    check_manifest(&download, &unpacked, &release.platform)?;
    let program = download.join(program_name(&release.platform));
    if !program.is_file() {
        bail!("the package has no server program");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&program, fs::Permissions::from_mode(PROGRAM_MODE))?;
    }
    let marker = json!({
        "build": release.build,
        "channel": release.channel,
        "platform": release.platform,
    });
    fs::write(download.join(MARKER), marker.to_string())?;
    let staged = folder.join(STAGED);
    remove(&staged)?;
    fs::rename(&download, &staged).with_context(|| format!("making {}", staged.display()))
}

/// Unpacks every file of `zip` under `into`; returns each file's path (with `/`) and SHA-256.
fn unpack(zip: &[u8], into: &Path) -> anyhow::Result<BTreeMap<String, (u64, String)>> {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(zip)).context("reading the package")?;
    if archive.len() > MAX_FILES {
        bail!("the package has too many files");
    }
    let (mut files, mut total) = (BTreeMap::new(), 0u64);
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let relative = entry
            .enclosed_name()
            .context("a path in the package leaves its folder")?;
        let path = into.join(&relative);
        if entry.is_dir() {
            fs::create_dir_all(&path)?;
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut bytes = Vec::new();
        (&mut entry)
            .take(MAX_UNPACKED - total + 1)
            .read_to_end(&mut bytes)?;
        total += bytes.len() as u64;
        if total > MAX_UNPACKED {
            bail!("the package unpacks to more than a server package may");
        }
        fs::File::create(&path)?.write_all(&bytes)?;
        let name = relative.to_string_lossy().replace('\\', "/");
        files.insert(name, (bytes.len() as u64, hex(&Sha256::digest(&bytes))));
    }
    Ok(files)
}

/// The package's `manifest.json` names `platform` and lists exactly the other files unpacked,
/// each with its size and SHA-256.
fn check_manifest(
    folder: &Path,
    unpacked: &BTreeMap<String, (u64, String)>,
    platform: &str,
) -> anyhow::Result<()> {
    let text = fs::read(folder.join(MANIFEST)).context("the package has no manifest.json")?;
    let manifest: Value = serde_json::from_slice(&text).context("reading manifest.json")?;
    if manifest.get("platform").and_then(Value::as_str) != Some(platform) {
        bail!("the package is not for {platform}");
    }
    let listed = manifest
        .get("files")
        .and_then(Value::as_array)
        .context("manifest.json lists no files")?;
    let mut expected = BTreeMap::new();
    for file in listed {
        let path = file.get("path").and_then(Value::as_str);
        let size = file.get("size").and_then(Value::as_u64);
        let sha256 = file.get("sha256").and_then(Value::as_str);
        let (Some(path), Some(size), Some(sha256)) = (path, size, sha256) else {
            bail!("manifest.json has a file without its path, size or SHA-256");
        };
        expected.insert(path.to_owned(), (size, sha256.to_ascii_lowercase()));
    }
    let mut found = unpacked.clone();
    found.remove(MANIFEST);
    for (path, wanted) in &expected {
        match found.remove(path) {
            Some(got) if &got == wanted => {}
            Some(_) => bail!("{path} does not match manifest.json"),
            None => bail!("{path} is listed in manifest.json but not in the package"),
        }
    }
    if let Some(path) = found.keys().next() {
        bail!("{path} is in the package but not in manifest.json");
    }
    Ok(())
}

/// Removes `path` and everything under it, if it is there.
pub(crate) fn remove(path: &Path) -> anyhow::Result<()> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(error).with_context(|| format!("removing {}", path.display()))
        }
        _ => Ok(()),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
