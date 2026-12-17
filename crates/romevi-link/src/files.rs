// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Opening the files stream on a game's connection ([`romevi_session::files`]).

use crate::{Stream, error::transport};
use romevi_session::files::PRIORITY;
use romevi_session::{CONNECT_TIMEOUT, Error, Files, Wire};
use std::time::Instant;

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

    /// A new stream on the connection, asking for the seat's asset files (`FILES <version>
    /// assets`), beside its pages' files stream.
    pub fn open_assets(&self) -> Result<Files<Stream>, Error> {
        let stream = self
            .0
            .open_bi(Some(Instant::now() + CONNECT_TIMEOUT))
            .map_err(transport)?;
        stream.set_priority(PRIORITY);
        Files::over_assets(Wire::over(Stream::from(stream))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory;
    use romevi_session::VERSION;
    use romevi_session::nui;
    use romevi_session::resource::hash;

    #[test]
    fn a_files_stream_asks_for_a_page_and_its_pieces() {
        let (ours, theirs) = memory::pipe();
        let bytes: Vec<u8> = (0..=255u8).cycle().take(nui::BLOB_CHUNK + 10).collect();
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
            for offset in [0, nui::BLOB_CHUNK] {
                assert_eq!(
                    wire.read().unwrap(),
                    format!("BLOB {} {offset}", hash(&sent))
                );
                let end = sent.len().min(offset + nui::BLOB_CHUNK);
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
            files.blob_chunk(&name, nui::MAX_FILE + 1, 0),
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
            format!("UI {} {index}", nui::MAX_INDEX + 1),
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
            wire.write(&format!("UI {} {index}", nui::MAX_INDEX))
                .unwrap();
        });
        let mut files = Files::over(Wire::over(ours).unwrap()).unwrap();
        for _ in 0..count {
            assert!(matches!(files.ui("Bad Name"), Err(Error::BadFrame)));
            assert!(matches!(files.ui("hud"), Err(Error::BadFrame)));
        }
        let entry = files.ui("hud").unwrap().unwrap();
        assert_eq!(entry.size, nui::MAX_INDEX);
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
