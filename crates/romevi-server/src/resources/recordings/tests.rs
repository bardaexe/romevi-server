// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The recordings under way, on a real folder, with the clock passed in.

use super::table::NOT_ANSWERED;
use super::*;
use crate::world::recordings as rules;
use romevi_session::mp4::Codec;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

static NEXT: AtomicU64 = AtomicU64::new(1);

/// A table on a folder of its own, removed afterwards.
struct Base(PathBuf, Table);

impl Base {
    fn new(settings: &[(&str, &str)]) -> Self {
        let root = std::env::temp_dir().join(format!(
            "romevi-recordings-live-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        let convars: BTreeMap<String, String> = settings
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        let table = Table::new(root.clone(), Arc::new(std::sync::RwLock::new(convars)));
        Self(root, table)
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

const VOICE: Of = Of::Voice;

#[test]
fn a_recording_keeps_every_part_and_ends_after_its_grace() {
    let mut base = Base::new(&[]);
    let table = &mut base.1;
    let start = Instant::now();
    assert_eq!(
        table.begin((1, 7, VOICE), "voicemail", "hi", start),
        Ok("hi.ogg".into())
    );
    assert_eq!(
        table.part(7, 1, &page(960), start),
        Kept::Yes,
        "the first part came before the word that it started"
    );
    assert_eq!(table.started(8, 1, start), None, "another player's");
    assert_eq!(table.started(7, 1, start).as_deref(), Some("voicemail"));
    assert_eq!(table.part(7, 1, &page(48_000), start), Kept::Yes);
    assert_eq!(table.part(8, 1, &page(48_000), start), Kept::Unknown);
    assert_eq!(
        table.progress("voicemail", 1),
        Some((2 * page(0).len() as u64, 1.0, None))
    );
    assert!(table.under_way("voicemail", "hi.ogg"));
    table.ended(7, 1, "player", start);
    // A last part on its way is still kept.
    assert_eq!(
        table.part(7, 1, &page(96_000), start + ENDING_GRACE / 2),
        Kept::Yes
    );
    assert!(table.due(start + ENDING_GRACE / 2).1.is_empty());
    let (stops, done) = table.due(start + ENDING_GRACE);
    assert!(stops.is_empty());
    let [
        Done::Ended {
            reason,
            file: Some(file),
            ..
        },
    ] = done.as_slice()
    else {
        panic!("{done:?}");
    };
    assert_eq!(
        (*reason, file.name.as_str(), file.seconds),
        ("player", "hi.ogg", 2.0)
    );
    assert!(!table.under_way("voicemail", "hi.ogg"));
}

#[test]
fn a_refusal_a_late_game_and_a_player_who_leaves_end_it_before_it_starts() {
    let mut base = Base::new(&[]);
    let table = &mut base.1;
    let start = Instant::now();
    table.begin((1, 7, VOICE), "voicemail", "a", start).unwrap();
    assert_eq!(table.refused(7, 1).as_deref(), Some("voicemail"));
    assert_eq!(table.shelf().used()["voicemail"], 0, "its file went");
    table.begin((2, 7, VOICE), "voicemail", "b", start).unwrap();
    let (_, done) = table.due(start + START_PATIENCE);
    assert!(matches!(&done[..], [Done::Refused { id: 2, why, .. }] if why == NOT_ANSWERED));
    table.begin((3, 7, VOICE), "voicemail", "c", start).unwrap();
    table.player_left(7, start);
    assert!(matches!(&table.due(start).1[..], [Done::Refused { id: 3, why, .. }] if why == "left"));
}

#[test]
fn a_player_is_recorded_once_in_a_kind_and_the_owners_limits_hold() {
    let mut base = Base::new(&[("recordings_max_at_once", "2")]);
    let table = &mut base.1;
    let start = Instant::now();
    table.begin((1, 7, VOICE), "voicemail", "a", start).unwrap();
    assert_eq!(
        table.begin((2, 7, VOICE), "voicemail", "b", start),
        Err(rules::PLAYER_BUSY.to_owned())
    );
    table.begin((3, 8, VOICE), "voicemail", "c", start).unwrap();
    assert_eq!(
        table.begin((4, 9, VOICE), "voicemail", "d", start),
        Err(rules::BUSY.to_owned())
    );
    assert!(
        table.begin((5, 9, VOICE), "voicemail", "a", start).is_err(),
        "a name under way"
    );
    let mut off = Base::new(&[("recordings_max_resource_mb", "0")]);
    assert_eq!(
        off.1.begin((1, 7, VOICE), "voicemail", "a", start),
        Err(rules::OFF.to_owned())
    );
}

#[test]
fn a_broken_part_ends_the_recording_and_the_game_is_told_to_stop() {
    let mut base = Base::new(&[]);
    let table = &mut base.1;
    let start = Instant::now();
    table.begin((1, 7, VOICE), "voicemail", "a", start).unwrap();
    table.started(7, 1, start);
    assert_eq!(table.part(7, 1, &page(960), start), Kept::Yes);
    assert_eq!(table.part(7, 1, b"not ogg", start), Kept::Ended);
    let (stops, done) = table.due(start);
    assert_eq!(stops, [(7, 1)]);
    assert!(done.is_empty(), "its last parts may still come");
    let (_, done) = table.due(start + ENDING_GRACE);
    assert!(matches!(
        &done[..],
        [Done::Ended {
            reason: "failed",
            file: Some(_),
            ..
        }]
    ));
}

#[test]
fn a_stop_a_game_does_not_answer_and_a_resource_that_stops_end_it() {
    let mut base = Base::new(&[]);
    let table = &mut base.1;
    let start = Instant::now();
    table.begin((1, 7, VOICE), "voicemail", "a", start).unwrap();
    table.started(7, 1, start);
    assert_eq!(table.stop("other", 1, start), None, "another resource's");
    assert_eq!(table.stop("voicemail", 1, start), Some(7));
    assert_eq!(table.stop("voicemail", 1, start), None, "asked once");
    let later = start + STOP_PATIENCE;
    table.due(later);
    let (_, done) = table.due(later + ENDING_GRACE);
    assert!(matches!(
        &done[..],
        [Done::Ended {
            reason: "stopped",
            file: None,
            ..
        }]
    ));
    table.begin((2, 8, VOICE), "voicemail", "b", start).unwrap();
    table.started(8, 2, start);
    table.resource_stopped("voicemail", start);
    assert_eq!(table.due(start).0, [(8, 2)]);
}

#[test]
fn a_recording_as_long_as_the_owner_allows_ends_and_the_game_is_told() {
    let mut base = Base::new(&[("recordings_max_minutes", "2")]);
    let table = &mut base.1;
    let start = Instant::now();
    table.begin((1, 7, VOICE), "voicemail", "a", start).unwrap();
    let began = start + START_PATIENCE / 2;
    table.started(7, 1, began);
    let longest = Duration::from_secs(120);
    assert!(table.due(began + longest / 2).0.is_empty());
    assert_eq!(table.due(began + longest).0, [(7, 1)]);
    let (_, done) = table.due(began + longest + ENDING_GRACE);
    assert!(matches!(
        &done[..],
        [Done::Ended {
            reason: "length",
            ..
        }]
    ));
}

#[test]
fn what_is_kept_counts_as_parts_come_and_go() {
    let mut base = Base::new(&[("recordings_max_resource_mb", "1")]);
    let table = &mut base.1;
    let start = Instant::now();
    table.begin((1, 7, VOICE), "voicemail", "a", start).unwrap();
    table.started(7, 1, start);
    let mut kept = 0;
    // An Ogg page of 63,750 bytes of body: seventeen of them pass one MiB.
    let mut big = b"OggS".to_vec();
    big.resize(26, 0);
    big.push(250);
    big.extend_from_slice(&[255; 250]);
    big.resize(27 + 250 + 250 * 255, 7);
    while table.part(7, 1, &big, start) == Kept::Yes {
        kept += 1;
    }
    assert_eq!(kept, 16);
    let (_, done) = table.due(start + ENDING_GRACE);
    assert!(matches!(
        &done[..],
        [Done::Ended {
            reason: "full",
            file: Some(_),
            ..
        }]
    ));
    assert!(table.delete("voicemail", "a.ogg").unwrap());
    assert!(!table.delete("voicemail", "a.ogg").unwrap());
    table.begin((2, 7, VOICE), "voicemail", "b", start).unwrap();
    table.started(7, 2, start);
    assert_eq!(
        table.part(7, 2, &big, start),
        Kept::Yes,
        "there is room again"
    );
}

/// A screen recording's parts: its header, then a fragment of a second.
fn screen_parts() -> Vec<Vec<u8>> {
    use romevi_session::mp4::{Sample, Writer};
    let mut writer = Writer::h264(320, 180);
    let key = vec![
        0, 0, 1, 0x67, 66, 0, 30, 1, 0, 0, 1, 0x68, 0xCE, 0, 0, 1, 0x65, 9,
    ];
    writer.push(Sample { stream: key, at: 0 }).unwrap();
    writer.finish(romevi_session::screen::TIMESCALE)
}

#[test]
fn a_screen_recording_keeps_whole_boxes_and_its_header_first() {
    let mut base = Base::new(&[]);
    let table = &mut base.1;
    let start = Instant::now();
    let screen = Of::Screen(romevi_session::screen::Video::default(), true);
    assert_eq!(
        table.begin((1, 7, screen), "replays", "race", start),
        Ok("race.mp4".into())
    );
    table
        .begin((2, 7, VOICE), "replays", "talk", start)
        .unwrap();
    table.started(7, 1, start);
    assert_eq!(
        table.rate_of(7),
        168_000 + romevi_session::record::VOICE_BYTES_PER_SECOND
    );
    let parts = screen_parts();
    assert_eq!(
        table.part(7, 1, &parts[1], start),
        Kept::Ended,
        "not its header first"
    );
    let mut base = Base::new(&[]);
    let table = &mut base.1;
    table
        .begin((1, 7, screen), "replays", "race", start)
        .unwrap();
    table.started(7, 1, start);
    assert_eq!(table.part(7, 1, &parts[0], start), Kept::First(Codec::H264));
    assert_eq!(table.part(7, 1, &parts[1], start), Kept::Yes);
    let bytes = (parts[0].len() + parts[1].len()) as u64;
    assert_eq!(
        table.progress("replays", 1),
        Some((bytes, 1.0, Some(Codec::H264)))
    );
    assert_eq!(table.part(7, 1, &page(10), start), Kept::Ended, "not MP4");
    let (stops, _) = table.due(start);
    assert_eq!(stops, [(7, 1)]);
    let (_, done) = table.due(start + ENDING_GRACE);
    let [
        Done::Ended {
            reason,
            file: Some(file),
            ..
        },
    ] = done.as_slice()
    else {
        panic!("{done:?}");
    };
    assert_eq!((*reason, file.name.as_str()), ("failed", "race.mp4"));
    assert_eq!((file.format.word(), file.seconds), ("screen", 1.0));
    assert_eq!(file.codec, Some(crate::store::recordings::Codec::H264));
}

/// A Motion JPEG recording's parts: its header, then a fragment of a second of two pictures.
fn jpeg_parts() -> Vec<Vec<u8>> {
    use romevi_session::mp4::{Sample, Writer};
    let mut writer = Writer::jpeg(320, 180);
    let half = u64::from(romevi_session::screen::TIMESCALE / 2);
    for frame in 0..2 {
        let picture = vec![0xFF, 0xD8, 9, 9, 0xFF, 0xD9];
        writer
            .push(Sample {
                stream: picture,
                at: frame * half,
            })
            .unwrap();
    }
    writer.finish(romevi_session::screen::TIMESCALE / 2)
}

#[test]
fn a_motion_jpeg_recording_names_its_codec_and_keeps_whole_pictures() {
    let mut base = Base::new(&[]);
    let table = &mut base.1;
    let start = Instant::now();
    let screen = Of::Screen(romevi_session::screen::Video::default(), false);
    table
        .begin((1, 7, screen), "replays", "race", start)
        .unwrap();
    table.started(7, 1, start);
    let parts = jpeg_parts();
    assert_eq!(
        table.progress("replays", 1).unwrap().2,
        None,
        "not known yet"
    );
    assert_eq!(table.part(7, 1, &parts[0], start), Kept::First(Codec::Jpeg));
    assert_eq!(table.part(7, 1, &parts[1], start), Kept::Yes);
    assert_eq!(table.progress("replays", 1).unwrap().2, Some(Codec::Jpeg));
    let mut broken = parts[1].clone();
    let last = broken.len() - 1;
    broken[last] = 0;
    assert_eq!(
        table.part(7, 1, &broken, start),
        Kept::Ended,
        "a cut picture"
    );
    let (_, done) = table.due(start + ENDING_GRACE);
    let [
        Done::Ended {
            file: Some(file), ..
        },
    ] = done.as_slice()
    else {
        panic!("{done:?}");
    };
    assert_eq!(file.codec, Some(crate::store::recordings::Codec::Mjpeg));
    assert_eq!(file.seconds, 1.0);
}

#[test]
fn one_without_a_name_takes_the_first_free_one_and_says_why_it_may_not_start() {
    let mut base = Base::new(&[]);
    let table = &mut base.1;
    let start = Instant::now();
    let names = || ["a", "b"].map(str::to_owned).into_iter();
    table.begin((1, 7, VOICE), "voicemail", "a", start).unwrap();
    assert_eq!(
        table.begin_unnamed((2, 7, VOICE), "voicemail", names(), start),
        Err(rules::PLAYER_BUSY.to_owned())
    );
    assert_eq!(
        table.begin_unnamed((2, 8, VOICE), "voicemail", names(), start),
        Ok("b.ogg".to_owned())
    );
    let why = table.begin_unnamed((3, 9, VOICE), "voicemail", names(), start);
    assert_eq!(why, Err("no name was free for the recording".to_owned()));
}
