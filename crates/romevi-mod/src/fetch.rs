// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A version's package on the disk, begun or gone on with, and checked against its signed manifest.

use std::fs::File;
use std::io::{Read, Seek, Write};
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::feed::{Offer, Source, Why};
use crate::install::{Room, Step};
use crate::package::hex;

/// Room asked for before a download, in sizes of the package: itself, and what is in it (programs pack
/// to about 40 %).
const ROOM_FOR_PACKAGE: u64 = 4;
/// Bytes read at once.
const CHUNK: usize = 256 * 1024;

/// The whole package at `part`, as its manifest says. A part that turns out wrong at its end is begun
/// anew once: the disk may have lost some of it.
pub fn package(
    part: &Path,
    offer: &Offer,
    source: &dyn Source,
    room: Room,
    tell: &dyn Fn(Step),
) -> Result<(), Why> {
    let begun = std::fs::metadata(part).map_or(0, |known| known.len());
    let size = offer.release.package.size;
    let needed = size.saturating_mul(ROOM_FOR_PACKAGE).saturating_sub(begun);
    if room(part.parent().unwrap_or(part)).is_some_and(|free| free < needed) {
        return Err(Why::DiskFull);
    }
    let whole = go_on(part, begun, offer, source, tell)?
        || (begun > 0 && go_on(part, 0, offer, source, tell)?);
    whole
        .then_some(())
        .ok_or(Why::NotSigned("the package is not the one of its manifest"))
}

/// The part as far as it is there.
struct Part {
    file: File,
    hasher: Sha256,
    done: u64,
    chunk: Vec<u8>,
}

impl Part {
    /// The first `begun` bytes at `path`, read again for their hash. None when they are not there.
    fn open(path: &Path, begun: u64) -> std::io::Result<Option<Self>> {
        let mut options = File::options();
        options.create(true).read(true).write(true);
        let mut part = Self {
            file: options.truncate(begun == 0).open(path)?,
            hasher: Sha256::new(),
            done: 0,
            chunk: vec![0; CHUNK],
        };
        while part.done < begun {
            let read = part.file.read(&mut part.chunk)?;
            if read == 0 {
                return Ok(None);
            }
            part.hasher.update(&part.chunk[..read]);
            part.done += read as u64;
        }
        Ok(Some(part))
    }

    fn begin_anew(&mut self) -> std::io::Result<()> {
        self.file.set_len(0)?;
        self.file.rewind()?;
        (self.hasher, self.done) = (Sha256::new(), 0);
        Ok(())
    }

    /// Take what `stream` has next, never past `size`.
    fn take(&mut self, stream: &mut dyn Read, size: u64) -> Result<(), Why> {
        let rest = usize::try_from(size - self.done).unwrap_or(CHUNK);
        let chunk = &mut self.chunk[..rest.min(CHUNK)];
        let read = match stream.read(chunk) {
            Ok(0) | Err(_) => return Err(Why::Lost),
            Ok(read) => read,
        };
        self.file.write_all(&chunk[..read])?;
        self.hasher.update(&chunk[..read]);
        self.done += read as u64;
        Ok(())
    }
}

/// Load what is missing after the first `begun` bytes; whether the whole is as signed.
fn go_on(
    path: &Path,
    begun: u64,
    offer: &Offer,
    source: &dyn Source,
    tell: &dyn Fn(Step),
) -> Result<bool, Why> {
    let package = &offer.release.package;
    let size = package.size;
    if begun > size {
        return Ok(false);
    }
    let Some(mut part) = Part::open(path, begun)? else {
        return Ok(false);
    };
    if part.done < size {
        let (at, mut stream) = source.package(&offer.url, part.done)?;
        if at != part.done {
            if at != 0 {
                return Err(Why::Answer);
            }
            part.begin_anew()?;
        }
        while part.done < size {
            part.take(&mut *stream, size)?;
            let done = part.done;
            tell(Step::Downloading { done, size });
        }
    }
    Ok(hex(&part.hasher.finalize()).eq_ignore_ascii_case(&package.sha256))
}
