// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The version to run: the newest one in the home that is complete, which is one whose signed
//! manifest and files agree.
//!
//! The files the game's process loads are checked first and kept open, so nobody changes them
//! between the check and the load, and the framework is there before the runtime maps the title.
//! The rest ([`Package::rest`]) is checked right after.

use std::fs::File;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::home::Version;
use crate::manifest;

/// The signed manifest in a version's folder.
const MANIFEST: &str = "manifest.jws";
/// The largest manifest read, in bytes.
const MANIFEST_MAX: u64 = 8 * 1024 * 1024;
/// What the game's process loads: the framework and its script runtime.
const FRAMEWORK: &str = "framework/romevi-client.dll";
const IN_GAME: [&str; 2] = [FRAMEWORK, "framework/romevi-lua.dll"];
/// Bytes read at once while hashing.
const CHUNK: usize = 1 << 20;
/// FILE_SHARE_READ: others may read a file held open here, not write or remove it.
#[cfg(windows)]
const SHARE_READ: u32 = 1;

/// A complete version.
#[derive(Debug)]
pub struct Package {
    pub version: String,
    pub framework: PathBuf,
    /// Its files outside the game's process, not checked yet: each with the SHA-256 it is signed with.
    pub rest: Vec<(PathBuf, String)>,
    /// The checked files, held open until the framework is loaded.
    _held: Vec<File>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("its manifest cannot be read")]
    NoManifest,
    #[error(transparent)]
    Manifest(#[from] manifest::Error),
    #[error("its manifest names a file outside it")]
    Outside,
    #[error("its manifest does not list {0}")]
    NotListed(&'static str),
    #[error("{0} is missing or is not ROME VI's")]
    File(String),
}

/// The path of a manifest's file inside `folder`: plain names between `/`, nothing that leaves it.
fn inside(folder: &Path, path: &str) -> Option<PathBuf> {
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

/// The file, when its SHA-256 is `sha256`; held open for reading only.
fn checked(path: &Path, sha256: &str) -> Option<File> {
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
    let found: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    found.eq_ignore_ascii_case(sha256).then_some(file)
}

/// The version in `folder`, when its manifest is signed with one of `keys` and what the game loads
/// of it is what the manifest says.
pub fn open(folder: &Path, version: &str, keys: &[&str]) -> Result<Package, Error> {
    let mut text = String::new();
    File::open(folder.join(MANIFEST))
        .and_then(|file| file.take(MANIFEST_MAX).read_to_string(&mut text))
        .map_err(|_| Error::NoManifest)?;
    let files = manifest::open(&text, keys, version)?;
    let mut package = Package {
        version: version.to_owned(),
        framework: PathBuf::new(),
        rest: Vec::new(),
        _held: Vec::new(),
    };
    for file in &files {
        let path = inside(folder, &file.path).ok_or(Error::Outside)?;
        if !IN_GAME.contains(&file.path.as_str()) {
            package.rest.push((path, file.sha256.clone()));
            continue;
        }
        let held = checked(&path, &file.sha256).ok_or_else(|| Error::File(file.path.clone()))?;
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

/// The newest complete version, and why each newer one was passed over.
pub fn newest(
    versions: Vec<(Version, PathBuf)>,
    keys: &[&str],
) -> (Option<Package>, Vec<(String, Error)>) {
    let mut passed = Vec::new();
    for (version, folder) in versions {
        match open(&folder, version.text(), keys) {
            Ok(package) => return (Some(package), passed),
            Err(error) => passed.push((version.text().to_owned(), error)),
        }
    }
    (None, passed)
}

impl Package {
    /// The first of the other files that is missing or not as signed.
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
    use crate::home;
    use crate::manifest::testing::TestKey;
    use serde_json::json;

    const NUI: &str = "framework/nui/romevi-nui.exe";

    /// A home of its own, removed at the end.
    struct Home(PathBuf);

    impl Home {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            Self(folder)
        }

        /// Put a version in, its manifest signed by `key`.
        fn install(&self, version: &str, key: &TestKey) -> PathBuf {
            let folder = self.0.join("versions").join(version);
            let mut files = Vec::new();
            for path in [FRAMEWORK, IN_GAME[1], NUI] {
                let at = inside(&folder, path).unwrap();
                std::fs::create_dir_all(at.parent().unwrap()).unwrap();
                let content = format!("{path} of {version}");
                std::fs::write(&at, &content).unwrap();
                let hash: String = Sha256::digest(&content)
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect();
                files.push(json!({ "path": path, "sha256": hash }));
            }
            let manifest = key.sign(&json!({ "format": 1, "product": "mod",
                "platform": "windows", "version": version, "files": files }));
            std::fs::write(folder.join(MANIFEST), manifest).unwrap();
            folder
        }

        fn newest(&self, key: &str) -> (Option<String>, Vec<String>) {
            let (found, passed) = newest(home::versions(&self.0), &[key]);
            (
                found.map(|package| package.version),
                passed
                    .into_iter()
                    .map(|(version, error)| format!("{version}: {error}"))
                    .collect(),
            )
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_newest_complete_version_is_used_and_nothing_without_one() {
        let home = Home::new("romevi-mod-newest");
        let key = TestKey::new(1);
        let public = key.public();
        assert_eq!(home.newest(&public), (None, vec![]));
        home.install("0.1.9", &key);
        home.install("0.1.10", &key);
        std::fs::create_dir_all(home.0.join("versions").join("downloading")).unwrap();
        assert_eq!(home.newest(&public), (Some("0.1.10".into()), vec![]));
        // One still being put in, without its manifest, is passed over.
        let half = home.install("0.2.0", &key);
        std::fs::remove_file(half.join(MANIFEST)).unwrap();
        let (found, passed) = home.newest(&public);
        assert_eq!((found.as_deref(), passed.len()), (Some("0.1.10"), 1));
    }

    #[test]
    fn a_wrong_signature_or_a_changed_file_is_never_loaded() {
        let home = Home::new("romevi-mod-wrong");
        let (key, stranger) = (TestKey::new(1), TestKey::new(2));
        let public = key.public();
        home.install("0.3.0", &stranger);
        let changed = home.install("0.2.0", &key);
        std::fs::write(inside(&changed, FRAMEWORK).unwrap(), "something else").unwrap();
        let (found, passed) = home.newest(&public);
        assert_eq!((found, passed.len()), (None, 2));
        assert!(passed[1].contains(FRAMEWORK), "{passed:?}");
        // What is loaded outside the game is told apart: the framework still runs without it.
        let folder = home.install("0.1.0", &key);
        std::fs::write(inside(&folder, NUI).unwrap(), "something else").unwrap();
        let package = open(&folder, "0.1.0", &[&public]).unwrap();
        assert_eq!(package.wrong(), inside(&folder, NUI).as_deref());
        std::fs::write(inside(&folder, NUI).unwrap(), format!("{NUI} of 0.1.0")).unwrap();
        assert_eq!(package.wrong(), None);
    }

    #[test]
    fn a_manifest_cannot_name_a_file_outside_its_version() {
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
