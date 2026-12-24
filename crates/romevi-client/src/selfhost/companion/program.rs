// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! ROME VI's own program in this version of the mod, and its start beside the game.
//!
//! It is only ever the file at one place of the version this DLL was loaded from, signed with it
//! (`crate::platform::host::signed_in`). Its SHA-256 is checked right before the start, with the file
//! held so that nobody can change it until it runs, and nothing unsigned may lie beside it, where
//! Windows would load a DLL from. No place of it is taken from a setting, a variable or the registry:
//! any program could write there.

use std::fs::File;
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use sha2::{Digest, Sha256};

use crate::platform::companion::OWN_VARIABLES;
use crate::platform::host;
use crate::selfhost::os;

/// The program's folder in a version, and its name.
const FOLDER: &str = "launcher";
const PROGRAM: &str = "romevi.exe";
/// Bytes read at once while hashing.
const CHUNK: usize = 1 << 20;
/// FILE_SHARE_READ: others may read the file, not write, move or remove it.
const SHARE_READ: u32 = 1;
/// CREATE_NO_WINDOW, and CREATE_BREAKAWAY_FROM_JOB: it outlives the game to start it again, whatever
/// the player's launcher does with what the game started.
const NO_WINDOW: u32 = 0x0800_0000;
const BREAKAWAY: u32 = 0x0100_0000;

/// The folder of the version this DLL is of.
fn version_folder() -> Option<PathBuf> {
    let framework = os::own_dir(version_folder as *const () as usize)?;
    framework.parent().map(Path::to_path_buf)
}

/// The version of ROME VI in the game: its folder's name.
pub(super) fn version() -> Option<String> {
    let folder = version_folder()?;
    Some(folder.file_name()?.to_str()?.to_owned())
}

fn sha256_of(file: &mut File) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    let mut chunk = vec![0u8; CHUNK];
    loop {
        match file.read(&mut chunk)? {
            0 => return Ok(hex::encode(hasher.finalize())),
            read => hasher.update(&chunk[..read]),
        }
    }
}

/// `program`, held open, when it is as signed and everything beside it is signed.
fn held(program: &Path) -> Result<File, String> {
    let words = |error: std::io::Error| error.to_string();
    let folder = program.parent().ok_or("it has no folder")?;
    let signed = host::signed_in(folder);
    let sha256 = signed
        .get(program)
        .ok_or("this version of ROME VI has no launcher in it")?;
    for entry in std::fs::read_dir(folder).map_err(words)? {
        let path = entry.map_err(words)?.path();
        if !signed.contains_key(&path) {
            return Err(format!("{} is not ROME VI's", path.display()));
        }
    }
    let mut file = File::options()
        .read(true)
        .share_mode(SHARE_READ)
        .open(program)
        .map_err(words)?;
    let found = sha256_of(&mut file).map_err(words)?;
    if !found.eq_ignore_ascii_case(sha256) {
        return Err("it is not as signed".into());
    }
    Ok(file)
}

/// Start it for this game.
pub(super) fn start() -> Result<(), String> {
    let folder = version_folder()
        .ok_or("this version's folder is not known")?
        .join(FOLDER);
    let program = folder.join(PROGRAM);
    let _held = held(&program)?;
    let spawn = |flags: u32| {
        let mut command = Command::new(&program);
        command
            .args(["social", "--game", &std::process::id().to_string()])
            .current_dir(&folder)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(flags);
        for name in OWN_VARIABLES {
            command.env_remove(name);
        }
        command.spawn()
    };
    // A job that lets nothing out refuses the first.
    spawn(NO_WINDOW | BREAKAWAY)
        .or_else(|_| spawn(NO_WINDOW))
        .map(drop)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_signed_program_with_nothing_strange_beside_it_is_started() {
        let folder = std::env::temp_dir().join(format!("romevi-companion-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join(PROGRAM);
        std::fs::write(&program, "the program").unwrap();
        let unsigned = held(&program).unwrap_err();
        assert!(unsigned.contains("no launcher in it"), "{unsigned}");
        let sha256 = hex::encode(Sha256::digest("the program"));
        host::file_is_signed(program.clone(), sha256);
        let file = held(&program).unwrap();
        assert!(std::fs::write(&program, "another").is_err(), "it is held");
        drop(file);
        let planted = folder.join("version.dll");
        std::fs::write(&planted, "planted").unwrap();
        assert!(held(&program).unwrap_err().contains("version.dll"));
        std::fs::remove_file(&planted).unwrap();
        std::fs::write(&program, "another").unwrap();
        assert_eq!(held(&program).unwrap_err(), "it is not as signed");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
