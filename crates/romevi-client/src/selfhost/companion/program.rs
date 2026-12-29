// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! ROME VI's own program in this version of the mod, and its start beside the game.
//!
//! It is only ever the file at one place of the version this DLL was loaded from, signed with it
//! (`crate::platform::host::signed_in`). Its SHA-256 is checked right before the start, with the file
//! held so that nobody can change it until it runs, and nothing unsigned may lie beside it, where
//! Windows would load a DLL from. No place of it is taken from a setting, a variable or the registry:
//! any program could write there.

use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsHandle;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::{job, process};
use crate::platform::companion::OWN_VARIABLES;
use crate::platform::host;
use crate::selfhost::os;

/// The list of a packed version's files. The first DLL of such a version, which no updater follows, names
/// it among the signed files (`crates/romevi-mod/src/packaged.rs`).
const LIST: &str = "SHA256SUMS";
/// The program's folder in a version, and its name.
const FOLDER: &str = "launcher";
const PROGRAM: &str = "romevi.exe";
/// Bytes read at once while hashing.
const CHUNK: usize = 1 << 20;
/// FILE_SHARE_READ: others may read the file, not write, move or remove it.
const SHARE_READ: u32 = 1;
/// CREATE_BREAKAWAY_FROM_JOB: it outlives the game to start it again, whatever the player's launcher
/// does with what the game started.
const BREAKAWAY: u32 = 0x0100_0000;
/// ABOVE_NORMAL_PRIORITY_CLASS: it only answers the game, and beside a runtime whose shader compilers
/// fill every core it would take seconds to. What it starts runs at normal priority again.
const SOON: u32 = 0x8000;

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

/// The SHA-256 of the list of this version's files, when it is a packed one: its launcher checks them by
/// it, and is the only one that may answer this game.
fn packed() -> Option<String> {
    let folder = version_folder()?;
    host::signed_in(&folder).remove(&folder.join(LIST))
}

/// The words for the player when `answering` is not the launcher of this packed version; none for a
/// version of any other kind, which takes every launcher.
pub(super) fn objection(answering: Option<&Path>) -> Option<String> {
    packed()?;
    let own = version_folder()?.join(FOLDER).join(PROGRAM);
    not_ours(answering, &own)
}

/// Whether it is the same file, whatever Windows calls the folders on the way to it.
fn not_ours(answering: Option<&Path>, own: &Path) -> Option<String> {
    let real = |path: &Path| std::fs::canonicalize(path).ok();
    let same = answering
        .and_then(real)
        .is_some_and(|answering| real(own) == Some(answering));
    (!same).then(|| "ROME VI's launcher is open. Close it and try again".into())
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
    let mut arguments = format!("social --game {}", std::process::id());
    if let Some(list) = packed() {
        arguments += &format!(" --list {list}");
    }
    let own = |name: &OsString| {
        OWN_VARIABLES
            .iter()
            .any(|own| name.eq_ignore_ascii_case(own))
    };
    let environment: Vec<_> = std::env::vars_os().filter(|(name, _)| !own(name)).collect();
    outliving(&program, &arguments, &environment).map_err(|error| error.to_string())
}

/// Start `program` so that it outlives this game wherever it can. A job that lets nothing out refuses
/// the first way; one that ends all that is in it is left by way of the player's launcher ([`job`]).
/// Should that fail too, it starts inside, sees that itself and offers no restart
/// (romevi-client `platform::ends_with`).
pub(super) fn outliving(
    program: &Path,
    arguments: &str,
    environment: &[(OsString, OsString)],
) -> std::io::Result<()> {
    if process::start(program, arguments, BREAKAWAY | SOON, environment, None).is_ok() {
        return Ok(());
    }
    if job::ends_all() {
        let started = job::parent_outside()
            .ok_or_else(|| std::io::Error::other("no launcher outside it may start one"))
            .and_then(|parent| {
                let parent = Some(parent.as_handle());
                process::start(program, arguments, SOON, environment, parent)
            });
        match started {
            Ok(()) => {
                tracing::info!(
                    "launcher: started outside the game's job, which ends with the game"
                );
                return Ok(());
            }
            Err(why) => tracing::warn!("launcher: it ends with the game's job: {why}"),
        }
    }
    process::start(program, arguments, SOON, environment, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packed_version_takes_no_other_launcher() {
        assert_eq!(objection(None), None, "this version is not a packed one");
        let own = std::env::current_exe().unwrap();
        assert_eq!(not_ours(Some(&own), &own), None);
        for other in [Some(own.parent().unwrap()), None] {
            assert!(not_ours(other, &own).unwrap().contains("Close it"));
        }
    }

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
