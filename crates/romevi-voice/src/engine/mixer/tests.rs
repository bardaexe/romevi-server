// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::{codec::Encoder, packet::Packet, stages::Plain};
use std::sync::mpsc::{TryRecvError, sync_channel};

fn packet(encoder: &mut Encoder, sequence: u32) -> Packet {
    encoder.encode(&[0; FRAME_SAMPLES], sequence).unwrap()
}

/// How far voices carry in these tests, in metres.
const RANGE: f32 = 30.0;
/// A volume the server leaves as it is.
const FULL: u8 = 100;

fn arrival(speaker: u64, packet: Packet) -> Arrival {
    heard(speaker, packet, Heard::Near { range: RANGE })
}

fn heard(speaker: u64, packet: Packet, heard: Heard) -> Arrival {
    Arrival {
        at: Instant::now(),
        received: Received {
            speaker,
            heard,
            volume: FULL,
            packet,
        },
    }
}

fn frames(mixer: &Mixer, speaker: u64) -> usize {
    mixer.speakers.get(&speaker).map_or(0, |s| s.frames.len())
}

/// A playback stage that notes whom it was told to forget.
#[derive(Default)]
struct Noting(Vec<u64>);

impl PlaybackStage for Noting {
    fn speaker(&mut self, _speaker: u64, _samples: &mut [f32]) {}
    fn forget(&mut self, speaker: u64) {
        self.0.push(speaker);
    }
    fn output(&mut self, _stereo: &mut [f32], _volume_percent: u16) {}
}

/// A scene with the listener at the origin facing north and `speakers` placed.
fn scene(speakers: &[(u64, [f32; 3])]) -> Scene {
    Scene {
        position: [0.0; 3],
        facing: [0.0, 1.0],
        speakers: speakers.iter().copied().collect(),
    }
}

#[test]
fn ready_speakers_mix_together() {
    let mut encoder = Encoder::new().unwrap();
    let (send, arrivals) = sync_channel(12);
    send.try_send(arrival(1, packet(&mut encoder, 1))).unwrap();
    send.try_send(arrival(2, packet(&mut encoder, 1))).unwrap();
    let mut mixer = Mixer::default();
    let counters = Counters::default();
    assert!(mixer.collect(&arrivals, &counters).is_empty());
    assert_eq!((frames(&mixer, 1), frames(&mixer, 2)), (1, 1));
    assert!(matches!(arrivals.try_recv(), Err(TryRecvError::Empty)));
    assert_eq!(counters.read().speakers_heard, 2);
}

#[test]
fn replays_are_dropped_and_one_lost_frame_is_filled_in() {
    let mut encoder = Encoder::new().unwrap();
    let mut mixer = Mixer::default();
    let counters = Counters::default();
    let now = Instant::now();
    let mut take = |mixer: &mut Mixer, sequence| {
        mixer
            .accept(arrival(5, packet(&mut encoder, sequence)), now, &counters)
            .unwrap();
        frames(mixer, 5)
    };
    assert_eq!(take(&mut mixer, 10), 1);
    assert_eq!(take(&mut mixer, 10), 1);
    assert_eq!(take(&mut mixer, 9), 1);
    // 12 after 10: 11 was lost and is filled in.
    assert_eq!(take(&mut mixer, 12), 3);
    // Far ahead: no filling in; the decoder starts afresh and what waited goes.
    assert_eq!(take(&mut mixer, 40), 1);
    let counted = counters.read();
    assert_eq!((counted.late, counted.concealed), (2, 1));
}

#[test]
fn late_packets_and_extra_speakers_are_ignored() {
    let mut encoder = Encoder::new().unwrap();
    let mut mixer = Mixer::default();
    let counters = Counters::default();
    let now = Instant::now();
    let mut late = arrival(1, packet(&mut encoder, 1));
    late.at = now - STALE;
    mixer.accept(late, now, &counters).unwrap();
    assert_eq!(frames(&mixer, 1), 0);
    assert_eq!(counters.read().late, 1);
    for speaker in 1..=MAX_SPEAKERS as u64 + 1 {
        mixer
            .accept(arrival(speaker, packet(&mut encoder, 1)), now, &counters)
            .unwrap();
    }
    assert_eq!(mixer.speakers.len(), MAX_SPEAKERS);
    assert_eq!(frames(&mixer, MAX_SPEAKERS as u64 + 1), 0);
}

