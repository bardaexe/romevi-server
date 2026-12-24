// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The self-hosted start. The mod's first DLL (`crates/romevi-mod`), which the runtime loads before
//! the title, loads this DLL from a thread of its own and calls [`romevi_selfhost_v1`]. The runtime is
//! recognised (`romevi_abi::runtimes`), and the code of its family ([`super::family`]) finds the title,
//! attaches and takes over frames and input: none of it does anything until something of ROME VI's
//! shows.

use std::os::windows::ffi::OsStringExt;
use std::sync::atomic::{AtomicBool, Ordering};

use romevi_abi::runtimes;
use romevi_game::image::SUPPORTED_BLAKE3;

use super::{family, os};
use crate::platform::host;

static STARTED: AtomicBool = AtomicBool::new(false);

/// The export's answers.
const STARTS: i32 = 0;
const REFUSED: i32 = -1;

/// What the mod's first DLL says of the title: it is mapped, and its thread waits at its entry point
/// until this returns.
const TITLE_HELD: u32 = 1;

/// Called once by the mod's first DLL, from its own thread (never under the loader's lock), with what it
/// found ([`TITLE_HELD`]). 0: the framework hosts itself.
#[unsafe(no_mangle)]
pub extern "C" fn romevi_selfhost_v1(found: u32) -> i32 {
    match std::panic::catch_unwind(|| start(found & TITLE_HELD != 0)) {
        Ok(Ok(())) => STARTS,
        Ok(Err(error)) => {
            tracing::error!("ROME VI does not host itself in this game: {error}");
            REFUSED
        }
        Err(_) => REFUSED,
    }
}

/// The mod's first DLL checked the version's other files: 1, all are as signed. Until then the
/// framework starts none of its programs.
#[unsafe(no_mangle)]
pub extern "C" fn romevi_selfhost_files_v1(signed: u32) {
    host::programs_checked(signed == 1);
    if signed != 1 {
        tracing::error!("ROME VI's programs are not as signed: none is started");
    }
}

/// The characters of a SHA-256 in hex.
const SHA256_HEX: usize = 64;

/// The mod's first DLL tells of a file of this version that is signed and runs outside the game: its
/// path, and its SHA-256 in hex.
///
/// # Safety
/// `path` points to `length` UTF-16 units and `sha256` to 64 characters, for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn romevi_selfhost_signed_v1(
    path: *const u16,
    length: usize,
    sha256: *const u8,
) {
    if path.is_null() || sha256.is_null() {
        return;
    }
    // SAFETY: the caller's contract.
    let (path, sha256) = unsafe {
        (
            std::slice::from_raw_parts(path, length),
            std::slice::from_raw_parts(sha256, SHA256_HEX),
        )
    };
    if let Ok(sha256) = std::str::from_utf8(sha256) {
        let path = std::ffi::OsString::from_wide(path);
        host::file_is_signed(path.into(), sha256.to_owned());
    }
}

fn start(held: bool) -> Result<(), String> {
    if STARTED.swap(true, Ordering::AcqRel) {
        return Ok(());
    }
    super::companion::remember_the_start();
    if let Some(home) = crate::platform::settings::home() {
        crate::platform::log::init(&home);
    }
    let runtime = runtimes::identify(os::program()).map_err(|why| why.words().to_owned())?;
    let family = family::of(&runtime.description.family)
        .ok_or_else(|| format!("no code for the family {}", runtime.description.family))?;
    tracing::info!(
        "ROME VI hosts itself in {} (build {}, {}); the title {} is expected",
        runtime.name(),
        runtime.build,
        if runtime.known {
            "described"
        } else {
            "not described: taken as the newest known"
        },
        runtime.description.title_name(&SUPPORTED_BLAKE3)
    );
    host::hosts_itself_in(runtime);
    family.find_title(held)?;
    family.present_hook();
    family.input_layers();
    Ok(())
}
