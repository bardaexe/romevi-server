// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A backup's file: a zip with the data and, written last, `backup.json`, which says what the
//! backup is and names every other entry with its size and hash. So a file that was cut off or
//! changed is told from a whole one.

use super::{Backup, private, room};
use anyhow::{Context, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Read, Write},
    path::{Component, Path, PathBuf},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const MANIFEST: &str = "backup.json";
/// The format this server writes and reads.
const FORMAT: u32 = 1;
/// The most `backup.json` is read of.
const MAX_MANIFEST: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Entry {
    name: String,
    bytes: u64,
    hash: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    format: u32,
    backup: Backup,
    entries: Vec<Entry>,
}

/// How much is written between two looks at the room on the disk.
const LOOK_AT_ROOM_EVERY: u64 = 64 * 1024 * 1024;
/// The longest text about a backup that is shown, in bytes.
const MAX_SHOWN: usize = 200;

/// A text of a backup as it is kept and shown: one line that is not too long, with nothing in it
/// that moves a console's cursor or begins a line of a log.
pub(super) fn plain(text: &str) -> String {
    romevi_session::text::shown(text.trim(), MAX_SHOWN)
}

/// A backup being written. What is written to it goes to the entry last begun.
pub(super) struct Writing {
    zip: ZipWriter<BufWriter<File>>,
    entries: Vec<Entry>,
    hasher: blake3::Hasher,
    bytes: u64,
    /// What stays free on the disk of the folder.
    room: (PathBuf, u64),
    /// Written since the room was looked at.
    unlooked: u64,
}

fn options() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true)
}

impl Writing {
    /// A new backup at `path`, which stops before less than `reserve` is free on its disk.
    pub(super) fn new(path: &Path, reserve: u64) -> anyhow::Result<Self> {
        let file = private::file(path).with_context(|| format!("making {}", path.display()))?;
        Ok(Self {
            zip: ZipWriter::new(BufWriter::new(file)),
            entries: Vec::new(),
            hasher: blake3::Hasher::new(),
            bytes: 0,
            room: (path.parent().unwrap_or(path).to_owned(), reserve),
            unlooked: 0,
        })
    }

    /// One entry, written by `fill`.
    pub(super) fn entry(
        &mut self,
        name: &str,
        fill: impl FnOnce(&mut Self) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.zip.start_file(name, options())?;
        self.hasher = blake3::Hasher::new();
        self.bytes = 0;
        fill(self).with_context(|| name.to_owned())?;
        self.entries.push(Entry {
            name: name.to_owned(),
            bytes: self.bytes,
            hash: self.hasher.finalize().to_hex().to_string(),
        });
        Ok(())
    }

    /// The file at `path` as the entry `name`.
    pub(super) fn file(&mut self, name: &str, path: &Path) -> anyhow::Result<()> {
        let mut file = File::open(path).with_context(|| format!("reading {}", path.display()))?;
        self.entry(name, |out| {
            std::io::copy(&mut file, out)?;
            Ok(())
        })
    }

    /// Says what the backup is and brings all of it to the disk.
    pub(super) fn finish(mut self, backup: Backup) -> anyhow::Result<()> {
        let manifest = Manifest {
            format: FORMAT,
            backup,
            entries: self.entries,
        };
        self.zip.start_file(MANIFEST, options())?;
        serde_json::to_writer(&mut self.zip, &manifest)?;
        let file = self
            .zip
            .finish()?
            .into_inner()
            .map_err(|e| e.into_error())?;
        file.sync_all()?;
        Ok(())
    }
}

impl Write for Writing {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let count = self.zip.write(bytes)?;
        self.hasher.update(&bytes[..count]);
        self.bytes += count as u64;
        self.unlooked += count as u64;
        if self.unlooked >= LOOK_AT_ROOM_EVERY {
            self.unlooked = 0;
            room::ensure(&self.room.0, 0, self.room.1).map_err(std::io::Error::other)?;
        }
        Ok(count)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.zip.flush()
    }
}

/// A backup opened to be read.
pub(super) struct Archive {
    zip: ZipArchive<BufReader<File>>,
    pub backup: Backup,
    entries: Vec<Entry>,
}

