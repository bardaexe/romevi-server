// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The flight recorder's memory and file, without the game: the time is passed in.

use std::time::{Duration, Instant};

use super::file::{self, HEADER, MAX_FILES, PREFIX};
use super::ring::*;

fn sample(at: Instant, x: f32, snapped: bool) -> Sample {
    Sample {
        at,
        wanted: [x, 0.0, 0.0],
        heading: 90.0,
        actual: Some([x + 1.0, 0.0, 0.0]),
        facing: None,
        age: None,
        told: "walk",
        snapped,
    }
}

#[test]
fn a_copy_is_sampled_at_most_every_tenth_of_a_second_but_a_snap_always() {
    let start = Instant::now();
    let mut recorder = Recorder::new();
    let track = Track::Player(3);
    assert!(recorder.due(track, start));
    recorder.record(track, sample(start, 0.0, false));
    assert!(!recorder.due(track, start + Duration::from_millis(50)));
    // Frames in between are not kept.
    recorder.record(track, sample(start + Duration::from_millis(50), 1.0, false));
    assert_eq!(recorder.rows(start + SAMPLE_EVERY).len(), 1);
    // A snap is, whenever it comes.
    recorder.record(track, sample(start + Duration::from_millis(60), 2.0, true));
    recorder.record(track, sample(start + SAMPLE_EVERY * 2, 3.0, false));
    let rows = recorder.rows(start + SAMPLE_EVERY * 2);
    let xs: Vec<f32> = rows.iter().map(|(_, sample)| sample.wanted[0]).collect();
    assert_eq!(xs, [0.0, 2.0, 3.0]);
}

#[test]
fn memory_is_bounded_by_the_window_the_ring_and_the_copies() {
    let start = Instant::now();
    let mut recorder = Recorder::new();
    let track = Track::Vehicle(1 << 20);
    // Three minutes of samples: only the last 90 s are kept, and never more than a ring.
    let mut now = start;
    for step in 0..(SAMPLES_PER_TRACK * 2) {
        now = start + SAMPLE_EVERY * u32::try_from(step).unwrap();
        recorder.record(track, sample(now, step as f32, false));
    }
    let rows = recorder.rows(now);
    assert!(rows.len() <= SAMPLES_PER_TRACK);
    assert!(rows.len() >= SAMPLES_PER_TRACK - 1);
    let oldest = rows.first().unwrap().1.at;
    assert!(now.duration_since(oldest) <= WINDOW);
    // A burst of snaps does not grow a ring past its size.
    for _ in 0..SAMPLES_PER_TRACK {
        recorder.record(track, sample(now, 0.0, true));
    }
    assert_eq!(recorder.rows(now).len(), SAMPLES_PER_TRACK);
    // More copies than it follows: the one heard of longest ago goes.
    let mut recorder = Recorder::new();
    for id in 0..MAX_TRACKS as u64 {
        recorder.record(
            Track::Player(id),
            sample(start + Duration::from_millis(id), 0.0, false),
        );
    }
    let later = start + Duration::from_secs(1);
    recorder.record(Track::Player(999), sample(later, 0.0, false));
    assert_eq!(recorder.tracks(), MAX_TRACKS);
    let kept: Vec<Track> = recorder
        .rows(later)
        .iter()
        .map(|(track, _)| *track)
        .collect();
    assert!(!kept.contains(&Track::Player(0)), "the stalest went");
    assert!(kept.contains(&Track::Player(999)));
    // A copy not heard of for the window is forgotten.
    recorder.record(Track::Player(999), sample(later + WINDOW * 2, 0.0, false));
    assert_eq!(recorder.tracks(), 1);
}

#[test]
fn a_snap_asks_for_a_file_after_its_aftermath_and_not_more_than_once_a_minute() {
    let start = Instant::now();
    let mut recorder = Recorder::new();
    let track = Track::Player(1);
    assert!(!recorder.take_snap_write(start), "no snap, no file");
    recorder.record(track, sample(start, 0.0, true));
    assert!(!recorder.take_snap_write(start + SNAP_AFTERMATH / 2));
    let first = start + SNAP_AFTERMATH;
    assert!(recorder.take_snap_write(first));
    assert!(!recorder.take_snap_write(first), "taken");
    // Another snap soon after: its file waits for the minute to pass.
    recorder.record(track, sample(first + Duration::from_secs(1), 0.0, true));
    assert!(!recorder.take_snap_write(first + Duration::from_secs(10)));
    assert!(recorder.take_snap_write(first + SNAP_WRITES_EVERY));
}

#[test]
fn the_file_has_its_columns_and_a_line_a_sample() {
    let start = Instant::now();
    let now = start + Duration::from_secs(2);
    let mut unread = sample(start, 5.0, true);
    unread.actual = None;
    let rows = [
        (
            Track::Player(7),
            sample(start + Duration::from_millis(1500), 1.0, false),
        ),
        (Track::Vehicle(1_048_577), unread),
    ];
    let text = file::text(&rows, now);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], HEADER);
    assert_eq!(HEADER.split(',').count(), 15);
    assert_eq!(
        lines[1],
        "-0.50,player,7,1.00,0.00,0.00,90.0,2.00,0.00,0.00,1.00,walk,0,,"
    );
    assert_eq!(
        lines[2],
        "-2.00,vehicle,1048577,5.00,0.00,0.00,90.0,,,,,walk,1,,"
    );
    for line in &lines {
        assert_eq!(line.split(',').count(), 15, "{line}");
    }
    assert_eq!(
        file::name(1_734_400_000, Reason::Snap),
        "flight-recorder-1734400000-snap.csv"
    );
}

#[test]
fn only_the_newest_files_are_kept() {
    let folder = std::env::temp_dir().join(format!("romevi-recorder-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("framework.log"), "kept").unwrap();
    for second in 0..(MAX_FILES as u64 + 3) {
        let name = file::name(1_700_000_000 + second, Reason::Asked);
        file::write(&folder, &name, HEADER).unwrap();
    }
    let mut names: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert!(
        names.contains(&"framework.log".to_owned()),
        "not ours: left"
    );
    let ours: Vec<&String> = names
        .iter()
        .filter(|name| name.starts_with(PREFIX))
        .collect();
    assert_eq!(ours.len(), MAX_FILES);
    assert_eq!(*ours[0], file::name(1_700_000_003, Reason::Asked));
    let _ = std::fs::remove_dir_all(&folder);
}
