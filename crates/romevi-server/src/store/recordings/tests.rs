// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Recordings on a real folder: names, the `.part` file and its rename, counts, range reads.

use super::{Codec, Format, Shelf, valid_name};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(1);

/// A shelf in a folder of its own, removed afterwards.
struct Base(PathBuf);

impl Base {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "romevi-recordings-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        Self(root)
    }

    fn shelf(&self) -> Shelf {
        Shelf::new(self.0.clone())
    }
}

impl Drop for Base {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An Ogg page of 10 bytes of body whose granule says `samples`.
fn page(samples: u64) -> Vec<u8> {
    let mut bytes = b"OggS".to_vec();
    bytes.resize(26, 0);
    bytes[6..14].copy_from_slice(&samples.to_le_bytes());
    bytes.push(1);
    bytes.push(10);
    bytes.extend_from_slice(&[7; 10]);
    bytes
}

#[test]
fn a_recording_is_written_as_a_part_and_renamed_at_its_end() {
    let base = Base::new();
    let shelf = base.shelf();
    let mut writer = shelf.begin("voicemail", "hello", Format::Voice).unwrap();
    assert_eq!(writer.name(), "hello.ogg");
    writer.append(&page(48_000)).unwrap();
    writer.append(&page(96_000)).unwrap();
    assert!(
        shelf.list("voicemail").unwrap().is_empty(),
        "not while under way"
    );
    assert_eq!(shelf.used()["voicemail"], 2 * page(0).len() as u64);
    assert!(
        shelf.begin("voicemail", "hello", Format::Voice).is_err(),
        "taken"
    );
    assert!(writer.finish());
    let listed = shelf.list("voicemail").unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (listed[0].name.as_str(), listed[0].format),
        ("hello.ogg", Format::Voice)
    );
    assert_eq!(listed[0].seconds, 2.0);
    assert_eq!(listed[0].codec, Some(Codec::Opus));
    assert_eq!(shelf.used().values().sum::<u64>(), listed[0].bytes);
    assert!(
        shelf.begin("voicemail", "hello", Format::Voice).is_err(),
        "a recording of that name"
    );
}

#[test]
fn a_range_is_read_and_a_recording_deleted() {
    let base = Base::new();
    let shelf = base.shelf();
    let mut writer = shelf.begin("voicemail", "a", Format::Voice).unwrap();
    writer.append(b"0123456789").unwrap();
    assert!(writer.finish());
    assert_eq!(shelf.read("voicemail", "a.ogg", 3, 4).unwrap(), b"3456");
    assert_eq!(shelf.read("voicemail", "a.ogg", 8, 100).unwrap(), b"89");
    assert!(shelf.read("voicemail", "a.ogg", 50, 4).unwrap().is_empty());
    assert!(shelf.delete("voicemail", "a.ogg").unwrap());
    assert!(!shelf.delete("voicemail", "a.ogg").unwrap());
    assert!(shelf.info("voicemail", "a.ogg").unwrap().is_none());
}

#[test]
fn an_empty_recording_leaves_nothing_and_one_never_started_goes() {
    let base = Base::new();
    let shelf = base.shelf();
    let writer = shelf.begin("voicemail", "empty", Format::Voice).unwrap();
    assert!(!writer.finish());
    let writer = shelf.begin("voicemail", "never", Format::Voice).unwrap();
    writer.discard();
    assert_eq!(shelf.used()["voicemail"], 0);
}

#[test]
fn recordings_left_under_way_are_renamed_in_at_the_next_start() {
    let base = Base::new();
    let shelf = base.shelf();
    let mut writer = shelf.begin("voicemail", "cut", Format::Voice).unwrap();
    writer.append(&page(4_800)).unwrap();
    // The server stops here: the writer is never finished.
    drop(writer);
    assert_eq!(shelf.recover(), 1);
    assert_eq!(shelf.list("voicemail").unwrap()[0].name, "cut.ogg");
    assert_eq!(shelf.recover(), 0);
}

