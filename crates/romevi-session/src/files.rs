// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The files stream: the files of the resources' pages (`UI`, `BLOB`) on a stream of their own
//! beside the control and push streams of the same connection. Its bytes are sent after theirs
//! (a lower send priority, [`PRIORITY`], on both ends), so a large page never holds up a
//! request's answer, a push or the players' state.
use crate::{
    CONNECT_TIMEOUT, Duplex, Error, Stream, VERSION, Wire,
    error::transport,
    parse_field,
    resource::{hash, ui, validate_hash, validate_name},
};
use std::time::Instant;

/// The send priority of a files stream, on both ends: below the control and push streams (0),
/// so their bytes always go first.
pub const PRIORITY: i32 = -1;

/// A files stream: `UI` and `BLOB`, request and answer, one at a time.
pub struct Files<S> {
    wire: Wire<S>,
}

/// What opens a files stream on a game's connection, from any thread
/// ([`crate::Connection::files_link`]). It keeps the connection open while it is kept.
#[derive(Clone)]
pub struct FilesLink(pub(crate) romevi_quic::Connection);

impl FilesLink {
    /// A new stream on the connection, asking for the files of its seat's pages (`FILES`).
    pub fn open(&self) -> Result<Files<Stream>, Error> {
        let stream = self
            .0
            .open_bi(Some(Instant::now() + CONNECT_TIMEOUT))
            .map_err(transport)?;
        stream.set_priority(PRIORITY);
        Files::over(Wire::over(Stream::from(stream))?)
    }
}

impl<S: Duplex> Files<S> {
    /// Ask for the files stream on `wire` (`FILES <version>`: the seat is the one its connection
    /// holds), answered `FILES`, or the `ERROR` that refuses it.
    pub fn over(mut wire: Wire<S>) -> Result<Self, Error> {
        wire.write(&format!("FILES {VERSION}"))?;
        match wire.read()?.as_str() {
            "FILES" => Ok(Self { wire }),
            reply => Err(reply
                .strip_prefix("ERROR ")
                .map_or(Error::BadFrame, Error::from_code)),
        }
    }

    /// The index of `name`'s page, when it has one (`UI`).
    pub fn ui(&mut self, name: &str) -> Result<Option<ui::UiEntry>, Error> {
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
        if !(1..=ui::MAX_INDEX).contains(&size) {
            return Err(Error::BadFrame);
        }
        Ok(Some(ui::UiEntry {
            size,
            hash: hash.to_owned(),
        }))
    }

    /// The next piece of the blob called `hash`, of `size` bytes, from `offset` (`BLOB`).
    /// At most [`ui::BLOB_CHUNK`] bytes come back, and never none before the end.
    pub fn blob_chunk(&mut self, hash: &str, size: usize, offset: usize) -> Result<Vec<u8>, Error> {
        validate_hash(hash)?;
        if size > ui::MAX_FILE || offset >= size {
            return Err(Error::BadFrame);
        }
        self.wire.write(&format!("BLOB {hash} {offset}"))?;
        let chunk = self.wire.read_data()?;
        if chunk.is_empty() || chunk.len() > ui::BLOB_CHUNK || chunk.len() > size - offset {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory;

    #[test]
    fn a_files_stream_asks_for_a_page_and_its_pieces() {
        let (ours, theirs) = memory::pipe();
        let bytes: Vec<u8> = (0..=255u8).cycle().take(ui::BLOB_CHUNK + 10).collect();
        let name = hash(&bytes);
        let sent = bytes.clone();
        let side = std::thread::spawn(move || {
            let mut wire = Wire::over(theirs).unwrap();
            assert_eq!(wire.read().unwrap(), format!("FILES {VERSION}"));
            wire.write("FILES").unwrap();
            assert_eq!(wire.read().unwrap(), "UI plain");
            wire.write("UI 0 -").unwrap();
            assert_eq!(wire.read().unwrap(), "UI hud");
            wire.write(&format!("UI 10 {}", hash(b"index"))).unwrap();
            assert_eq!(wire.read().unwrap(), "UI gone");
            wire.write("ERROR resource").unwrap();
            for offset in [0, ui::BLOB_CHUNK] {
                assert_eq!(
                    wire.read().unwrap(),
                    format!("BLOB {} {offset}", hash(&sent))
                );
                let end = sent.len().min(offset + ui::BLOB_CHUNK);
                wire.write_with_bytes(&format!("DATA {}", end - offset), &sent[offset..end])
                    .unwrap();
            }
        });
        let mut files = Files::over(Wire::over(ours).unwrap()).unwrap();
        assert!(files.ui("plain").unwrap().is_none());
        let entry = files.ui("hud").unwrap().unwrap();
        assert_eq!((entry.size, entry.hash), (10, hash(b"index")));
        assert!(matches!(files.ui("gone"), Err(Error::Resource)));
        assert_eq!(files.blob(&name, bytes.len()).unwrap(), bytes);
        side.join().unwrap();
        // Nothing is asked that could not be answered.
        assert!(matches!(
            files.blob_chunk(&name, 10, 10),
            Err(Error::BadFrame)
        ));
        assert!(matches!(
            files.blob_chunk(&name, ui::MAX_FILE + 1, 0),
            Err(Error::BadFrame)
        ));
    }

    #[test]
    fn a_page_index_out_of_bounds_is_refused() {
        let (ours, theirs) = memory::pipe();
        let index = hash(b"index");
        let answers = [
            format!("UI 0 {index}"),
            "UI 5 -".to_string(),
            format!("UI {} {index}", ui::MAX_INDEX + 1),
            format!("UI 10 {index} extra"),
            "UI 10".to_string(),
            format!("UI x {index}"),
            format!("PAGE 10 {index}"),
            format!("UI 10 {}", index.to_uppercase()),
        ];
        let count = answers.len();
        let side = std::thread::spawn(move || {
            let mut wire = Wire::over(theirs).unwrap();
            assert_eq!(wire.read().unwrap(), format!("FILES {VERSION}"));
            wire.write("FILES").unwrap();
            for answer in answers {
                // A refused name was never sent: the next request is the good one.
                assert_eq!(wire.read().unwrap(), "UI hud");
                wire.write(&answer).unwrap();
            }
            assert_eq!(wire.read().unwrap(), "UI hud");
            wire.write(&format!("UI {} {index}", ui::MAX_INDEX))
                .unwrap();
        });
        let mut files = Files::over(Wire::over(ours).unwrap()).unwrap();
        for _ in 0..count {
            assert!(matches!(files.ui("Bad Name"), Err(Error::BadFrame)));
            assert!(matches!(files.ui("hud"), Err(Error::BadFrame)));
        }
        let entry = files.ui("hud").unwrap().unwrap();
        assert_eq!(entry.size, ui::MAX_INDEX);
        side.join().unwrap();
    }

    #[test]
    fn a_refused_files_stream_says_why() {
        let (ours, theirs) = memory::pipe();
        let side = std::thread::spawn(move || {
            let mut wire = Wire::over(theirs).unwrap();
            wire.read().unwrap();
            wire.write("ERROR key").unwrap();
        });
        assert!(matches!(
            Files::over(Wire::over(ours).unwrap()),
            Err(Error::Key)
        ));
        side.join().unwrap();
    }
}
