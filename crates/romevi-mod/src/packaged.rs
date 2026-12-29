// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! ROME VI from a package that brings all of it: the build without the `updater` feature, for a site that
//! brings new versions itself (Vice Mods). It downloads, repairs and replaces nothing.
//!
//! The version lies beside this DLL, in `romevi\\<version>`. The SHA-256 of its list of files was built
//! into this DLL, so it loads that version alone, as it was packed.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::package::{Listed, Package, hex};
use crate::{log, notice, os, words};

/// The version, a space, and the SHA-256 of its list in hex (`scripts/vice-mods-package.py`). A build
/// without it loads nothing.
const PACKED: Option<&str> = option_env!("ROMEVI_PACKED");
/// The list of a version's files in its folder, and the most read of it, in bytes.
const LIST: &str = "SHA256SUMS";
const LIST_MAX: u64 = 1024 * 1024;
/// The folder beside this DLL that holds the version, and the one in a version that holds this DLL
/// alone, for a start into a server.
const BESIDE: &str = "romevi";
const ALONE: &str = "mods";
/// How long the words on missing files stay.
const WORDS_STAY: Duration = Duration::from_secs(20);

/// Where the version may lie, seen from this DLL's folder.
fn places(own: &Path, version: &str) -> Vec<PathBuf> {
    let around = own.parent().filter(|folder| {
        own.file_name().is_some_and(|name| name == ALONE)
            && folder.file_name().is_some_and(|name| name == version)
    });
    let beside = own.join(BESIDE).join(version);
    around
        .map(Path::to_path_buf)
        .into_iter()
        .chain([beside])
        .collect()
}

/// The files `text` names, as `sha256sum` writes them, when it is the list with this SHA-256; the list
/// itself is one more.
fn listed(text: &str, sha256: &str) -> Option<Vec<Listed>> {
    let listed = |path: &str, sha256: &str| Listed {
        path: path.to_owned(),
        sha256: sha256.to_owned(),
    };
    if hex(&Sha256::digest(text)) != sha256 {
        return None;
    }
    let mut files = vec![listed(LIST, sha256)];
    for line in text.lines() {
        let (sha256, path) = line.split_once("  ")?;
        files.push(listed(path, sha256));
    }
    Some(files)
}

/// The version `packed` names, from this DLL's folder `own`.
fn open(own: &Path, packed: &str) -> Result<Package, String> {
    let (version, sha256) = packed.split_once(' ').ok_or("it was not packed")?;
    let folder = places(own, version)
        .into_iter()
        .find(|folder| folder.join(LIST).is_file())
        .ok_or_else(|| format!("romevi\\{version} is not beside romevi.dll"))?;
    let mut text = String::new();
    std::fs::File::open(folder.join(LIST))
        .and_then(|file| file.take(LIST_MAX).read_to_string(&mut text))
        .map_err(|error| format!("{LIST}: {error}"))?;
    let files = listed(&text, sha256).ok_or("its list of files is not the packed one")?;
    Package::of(&folder, version, &files).map_err(|why| why.to_string())
}

/// The version to run: the one this DLL was packed with.
pub fn package(_: &Path) -> Option<Package> {
    let own = os::own_folder().ok_or("this DLL's folder is not known".to_owned());
    let opened = own.and_then(|own| open(&own, PACKED.unwrap_or_default()));
    opened
        .inspect_err(|why| log::line(&format!("the packed version is not used: {why}")))
        .ok()
}

/// Without the version the game goes on without ROME VI, and the player reads what to do.
pub fn without_a_version(_: &Path) {
    notice::show(words::damaged(), Some(WORDS_STAY));
}

/// With the version in the game nothing is left to do.
pub fn beside(_: &Path, _: &Package) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::IN_GAME;

    const PROGRAM: &str = "launcher/romevi.exe";

    /// A folder as a mods folder has it, and what is built into its DLL. Removed at the end.
    struct Mods(PathBuf, String);

    impl Mods {
        fn new(name: &str) -> Self {
            let mods = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&mods);
            let folder = mods.join(BESIDE).join("1.2.3");
            let mut list = String::new();
            for path in [IN_GAME[0], IN_GAME[1], PROGRAM] {
                let at = folder.join(path);
                std::fs::create_dir_all(at.parent().unwrap()).unwrap();
                std::fs::write(&at, path).unwrap();
                list += &format!("{}  {path}\n", hex(&Sha256::digest(path)));
            }
            std::fs::write(folder.join(LIST), &list).unwrap();
            let packed = format!("1.2.3 {}", hex(&Sha256::digest(&list)));
            Self(mods, packed)
        }

        fn version(&self) -> PathBuf {
            self.0.join(BESIDE).join("1.2.3")
        }
    }

    impl Drop for Mods {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_packed_version_is_found_beside_the_dll_and_around_the_folder_that_holds_it_alone() {
        let mods = Mods::new("romevi-packed");
        for own in [mods.0.clone(), mods.version().join(ALONE)] {
            let package = open(&own, &mods.1).unwrap();
            assert_eq!(package.version, "1.2.3");
            assert!(package.framework.is_file());
            // The list is told too: it names what may run outside the game.
            let told: Vec<_> = package.rest.iter().map(|(path, _)| path.clone()).collect();
            assert_eq!(
                told,
                [mods.version().join(LIST), mods.version().join(PROGRAM)]
            );
            assert_eq!(package.wrong(), None);
        }
    }

    #[test]
    fn another_version_list_or_file_is_not_loaded() {
        let mods = Mods::new("romevi-packed-other");
        let refused = |packed: &str| open(&mods.0, packed).unwrap_err();
        assert_eq!(refused(""), "it was not packed");
        assert!(refused(&mods.1.replace("1.2.3", "1.2.4")).contains("1.2.4 is not beside"));
        let list = mods.version().join(LIST);
        let right = std::fs::read_to_string(&list).unwrap();
        std::fs::write(&list, format!("{right}{}  more.dll\n", "0".repeat(64))).unwrap();
        assert!(refused(&mods.1).contains("not the packed one"));
        std::fs::write(&list, right).unwrap();
        std::fs::write(mods.version().join(IN_GAME[0]), "another").unwrap();
        assert!(refused(&mods.1).contains(IN_GAME[0]));
    }
}
