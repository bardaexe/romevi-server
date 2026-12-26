// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The shelf of every resource's recordings: each resource's folder, and each call on its files.

use super::{Format, Info, MAX_NAME, PART, Writer, valid_name};
use anyhow::{Context, bail};
use std::collections::HashMap;
use std::fs;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// The bytes read from a voice recording's end to find how long it is: more than one Ogg page.
const TAIL: u64 = 128 * 1024;
/// Samples a second of a voice recording (Opus, RFC 7845).
const OPUS_RATE: f64 = 48_000.0;

/// The most files whose length is remembered; past it all are forgotten and read again as asked for.
const MOST_REMEMBERED: usize = 65_536;

/// Every resource's recordings. A clone is the same shelf.
#[derive(Clone, Debug)]
pub(crate) struct Shelf {
    root: PathBuf,
    /// The bytes and the seconds of each file whose end was read once.
    lengths: Arc<Mutex<HashMap<PathBuf, (u64, f64)>>>,
}

impl Shelf {
    /// The shelf in `root` (`db/recordings`); folders are made when first written.
    pub(crate) fn new(root: PathBuf) -> Self {
        Self {
            root,
            lengths: Arc::default(),
        }
    }

    /// Resource `resource`'s folder.
    fn folder(&self, resource: &str) -> anyhow::Result<PathBuf> {
        let mut components = Path::new(resource).components();
        match (components.next(), components.next()) {
            (Some(Component::Normal(part)), None) if part == resource => {
                Ok(self.root.join(resource))
            }
            _ => bail!("`{resource}` cannot name a folder of recordings"),
        }
    }

