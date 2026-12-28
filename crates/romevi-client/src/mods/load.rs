// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The programs put into the game: each package read once, checked, unpacked into a new folder,
//! every file held so that nothing changes it, then its libraries loaded by their full paths.

use std::fs::File;
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use romevi_mods::judge::{Entry, MAX_PACKAGE};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LoadLibraryExW,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::PCWSTR;

use super::package::{Opened, open};
use super::{Program, trying};

/// Where the launcher keeps the packages, and where they are unpacked for one run of the game.
const PACKAGES: &str = "packages";
const RUNNING: &str = "running";
/// FILE_SHARE_READ: others may read the file, not write, move or remove it.
const SHARE_READ: u32 = 1;
/// A game that runs so long after loading them did not close over them.
const SETTLED: Duration = Duration::from_secs(60);

/// The files of the loaded programs, open until the game ends.
static HELD: Mutex<Vec<(PathBuf, File)>> = Mutex::new(Vec::new());
/// The folder with `trying.json`, for the game's end.
static TRYING: OnceLock<PathBuf> = OnceLock::new();

unsafe extern "C" {
    /// The C runtime's: `f` runs when the process ends in the ordinary way, not in a crash.
    fn atexit(f: extern "C" fn()) -> i32;
}

/// Load `programs` from `folder`: the files of theirs that are held. All of them, or an error for the player
/// and none, unless one of them fails while Windows loads it.
pub(super) fn all(folder: &Path, programs: &[Program]) -> Result<Vec<PathBuf>, String> {
    if elevated() {
        return Err(
            "the game runs as administrator, and programs of a server never get those rights. Start your launcher without them".into(),
        );
    }
    if let Some(name) = trying::pending(folder, programs) {
        return Err(format!(
            "the game closed right after {name} was loaded the last time. Join again from the launcher to decide"
        ));
    }
    let running = folder.join(RUNNING);
    tidy(&running);
    let running = running.join(std::process::id().to_string());
    let mut libraries = Vec::new();
    for (number, program) in programs.iter().enumerate() {
        let place = running.join(format!("{number}-{}", &program.sha256[..SHORT]));
        let paths = unpacked(folder, &place, program);
        let paths = paths.map_err(|why| format!("{}: {why}", program.name))?;
        libraries.push((program, paths));
    }
    let server = crate::platform::target::server().unwrap_or_default();
    trying::begin(folder, &server, programs)
        .map_err(|error| format!("trying.json cannot be written: {error}"))?;
    watch(folder);
    for (program, paths) in libraries {
        for path in paths {
            tracing::info!(
                "server mods: loading {} {} (SHA-256 {}): {}",
                program.name,
                program.version,
                program.sha256,
                path.display()
            );
            library(&path).map_err(|why| format!("{} does not load: {why}", program.name))?;
        }
    }
    let held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    Ok(held.iter().map(|(path, _)| path.clone()).collect())
}

/// The digits of a hash in a folder's name.
const SHORT: usize = 16;

/// The package of `program` unpacked into `place`: the full paths of what is loaded of it.
fn unpacked(folder: &Path, place: &Path, program: &Program) -> Result<Vec<PathBuf>, String> {
    let package = folder
        .join(PACKAGES)
        .join(format!("{}.mod", program.sha256));
    let words = |error: std::io::Error| error.to_string();
    let mut bytes = Vec::new();
    let file = File::open(package).map_err(|_| "its file is not on this PC".to_owned())?;
    file.take(MAX_PACKAGE + 1)
        .read_to_end(&mut bytes)
        .map_err(words)?;
    // One reading: what is checked is what is unpacked.
    let Opened { files, entries } = open(program, &bytes)?;
    drop(bytes);
    if place.exists() {
        return Err("its folder is there already".into());
    }
    for file in &files {
        hold(place, file).map_err(words)?;
    }
    Ok(entries
        .iter()
        .map(|entry| {
            entry
                .split('/')
                .fold(place.to_path_buf(), |path, part| path.join(part))
        })
        .collect())
}

/// Write `file` below `place` and keep it open, as it was checked.
fn hold(place: &Path, file: &Entry) -> std::io::Result<()> {
    let path = file
        .path
        .split('/')
        .fold(place.to_path_buf(), |path, part| path.join(part));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut written = File::options().write(true).create_new(true).open(&path)?;
    std::io::Write::write_all(&mut written, &file.bytes)?;
    drop(written);
    let mut held = File::options()
        .read(true)
        .share_mode(SHARE_READ)
        .open(&path)?;
    let mut there = Vec::with_capacity(file.bytes.len());
    held.read_to_end(&mut there)?;
    if there != file.bytes {
        return Err(std::io::Error::other("another program changed it"));
    }
    HELD.lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((path, held));
    Ok(())
}

/// The folders of games that ended are deleted; one that still runs holds its own.
fn tidy(running: &Path) {
    for entry in std::fs::read_dir(running).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Takes `trying.json` away once the game has run a while, or when it ends as games do.
fn watch(folder: &Path) {
    let _ = TRYING.set(folder.to_path_buf());
    // SAFETY: a function of this DLL, which stays loaded until the process ends.
    unsafe { atexit(ended) };
    let watched = std::thread::Builder::new()
        .name("romevi-server-mods".into())
        .spawn(|| {
            std::thread::sleep(SETTLED);
            ended();
        });
    if let Err(error) = watched {
        tracing::warn!("server mods: nothing watches the first minute: {error}");
    }
}

extern "C" fn ended() {
    if let Some(folder) = TRYING.get() {
        trying::over(folder);
    }
}

/// Load one library by its full path; what it needs is looked for beside it and in Windows.
fn library(path: &Path) -> Result<(), String> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let where_from = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS;
    // SAFETY: a path that ends in zero and outlives the call. The player allowed this very file to
    // run, and it is held unchanged since it was checked.
    let library = unsafe { LoadLibraryExW(PCWSTR(wide.as_ptr()), None, where_from) };
    library.map(|_| ()).map_err(|error| error.message())
}

/// Whether the game runs with an administrator's rights. Not knowing counts as yes.
fn elevated() -> bool {
    let mut token = HANDLE::default();
    let mut elevation = TOKEN_ELEVATION::default();
    let mut length = 0;
    // SAFETY: this process's own token, opened and closed here; the answer goes into `elevation`,
    // whose size is given.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return true;
        }
        let known = GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut length,
        );
        let _ = CloseHandle(token);
        known.is_err() || elevation.TokenIsElevated != 0
    }
}
