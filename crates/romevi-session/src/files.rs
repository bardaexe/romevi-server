// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The files stream: the files of the resources' pages (`UI`, `BLOB`) on a stream of their own
//! beside the control and push streams of the same connection. Its bytes are sent after theirs
//! (a lower send priority, [`PRIORITY`], on both ends), so a large page never holds up a
//! request's answer, a push or the players' state.
//!
//! The same stream carries the running resources' assets ([`crate::assets`]): `ASSETS` names
//! the asset index, and `ASSET <hash> <offset>` gives a piece of it or of any file it lists.
use crate::{
    Duplex, Error, VERSION, Wire,
    assets::limits::{ASSET_CHUNK, MAX_ASSET_FILE, MAX_ASSET_INDEX},
    nui, parse_field,
    resource::{hash, validate_hash, validate_name},
};

/// The send priority of a files stream, on both ends: below the control and push streams (0),
/// so their bytes always go first.
pub const PRIORITY: i32 = -1;

/// A files stream: `UI` and `BLOB`, request and answer, one at a time.
pub struct Files<S> {
    wire: Wire<S>,
}

impl<S: Duplex> Files<S> {
    /// Ask for the files stream on `wire` (`FILES <version>`: the seat is the one its connection
    /// holds), answered `FILES`, or the `ERROR` that refuses it.
    pub fn over(wire: Wire<S>) -> Result<Self, Error> {
        Self::open(wire, &format!("FILES {VERSION}"))
    }

    /// Ask for the seat's asset files stream on `wire` (`FILES <version> assets`): a second
    /// files stream, for [`Files::assets`] and [`Files::asset_chunk`] only.
    pub fn over_assets(wire: Wire<S>) -> Result<Self, Error> {
        Self::open(wire, &format!("FILES {VERSION} assets"))
    }

    fn open(mut wire: Wire<S>, hello: &str) -> Result<Self, Error> {
        wire.write(hello)?;
        match wire.read()?.as_str() {
            "FILES" => Ok(Self { wire }),
            reply => Err(reply
                .strip_prefix("ERROR ")
                .map_or(Error::BadFrame, Error::from_code)),
        }
    }

    /// The index of `name`'s page, when it has one (`UI`).
    pub fn ui(&mut self, name: &str) -> Result<Option<nui::UiEntry>, Error> {
        validate_name(name)?;
        self.wire.write(&format!("UI {name}"))?;
        let frame = self.wire.read()?;
        let mut fields = frame.split_whitespace();
        match fields.next() {
            Some("UI") => {}
            Some("ERROR") => return Err(fields.next().map_or(Error::BadFrame, Error::from_code)),
            _ => return Err(Error::BadFrame),
        }
        let size: usize = parse_field(fields.next())?;
        let hash = fields.next().ok_or(Error::BadFrame)?;
        if fields.next().is_some() {
            return Err(Error::BadFrame);
        }
        // `UI 0 -`: the resource has no page.
        if size == 0 && hash == "-" {
            return Ok(None);
        }
        validate_hash(hash)?;
        if !(1..=nui::MAX_INDEX).contains(&size) {
            return Err(Error::BadFrame);
        }
        Ok(Some(nui::UiEntry {
            size,
            hash: hash.to_owned(),
        }))
    }

    /// The next piece of the blob called `hash`, of `size` bytes, from `offset` (`BLOB`).
    /// At most [`nui::BLOB_CHUNK`] bytes come back, and never none before the end.
    pub fn blob_chunk(&mut self, hash: &str, size: usize, offset: usize) -> Result<Vec<u8>, Error> {
        validate_hash(hash)?;
        if size > nui::MAX_FILE || offset >= size {
            return Err(Error::BadFrame);
        }
        self.wire.write(&format!("BLOB {hash} {offset}"))?;
        let chunk = self.wire.read_data()?;
        if chunk.is_empty() || chunk.len() > nui::BLOB_CHUNK || chunk.len() > size - offset {
            return Err(Error::BadFrame);
        }
        Ok(chunk)
    }

    /// The asset index of every running resource, when one streams any (`ASSETS`): its size
    /// and hash, fetched with [`Self::asset_chunk`].
    pub fn assets(&mut self) -> Result<Option<nui::UiEntry>, Error> {
        self.wire.write("ASSETS")?;
        let frame = self.wire.read()?;
        parse_assets(&frame)
    }

    /// The next piece of the asset (or asset index) called `hash`, of `size` bytes, from
    /// `offset` (`ASSET`). At most [`ASSET_CHUNK`] bytes come back, and never none before the
    /// end.
    pub fn asset_chunk(&mut self, hash: &str, size: u64, offset: u64) -> Result<Vec<u8>, Error> {
        validate_hash(hash)?;
        if size > MAX_ASSET_FILE || offset >= size {
            return Err(Error::BadFrame);
        }
        self.wire.write(&format!("ASSET {hash} {offset}"))?;
        let chunk = self.wire.read_data()?;
        if chunk.is_empty() || chunk.len() > ASSET_CHUNK || chunk.len() as u64 > size - offset {
            return Err(Error::BadFrame);
        }
        Ok(chunk)
    }

    /// The whole blob called `hash`, checked against its hash.
    pub fn blob(&mut self, hash_: &str, size: usize) -> Result<Vec<u8>, Error> {
        let mut bytes = Vec::with_capacity(size);
        while bytes.len() < size {
            let chunk = self.blob_chunk(hash_, size, bytes.len())?;
            bytes.extend_from_slice(&chunk);
        }
        if hash(&bytes) != hash_ {
            return Err(Error::BadFrame);
        }
        Ok(bytes)
    }
}

/// Read an `ASSETS` answer: `ASSETS <size> <hash>`, or `ASSETS 0 -` when nothing is streamed.
pub fn parse_assets(frame: &str) -> Result<Option<nui::UiEntry>, Error> {
    let mut fields = frame.split_whitespace();
    match fields.next() {
        Some("ASSETS") => {}
        Some("ERROR") => return Err(fields.next().map_or(Error::BadFrame, Error::from_code)),
        _ => return Err(Error::BadFrame),
    }
    let size: usize = parse_field(fields.next())?;
    let hash = fields.next().ok_or(Error::BadFrame)?;
    if fields.next().is_some() {
        return Err(Error::BadFrame);
    }
    if size == 0 && hash == "-" {
        return Ok(None);
    }
    validate_hash(hash)?;
    if !(1..=MAX_ASSET_INDEX).contains(&size) {
        return Err(Error::BadFrame);
    }
    Ok(Some(nui::UiEntry {
        size,
        hash: hash.to_owned(),
    }))
}