    /// A file of `resource` by its whole name (with its extension), checked; no link is followed.
    fn file(&self, resource: &str, whole: &str) -> anyhow::Result<PathBuf> {
        let stem = whole.rsplit_once('.').map(|(stem, _)| stem);
        if !stem.is_some_and(valid_name) || Format::of(whole).is_none() {
            bail!("`{whole}` is not the name of a recording");
        }
        let path = self.folder(resource)?.join(whole);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() => bail!("`{whole}`: a link is not followed"),
            _ => Ok(path),
        }
    }

    /// Whether `resource` has a recording `name` of `format` already, or one under way.
    pub(crate) fn is_taken(&self, resource: &str, name: &str, format: Format) -> bool {
        let whole = format!("{name}.{}", format.extension());
        self.file(resource, &whole).is_ok_and(|done| {
            let part = done.with_file_name(format!("{whole}{PART}"));
            [done, part].iter().any(|path| exists(path).unwrap_or(true))
        })
    }

    /// The seconds the recording at `path`, `bytes` long, lasts: read from its end once.
    fn seconds(&self, path: &Path, bytes: u64, format: Format) -> f64 {
        let remembered = || self.lengths.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((of, seconds)) = remembered().get(path).copied()
            && of == bytes
        {
            return seconds;
        }
        let seconds = match format {
            Format::Voice => seconds_of(path, bytes),
            Format::Screen => super::length::screen_seconds(path),
        };
        let mut lengths = remembered();
        if lengths.len() >= MOST_REMEMBERED {
            lengths.clear();
        }
        lengths.insert(path.to_owned(), (bytes, seconds));
        seconds
    }

    /// Start recording `name` (checked) of `resource` as `format`: none of that name may exist
    /// or be under way.
    pub(crate) fn begin(
        &self,
        resource: &str,
        name: &str,
        format: Format,
    ) -> anyhow::Result<Writer> {
        if !valid_name(name) {
            bail!(
                "`{}` is not a recording's name: 1 to {MAX_NAME} of A-Z a-z 0-9 _ -",
                name.chars().take(MAX_NAME + 1).collect::<String>()
            );
        }
        let whole = format!("{name}.{}", format.extension());
        let done = self.file(resource, &whole)?;
        let part = done.with_file_name(format!("{whole}{PART}"));
        if exists(&done)? || exists(&part)? {
            bail!("a recording named `{whole}` exists already");
        }
        let folder = self.folder(resource)?;
        fs::create_dir_all(&folder).with_context(|| format!("the recordings of `{resource}`"))?;
        Writer::create(part, done, whole)
    }

    /// The recordings left under way by a server that stopped, renamed in: how many.
    pub(crate) fn recover(&self) -> usize {
        let Ok(folders) = fs::read_dir(&self.root) else {
            return 0;
        };
        let mut recovered = 0;
        for folder in folders.flatten().filter(is_folder) {
            let Ok(files) = fs::read_dir(folder.path()) else {
                continue;
            };
            for file in files.flatten() {
                let path = file.path();
                let Some(done) = path.to_str().and_then(|text| text.strip_suffix(PART)) else {
                    continue;
                };
                let done = PathBuf::from(done);
                if !exists(&done).unwrap_or(true) && fs::rename(&path, &done).is_ok() {
                    recovered += 1;
                }
            }
        }
        recovered
    }

    /// The recordings of `resource` (not those under way), by name.
    pub(crate) fn list(&self, resource: &str) -> anyhow::Result<Vec<Info>> {
        let folder = self.folder(resource)?;
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error).context("the recordings"),
        };
        let mut found: Vec<Info> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter_map(|whole| self.info(resource, &whole).ok().flatten())
            .collect();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(found)
    }

    /// Recording `whole` of `resource`: none when there is no such recording.
    pub(crate) fn info(&self, resource: &str, whole: &str) -> anyhow::Result<Option<Info>> {
        let path = self.file(resource, whole)?;
        let meta = match fs::metadata(&path) {
            Ok(meta) if meta.is_file() => meta,
            Ok(_) => return Ok(None),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error).with_context(|| format!("`{whole}`")),
        };
        let Some(format) = Format::of(whole) else {
            return Ok(None);
        };
        Ok(Some(Info {
            name: whole.to_owned(),
            format,
            bytes: meta.len(),
            seconds: self.seconds(&path, meta.len(), format),
        }))
    }

    /// At most `length` bytes of recording `whole` of `resource` from `offset`: none past its end.
    pub(crate) fn read(
        &self,
        resource: &str,
        whole: &str,
        offset: u64,
        length: usize,
    ) -> anyhow::Result<Vec<u8>> {
        let path = self.file(resource, whole)?;
        let mut file = fs::File::open(&path).with_context(|| format!("`{whole}`"))?;
        file.seek(SeekFrom::Start(offset))?;
        let mut bytes = Vec::with_capacity(length);
        file.take(length as u64).read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    /// Delete recording `whole` of `resource`: whether there was one.
    pub(crate) fn delete(&self, resource: &str, whole: &str) -> anyhow::Result<bool> {
        let path = self.file(resource, whole)?;
        self.lengths
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&path);
        match fs::remove_file(&path) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error).with_context(|| format!("`{whole}`")),
        }
    }

    /// The bytes each resource keeps, its recordings under way too.
    pub(crate) fn used(&self) -> std::collections::BTreeMap<String, u64> {
        let Ok(folders) = fs::read_dir(&self.root) else {
            return std::collections::BTreeMap::new();
        };
        folders
            .flatten()
            .filter(is_folder)
            .filter_map(|folder| {
                let name = folder.file_name().into_string().ok()?;
                Some((name, folder_bytes(&folder.path())))
            })
            .collect()
    }
}

fn exists(path: &Path) -> anyhow::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error).context("a recording's file"),
    }
}

fn is_folder(entry: &fs::DirEntry) -> bool {
    entry.file_type().is_ok_and(|kind| kind.is_dir())
}

/// The bytes of the files in `folder` (not below it), each asked for itself: Windows' list of a folder
/// does not know the size of a file that is being written.
fn folder_bytes(folder: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(folder) else {
        return 0;
    };
    entries
        .flatten()
        .filter_map(|entry| fs::symlink_metadata(entry.path()).ok())
        .filter(fs::Metadata::is_file)
        .map(|meta| meta.len())
        .sum()
}

/// How long the voice recording at `path` (`bytes` long) is, from its last Ogg page.
fn seconds_of(path: &Path, bytes: u64) -> f64 {
    let tail = || -> std::io::Result<Vec<u8>> {
        let mut file = fs::File::open(path)?;
        file.seek(SeekFrom::Start(bytes.saturating_sub(TAIL)))?;
        let mut tail = Vec::new();
        file.read_to_end(&mut tail)?;
        Ok(tail)
    };
    let granule = tail()
        .ok()
        .and_then(|tail| romevi_session::record::ogg_last_granule(&tail));
    granule.map_or(0.0, |granule| granule as f64 / OPUS_RATE)
}
