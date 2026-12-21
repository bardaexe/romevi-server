// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One resource's folder of files: its names resolved inside it, and each call on its files.

use super::{Kept, Limits, names, walk};
use anyhow::{Context, bail};
use std::{
    io::{ErrorKind, Write},
    path::{Component, Path, PathBuf},
};

/// One resource's folder of files.
#[derive(Clone, Debug)]
pub(crate) struct Area {
    root: PathBuf,
}

impl Area {
    /// The folder of resource `resource` in `base` (the server's folder of every resource's
    /// files). Made only when a file is first written.
    pub(crate) fn new(base: &Path, resource: &str) -> anyhow::Result<Self> {
        let mut components = Path::new(resource).components();
        match (components.next(), components.next()) {
            (Some(Component::Normal(part)), None) if part == resource => Ok(Self {
                root: base.join(resource),
            }),
            _ => bail!("`{resource}` cannot name a folder of files"),
        }
    }

    /// The file `name`, checked, with no link on the way to it.
    fn path(&self, name: &str) -> anyhow::Result<PathBuf> {
        let mut at = self.root.clone();
        for part in names::parts(name)? {
            at.push(part);
            match std::fs::symlink_metadata(&at) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    bail!("`{name}`: a link is not followed")
                }
                Err(error) if error.kind() != ErrorKind::NotFound => {
                    return Err(error).with_context(|| format!("`{name}`"));
                }
                _ => {}
            }
        }
        Ok(at)
    }

    /// The bytes of file `name`; `None` when there is none.
    pub(crate) fn read(&self, name: &str, limits: &Limits) -> anyhow::Result<Option<Vec<u8>>> {
        let path = self.path(name)?;
        let Some(size) = file_size(&path, name)? else {
            return Ok(None);
        };
        if size > limits.file {
            bail!(
                "`{name}` is {size} bytes, over the largest file of {} bytes",
                limits.file
            );
        }
        match std::fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).with_context(|| format!("reading `{name}`")),
        }
    }

    /// Whether file `name` is kept.
    pub(crate) fn exists(&self, name: &str) -> anyhow::Result<bool> {
        Ok(file_size(&self.path(name)?, name)?.is_some())
    }

    /// Every file kept in folder `folder` and the folders inside it (the whole area for
    /// `None`), by name: the names are whole, as [`Area::read`] takes them.
    pub(crate) fn list(&self, folder: Option<&str>, limits: &Limits) -> anyhow::Result<Vec<Kept>> {
        let (start, prefix) = match folder {
            Some(folder) => (self.path(folder)?, format!("{folder}/")),
            None => (self.root.clone(), String::new()),
        };
        let mut kept = walk::files(&start, &prefix, walk::bound(limits))?;
        kept.sort_by(|first, second| first.name.cmp(&second.name));
        Ok(kept)
    }

    /// Writes `bytes` as file `name`, replacing what it held, within `limits`.
    pub(crate) fn write(&self, name: &str, bytes: &[u8], limits: &Limits) -> anyhow::Result<()> {
        let path = self.path(name)?;
        let size = bytes.len() as u64;
        if size > limits.file {
            bail!(
                "`{name}` would be {size} bytes, over the largest file of {} bytes",
                limits.file
            );
        }
        self.check_room(name, &path, size, limits)?;
        let folder = path.parent().context("a file has a folder")?;
        std::fs::create_dir_all(folder)
            .with_context(|| format!("`{name}`: making its folder (is a file in the way?)"))?;
        // Made just now, or there before: no part of the way may be a link.
        self.path(name)?;
        if std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_dir()) {
            bail!("`{name}` is a folder");
        }
        replace(&path, bytes).with_context(|| format!("writing `{name}`"))
    }

    /// Whether `size` bytes fit as file `name` (at `path`) beside every other file kept.
    fn check_room(
        &self,
        name: &str,
        path: &Path,
        size: u64,
        limits: &Limits,
    ) -> anyhow::Result<()> {
        let kept = walk::files(&self.root, "", walk::bound(limits))?;
        let total: u64 = kept.iter().map(|file| file.size).sum();
        let before = file_size(path, name)?;
        if before.is_none() && kept.len() >= limits.count {
            bail!(
                "`{name}`: this resource keeps {} files, the most it may",
                kept.len()
            );
        }
        let after = total - before.unwrap_or(0).min(total) + size;
        if after > limits.resource {
            bail!(
                "`{name}`: this resource's files would be {after} bytes together, over its {} bytes",
                limits.resource
            );
        }
        Ok(())
    }

    /// Removes file `name`, and the folders it leaves empty. False when there was none.
    pub(crate) fn delete(&self, name: &str) -> anyhow::Result<bool> {
        let path = self.path(name)?;
        if file_size(&path, name)?.is_none() {
            return Ok(false);
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error).with_context(|| format!("removing `{name}`")),
        }
        let mut folder = path.parent().map(Path::to_path_buf);
        while let Some(at) = folder.filter(|at| at.starts_with(&self.root) && *at != self.root) {
            // A folder that still holds something stays, and so do those above it.
            if std::fs::remove_dir(&at).is_err() {
                break;
            }
            folder = at.parent().map(Path::to_path_buf);
        }
        Ok(true)
    }
}

/// The size of the file at `path`; `None` when there is no file (nothing, or a folder).
fn file_size(path: &Path, name: &str) -> anyhow::Result<Option<u64>> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(Some(meta.len())),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("`{name}`")),
    }
}

/// Names tried for the file a write goes to before the write gives up: one name can be taken
/// by a file a stopped write left behind, or by something put there.
pub(super) const TEMPORARY_TRIES: usize = 16;

/// Puts `bytes` at `path` whole: written and flushed to a new file beside it first, which then
/// takes its place. Only that new file is removed when a step fails.
fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let (temporary, mut file) = new_temporary(path)?;
    let written = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, path)
    })();
    if written.is_err() {
        // Made by this write just now: nothing else had this name.
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

/// A file made new beside `path` for a write: `.<name>.tmp`, or `.<name>.<n>.tmp` when that is
/// taken. A name that is taken (a file, a folder or a link) is passed over, never opened.
fn new_temporary(path: &Path) -> std::io::Result<(PathBuf, std::fs::File)> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    for attempt in 0..TEMPORARY_TRIES {
        let temporary = path.with_file_name(temporary_name(file_name, attempt));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => return Ok((temporary, file)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            // Windows answers "access denied", not "already exists", when a folder has the name.
            Err(error)
                if error.kind() == ErrorKind::PermissionDenied
                    && std::fs::symlink_metadata(&temporary).is_ok_and(|meta| meta.is_dir()) =>
            {
                continue;
            }
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::new(
        ErrorKind::AlreadyExists,
        "every name for the file being written is taken",
    ))
}

/// The name of try `attempt` at the file a write of `file_name` goes to first.
fn temporary_name(file_name: &str, attempt: usize) -> String {
    if attempt == 0 {
        format!(".{file_name}.tmp")
    } else {
        format!(".{file_name}.{attempt}.tmp")
    }
}
