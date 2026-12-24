// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Finding the title in the runtime (`docs/design/ROMEVI-MOD.md`).
//!
//! The runtime maps a prepared copy of the game's executable with the Windows loader, named after
//! the original's BLAKE3 ([`Family::image_name`]), then binds its imports,
//! patches it and starts its entry point on a thread named `title-main`. The copy's header has
//! its entry point and import directory cleared (the runtime calls them itself), so both come from the
//! original executable on disk, whose BLAKE3 the framework checks against the supported build.

use std::path::{Path, PathBuf};

use romevi_abi::runtimes::Family;
use romevi_game::image::{MIN_IMAGE_SIZE, SUPPORTED_BLAKE3};

use crate::selfhost::pe::{self, Import, Pe};

/// The DLL the title imports its input interface from, and the import (by ordinal).
pub const GAMEINPUT_DLL: &str = "gameinput.dll";
pub const GAMEINPUT_CREATE: Import = Import::Ordinal(1);

/// The name of the supported build's mapped copy.
pub fn supported_name(family: &Family) -> String {
    family.image_name(&SUPPORTED_BLAKE3)
}

/// Whether a loaded module's path or name is the supported title's copy.
pub fn is_title(family: &Family, path: &str) -> bool {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    name.eq_ignore_ascii_case(&supported_name(family))
}

/// The game executable: the path after the runtime's word for a game run on its command line
/// (`<program> run <exe> ...`).
pub fn game_exe(family: &Family, arguments: &[String]) -> Option<PathBuf> {
    let at = arguments
        .iter()
        .skip(1)
        .position(|a| a.eq_ignore_ascii_case(family.run))?;
    arguments
        .get(at + 2)
        .filter(|a| !a.starts_with('-'))
        .map(PathBuf::from)
}

/// What the original executable says about the title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Original {
    pub blake3: [u8; 32],
    pub entry: u32,
    pub size_of_image: u32,
    pub timestamp: u32,
    /// The slot of `gameinput.dll` ordinal 1 (`GameInputCreate`), when imported.
    pub gameinput: Option<u32>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("the runtime's command line names no game executable")]
    NoPath,
    #[error("the game executable could not be read")]
    Read,
    #[error("the game executable is not a 64-bit PE image")]
    NotPe,
    #[error("this game build is not supported; ROME VI needs the build it was made for")]
    Unsupported,
    #[error("the mapped title does not match the game executable")]
    Mismatch,
}

/// Read the original: its BLAKE3 (the whole file, streamed), its entry point, size and the
/// input import's slot.
pub fn read_original(path: &Path) -> Result<Original, Error> {
    use std::io::{Read, Seek};
    let mut file = std::fs::File::open(path).map_err(|_| Error::Read)?;
    let pe = Pe::parse(&file, true).ok_or(Error::NotPe)?;
    let slots = pe.import_slots(&file).ok_or(Error::NotPe)?;
    // Windows' positioned reads move the file's cursor: the hash starts from the start.
    file.rewind().map_err(|_| Error::Read)?;
    let mut hasher = blake3::Hasher::new();
    let mut reader = std::io::BufReader::with_capacity(1 << 20, &file);
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                hasher.update(&buffer[..n]);
            }
            Err(_) => return Err(Error::Read),
        }
    }
    Ok(Original {
        blake3: *hasher.finalize().as_bytes(),
        entry: pe.entry,
        size_of_image: pe.size_of_image,
        timestamp: pe.timestamp,
        gameinput: pe::find(&slots, GAMEINPUT_DLL, &GAMEINPUT_CREATE),
    })
}

impl Original {
    /// The supported build, with an entry point.
    pub fn supported(&self) -> Result<(), Error> {
        if self.blake3 != SUPPORTED_BLAKE3 || self.entry == 0 {
            return Err(Error::Unsupported);
        }
        if u64::from(self.size_of_image) < MIN_IMAGE_SIZE {
            return Err(Error::Unsupported);
        }
        Ok(())
    }

    /// Whether the mapped copy (its headers) is this executable's: same size and link time,
    /// and the entry point the runtime cleared stays inside it.
    pub fn matches(&self, mapped: &Pe) -> Result<(), Error> {
        if mapped.size_of_image != self.size_of_image
            || mapped.timestamp != self.timestamp
            || self.entry >= mapped.size_of_image
        {
            return Err(Error::Mismatch);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use romevi_abi::runtimes::OWN_CLIENT;

    use super::*;

    #[test]
    fn the_supported_copy_is_known_by_its_name() {
        assert_eq!(
            supported_name(OWN_CLIENT),
            "larp-image-b99f876b74d4a77f.dll"
        );
        assert!(is_title(
            OWN_CLIENT,
            r"C:\Users\p\AppData\Local\larp\cache\images\LARP-IMAGE-B99F876B74D4A77F.dll"
        ));
        assert!(!is_title(
            OWN_CLIENT,
            r"C:\x\larp-image-b99f876b74d4a770.dll"
        ));
        assert!(!is_title(OWN_CLIENT, "larp-image-b99f876b74d4a77f.dll.bak"));
    }

    #[test]
    fn the_game_comes_from_the_runtimes_command_line() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let game = r"F:\T\game_scarlett_master.exe";
        assert_eq!(
            game_exe(
                OWN_CLIENT,
                &args(&["runtime.exe", "run", game, "--execute"])
            ),
            Some(PathBuf::from(game))
        );
        assert_eq!(
            game_exe(OWN_CLIENT, &args(&["runtime.exe", "run", "--execute"])),
            None
        );
        assert_eq!(
            game_exe(OWN_CLIENT, &args(&["runtime.exe", "config"])),
            None
        );
    }

    #[test]
    fn the_original_is_read_and_checked_against_the_mapped_copy() {
        let dir = std::env::temp_dir().join(format!("romevi-title-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("game.exe");
        let file = pe::synthetic(true, 0x1010);
        std::fs::write(&path, &file).unwrap();
        let original = read_original(&path).unwrap();
        assert_eq!(original.blake3, *blake3::hash(&file).as_bytes());
        assert_eq!(original.entry, 0x1010);
        assert_eq!(original.gameinput, Some(0x2060));
        // Not the supported build.
        assert_eq!(original.supported(), Err(Error::Unsupported));
        // The mapped copy: the runtime cleared its entry point; size and link time must agree.
        let mut mapped = Pe::parse(&pe::synthetic(false, 0)[..], false).unwrap();
        assert_eq!(original.matches(&mapped), Ok(()));
        mapped.timestamp += 1;
        assert_eq!(original.matches(&mapped), Err(Error::Mismatch));
        assert_eq!(read_original(&dir.join("missing.exe")), Err(Error::Read));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