/// A screen recording's file in `codec`: its header, then a fragment of one picture.
fn screen_file(codec: romevi_session::mp4::Codec) -> Vec<u8> {
    use romevi_session::mp4::{Codec as Track, Sample, Writer};
    let (mut writer, stream) = match codec {
        Track::H264 => (
            Writer::h264(320, 180),
            vec![
                0, 0, 1, 0x67, 66, 0, 30, 1, 0, 0, 1, 0x68, 0xCE, 0, 0, 1, 0x65, 9,
            ],
        ),
        Track::Jpeg => (Writer::jpeg(320, 180), vec![0xFF, 0xD8, 9, 0xFF, 0xD9]),
    };
    writer.push(Sample { stream, at: 0 }).unwrap();
    writer.finish(romevi_session::screen::TIMESCALE).concat()
}

#[test]
fn a_screen_recordings_codec_is_read_from_its_file_also_after_a_recovery() {
    let base = Base::new();
    let shelf = base.shelf();
    let codecs = [
        ("h264", romevi_session::mp4::Codec::H264, Codec::H264),
        ("mjpeg", romevi_session::mp4::Codec::Jpeg, Codec::Mjpeg),
    ];
    for (name, track, _) in codecs {
        let mut writer = shelf.begin("replays", name, Format::Screen).unwrap();
        writer.append(&screen_file(track)).unwrap();
        if track == romevi_session::mp4::Codec::H264 {
            assert!(writer.finish());
        } else {
            drop(writer);
        }
    }
    assert_eq!(shelf.recover(), 1);
    let listed = shelf.list("replays").unwrap();
    let found: Vec<_> = listed
        .iter()
        .map(|info| (info.name.as_str(), info.codec))
        .collect();
    assert_eq!(
        found,
        [
            ("h264.mp4", Some(Codec::H264)),
            ("mjpeg.mp4", Some(Codec::Mjpeg))
        ]
    );
    assert!(listed.iter().all(|info| info.seconds == 1.0));
    let mut writer = shelf.begin("replays", "cut", Format::Screen).unwrap();
    writer.append(b"not a header").unwrap();
    assert!(writer.finish());
    assert_eq!(
        shelf.info("replays", "cut.mp4").unwrap().unwrap().codec,
        None
    );
}

#[test]
fn names_that_mean_something_else_are_refused() {
    for name in ["hello", "a-b_c", "X1"] {
        assert!(valid_name(name), "{name}");
    }
    for name in ["", "a.b", "../a", "a/b", "con", " a", &"a".repeat(65)] {
        assert!(!valid_name(name), "{name}");
    }
    let base = Base::new();
    let shelf = base.shelf();
    assert!(shelf.begin("voicemail", "../x", Format::Voice).is_err());
    assert!(shelf.begin("../x", "a", Format::Voice).is_err());
    assert!(shelf.read("voicemail", "a.txt", 0, 1).is_err());
    assert!(shelf.read("voicemail", "../a.ogg", 0, 1).is_err());
}

#[test]
fn a_files_length_is_read_once_and_again_when_it_is_another_file() {
    let base = Base::new();
    let shelf = base.shelf();
    let keep = |samples: &[u64]| {
        let mut writer = shelf.begin("voicemail", "hello", Format::Voice).unwrap();
        for samples in samples {
            writer.append(&page(*samples)).unwrap();
        }
        assert!(writer.finish());
    };
    let seconds = || {
        shelf
            .info("voicemail", "hello.ogg")
            .unwrap()
            .unwrap()
            .seconds
    };
    keep(&[48_000]);
    assert_eq!(seconds(), 1.0);
    // The same number of bytes that say something else: the first reading counts.
    std::fs::write(base.0.join("voicemail/hello.ogg"), page(96_000)).unwrap();
    assert_eq!(seconds(), 1.0);
    assert!(shelf.is_taken("voicemail", "hello", Format::Voice));
    assert!(shelf.delete("voicemail", "hello.ogg").unwrap());
    assert!(!shelf.is_taken("voicemail", "hello", Format::Voice));
    keep(&[96_000]);
    assert_eq!(seconds(), 2.0);
}
