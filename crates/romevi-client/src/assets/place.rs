// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where streamed files are put for the game: the mount folder (`<home>/assets/mount`, or the
//! launcher's `ROMEVI_ASSETS_DIR`), each file under its own name in a folder named by its hash;
//! and the path the game opens it by (through the runtime's assets drive when the runtime mapped
//! one, `ROMEVI_ASSETS_DRIVE`; else the host path).

use romevi_link::asset_cache::{AssetCache, CacheError, MOUNT_DIGITS};
use romevi_session::assets::limits::MAX_MOUNT_PATH;
use romevi_session::assets::{AssetFile, Kind};
use std::path::{Path, PathBuf};

/// The launcher's mount folder for this run (an absolute host path).
pub const ASSETS_DIR: &str = "ROMEVI_ASSETS_DIR";
/// The drive the runtime mapped the mount folder to (`R:`), when it did.
pub const ASSETS_DRIVE: &str = "ROMEVI_ASSETS_DRIVE";
/// The folder under the assets folder files are placed in when the launcher named none.
const MOUNT: &str = "mount";
/// The runtime's own virtual drives: a host path on one of them would be read as the runtime's.
const RUNTIME_DRIVES: [char; 2] = ['G', 'T'];

/// A file ready for the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    /// The game's name of the asset with its kind, one file per key (`zdr:garage_shelf`).
    pub key: String,
    pub hash: String,
    pub kind: Kind,
    /// The path the game opens.
    pub path: String,
    /// Where it is on this machine.
    pub host: PathBuf,
    pub replace: bool,
    /// Whether this client gives files of its kind to the game.
    pub registers: bool,
}

/// Where files are placed, and how the game names that folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub host: PathBuf,
    /// The folder as the game opens it, ending in a separator.
    pub game: String,
}

impl Mount {
    /// The mount for a home folder, from the launcher's and the runtime's settings; why there
    /// is none when the game could not open files under it.
    pub fn new(home: &Path, dir: Option<PathBuf>, drive: Option<String>) -> Result<Self, String> {
        let host = dir
            .filter(|dir| dir.is_absolute())
            .unwrap_or_else(|| home.join(romevi_link::asset_cache::FOLDER).join(MOUNT));
        if let Some(drive) = drive.filter(|drive| valid_drive(drive)) {
            return Ok(Self {
                host,
                game: format!("{}\\", drive.trim_end_matches(['\\', '/'])),
            });
        }
        let text = host
            .to_str()
            .ok_or("the assets folder's path is not text")?;
        let letter = text.chars().next().map(|c| c.to_ascii_uppercase());
        if letter.is_some_and(|letter| RUNTIME_DRIVES.contains(&letter))
            && text.get(1..2) == Some(":")
        {
            return Err(format!(
                "the assets folder is on drive {}:, which the game's runtime keeps for itself",
                letter.unwrap_or('?')
            ));
        }
        Ok(Self {
            game: format!("{}\\", text.trim_end_matches(['\\', '/'])),
            host,
        })
    }

    /// Place `file` (kept in `cache`) for the game.
    pub fn place(&self, cache: &mut AssetCache, file: &AssetFile) -> Result<Placed, CacheError> {
        let leaf = file.leaf();
        let path = format!("{}{}\\{leaf}", self.game, &file.hash[..MOUNT_DIGITS]);
        if path.len() > MAX_MOUNT_PATH {
            return Err(CacheError::Rule);
        }
        cache.place(&file.hash, file.size, leaf, &self.host)?;
        let host = self.host.join(&file.hash[..MOUNT_DIGITS]).join(leaf);
        let registers = romevi_session::assets::kind::extension_of(leaf)
            .is_some_and(|extension| extension.registers || tried(extension.extension));
        Ok(Placed {
            key: file.game_key(),
            hash: file.hash.clone(),
            kind: file.kind,
            path,
            host,
            replace: file.replace,
            registers,
        })
    }
}

/// The drive the runtime mapped the mount folder to, when it did. The development trial
/// (`super::trial`) goes the way of a runtime that maps none.
pub fn drive() -> Option<String> {
    crate::platform::settings::text(ASSETS_DRIVE).filter(|_| !romevi_game::probe::assets())
}

/// A drive as the runtime names it: one letter and a colon.
fn valid_drive(drive: &str) -> bool {
    let drive = drive.trim_end_matches(['\\', '/']);
    drive.len() == 2 && drive.as_bytes()[0].is_ascii_alphabetic() && drive.ends_with(':')
}

/// The developer switch that gives the game kinds not proven yet (`ROMEVI_ASSETS_TRY=zdd,zft`):
/// for the in-game checks only.
const TRY: &str = "ROMEVI_ASSETS_TRY";

/// Whether the developer asked to give files of `extension` to the game.
pub(super) fn tried(extension: &str) -> bool {
    crate::platform::settings::text(TRY).is_some_and(|list| {
        list.split(',')
            .any(|one| one.trim().eq_ignore_ascii_case(extension))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mount_uses_the_runtimes_drive_or_a_host_path_off_its_drives() {
        let home = Path::new("C:\\Users\\a\\romevi");
        let mount = Mount::new(home, None, Some("R:".into())).unwrap();
        assert_eq!(mount.game, "R:\\");
        let mount = Mount::new(home, None, None).unwrap();
        assert!(mount.game.ends_with("mount\\"));
        assert!(Mount::new(Path::new("G:\\romevi"), None, None).is_err());
        let dir = std::env::temp_dir().join("romevi-mount");
        let launcher = Mount::new(home, Some(dir.clone()), Some("bad".into())).unwrap();
        assert_eq!(launcher.host, dir);
        assert!(launcher.game.starts_with(dir.to_str().unwrap()));
    }
}
