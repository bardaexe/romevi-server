// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who is talking and how loud a channel is: start, hang and stop with a moved clock; the
//! channel volume's product and cap; the loudest shared channel; kept while out of the channel;
//! forgotten on leave.
use std::time::{Duration, Instant};

use romevi_session::datagram::voice::{DEFAULT_VOLUME, MAX_VOLUME};

use super::{Membership, TALKING_HANG, Talk};

#[test]
fn a_speaker_starts_once_and_stops_after_the_hang() {
    let now = Instant::now();
    let mut talk = Talk::default();
    assert!(talk.heard(1, now));
    assert!(!talk.heard(1, now + Duration::from_millis(100)));
    assert!(talk.is_talking(1));
    assert_eq!(talk.talking(), [1]);
    // Between words: still talking.
    assert!(talk.quiet(now + Duration::from_millis(350)).is_empty());
    assert_eq!(
        talk.quiet(now + Duration::from_millis(100) + TALKING_HANG),
        [1]
    );
    assert!(!talk.is_talking(1));
    assert!(talk.heard(1, now + Duration::from_secs(1)));
    talk.forget(1);
    assert!(talk.talking().is_empty());
}

#[test]
fn a_channel_s_volume_multiplies_the_pair_s_and_the_loudest_shared_channel_counts() {
    let mut talk = Talk::default();
    talk.join(1, "police", Membership::Talk);
    talk.join(2, "police", Membership::Listen);
    talk.join(1, "taxi", Membership::Radio);
    talk.join(2, "taxi", Membership::Talk);
    assert_eq!(talk.channel_hearing(2, 1), DEFAULT_VOLUME);
    assert!(talk.set_channel_volume(2, "police", 30));
    assert_eq!(talk.channel_hearing(2, 1), 30);
    // The radio carries too while transmitting: the louder of the two counts.
    assert!(talk.set_channel_volume(2, "taxi", 80));
    talk.set_transmitting(1, true);
    assert_eq!(talk.heard_channels(1), ["police", "taxi"]);
    assert_eq!(talk.channel_hearing(2, 1), 80);
    // The product, and its cap.
    talk.set_volume(2, 1, 150);
    assert_eq!(talk.channel_hearing(2, 1), 120);
    assert!(talk.set_channel_volume(2, "taxi", MAX_VOLUME));
    assert_eq!(talk.channel_hearing(2, 1), MAX_VOLUME);
    assert!(!talk.set_channel_volume(2, "taxi", MAX_VOLUME + 1));
    assert!(!talk.set_channel_volume(2, "two words", 50));
    assert!(!talk.set_channel_volume(0, "taxi", 50));
}

#[test]
fn a_channel_volume_is_kept_out_of_the_channel_and_goes_with_the_listener() {
    let mut talk = Talk::default();
    assert!(talk.set_channel_volume(2, "police", 40));
    talk.join(2, "police", Membership::Listen);
    talk.leave(2, "police");
    assert_eq!(talk.channel_volume(2, "police"), 40);
    assert_eq!(talk.channel_volumes(2).get("police"), Some(&40));
    // Back to the default: nothing is kept.
    assert!(talk.set_channel_volume(2, "police", DEFAULT_VOLUME));
    assert!(talk.channel_volumes(2).is_empty());
    talk.set_channel_volume(2, "taxi", 10);
    talk.forget(2);
    assert_eq!(talk.channel_volume(2, "taxi"), DEFAULT_VOLUME);
}
