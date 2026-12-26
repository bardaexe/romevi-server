// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

/// A screen's shape: 16 by 9.
const WIDE: (u32, u32) = (1920, 1080);
/// The grabs' interval at 30 frames a second.
const GRAB: Duration = Duration::from_nanos(33_333_333);
/// A minute of grabs at 30 frames a second.
const MINUTE_OF_GRABS: u32 = 30 * 60;

#[test]
fn the_width_is_the_widest_half_that_fits_the_bitrate() {
    assert_eq!(fallback_width(WIDE, 640, 800), 320);
    assert_eq!(fallback_width(WIDE, 640, 1500), 640);
    assert_eq!(fallback_width(WIDE, 640, 4000), 640);
    assert_eq!(
        fallback_width(WIDE, 1280, 4000),
        640,
        "1280 does not fit even there"
    );
    assert_eq!(
        fallback_width(WIDE, 1280, 200),
        320,
        "never under the least"
    );
    assert_eq!(fallback_width(WIDE, 500, 200), 320);
}

/// What `minute` of grabs gives with frames of `bytes` each, encoded in `encode_time`: the bytes
/// spent, the frames encoded, and the budget after.
fn run(kbps: u32, fps: u32, bytes: usize, encode_time: Duration) -> (u64, u32, Budget) {
    let mut budget = Budget::new(kbps, fps);
    let (mut spent, mut frames, mut since) = (0u64, 0u32, None);
    for _ in 0..MINUTE_OF_GRABS {
        budget.pass(GRAB);
        since = since.map(|since: Duration| since + GRAB);
        if budget.due(since) {
            budget.spent(bytes, encode_time);
            spent += bytes as u64;
            frames += 1;
            since = Some(Duration::ZERO);
        }
    }
    (spent, frames, budget)
}

#[test]
fn the_bytes_spent_never_pass_the_bitrate_and_one_bucket() {
    let seconds = u64::from(MINUTE_OF_GRABS) / 30;
    for (kbps, bytes) in [(800, 14_000), (800, 40_000), (1500, 20_000), (200, 30_000)] {
        let (spent, frames, _) = run(kbps, 15, bytes, Duration::from_millis(3));
        let allowed = u64::from(kbps) * BYTES_PER_KBIT * (seconds + 1);
        assert!(
            spent <= allowed,
            "{kbps} kbit/s, {bytes} a frame: {spent} of {allowed}"
        );
        // One larger than a second's bytes too: it is waited for, and the next one comes.
        let affordable = seconds * u64::from(kbps) * BYTES_PER_KBIT / bytes as u64;
        assert!(
            u64::from(frames) * 10 >= affordable * 7,
            "{kbps} kbit/s, {bytes}: {frames}"
        );
    }
}

#[test]
fn small_frames_come_at_the_frame_rate_but_never_more_than_fifteen() {
    let (_, frames, _) = run(4000, 30, 5_000, Duration::from_millis(1));
    let seconds = MINUTE_OF_GRABS / 30;
    assert!(frames <= FALLBACK_FRAME_RATE_MOST * seconds + 1, "{frames}");
    assert!(
        frames >= FALLBACK_FRAME_RATE_MOST * seconds * 9 / 10,
        "{frames}"
    );
    let (_, frames, _) = run(4000, 10, 5_000, Duration::from_millis(1));
    assert!(frames <= 10 * seconds + 1, "{frames}");
}

#[test]
fn the_quality_steps_down_when_starved_and_up_when_idle() {
    let (_, _, budget) = run(200, 15, 40_000, Duration::from_millis(3));
    assert_eq!(budget.quality(), QUALITIES[0]);
    let (_, _, budget) = run(4000, 15, 2_000, Duration::from_millis(1));
    assert_eq!(budget.quality(), QUALITIES[QUALITIES.len() - 1]);
    assert_eq!(Budget::new(800, 15).quality(), QUALITIES[START_QUALITY]);
    assert_eq!(Budget::lower(40), Some(30));
    assert_eq!(Budget::lower(20), None);
}

#[test]
fn the_interval_follows_the_encoding_time() {
    let mut budget = Budget::new(4000, 15);
    assert_eq!(budget.interval(), Duration::from_secs(1) / 15);
    budget.spent(1000, Duration::from_millis(20));
    assert_eq!(budget.interval(), Duration::from_millis(160));
    budget.pass(Duration::from_millis(500));
    assert!(!budget.due(Some(Duration::from_millis(100))));
    assert!(
        budget.due(Some(Duration::from_millis(150))),
        "a little early is due"
    );
}
