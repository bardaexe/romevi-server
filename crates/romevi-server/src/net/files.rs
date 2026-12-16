// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A seat's files stream (`FILES`): `BLOB` and `UI` requests.
use crate::{
    app::{Hub, Requester},
    net::connection::{Link, keep_gap, refusal},
};
use romevi_session::{Duplex, Error, VERSION, Wire};
use std::{
    sync::{Arc, atomic::Ordering},
    time::Instant,
};

/// A connection's files stream, open while this is kept.
pub(crate) struct FilesOpen<'a>(&'a Link);

impl Drop for FilesOpen<'_> {
    fn drop(&mut self) {
        self.0.files.store(false, Ordering::Release);
    }
}

/// One answer on a files stream.
pub(crate) enum FilesAnswer {
    /// A line.
    Line(String),
    /// `DATA` and a piece of a file.
    Piece(Arc<Vec<u8>>, std::ops::Range<usize>),
}

impl Hub {
    /// `FILES <version>`: the files stream of the seat its connection holds, one a connection
    /// at a time, sent after every other stream.
    pub(crate) fn serve_files<S: Duplex>(
        &self,
        mut wire: Wire<S>,
        hello: &str,
        link: &Link,
    ) -> Result<(), Error> {
        let mut fields = hello.split_whitespace().skip(1);
        if fields.next() != Some(VERSION) {
            return wire.write("ERROR version");
        }
        if fields.next().is_some() {
            return wire.write("ERROR bad-frame");
        }
        let Some((id, connection)) = link.seat() else {
            return wire.write("ERROR key");
        };
        let asking = Requester { id, connection };
        if let Err(error) = self.acts_for(&asking) {
            return wire.write(&refusal(&error));
        }
        if link.files.swap(true, Ordering::AcqRel) {
            return wire.write("ERROR bad-frame");
        }
        let _open = FilesOpen(link);
        wire.set_priority(romevi_session::files::PRIORITY);
        wire.write("FILES")?;
        let mut last = Instant::now();
        loop {
            let frame = wire.read_next()?;
            keep_gap(&mut last);
            match self.files_request(&asking, &frame) {
                Ok(FilesAnswer::Line(line)) => wire.write(&line)?,
                Ok(FilesAnswer::Piece(file, range)) => {
                    wire.write_with_bytes(&format!("DATA {}", range.len()), &file[range])?;
                }
                Err(error @ Error::Io(_)) => return Err(error),
                // The seat is no longer this connection's: nothing more for it here.
                Err(error @ (Error::Key | Error::Launcher)) => {
                    return wire.write(&refusal(&error));
                }
                Err(error) => wire.write(&refusal(&error))?,
            }
        }
    }

    /// One request of a files stream.
    pub(crate) fn files_request(
        &self,
        asking: &Requester,
        frame: &str,
    ) -> Result<FilesAnswer, Error> {
        match frame.split_whitespace().next() {
            Some("BLOB") => {
                self.acts_for(asking)?;
                let (file, range) = self.blob(frame)?;
                Ok(FilesAnswer::Piece(file, range))
            }
            Some("UI") => {
                self.acts_for(asking)?;
                let service = self.resources.get().ok_or(Error::Resource)?;
                Ok(FilesAnswer::Line(service.frame(
                    asking.id,
                    asking.connection,
                    frame,
                )?))
            }
            _ => Err(Error::BadFrame),
        }
    }

    /// `BLOB <hash> <offset>`: the running page file with that hash, and the piece of it from
    /// `offset` (at most `BLOB_CHUNK` bytes).
    pub(crate) fn blob(
        &self,
        frame: &str,
    ) -> Result<(Arc<Vec<u8>>, std::ops::Range<usize>), Error> {
        let mut fields = frame.split_whitespace().skip(1);
        let hash = fields.next().ok_or(Error::BadFrame)?;
        let offset: usize = fields
            .next()
            .and_then(|field| field.parse().ok())
            .ok_or(Error::BadFrame)?;
        romevi_session::resource::validate_hash(hash)?;
        if fields.next().is_some() {
            return Err(Error::BadFrame);
        }
        let file = self
            .blobs
            .read()
            .map_err(|_| Error::Resource)?
            .get(hash)
            .cloned()
            .ok_or(Error::Resource)?;
        if offset > file.len() {
            return Err(Error::BadFrame);
        }
        let end = file
            .len()
            .min(offset + romevi_session::resource::ui::BLOB_CHUNK);
        Ok((file, offset..end))
    }
}
