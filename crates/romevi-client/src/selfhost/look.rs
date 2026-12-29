// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What else is in this game: the folders beside the program and the modules loaded, gathered for
//! `crate::platform::self_check`.

use std::io::Read;
use std::path::Path;

use romevi_abi::runtimes::Runtime;

use super::family::Family;
use super::os;
use crate::platform::{self_check, settings};

/// The most files read of one folder, and of all its folders.
const FILES_MAX: usize = 4096;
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

/// Whether the file `name` in `folder` is VIper's. One that cannot be read is another mod's.
fn is_vipers(folder: &Path, name: &str) -> bool {
    let mut content = Vec::new();
    self_check::may_be_vipers(name)
        && std::fs::File::open(folder.join(name))
            .and_then(|file| {
                let most = self_check::VIPER_FILE_MAX + 1;
                file.take(most).read_to_end(&mut content)
            })
            .is_ok()
        && self_check::is_vipers(name, &content)
}

/// The files in `folder`, by name, and apart from them those that are VIper's.
fn files_and_vipers(folder: &Path) -> (Vec<String>, Vec<String>) {
    let (vipers, others) = files(folder)
        .into_iter()
        .partition(|name| is_vipers(folder, name));
    (others, vipers)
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

/// Look around the program and at the loaded modules, and say in the log what is new. Whether other
/// mods are not those found before.
pub(super) fn look(family: &dyn Family, runtime: &Runtime) -> bool {
    let runtime_dir = os::program_dir().unwrap_or_default();
    let framework_dir = os::own_dir(look as *const () as usize).unwrap_or_default();
    let (beside, mut viper) = files_and_vipers(&runtime_dir);
    let mut mods = Vec::new();
    for folder in family.mods_folders(runtime, &runtime_dir) {
        let (others, vipers) = files_and_vipers(&folder);
        mods.extend(others);
        viper.extend(vipers);
    }
    let report = self_check::check(self_check::Inputs {
        beside,
        inside: PLUGIN_FOLDERS
            .iter()
            .flat_map(|name| files_below(&runtime_dir.join(name), name))
            .collect(),
        mods,
        viper,
        viper_off: settings::text(self_check::VIPER_SWITCH).is_some_and(|value| !value.is_empty()),
        modules: os::loaded_modules(),
        runtime_dir: runtime_dir.to_string_lossy().into_owned(),
        framework_dir: framework_dir.to_string_lossy().into_owned(),
        windows_dir: os::windows_dir(),
        ours: crate::mods::files()
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect(),
        wine: os::wine(),
    });
    let changed = self_check::found(report.clone());
    if changed {
        for finding in report.findings() {
            tracing::warn!("self-check: {finding}: this game does not join a server");
        }
        tracing::info!("self-check: other modules loaded: {:?}", report.modules);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vipers_file_is_told_apart_from_another_of_its_name() {
        let folder = std::env::temp_dir().join(format!("romevi-look-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("viper_asi.dll"), b"MZ viper_core_start\0").unwrap();
        std::fs::write(folder.join("version.dll"), b"MZ another loader").unwrap();
        let (others, vipers) = files_and_vipers(&folder);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(others, ["version.dll"]);
        assert_eq!(vipers, ["viper_asi.dll"]);
    }
}
