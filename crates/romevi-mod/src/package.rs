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
pub const MANIFEST: &str = "manifest.jws";
/// The largest manifest read, in bytes.
const MANIFEST_MAX: u64 = 8 * 1024 * 1024;
/// What the game's process loads: the framework and its script runtime.
const FRAMEWORK: &str = "framework/romevi-client.dll";
pub const IN_GAME: [&str; 2] = [FRAMEWORK, "framework/romevi-lua.dll"];
/// ROME VI's own program in a version.
const LAUNCHER: &str = "launcher/romevi.exe";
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
    folder: PathBuf,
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

/// What the signed manifest in `folder` says.
pub fn signed(folder: &Path, version: &str, keys: &[&str]) -> Result<manifest::Release, Error> {
    let mut text = String::new();
    File::open(folder.join(MANIFEST))
        .and_then(|file| file.take(MANIFEST_MAX).read_to_string(&mut text))
        .map_err(|_| Error::NoManifest)?;
    Ok(manifest::open(&text, keys, version)?)
}

/// The version in `folder`, when its manifest is signed with one of `keys` and what the game loads
/// of it is what the manifest says.
pub fn open(folder: &Path, version: &str, keys: &[&str]) -> Result<Package, Error> {
    let files = signed(folder, version, keys)?.files;
    let mut package = Package {
        version: version.to_owned(),
        framework: PathBuf::new(),
        folder: folder.to_path_buf(),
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
    versions: &[(Version, PathBuf)],
    keys: &[&str],
) -> (Option<Package>, Vec<(String, Error)>) {
    let mut passed = Vec::new();
    for (version, folder) in versions {
        match open(folder, version.text(), keys) {
            Ok(package) => return (Some(package), passed),
            Err(error) => passed.push((version.text().to_owned(), error)),
        }
    }
    (None, passed)
}

/// ROME VI's own program, checked and held so until it is dropped.
#[derive(Debug)]
pub struct Program {
    pub path: PathBuf,
    _held: File,
}

/// What lies beside ROME VI's own program in the version in `folder` and is not one of its `files`:
/// Windows would load a DLL from there. None when the folder cannot be read.
pub fn strange(folder: &Path, files: &[manifest::File]) -> Option<Vec<PathBuf>> {
    let known: Vec<PathBuf> = (files.iter())
        .filter_map(|file| inside(folder, &file.path))
        .collect();
    let mut strange = Vec::new();
    for entry in std::fs::read_dir(inside(folder, LAUNCHER)?.parent()?).ok()? {
        let path = entry.ok()?.path();
        if !known.iter().any(|known| known.starts_with(&path)) {
            strange.push(path);
        }
    }
    Some(strange)
}

/// ROME VI's own program in the version in `folder`, where it is as signed and nothing unsigned lies
/// beside it.
fn program(folder: &Path, files: &[manifest::File]) -> Option<Program> {
    let file = files.iter().find(|file| file.path == LAUNCHER)?;
    let path = inside(folder, LAUNCHER)?;
    strange(folder, files)?.is_empty().then_some(())?;
    let _held = checked(&path, &file.sha256)?;
    Some(Program { path, _held })
}

/// The program that puts the home right again, for when no version may be loaded: of the newest
/// version whose signed manifest lists it and that has it whole.
pub fn repairer(versions: &[(Version, PathBuf)], keys: &[&str]) -> Option<Program> {
    versions.iter().find_map(|(version, folder)| {
        let release = signed(folder, version.text(), keys).ok()?;
        program(folder, &release.files)
    })
}

impl Package {
    /// Whether the version should have ROME VI's own program and has none that may be started: then
    /// nobody else brings new versions or repairs this one.
    pub fn lacks_its_program(&self, keys: &[&str]) -> bool {
        signed(&self.folder, &self.version, keys).is_ok_and(|release| {
            let listed = release.files.iter().any(|file| file.path == LAUNCHER);
            listed && program(&self.folder, &release.files).is_none()
        })
    }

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
            for path in [FRAMEWORK, IN_GAME[1], NUI, LAUNCHER] {
                let at = inside(&folder, path).unwrap();
                std::fs::create_dir_all(at.parent().unwrap()).unwrap();
                let content = format!("{path} of {version}");
                std::fs::write(&at, &content).unwrap();
                let hash = hex(&Sha256::digest(&content));
                files.push(json!({ "path": path, "sha256": hash }));
            }
            let manifest = key.sign(&json!({ "format": 1, "product": "mod",
                "platform": "windows", "version": version, "files": files }));
            std::fs::write(folder.join(MANIFEST), manifest).unwrap();
            folder
        }

        fn newest(&self, key: &str) -> (Option<String>, Vec<String>) {
            let (found, passed) = newest(&home::versions(&self.0), &[key]);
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

    /// Put a version in as the shared table's `state` says.
    fn put(home: &Home, version: &str, state: &str, key: &TestKey) {
        let signer = TestKey::new(if state == "other-key" { 2 } else { 1 });
        let folder = home.install(version, if state == "other-key" { &signer } else { key });
        let change = |path: &str| {
            std::fs::write(inside(&folder, path).unwrap(), "something else").unwrap();
        };
        match state {
            "whole" | "other-key" => {}
            "no-manifest" => std::fs::remove_file(folder.join(MANIFEST)).unwrap(),
            "other-version" => {
                let other = home.install("0.0.1", key);
                std::fs::copy(other.join(MANIFEST), folder.join(MANIFEST)).unwrap();
                std::fs::remove_dir_all(other).unwrap();
            }
            "framework-changed" => change(FRAMEWORK),
            "script-missing" => std::fs::remove_file(inside(&folder, IN_GAME[1]).unwrap()).unwrap(),
            "program-changed" => change(NUI),
            other => panic!("the table has a state this test does not know: {other}"),
        }
    }

    /// The table both sides pick the next version by: the launcher tests its rule against it too.
    #[test]
    fn the_next_version_is_the_one_the_launcher_expects() {
        let table: serde_json::Value =
            serde_json::from_str(include_str!("../tests/next-version.json")).unwrap();
        let text = |value: &serde_json::Value| value.as_str().unwrap().to_owned();
        let ordered = table["oldest_first"].as_array().unwrap();
        let ordered: Vec<Version> = ordered
            .iter()
            .map(|name| Version::parse(&text(name)).unwrap())
            .collect();
        assert!(
            ordered.is_sorted_by(|older, newer| older < newer),
            "{ordered:?}"
        );
        for name in table["no_versions"].as_array().unwrap() {
            assert_eq!(Version::parse(&text(name)), None, "{name}");
        }
        let key = TestKey::new(1);
        for (number, case) in table["next"].as_array().unwrap().iter().enumerate() {
            let home = Home::new(&format!("romevi-mod-table-{number}"));
            for (version, state) in case["home"].as_object().unwrap() {
                put(&home, version, &text(state), &key);
            }
            let (found, _) = home.newest(&key.public());
            assert_eq!(found.as_deref(), case["is"].as_str(), "{case}");
        }
    }

    #[test]
    fn the_home_is_repaired_by_a_program_as_signed_with_nothing_strange_beside_it() {
        let home = Home::new("romevi-mod-repair");
        let key = TestKey::new(1);
        let public = key.public();
        let repairs = || {
            let found = repairer(&home::versions(&home.0), &[&public])?;
            let folder = found.path.parent()?.parent()?;
            Some(folder.file_name()?.to_str()?.to_owned())
        };
        assert_eq!(repairs(), None);
        put(&home, "0.1.0", "whole", &key);
        put(&home, "0.2.0", "framework-changed", &key);
        put(&home, "0.3.0", "no-manifest", &key);
        put(&home, "0.4.0", "other-key", &key);
        assert_eq!(repairs().as_deref(), Some("0.2.0"));
        let program = |version: &str| {
            let folder = home.0.join("versions").join(version);
            inside(&folder, LAUNCHER).unwrap()
        };
        std::fs::write(program("0.2.0").with_file_name("version.dll"), "planted").unwrap();
        assert_eq!(repairs().as_deref(), Some("0.1.0"));
        let lacks = |version: &str| {
            let folder = home.0.join("versions").join(version);
            let package = open(&folder, version, &[&public]).unwrap();
            package.lacks_its_program(&[&public])
        };
        assert!(!lacks("0.1.0"));
        std::fs::write(program("0.1.0"), "something else").unwrap();
        assert!(lacks("0.1.0"));
        assert_eq!(repairs(), None);
    }
}
