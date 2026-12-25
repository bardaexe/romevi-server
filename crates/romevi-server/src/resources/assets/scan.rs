// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A resource's assets read when it starts: every file of its `stream/` folder and every
//! `data_files` entry, each checked (name, place, header, size), hashed and described as the
//! asset index lists it. A broken rule stops the resource with a message naming the file.

use super::hash_cache::HashCache;
use super::problems::ScanProblem;
use super::settings::Rules;
use romevi_script::manifest::Manifest;
use romevi_session::assets::AssetFile;
use romevi_session::assets::header::{HEADER_LEN, check_resource, check_text, check_texture};
use romevi_session::assets::kind::{Extension, Kind, Layout};
use romevi_session::assets::limits::MAX_ASSET_DEPTH;
use romevi_session::assets::name::{STREAM_FOLDER, check_data_path, check_stream_path};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// One asset file of a resource: as the index lists it, and where it is on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScannedFile {
    pub file: AssetFile,
    /// Its canonical path, inside the resource's folder.
    pub disk: PathBuf,
    /// When it was last changed, as read when the resource started: a file changed since is
    /// not served.
    pub modified: SystemTime,
}

/// How many of `files` are archetype files (`.ztyp`): each takes one of the game's limited
/// places for archetype files in every player's game.
pub(crate) fn archetype_files(files: &[ScannedFile]) -> usize {
    files
        .iter()
        .filter(|scanned| scanned.file.kind == romevi_session::assets::Kind::Archetypes)
        .count()
}

/// What a scan is given: the server's rules and the kept hashes.
pub(crate) struct Scan<'a> {
    pub rules: Rules,
    pub cache: &'a mut HashCache,
}

impl Scan<'_> {
    /// The assets of the resource in `folder` (canonical) whose manifest is `manifest`; none
    /// when it streams nothing.
    pub(crate) fn resource(
        &mut self,
        folder: &Path,
        manifest: &Manifest,
    ) -> Result<Vec<ScannedFile>, ScanProblem> {
        let mut paths = Vec::new();
        let stream = folder.join(STREAM_FOLDER);
        if stream.is_dir() {
            walk(&stream, STREAM_FOLDER, 0, &mut paths)?;
        }
        if paths.is_empty() && manifest.data_files.is_empty() {
            if let Some(name) = manifest.replace.first() {
                return Err(ScanProblem::NotStreamed(name.clone()));
            }
            return Ok(Vec::new());
        }
        if !self.rules.enabled {
            return Err(ScanProblem::Off);
        }
        if !manifest.replace.is_empty() && !self.rules.replace {
            return Err(ScanProblem::ReplaceOff);
        }
        if paths.len() + manifest.data_files.len() > self.rules.max_files {
            return Err(ScanProblem::TooMany(self.rules.max_files));
        }
        let mut files = Vec::with_capacity(paths.len() + manifest.data_files.len());
        for path in paths {
            let extension =
                check_stream_path(&path).map_err(|why| ScanProblem::name(&path, why))?;
            files.push(self.file(folder, &path, extension, None)?);
        }
        for data in &manifest.data_files {
            if data.file.split('/').next() == Some(STREAM_FOLDER) {
                return Err(ScanProblem::DataInStream(data.file.clone()));
            }
            let extension =
                check_data_path(&data.file).map_err(|why| ScanProblem::name(&data.file, why))?;
            files.push(self.file(folder, &data.file, extension, Some(&data.game_name))?);
        }
        mark_replaced(&mut files, &manifest.replace)?;
        check_resource_rules(&files, &self.rules)?;
        Ok(files)
    }

    /// One file at `path` in the resource, checked and hashed.
    fn file(
        &mut self,
        folder: &Path,
        path: &str,
        extension: &Extension,
        game_name: Option<&str>,
    ) -> Result<ScannedFile, ScanProblem> {
        let joined = folder.join(path);
        let meta = fs::symlink_metadata(&joined).map_err(|_| ScanProblem::Missing(path.into()))?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(ScanProblem::Link(path.into()));
        }
        let disk = joined
            .canonicalize()
            .map_err(|_| ScanProblem::Link(path.into()))?;
        if !disk.starts_with(folder) {
            return Err(ScanProblem::Link(path.into()));
        }
        let size = meta.len();
        if size > self.rules.max_file {
            return Err(ScanProblem::TooBig {
                path: path.into(),
                size,
                max: self.rules.max_file,
            });
        }
        let unreadable = |error: std::io::Error| ScanProblem::Unreadable {
            path: path.into(),
            error: error.to_string(),
        };
        check_content(&disk, path, extension, size).map_err(|problem| match problem {
            Content::Io(error) => unreadable(error),
            Content::Problem(problem) => problem,
        })?;
        let modified = meta.modified().map_err(unreadable)?;
        let hash = self.cache.hash(&disk, size, modified).map_err(unreadable)?;
        let kind = if game_name.is_some() {
            Kind::Data
        } else {
            extension.kind
        };
        Ok(ScannedFile {
            file: AssetFile {
                path: path.into(),
                kind,
                size,
                hash,
                replace: false,
                game_name: game_name.map(str::to_owned),
            },
            disk,
            modified,
        })
    }
}

