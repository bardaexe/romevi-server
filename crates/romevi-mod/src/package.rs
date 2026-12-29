// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A version of ROME VI as it lies in its folder, checked against the list of its files.
//!
//! The files the game's process loads are checked first and kept open, so nobody changes them
//! between the check and the load, and the framework is there before the runtime maps the title.
//! The rest ([`Package::rest`]) is checked right after.

use std::fs::File;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// What the game's process loads: the framework and its script runtime.
pub const FRAMEWORK: &str = "framework/romevi-client.dll";
pub const IN_GAME: [&str; 2] = [FRAMEWORK, "framework/romevi-lua.dll"];
/// Bytes read at once while hashing.
const CHUNK: usize = 1 << 20;
/// FILE_SHARE_READ: others may read a file held open here, not write or remove it.
#[cfg(windows)]
const SHARE_READ: u32 = 1;

/// One file of a version, as its list names it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "updater", derive(serde::Deserialize))]
pub struct Listed {
    /// Relative to the version's folder, with `/`.
    pub path: String,
    /// 64 hex digits.
    pub sha256: String,
}

/// A complete version.
#[derive(Debug)]
pub struct Package {
    pub version: String,
    pub framework: PathBuf,
    #[cfg(feature = "updater")]
    pub folder: PathBuf,
    /// Its files outside the game's process, not checked yet: each with the SHA-256 it is listed with.
    pub rest: Vec<(PathBuf, String)>,
    /// The checked files, held open until the framework is loaded.
    _held: Vec<File>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("its list names a file outside it")]
    Outside,
    #[error("its list does not name {0}")]
    NotListed(&'static str),
    #[error("{0} is missing or is not ROME VI's")]
    File(String),
}

/// The path of a listed file inside `folder`: plain names between `/`, nothing that leaves it.
pub fn inside(folder: &Path, path: &str) -> Option<PathBuf> {
    let plain = |part: &str| {
        !part.is_empty() && part != "." && part != ".." && !part.contains(['\\', ':', '\0'])
    };
    path.split('/').all(plain).then(|| {
        path.split('/')
            .fold(folder.to_path_buf(), |at, part| at.join(part))
    })
}

fn hold(path: &Path) -> std::io::Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, SHARE_READ);
    options.open(path)
}

/// A SHA-256 as 64 hex digits.
pub fn hex(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The file, when its SHA-256 is `sha256`; held open for reading only.
pub fn checked(path: &Path, sha256: &str) -> Option<File> {
    let mut file = hold(path).ok()?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0u8; CHUNK];
    loop {
        match file.read(&mut chunk).ok()? {
            0 => break,
            read => hasher.update(&chunk[..read]),
        }
    }
    file.rewind().ok()?;
    hex(&hasher.finalize())
        .eq_ignore_ascii_case(sha256)
        .then_some(file)
}

impl Package {
    /// The version in `folder`, when what the game loads of it is what the list of its `files` says.
    pub fn of(folder: &Path, version: &str, files: &[Listed]) -> Result<Self, Error> {
        let mut package = Self {
            version: version.to_owned(),
            framework: PathBuf::new(),
            #[cfg(feature = "updater")]
            folder: folder.to_path_buf(),
            rest: Vec::new(),
            _held: Vec::new(),
        };
        for file in files {
            let path = inside(folder, &file.path).ok_or(Error::Outside)?;
            if !IN_GAME.contains(&file.path.as_str()) {
                package.rest.push((path, file.sha256.clone()));
                continue;
            }
            let held =
                checked(&path, &file.sha256).ok_or_else(|| Error::File(file.path.clone()))?;
            package._held.push(held);
            if file.path == FRAMEWORK {
                package.framework = path;
            }
        }
        match IN_GAME
            .into_iter()
            .find(|name| !files.iter().any(|file| file.path == *name))
        {
            Some(missing) => Err(Error::NotListed(missing)),
            None => Ok(package),
        }
    }

    /// The first of the other files that is missing or not as listed.
    pub fn wrong(&self) -> Option<&Path> {
        self.rest
            .iter()
            .find(|(path, sha256)| checked(path, sha256).is_none())
            .map(|(path, _)| path.as_path())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_cannot_name_a_file_outside_its_version() {
        let folder = Path::new("home");
        for path in [
            "../a.dll",
            "a/../../b",
            "C:/a.dll",
            "/a",
            "a\\b",
            "",
            "a//b",
        ] {
            assert_eq!(inside(folder, path), None, "{path}");
        }
        assert_eq!(
            inside(folder, "a/b.dll"),
            Some(folder.join("a").join("b.dll"))
        );
    }
}
