// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A version's package unpacked. Every file has to be one its signed manifest names, with that hash.

use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::feed::Why;
use crate::install::Room;
use crate::manifest::Release;
use crate::package::{hex, inside};

/// The package's own list of its files: the one entry the manifest does not name.
const LIST: &str = "SHA256SUMS";
/// Bytes read at once.
const CHUNK: usize = 256 * 1024;

const OTHER: Why = Why::NotSigned("the package does not hold what its manifest says");

/// The files of the package at `part` in `folder`. One that is not as the manifest says, one that is
/// missing and one it does not name refuse the whole package.
pub fn package(part: &Path, release: &Release, folder: &Path, room: Room) -> Result<(), Why> {
    if folder.exists() {
        std::fs::remove_dir_all(folder)?;
    }
    let mut archive = zip::ZipArchive::new(File::open(part)?).map_err(|_| OTHER)?;
    // A package may not say it; what is written is checked either way.
    let size = archive.decompressed_size().unwrap_or(0);
    if room(part.parent().unwrap_or(part)).is_some_and(|free| u128::from(free) < size) {
        return Err(Why::DiskFull);
    }
    let mut laid = 0;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|_| OTHER)?;
        let name = entry.name().trim_start_matches("./").to_owned();
        if entry.is_dir() || name == LIST {
            continue;
        }
        let known = release.files.iter().find(|file| file.path == name);
        let known = known.ok_or(OTHER)?;
        let to = inside(folder, &known.path).ok_or(OTHER)?;
        if to.exists() || !write(&mut entry, &to)?.eq_ignore_ascii_case(&known.sha256) {
            return Err(OTHER);
        }
        laid += 1;
    }
    (laid == release.files.len()).then_some(()).ok_or(OTHER)
}

/// An entry of the package at `to`; its SHA-256.
fn write(entry: &mut dyn Read, to: &Path) -> Result<String, Why> {
    std::fs::create_dir_all(to.parent().unwrap_or(to))?;
    let mut out = File::create(to)?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0u8; CHUNK];
    loop {
        let read = entry.read(&mut chunk);
        let read = read.map_err(|_| Why::NotSigned("the package cannot be unpacked"))?;
        if read == 0 {
            return Ok(hex(&hasher.finalize()));
        }
        hasher.update(&chunk[..read]);
        out.write_all(&chunk[..read])?;
    }
}
