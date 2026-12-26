// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How long a screen recording's file is: where its last whole fragment ends
//! (`romevi_session::mp4`), read from the file's end, however long it is.

use romevi_session::mp4::file_end;
use romevi_session::record::PART_MAX;
use romevi_session::screen::TIMESCALE;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The bytes read from the end: the last whole fragment and one cut off after it, each at most a
/// part.
const TAIL: u64 = 2 * PART_MAX as u64;

/// The seconds the screen recording at `path` lasts, up to its last whole fragment.
pub(super) fn screen_seconds(path: &Path) -> f64 {
    let ticks = fs::File::open(path)
        .ok()
        .and_then(|file| last_end(file).ok())
        .flatten();
    ticks.map_or(0.0, |ticks| ticks as f64 / f64::from(TIMESCALE))
}

/// Where the last whole fragment in `file` ends, in ticks.
fn last_end(mut file: impl Read + Seek) -> std::io::Result<Option<u64>> {
    let length = file.seek(SeekFrom::End(0))?;
    file.seek(SeekFrom::Start(length.saturating_sub(TAIL)))?;
    let mut tail = Vec::new();
    file.take(TAIL).read_to_end(&mut tail)?;
    Ok(file_end(&tail))
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::mp4::{Sample, Writer};

    /// A key frame with its parameter sets, or another frame.
    fn unit(key: bool) -> Vec<u8> {
        if key {
            vec![
                0, 0, 1, 0x67, 66, 0, 30, 1, 0, 0, 1, 0x68, 0xCE, 0, 0, 1, 0x65, 9, 9,
            ]
        } else {
            vec![0, 0, 1, 0x41, 9, 9]
        }
    }

    #[test]
    fn a_files_length_is_where_its_last_whole_fragment_ends() {
        let mut writer = Writer::h264(320, 180);
        for frame in 0..45u64 {
            let sample = Sample {
                stream: unit(frame % 30 == 0),
                at: frame * 6000,
            };
            writer.push(sample).unwrap();
        }
        let file: Vec<u8> = writer.finish(6000).concat();
        let end = last_end(std::io::Cursor::new(file.clone())).unwrap();
        assert_eq!(end, Some(45 * 6000));
        // A file cut in its last fragment ends where the one before did.
        let cut = file[..file.len() - 3].to_vec();
        assert_eq!(
            last_end(std::io::Cursor::new(cut)).unwrap(),
            Some(30 * 6000)
        );
        assert_eq!(last_end(std::io::Cursor::new(Vec::new())).unwrap(), None);
        // Read from the middle on, the last fragment is still found.
        assert_eq!(file_end(&file[file.len() / 2..]), Some(45 * 6000));
        // Bytes that only look like a fragment's start are passed over.
        let mut odd = b"\0\0\0\x10moofxxxxmoof".to_vec();
        odd.extend_from_slice(&file);
        assert_eq!(file_end(&odd), Some(45 * 6000));
    }
}
