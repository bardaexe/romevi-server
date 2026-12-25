// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A seat's files stream (`FILES`): `BLOB`, `UI`, `ASSETS` and `ASSET` requests; and a
//! launcher's asset stream (`ASSETFILES`), which fetches the assets before its game starts.
use crate::{
    app::{Hub, Requester},
    net::connection::{Link, keep_gap, refusal},
    resources::service::{AssetPace, AssetRules},
};
use romevi_session::{Duplex, Error, VERSION, Wire};
use std::{
    sync::{Arc, atomic::Ordering},
    time::Instant,
};

/// A connection's files stream (or its asset files stream), open while this is kept.
pub(crate) struct FilesOpen<'a>(pub(crate) &'a std::sync::atomic::AtomicBool);

impl Drop for FilesOpen<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// The word after the version that asks for the asset files stream: a second files stream of
/// the seat, for `ASSETS` and `ASSET` only, so a long download never holds up its pages.
pub(crate) const ASSETS_STREAM: &str = "assets";

/// One answer on a files stream.
pub(crate) enum FilesAnswer {
    /// A line.
    Line(String),
    /// `DATA` and a piece of a file.
    Piece(Arc<Vec<u8>>, std::ops::Range<usize>),
}

impl Hub {
    /// `FILES <version>`: the files stream of the seat its connection holds, one a connection
    /// at a time, sent after every other stream. `FILES <version> assets`: its asset files
    /// stream, one more, for `ASSETS` and `ASSET` only.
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
        let assets_only = match (fields.next(), fields.next()) {
            (None, None) => false,
            (Some(ASSETS_STREAM), None) => true,
            _ => return wire.write("ERROR bad-frame"),
        };
        let Some((id, connection)) = link.seat() else {
            return wire.write("ERROR key");
        };
        let asking = Requester { id, connection };
        if let Err(error) = self.acts_for(&asking) {
            return wire.write(&refusal(&error));
        }
        let open = if assets_only {
            &link.asset_files
        } else {
            &link.files
        };
        if open.swap(true, Ordering::AcqRel) {
            return wire.write("ERROR bad-frame");
        }
        let _open = FilesOpen(open);
        if !assets_only {
            self.loads_files(id);
        }
        wire.set_priority(romevi_session::files::PRIORITY);
        wire.write("FILES")?;
        let mut last = Instant::now();
        let mut pace = AssetPace::default();
        loop {
            let frame = wire.read_next()?;
            keep_gap(&mut last);
            let asset = frame.starts_with("ASSET");
            let answer = if assets_only && !asset {
                Err(Error::BadFrame)
            } else {
                self.files_request(&asking, &frame)
            };
            match answer {
                Ok(FilesAnswer::Line(line)) => wire.write(&line)?,
                Ok(FilesAnswer::Piece(file, range)) => {
                    if asset {
                        self.pace_asset(&mut pace, range.len());
                    }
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
            Some("ASSETS" | "ASSET") => {
                self.acts_for(asking)?;
                self.asset_request(frame)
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
        let end = file.len().min(offset + romevi_session::nui::BLOB_CHUNK);
        Ok((file, offset..end))
    }
}

impl Hub {
    /// `ASSETS` (the asset index's size and hash) or `ASSET <hash> <offset>` (a piece of the
    /// index or of a streamed file, read from disk).
    pub(crate) fn asset_request(&self, frame: &str) -> Result<FilesAnswer, Error> {
        let published = self.streamed.read().map_err(|_| Error::Resource)?.clone();
        let mut fields = frame.split_whitespace();
        match (fields.next(), fields.next(), fields.next(), fields.next()) {
            (Some("ASSETS"), None, None, None) => Ok(FilesAnswer::Line(published.frame())),
            (Some("ASSET"), Some(hash), Some(offset), None) => {
                romevi_session::resource::validate_hash(hash)?;
                let offset: u64 = offset.parse().map_err(|_| Error::BadFrame)?;
                let piece = published.piece(hash, offset)?;
                let length = piece.len();
                Ok(FilesAnswer::Piece(Arc::new(piece), 0..length))
            }
            _ => Err(Error::BadFrame),
        }
    }

    /// Wait as the owner's download rates say before sending `bytes` of an asset: this
    /// connection's (`assets_download_kib_player`) and every connection's together
    /// (`assets_download_kib_total`).
    pub(crate) fn pace_asset(&self, pace: &mut AssetPace, bytes: usize) {
        let rules = self
            .convars
            .read()
            .map(|convars| AssetRules::from_convars(&convars))
            .unwrap_or_default();
        let now = Instant::now();
        pace.set_rate(rules.rate_player);
        let mine = pace.take(bytes as u64, now);
        let everyone = self
            .asset_pace
            .lock()
            .map_or(std::time::Duration::ZERO, |mut total| {
                total.set_rate(rules.rate_total);
                total.take(bytes as u64, now)
            });
        let wait = mine.max(everyone);
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
    }

    /// `ASSETFILES <version> <lease>`: a launcher fetching the assets before its game starts,
    /// with the lease it opened (`LAUNCHER`). Only `ASSETS` and `ASSET`, one at a time, sent after
    /// every other stream.
    pub(crate) fn serve_asset_files<S: Duplex>(
        &self,
        mut wire: Wire<S>,
        hello: &str,
    ) -> Result<(), Error> {
        let mut fields = hello.split_whitespace().skip(1);
        if fields.next() != Some(VERSION) {
            return wire.write("ERROR version");
        }
        let (Some(lease), None) = (fields.next(), fields.next()) else {
            return wire.write("ERROR bad-frame");
        };
        if !self.launchers.live(lease) {
            return wire.write("ERROR launcher");
        }
        wire.set_priority(romevi_session::files::PRIORITY);
        wire.write("ASSETFILES")?;
        let mut last = Instant::now();
        let mut pace = AssetPace::default();
        loop {
            let frame = wire.read_next()?;
            keep_gap(&mut last);
            if !self.launchers.live(lease) {
                return wire.write("ERROR launcher");
            }
            match self.asset_request(&frame) {
                Ok(FilesAnswer::Line(line)) => wire.write(&line)?,
                Ok(FilesAnswer::Piece(file, range)) => {
                    self.pace_asset(&mut pace, range.len());
                    wire.write_with_bytes(&format!("DATA {}", range.len()), &file[range])?;
                }
                Err(error @ Error::Io(_)) => return Err(error),
                Err(error) => wire.write(&refusal(&error))?,
            }
        }
    }
}