impl Archive {
    pub(super) fn open(path: &Path) -> anyhow::Result<Self> {
        let file = File::open(path).with_context(|| format!("reading {}", path.display()))?;
        let bytes = file.metadata()?.len();
        let broken = "the file is no whole backup";
        let mut zip = ZipArchive::new(BufReader::new(file)).context(broken)?;
        let manifest = zip.by_name(MANIFEST).context(broken)?;
        let manifest: Manifest =
            serde_json::from_reader(manifest.take(MAX_MANIFEST)).context(broken)?;
        ensure!(
            manifest.format == FORMAT,
            "the backup has format {}, and this server reads {FORMAT}: use the server version that made it",
            manifest.format
        );
        let mut backup = manifest.backup;
        backup.bytes = bytes;
        // Whoever wrote the file wrote these too.
        for text in [
            &mut backup.note,
            &mut backup.server_build,
            &mut backup.database,
        ] {
            *text = plain(text);
        }
        for text in &mut backup.left_out {
            *text = plain(text);
        }
        Ok(Self {
            zip,
            backup,
            entries: manifest.entries,
        })
    }

    /// Reads every entry once and compares it with what `backup.json` says of it.
    pub(super) fn check(&mut self) -> anyhow::Result<()> {
        for entry in self.entries.clone() {
            self.copy(&entry, &mut std::io::sink())?;
        }
        Ok(())
    }

    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|entry| entry.name.as_str())
    }

    /// How much the entries whose names begin with `prefix` hold.
    pub(super) fn holds(&self, prefix: &str) -> u64 {
        let ours = self.entries.iter().filter(|e| e.name.starts_with(prefix));
        ours.fold(0, |sum, entry| sum.saturating_add(entry.bytes))
    }

    fn known(&self, name: &str) -> anyhow::Result<Entry> {
        let entry = self.entries.iter().find(|entry| entry.name == name);
        entry
            .cloned()
            .with_context(|| format!("the backup has no {name}"))
    }

    /// Writes an entry to `out`; an error when it is not what was backed up.
    fn copy(&mut self, entry: &Entry, out: &mut dyn Write) -> anyhow::Result<()> {
        const BLOCK: usize = 64 * 1024;
        let mut from = self
            .zip
            .by_name(&entry.name)
            .with_context(|| format!("the backup lacks {}", entry.name))?
            // One byte more than it should have is enough to tell.
            .take(entry.bytes + 1);
        let (mut hasher, mut bytes) = (blake3::Hasher::new(), 0);
        let mut block = vec![0; BLOCK];
        loop {
            let count = from
                .read(&mut block)
                .with_context(|| format!("the backup's {} is damaged", entry.name))?;
            if count == 0 {
                break;
            }
            hasher.update(&block[..count]);
            bytes += count as u64;
            out.write_all(&block[..count])?;
        }
        if bytes != entry.bytes || hasher.finalize().to_hex().as_str() != entry.hash {
            bail!("the backup's {} is damaged", entry.name);
        }
        Ok(())
    }

    /// Unpacks the entry `name` into the new file `path`.
    pub(super) fn unpack(&mut self, name: &str, path: &Path) -> anyhow::Result<()> {
        let plain = |part: Component<'_>| matches!(part, Component::Normal(_));
        ensure!(
            Path::new(name).components().all(plain) && !name.contains(['\\', ':']),
            "the backup has an entry with the wrong name {name}"
        );
        let entry = self.known(name)?;
        if let Some(folder) = path.parent() {
            private::folder(folder)?;
        }
        let mut file = BufWriter::new(private::file(path)?);
        self.copy(&entry, &mut file)?;
        file.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        Ok(())
    }

    /// A small entry whole.
    pub(super) fn read(&mut self, name: &str) -> anyhow::Result<Vec<u8>> {
        let entry = self.known(name)?;
        let mut bytes = Vec::new();
        self.copy(&entry, &mut bytes)?;
        Ok(bytes)
    }

    /// Gives each line of the entry `name` to `each`. Its hash is not looked at here:
    /// [`Archive::check`] did.
    pub(super) fn lines(
        &mut self,
        name: &str,
        mut each: impl FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let mut from = BufReader::new(self.zip.by_name(name)?);
        let mut line = String::new();
        while from.read_line(&mut line)? > 0 {
            each(line.trim_end_matches('\n'))?;
            line.clear();
        }
        Ok(())
    }
}