#[test]
fn the_scene_places_and_gates_every_voice() {
    let mut encoder = Encoder::new().unwrap();
    let mut mixer = Mixer::default();
    let counters = Counters::default();
    let none = HashMap::new();
    let mut stage = Noting::default();
    let now = Instant::now();
    let give = |mixer: &mut Mixer, arrival: Arrival| {
        mixer.accept(arrival, now, &counters).unwrap();
    };
    for speaker in [1, 2] {
        give(&mut mixer, arrival(speaker, packet(&mut encoder, 1)));
    }
    // No scene: nothing plays and the queues empty.
    assert!(mixer.mix(None, &none, &mut stage, now).is_none());
    assert!(!mixer.has_frames());

    for speaker in [1, 2] {
        give(&mut mixer, arrival(speaker, packet(&mut encoder, 2)));
    }
    let near = scene(&[(1, [5.0, 0.0, 0.0])]);
    // Silence placed 5 m away is audible (the gains count, not the samples); speaker 2 is
    // not in the scene and is forgotten, by the stage too.
    let mixed = mixer.mix(Some(&near), &none, &mut stage, now).unwrap();
    assert_eq!(mixed.stereo.len(), FRAME_SAMPLES * 2);
    assert_eq!(mixed.speakers, [1]);
    assert!(!mixer.speakers.contains_key(&2));
    assert_eq!(stage.0, [2]);
    // Nothing left to play.
    assert!(mixer.mix(Some(&near), &none, &mut stage, now).is_none());

    // Out of range: not audible.
    give(&mut mixer, arrival(1, packet(&mut encoder, 3)));
    let far = scene(&[(1, [RANGE, 0.0, 0.0])]);
    assert!(mixer.mix(Some(&far), &none, &mut stage, now).is_none());

    // Out of range for one range, within a longer one the server says it carries.
    give(
        &mut mixer,
        heard(1, packet(&mut encoder, 4), Heard::Near { range: 60.0 }),
    );
    assert!(mixer.mix(Some(&far), &none, &mut stage, now).is_some());
    // On a channel: heard from anywhere, even out of the scene.
    give(
        &mut mixer,
        heard(7, packet(&mut encoder, 1), Heard::Channel),
    );
    assert!(mixer.mix(Some(&far), &none, &mut stage, now).is_some());
    assert!(mixer.speakers.contains_key(&7));
}

#[test]
fn a_muted_or_silenced_voice_is_not_played() {
    let mut encoder = Encoder::new().unwrap();
    let mut mixer = Mixer::default();
    let counters = Counters::default();
    let now = Instant::now();
    let near = scene(&[(1, [2.0, 0.0, 0.0]), (2, [3.0, 0.0, 0.0])]);
    let mut give = |mixer: &mut Mixer, speaker, sequence, volume| {
        let mut arrival = arrival(speaker, packet(&mut encoder, sequence));
        arrival.received.volume = volume;
        mixer.accept(arrival, now, &counters).unwrap();
    };
    give(&mut mixer, 1, 1, FULL);
    give(&mut mixer, 2, 1, FULL);
    let muted = HashMap::from([(
        1,
        Hearing {
            muted: true,
            volume: FULL,
        },
    )]);
    let mixed = mixer.mix(Some(&near), &muted, &mut Plain, now).unwrap();
    assert_eq!(mixed.speakers, [2]);
    // The server turned speaker 2 down to nothing for this listener.
    give(&mut mixer, 2, 2, 0);
    assert!(
        mixer
            .mix(Some(&near), &HashMap::new(), &mut Plain, now)
            .is_none()
    );
}
