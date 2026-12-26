// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How long a screen recording's file is: where its last whole fragment ends
//! (`romevi_session::mp4`). The boxes' heads are walked and only the fragments' `moof`s read.

use romevi_session::mp4::{HEAD, fragment_end, head};
use romevi_session::record::PART_MAX;
use romevi_session::screen::TIMESCALE;
use std::fs;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

/// The types of a fragment's two boxes.
const MOOF: [u8; 4] = *b"moof";
const MDAT: [u8; 4] = *b"mdat";

/// The seconds the screen recording at `path` lasts, up to its last whole fragment.
pub(super) fn screen_seconds(path: &Path) -> f64 {
    let ticks = fs::File::open(path)
        .ok()
        .and_then(|file| last_end(BufReader::new(file)).ok())
        .flatten();
    ticks.map_or(0.0, |ticks| ticks as f64 / f64::from(TIMESCALE))
}

/// Where the last whole fragment in `file` ends, in ticks: a `moof` counts once its `mdat` is
/// whole.
fn last_end(mut file: impl Read + Seek) -> std::io::Result<Option<u64>> {
    let length = file.seek(SeekFrom::End(0))?;
    file.seek(SeekFrom::Start(0))?;
    let (mut at, mut last, mut fragment) = (0u64, None, None);
    let mut bytes = [0u8; HEAD];
    while at + HEAD as u64 <= length {
        file.read_exact(&mut bytes)?;
        let Some((kind, size)) = head(&bytes) else {
            break;
        };
        let end = at + size as u64;
        if end > length {
            break;
        }
        if kind == MOOF && size <= PART_MAX {
            let mut moof = bytes.to_vec();
            moof.resize(size, 0);
            file.read_exact(&mut moof[HEAD..])?;
            fragment = fragment_end(&moof);
        } else if kind == MDAT {
            last = fragment.take().or(last);
        }
        file.seek(SeekFrom::Start(end))?;
        at = end;
    }
    Ok(last)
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
    }
}
