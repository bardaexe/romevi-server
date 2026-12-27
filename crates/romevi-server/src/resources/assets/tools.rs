// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The asset tools of the program: `asset check` runs the server's rules on one resource without
//! a server, `asset survey` counts the header versions and sizes of a folder of game files (the
//! numbers behind the header checks), `asset patch` changes scalar values in a copy of a metadata
//! file ([`patch`](super::patch)).

use super::hash_cache::HashCache;
pub use super::patch::{Edit, parse_edit, patch_file};
use super::problems::mebibytes;
use super::scan::Scan;
use super::settings::Rules;
use romevi_script::manifest::{self, Manifest};
use romevi_session::assets::header::{HEADER_LEN, Rsc8, check_texture};
use romevi_session::assets::kind::extension_of;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

/// The resource in `folder` as the server would stream it with the default rules: one line a
/// file (kind, size, name), then the totals; or why it would not start.
pub fn check_resource(folder: &Path) -> Result<String, String> {
    let folder = folder
        .canonicalize()
        .map_err(|error| format!("{}: {error}", folder.display()))?;
    let file = manifest::find(|name| folder.join(name).is_file())
        .map_err(|wrong| format!("{} {wrong}", folder.display()))?
        .ok_or_else(|| format!("{} has no {}", folder.display(), manifest::FILE))?;
    let text = std::fs::read(folder.join(file)).map_err(|error| format!("{file}: {error}"))?;
    let manifest = Manifest::parse_file(file, &text).map_err(|error| error.to_string())?;
    let mut cache = HashCache::default();
    let mut scan = Scan {
        rules: Rules::default(),
        cache: &mut cache,
    };
    let files = scan
        .resource(&folder, &manifest)
        .map_err(|problem| problem.to_string())?;
    let mut out = String::new();
    let mut weight = 0u64;
    for scanned in &files {
        let file = &scanned.file;
        weight += file.size;
        let replace = if file.replace {
            "  replaces the game's own"
        } else {
            ""
        };
        let game_name = file
            .game_name
            .as_ref()
            .map_or(String::new(), |name| format!("  as {name}"));
        out.push_str(&format!(
            "{:<11} {:>10}  {}{game_name}{replace}\n",
            file.kind.word(),
            mebibytes(file.size),
            file.path
        ));
        if file.extension() == "dds" {
            out.push_str(&texture_line(&scanned.disk));
        }
    }
    out.push_str(&format!(
        "{} files, {}; archetype files: {}\n",
        files.len(),
        mebibytes(weight),
        super::scan::archetype_files(&files)
    ));
    Ok(out)
}

/// A streamed texture's sizes, format, levels and family, as the line under its file.
fn texture_line(disk: &Path) -> String {
    let checked = std::fs::read(disk)
        .map_err(|error| error.to_string())
        .and_then(|bytes| check_texture(&bytes).map_err(|why| why.to_string()));
    match checked {
        Ok(dds) => format!(
            "{:<11} {} x {} {}, {} level{}, {} texture\n",
            "",
            dds.width,
            dds.height,
            dds.format.name,
            dds.levels,
            if dds.levels == 1 { "" } else { "s" },
            dds.family.word()
        ),
        Err(why) => format!("{:<11} {why}\n", ""),
    }
}

/// What a survey found for one extension: header version words and how many files had each,
/// and the files' sizes.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Surveyed {
    pub versions: BTreeMap<u32, usize>,
    pub files: usize,
    pub smallest: u64,
    pub largest: u64,
    pub not_resources: usize,
}

/// Every streamable file under `folder`, by extension.
pub fn survey(folder: &Path) -> std::io::Result<BTreeMap<String, Surveyed>> {
    let mut found: BTreeMap<String, Surveyed> = BTreeMap::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(next) = folders.pop() {
        for entry in std::fs::read_dir(&next)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                folders.push(entry.path());
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let Some(extension) = extension_of(&name) else {
                continue;
            };
            let size = entry.metadata()?.len();
            let mut header = [0u8; HEADER_LEN];
            let read = std::fs::File::open(entry.path())?.read(&mut header)?;
            let one = found.entry(extension.extension.to_owned()).or_default();
            one.smallest = if one.files == 0 {
                size
            } else {
                one.smallest.min(size)
            };
            one.largest = one.largest.max(size);
            one.files += 1;
            match Rsc8::read(&header[..read]) {
                Ok(rsc8) => *one.versions.entry(rsc8.version).or_default() += 1,
                Err(_) => one.not_resources += 1,
            }
        }
    }
    Ok(found)
}

/// A survey as text: one line an extension.
pub fn survey_text(found: &BTreeMap<String, Surveyed>) -> String {
    let mut out = String::new();
    for (extension, one) in found {
        let versions: Vec<String> = one
            .versions
            .iter()
            .map(|(version, count)| format!("{version:#06x}×{count}"))
            .collect();
        out.push_str(&format!(
            ".{extension}: {} files, {} to {}, versions {}, {} without a resource header\n",
            one.files,
            mebibytes(one.smallest),
            mebibytes(one.largest),
            versions.join(" "),
            one.not_resources
        ));
    }
    out
}
