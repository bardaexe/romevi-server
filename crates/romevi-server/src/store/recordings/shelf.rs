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

/// The most files of which it is remembered what they say; past it all are forgotten and read again as asked for.
const MOST_REMEMBERED: usize = 65_536;

/// Every resource's recordings. A clone is the same shelf.
#[derive(Clone, Debug)]
pub(crate) struct Shelf {
    root: PathBuf,
    /// What was read of each file once.
    known: Arc<Mutex<HashMap<PathBuf, Known>>>,
}

/// What a recording's file of `bytes` says of itself.
#[derive(Clone, Copy, Debug)]
struct Known {
    bytes: u64,
    seconds: f64,
    codec: Option<super::Codec>,
}

impl Shelf {
    /// The shelf in `root` (`db/recordings`); folders are made when first written.
    pub(crate) fn new(root: PathBuf) -> Self {
        Self {
            root,
            known: Arc::default(),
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

    /// What the recording at `path`, `bytes` long, says of itself: read from its end and its head once.
    fn read_once(&self, path: &Path, bytes: u64, format: Format) -> Known {
        let known = || self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(read) = known().get(path).copied()
            && read.bytes == bytes
        {
            return read;
        }
        let (seconds, codec) = match format {
            Format::Voice => (seconds_of(path, bytes), Some(super::Codec::Opus)),
            Format::Screen => (
                super::length::screen_seconds(path),
                super::codec::screen_codec(path),
            ),
        };
        let read = Known {
            bytes,
            seconds,
            codec,
        };
        let mut known = known();
        if known.len() >= MOST_REMEMBERED {
            known.clear();
        }
        known.insert(path.to_owned(), read);
        read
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
        let read = self.read_once(&path, meta.len(), format);
        Ok(Some(Info {
            name: whole.to_owned(),
            format,
            bytes: meta.len(),
            seconds: read.seconds,
            codec: read.codec,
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

    /// The file of voice recording `whole` of `resource`, to play it; refused when there is no
    /// such voice recording.
    pub(crate) fn voice_file(&self, resource: &str, whole: &str) -> anyhow::Result<PathBuf> {
        let path = self.file(resource, whole)?;
        if Format::of(whole) != Some(Format::Voice) || !path.is_file() {
            bail!("`{whole}` is not a voice recording of this resource");
        }
        Ok(path)
    }

    /// Delete recording `whole` of `resource`: whether there was one.
    pub(crate) fn delete(&self, resource: &str, whole: &str) -> anyhow::Result<bool> {
        let path = self.file(resource, whole)?;
        self.known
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