/// Why a file's content was refused: the disk's error, or the rule it breaks.
enum Content {
    Io(std::io::Error),
    Problem(ScanProblem),
}

/// The header check of a file of `extension`: a game resource's 16 bytes and length, a text
/// file read whole (they are small) and parsed as XML, or a texture read whole and checked.
fn check_content(disk: &Path, path: &str, extension: &Extension, size: u64) -> Result<(), Content> {
    let mut file = fs::File::open(disk).map_err(Content::Io)?;
    match extension.layout {
        Layout::Resource => {
            let mut header = [0u8; HEADER_LEN];
            let read = file.read(&mut header).map_err(Content::Io)?;
            check_resource(extension.extension, &header[..read], size)
                .map(|_| ())
                .map_err(|why| Content::Problem(ScanProblem::header(path, why)))
        }
        Layout::Text => {
            let mut bytes = Vec::new();
            (&mut file)
                .take(romevi_session::assets::limits::MAX_TEXT_DATA + 1)
                .read_to_end(&mut bytes)
                .map_err(Content::Io)?;
            let text = check_text(&bytes)
                .map_err(|why| Content::Problem(ScanProblem::header(path, why)))?;
            roxmltree::Document::parse(text).map(|_| ()).map_err(|why| {
                Content::Problem(ScanProblem::Xml {
                    path: path.into(),
                    why: why.to_string(),
                })
            })
        }
        Layout::Dds => {
            let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or_default());
            file.read_to_end(&mut bytes).map_err(Content::Io)?;
            check_texture(&bytes)
                .map(|_| ())
                .map_err(|why| Content::Problem(ScanProblem::header(path, why)))
        }
    }
}

/// Every file under `folder`, as `/`-separated paths from the resource's folder (`relative` is
/// `folder`'s). Hidden files (a leading `.`) are skipped; links are refused.
fn walk(
    folder: &Path,
    relative: &str,
    depth: usize,
    output: &mut Vec<String>,
) -> Result<(), ScanProblem> {
    let entries = fs::read_dir(folder).map_err(|error| ScanProblem::Unreadable {
        path: relative.into(),
        error: error.to_string(),
    })?;
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = format!("{relative}/{name}");
        let kind = entry
            .file_type()
            .map_err(|_| ScanProblem::Link(path.clone()))?;
        if kind.is_symlink() {
            return Err(ScanProblem::Link(path));
        }
        if kind.is_dir() {
            if depth >= MAX_ASSET_DEPTH {
                return Err(ScanProblem::name(
                    &path,
                    romevi_session::assets::name::NameProblem::TooDeep(path.clone()),
                ));
            }
            walk(&entry.path(), &path, depth + 1, output)?;
        } else {
            output.push(path);
        }
    }
    Ok(())
}

/// Mark the files `replace` names (by file name, any case); a name that is no file of
/// `stream/` is a mistake.
fn mark_replaced(files: &mut [ScannedFile], replace: &[String]) -> Result<(), ScanProblem> {
    for name in replace {
        let mut found = false;
        for scanned in files
            .iter_mut()
            .filter(|scanned| scanned.file.kind != Kind::Data)
        {
            if scanned.file.leaf().eq_ignore_ascii_case(name) {
                scanned.file.replace = true;
                found = true;
            }
        }
        if !found {
            return Err(ScanProblem::NotStreamed(name.clone()));
        }
    }
    Ok(())
}

/// The rules over a resource's files together: its weight, and no game name claimed twice with
/// different content.
fn check_resource_rules(files: &[ScannedFile], rules: &Rules) -> Result<(), ScanProblem> {
    let weight: u64 = files.iter().map(|scanned| scanned.file.size).sum();
    if weight > rules.max_resource {
        return Err(ScanProblem::ResourceTooBig {
            size: weight,
            max: rules.max_resource,
        });
    }
    let mut claimed: BTreeMap<String, &ScannedFile> = BTreeMap::new();
    for scanned in files {
        if let Some(first) = claimed.insert(scanned.file.game_key(), scanned)
            && first.file.hash != scanned.file.hash
        {
            return Err(ScanProblem::Clash {
                one: first.file.path.clone(),
                two: scanned.file.path.clone(),
            });
        }
    }
    Ok(())
}
