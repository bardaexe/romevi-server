// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The file behind the profile store: its bytes are held in memory, where the database reads and
//! writes them, and a writer (`super::writer`) makes the same writes in the file, in the same
//! order and with the same syncs between them. So a sign-in never waits for the disk, and
//! after a crash the file is as it was at one of the last commits.
use super::writer::{Target, Writer};
use redb::StorageBackend;
use std::{
    collections::VecDeque,
    io,
    sync::{Arc, RwLock},
};

/// One step of the database, for the file.
pub(super) enum Step {
    Write(u64, Vec<u8>),
    Length(u64),
    Sync,
}

/// The file's writer, shared by the database (which gives it steps) and the store (which
/// finishes it when the server stops).
pub(super) type FileWriter = Arc<Writer<Step>>;

/// The bytes of the database, and the writer that repeats each change in the file.
#[derive(Debug)]
pub(super) struct InFront {
    bytes: Bytes,
    writer: FileWriter,
}

/// The database's file as it is now: at any moment what a crash then would leave on the disk.
pub(super) type Bytes = Arc<RwLock<Vec<u8>>>;

impl InFront {
    /// The bytes, shared, for a copy of them while the database goes on.
    pub(super) fn bytes(&self) -> Bytes {
        Arc::clone(&self.bytes)
    }

    /// The database kept in `file`, which the console calls `name`.
    pub(super) fn of(file: impl StorageBackend, name: String) -> io::Result<(Self, FileWriter)> {
        let length = usize::try_from(file.len()?).map_err(io::Error::other)?;
        let bytes = file.read(0, length)?;
        let writer = Arc::new(Writer::start(name, Behind(file))?);
        let front = Self {
            bytes: Arc::new(RwLock::new(bytes)),
            writer: Arc::clone(&writer),
        };
        Ok((front, writer))
    }
}

/// The bytes `offset..offset + length` of a storage of `size` bytes.
fn range(offset: u64, length: usize, size: usize) -> io::Result<std::ops::Range<usize>> {
    usize::try_from(offset)
        .ok()
        .and_then(|start| Some(start..start.checked_add(length)?))
        .filter(|range| range.end <= size)
        .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "past the end of the file"))
}

impl StorageBackend for InFront {
    fn len(&self) -> io::Result<u64> {
        let bytes = self.bytes.read().unwrap_or_else(|e| e.into_inner());
        Ok(bytes.len() as u64)
    }

    fn read(&self, offset: u64, length: usize) -> io::Result<Vec<u8>> {
        let bytes = self.bytes.read().unwrap_or_else(|e| e.into_inner());
        Ok(bytes[range(offset, length, bytes.len())?].to_vec())
    }

    // Each step is given while the bytes are held, so the file's steps keep their order.
    fn set_len(&self, length: u64) -> io::Result<()> {
        let mut bytes = self.bytes.write().unwrap_or_else(|e| e.into_inner());
        bytes.resize(usize::try_from(length).map_err(io::Error::other)?, 0);
        self.writer.give(Step::Length(length));
        Ok(())
    }

    fn sync_data(&self, _eventual: bool) -> io::Result<()> {
        let _bytes = self.bytes.write().unwrap_or_else(|e| e.into_inner());
        self.writer.give(Step::Sync);
        Ok(())
    }

    fn write(&self, offset: u64, data: &[u8]) -> io::Result<()> {
        let mut bytes = self.bytes.write().unwrap_or_else(|e| e.into_inner());
        let place = range(offset, data.len(), bytes.len())?;
        bytes[place].copy_from_slice(data);
        self.writer.give(Step::Write(offset, data.to_vec()));
        Ok(())
    }
}

/// The writer's side: the file itself.
struct Behind<F>(F);

impl<F: StorageBackend> Target for Behind<F> {
    type Job = Step;

    fn write(&mut self, steps: &mut VecDeque<Step>) -> Result<(), String> {
        while let Some(step) = steps.front() {
            match step {
                Step::Write(offset, data) => self.0.write(*offset, data),
                Step::Length(length) => self.0.set_len(*length),
                Step::Sync => self.0.sync_data(false),
            }
            .map_err(|error| error.to_string())?;
            steps.pop_front();
        }
        Ok(())
    }
}

/// A disk for the tests, which stops answering while [`TestDisk::stall`]'s guard is held.
#[cfg(test)]
#[derive(Clone, Debug, Default)]
pub(crate) struct TestDisk {
    file: Arc<redb::backends::InMemoryBackend>,
    gate: Arc<std::sync::Mutex<()>>,
}

#[cfg(test)]
impl TestDisk {
    pub(crate) fn stall(&self) -> std::sync::MutexGuard<'_, ()> {
        self.gate.lock().unwrap()
    }

    /// Waits while the disk does not answer.
    fn answers(&self) {
        drop(self.gate.lock().unwrap());
    }

    /// The file as it is on the disk now: what a server started after a crash finds.
    pub(crate) fn as_after_a_crash(&self) -> Self {
        let copy = Self::default();
        let length = self.file.len().unwrap();
        let bytes = self.file.read(0, usize::try_from(length).unwrap()).unwrap();
        copy.file.set_len(length).unwrap();
        copy.file.write(0, &bytes).unwrap();
        copy
    }
}

#[cfg(test)]
impl StorageBackend for TestDisk {
    fn len(&self) -> io::Result<u64> {
        self.file.len()
    }

    fn read(&self, offset: u64, length: usize) -> io::Result<Vec<u8>> {
        self.answers();
        self.file.read(offset, length)
    }

    fn set_len(&self, length: u64) -> io::Result<()> {
        self.answers();
        self.file.set_len(length)
    }

    fn sync_data(&self, eventual: bool) -> io::Result<()> {
        self.answers();
        self.file.sync_data(eventual)
    }

    fn write(&self, offset: u64, data: &[u8]) -> io::Result<()> {
        self.answers();
        self.file.write(offset, data)
    }
}
