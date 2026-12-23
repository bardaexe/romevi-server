// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What else is in this game: the folders beside the program and the modules loaded, gathered for
//! `crate::platform::self_check`.

use std::path::{Path, PathBuf};

use romevi_abi::runtimes::{MODS_DIR, Runtime};

use super::os;
use crate::platform::{self_check, settings};

/// The most files read of one folder, and of all its folders.
const FILES_MAX: usize = 4096;
/// The runtime's own mods folder, beside its program.
const MODS: &str = "mods";
/// The folders plugin loaders and VISE read.
const PLUGIN_FOLDERS: [&str; 2] = ["plugins", "scripts"];

/// The files in `folder`, by name.
fn files(folder: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .flatten()
        .take(FILES_MAX)
        .filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_dir()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

/// The files in `folder` and the folders inside it, each as `name\...\file`.
fn files_below(folder: &Path, name: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![(folder.to_path_buf(), name.to_owned())];
    while let Some((at, name)) = folders.pop() {
        for entry in std::fs::read_dir(at).into_iter().flatten().flatten() {
            if found.len() + folders.len() >= FILES_MAX {
                return found;
            }
            let path = format!("{name}\\{}", entry.file_name().to_string_lossy());
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                folders.push((entry.path(), path));
            } else {
                found.push(path);
            }
        }
    }
    found
}

/// The folders this runtime loaded mods from: the one named for it, and its own unless it was told
/// to load from the named one alone.
fn mods_folders(runtime: &Runtime, beside: &Path) -> Vec<PathBuf> {
    let named = settings::path(MODS_DIR).filter(|path| !path.as_os_str().is_empty());
    let only = runtime.release.switches.only_folder;
    let alone = named.is_some() && only.is_some_and(settings::switch);
    named
        .into_iter()
        .chain((!alone).then(|| beside.join(MODS)))
        .collect()
}

/// Look around the program and at the loaded modules, and say in the log what was found.
pub(super) fn look(runtime: &Runtime) -> &'static self_check::Report {
    let runtime_dir = os::program_dir().unwrap_or_default();
    let framework_dir = os::own_dir(look as *const () as usize).unwrap_or_default();
    let report = self_check::check(self_check::Inputs {
        beside: files(&runtime_dir),
        inside: PLUGIN_FOLDERS
            .iter()
            .flat_map(|name| files_below(&runtime_dir.join(name), name))
            .collect(),
        mods: mods_folders(runtime, &runtime_dir)
            .iter()
            .flat_map(|folder| files(folder))
            .collect(),
        modules: os::loaded_modules(),
        runtime_dir: runtime_dir.to_string_lossy().into_owned(),
        framework_dir: framework_dir.to_string_lossy().into_owned(),
        windows_dir: os::windows_dir(),
        wine: os::wine(),
    });
    for finding in report.findings() {
        tracing::warn!("self-check: {finding}: this game does not join a server");
    }
    tracing::info!("self-check: other modules loaded: {:?}", report.modules);
    self_check::found(report)
}
