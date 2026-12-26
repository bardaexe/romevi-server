// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which codec a recording's file is in: Opus for a voice recording; for a screen recording what
//! its file's first boxes name (`romevi_session::mp4::codec`), H.264 or Motion JPEG. Only the
//! file's head is read: `ftyp` and `moov`, each at most a part.

use romevi_session::mp4::{self, HEAD, head};
use romevi_session::record::PART_MAX;
use std::fs;
use std::io::Read;
use std::path::Path;

/// The type of the box that holds the track.
const MOOV: [u8; 4] = *b"moov";
/// The boxes a recording's first part is: `ftyp`, then `moov`.
const HEADER_BOXES: usize = 2;

/// A recording's codec, as the script API names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Codec {
    /// Opus: a voice recording.
    Opus,
    /// H.264: a screen recording made with Windows' encoder.
    H264,
    /// Motion JPEG: a screen recording made without an H.264 encoder.
    Mjpeg,
}

impl Codec {
    /// The word the script API gives for it.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Codec::Opus => "opus",
            Codec::H264 => "h264",
            Codec::Mjpeg => "mjpeg",
        }
    }

    /// The codec of a screen recording's track.
    pub(crate) fn of_screen(codec: mp4::Codec) -> Self {
        match codec {
            mp4::Codec::H264 => Codec::H264,
            mp4::Codec::Jpeg => Codec::Mjpeg,
        }
    }
}

/// The codec of the screen recording at `path`, when its head names one.
pub(super) fn screen_codec(path: &Path) -> Option<Codec> {
    let file = fs::File::open(path).ok()?;
    let header = header(file).ok()??;
    mp4::codec(&header).map(Codec::of_screen)
}

/// The first boxes of `file` up to its `moov`: none when they are not whole or too large.
fn header(mut file: impl Read) -> std::io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    for _ in 0..HEADER_BOXES {
        let mut box_head = [0u8; HEAD];
        file.read_exact(&mut box_head)?;
        let Some((kind, size)) = head(&box_head) else {
            return Ok(None);
        };
        if bytes.len() + size > PART_MAX {
            return Ok(None);
        }
        let start = bytes.len();
        bytes.extend_from_slice(&box_head);
        bytes.resize(start + size, 0);
        file.read_exact(&mut bytes[start + HEAD..])?;
        if kind == MOOV {
            return Ok(Some(bytes));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::mp4::{Sample, Writer};

    #[test]
    fn the_codec_is_read_from_the_files_head() {
        let mut writer = Writer::jpeg(320, 180);
        let picture = vec![0xFF, 0xD8, 9, 0xFF, 0xD9];
        writer
            .push(Sample {
                stream: picture,
                at: 0,
            })
            .unwrap();
        let file = writer.finish(3000).concat();
        let read = header(std::io::Cursor::new(&file)).unwrap().unwrap();
        assert_eq!(mp4::codec(&read).map(Codec::of_screen), Some(Codec::Mjpeg));
        assert!(header(std::io::Cursor::new(&file[..20])).is_err(), "cut");
        assert_eq!(header(std::io::Cursor::new(vec![0u8; 16])).unwrap(), None);
        assert_eq!(Codec::Opus.word(), "opus");
    }
}
