// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A template's zip taken apart into a waiting folder, before anything of it counts: its size, the
//! number of its files, their names and their kinds are checked first, and nothing runs.
use std::{
    fs::File,
    io::Read,
    path::{Component, Path},
};

use super::folder::sound;
use super::order::Refusal;
use crate::config::private;

/// The most files, and the most bytes of all of them together, out of the zip.
const MAX_FILES: usize = 2000;
const MAX_UNPACKED: u64 = 128 * 1024 * 1024;
/// The kinds of files a template may hold: what resources are made of, never a program.
const KINDS: [&str; 21] = [
    "toml", "lua", "md", "txt", "html", "css", "js", "json", "sql", "png", "jpg", "jpeg", "webp",
    "svg", "gif", "woff", "woff2", "ogg", "mp3", "wav", "gfx",
];

/// Whether a template may hold a file at `path` (with `/`).
pub(crate) fn fits(path: &str) -> bool {
    let ending = path.rsplit_once('.').map(|(_, ending)| ending);
    !path.contains(['\\', ':', '\0'])
        && Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        && path.split('/').all(sound)
        && ending.is_some_and(|ending| KINDS.contains(&ending.to_ascii_lowercase().as_str()))
}

/// Unpacks the zip at `zip` into `into`, a new folder. A zip whose files are all in one folder
/// gives what is in that folder.
pub(crate) fn unpack(zip: &Path, into: &Path) -> Result<(), Refusal> {
    let broken = |_| Refusal::bad("that is not a zip file this server can read");
    let mut archive = zip::ZipArchive::new(File::open(zip)?).map_err(broken)?;
    if archive.len() > MAX_FILES {
        return Err(Refusal::bad(format!(
            "a template has at most {MAX_FILES} files"
        )));
    }
    let names: Vec<String> = archive.file_names().map(str::to_owned).collect();
    let common = common_folder(&names);
    let mut left = MAX_UNPACKED;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(broken)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_owned();
        let path = name.strip_prefix(&common).unwrap_or(&name);
        if !fits(path) || entry.is_symlink() {
            return Err(Refusal::bad(format!(
                "a template may not hold {name}: scripts, pages, pictures, sounds and .toml files only"
            )));
        }
        let mut bytes = Vec::new();
        // The size a zip says is not believed.
        let read = entry.by_ref().take(left + 1).read_to_end(&mut bytes)? as u64;
        left = left.checked_sub(read).ok_or_else(|| {
            Refusal::bad(format!(
                "a template is at most {} MiB unpacked",
                MAX_UNPACKED / (1024 * 1024)
            ))
        })?;
        let place = into.join(path);
        if let Some(folder) = place.parent() {
            private::folder(folder)?;
        }
        private::write(&place, &bytes)?;
    }
    Ok(())
}

/// The one folder every file of the zip is in, with its `/`; empty when there is none.
fn common_folder(names: &[String]) -> String {
    let first = |name: &String| name.split_once('/').map(|(folder, _)| format!("{folder}/"));
    let Some(folder) = names.first().and_then(first) else {
        return String::new();
    };
    match names.iter().all(|name| name.starts_with(&folder)) {
        // `resources/` alone is not a folder around the template.
        true if folder != "resources/" => folder,
        _ => String::new(),
    }
}
