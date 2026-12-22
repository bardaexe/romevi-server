// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::effects::STOPPED_AFTER;
use crate::{codec::Encoder, packet::Packet, stages::Plain};
use romevi_session::voice_effect::{NO_EFFECT, VoiceEffects};
use std::sync::mpsc::{TryRecvError, sync_channel};

fn packet(encoder: &mut Encoder, sequence: u32) -> Packet {
    encoder.encode(&[0; FRAME_SAMPLES], sequence).unwrap()
}

/// How far voices carry in these tests, in metres.
const RANGE: f32 = 30.0;
/// A volume the server leaves as it is.
const FULL: u8 = 100;

/// Where the server says the speakers of these tests are, unless a test says otherwise.
const THERE: [f32; 3] = [5.0, 0.0, 0.0];

fn arrival(speaker: u64, packet: Packet) -> Arrival {
    heard(speaker, packet, near(RANGE, THERE))
}

fn near(range: f32, at: [f32; 3]) -> Heard {
    Heard::Near { range, at }
}

fn heard(speaker: u64, packet: Packet, heard: Heard) -> Arrival {
    Arrival {
        at: Instant::now(),
        received: Received {
            speaker,
            heard,
            volume: FULL,
            effect: NO_EFFECT,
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
    let plain = Table::default();
    let mut stage = Noting::default();
    let now = Instant::now();
    let give = |mixer: &mut Mixer, arrival: Arrival| {
        mixer.accept(arrival, now, &counters).unwrap();
    };
    for speaker in [1, 2] {
        give(&mut mixer, arrival(speaker, packet(&mut encoder, 1)));
    }
    // No scene: nothing plays and the queues empty.
    assert!(mixer.mix(None, &none, &plain, &mut stage, now).is_none());
    assert!(!mixer.has_frames());

    for speaker in [1, 2] {
        give(&mut mixer, arrival(speaker, packet(&mut encoder, 2)));
    }
    let far = [RANGE, 0.0, 0.0];
    let shown = scene(&[(1, [2.0, 0.0, 0.0])]);
    let mut mix = |mixer: &mut Mixer, now| mixer.mix(Some(&shown), &none, &plain, &mut stage, now);
    // Silence 5 m away is audible (the gains count, not the samples): speaker 1 where the game
    // shows them, speaker 2 (not shown) where the server says.
    let mixed = mix(&mut mixer, now).unwrap();
    assert_eq!(mixed.stereo.len(), FRAME_SAMPLES * 2);
    let mut speakers = mixed.speakers;
    speakers.sort_unstable();
    assert_eq!(speakers, [1, 2]);
    // Nothing left to play.
    assert!(mix(&mut mixer, now).is_none());

    // Out of range where the server says the speaker is: not audible.
    let frame = packet(&mut encoder, 3);
    give(&mut mixer, heard(2, frame, near(RANGE, far)));
    assert!(mix(&mut mixer, now).is_none());

    // Out of range for one range, within a longer one the server says it carries.
    let frame = packet(&mut encoder, 4);
    give(&mut mixer, heard(2, frame, near(60.0, far)));
    assert!(mix(&mut mixer, now).is_some());

    // Silent long enough: forgotten, by the stage too.
    assert!(mix(&mut mixer, Instant::now() + FORGET_SILENT).is_none());
    assert!(mixer.speakers.is_empty());
    stage.0.sort_unstable();
    assert_eq!(stage.0, [1, 2]);
    // On a channel: heard from anywhere, even out of the scene.
    give(
        &mut mixer,
        heard(7, packet(&mut encoder, 1), Heard::Channel),
    );
    let nobody = scene(&[]);
    assert!(
        mixer
            .mix(Some(&nobody), &none, &plain, &mut stage, now)
            .is_some()
    );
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
    let mixed = mixer
        .mix(Some(&near), &muted, &Table::default(), &mut Plain, now)
        .unwrap();
    assert_eq!(mixed.speakers, [2]);
    // The server turned speaker 2 down to nothing for this listener.
    give(&mut mixer, 2, 2, 0);
    assert!(
        mixer
            .mix(
                Some(&near),
                &HashMap::new(),
                &Table::default(),
                &mut Plain,
                now
            )
            .is_none()
    );
}

/// One effect of each kind the tests below need, by id.
const SILENT: VoiceEffect = VoiceEffect {
    volume: 0,
    ..VoiceEffect::neutral(1)
};
const CLICKS: VoiceEffect = VoiceEffect {
    squelch: 100,
    ..VoiceEffect::neutral(2)
};
const HALF_FADE: VoiceEffect = VoiceEffect {
    fade: 50,
    ..VoiceEffect::neutral(3)
};

fn table(effects: &[VoiceEffect]) -> Table {
    Table::new(&VoiceEffects {
        effects: effects.to_vec(),
    })
}

/// A stage that gives every frame the same loudness, whatever was decoded.
struct Steady;

/// How loud [`Steady`] makes every sample.
const LEVEL: f32 = 0.5;

impl PlaybackStage for Steady {
    fn speaker(&mut self, _speaker: u64, samples: &mut [f32]) {
        samples.fill(LEVEL);
    }
    fn forget(&mut self, _speaker: u64) {}
    fn output(&mut self, _stereo: &mut [f32], _volume_percent: u16) {}
}

/// A mixer, and the packets of its speakers, all arriving at one time a test moves on.
struct Bench {
    mixer: Mixer,
    encoder: Encoder,
    counters: Counters,
    now: Instant,
}

impl Bench {
    fn new() -> Self {
        Self {
            mixer: Mixer::default(),
            encoder: Encoder::new().unwrap(),
            counters: Counters::default(),
            now: Instant::now(),
        }
    }

    /// A frame of `speaker`'s arrives, heard through effect `id`.
    fn give(&mut self, speaker: u64, sequence: u32, how: Heard, id: u8) {
        let mut arrival = heard(speaker, packet(&mut self.encoder, sequence), how);
        arrival.at = self.now;
        arrival.received.effect = id;
        self.mixer
            .accept(arrival, self.now, &self.counters)
            .unwrap();
    }

    fn mix(&mut self, scene: &Scene, effects: &Table) -> Option<Mixed> {
        let none = HashMap::new();
        self.mixer
            .mix(Some(scene), &none, effects, &mut Steady, self.now)
    }
}

#[test]
fn a_voice_plays_through_the_effect_its_frame_names() {
    let mut bench = Bench::new();
    let nowhere = scene(&[]);
    let effects = table(&[SILENT]);
    let level = |mixed: Option<Mixed>| mixed.unwrap().stereo[0];
    // Without an effect, and through one this game does not know: as it is, to the bit.
    bench.give(1, 1, Heard::Channel, NO_EFFECT);
    assert_eq!(level(bench.mix(&nowhere, &effects)), LEVEL * CHANNEL_GAIN);
    bench.give(1, 2, Heard::Channel, 9);
    let mixed = bench.mix(&nowhere, &effects).unwrap();
    assert!(mixed.stereo.iter().all(|s| *s == LEVEL * CHANNEL_GAIN));
    assert!(!bench.mixer.chains.any());
    // Only the speaker whose frame names the effect is changed.
    bench.give(1, 3, Heard::Channel, SILENT.id);
    bench.give(2, 1, Heard::Channel, NO_EFFECT);
    assert_eq!(level(bench.mix(&nowhere, &effects)), LEVEL * CHANNEL_GAIN);
    // Another table counts from the next frame on.
    bench.give(1, 4, Heard::Channel, SILENT.id);
    assert_eq!(level(bench.mix(&nowhere, &effects)), 0.0);
    bench.give(1, 5, Heard::Channel, SILENT.id);
    let louder = table(&[VoiceEffect {
        volume: 200,
        ..SILENT
    }]);
    let expected = 2.0 * LEVEL * CHANNEL_GAIN;
    assert_eq!(level(bench.mix(&nowhere, &louder)), expected);
}

#[test]
fn a_tail_plays_once_the_voice_stopped_and_ends() {
    let mut bench = Bench::new();
    let nowhere = scene(&[]);
    let effects = table(&[CLICKS]);
    bench.give(1, 1, Heard::Channel, CLICKS.id);
    assert_eq!(bench.mix(&nowhere, &effects).unwrap().speakers, [1]);
    assert!(bench.mixer.has_frames(), "the burst is still to come");
    assert!(bench.mix(&nowhere, &effects).is_none());
    bench.now += STOPPED_AFTER;
    // The burst's 140 ms are four frames, and nobody speaks in them. The effect may be gone.
    for _ in 0..4 {
        let mixed = bench.mix(&nowhere, &Table::default()).unwrap();
        assert!(mixed.speakers.is_empty());
        assert!(mixed.stereo.iter().any(|sample| *sample != 0.0));
    }
    assert!(bench.mix(&nowhere, &effects).is_none());
    assert!(!bench.mixer.has_frames());
}

#[test]
fn a_speaker_no_longer_heard_leaves_no_tail() {
    let effects = table(&[CLICKS]);
    let shown = scene(&[(1, [2.0, 0.0, 0.0])]);
    let far = scene(&[(1, [RANGE + 1.0, 0.0, 0.0])]);
    let mut bench = Bench::new();
    bench.give(1, 1, near(RANGE, THERE), CLICKS.id);
    assert!(bench.mix(&shown, &effects).is_some());
    bench.now += STOPPED_AFTER;
    assert!(bench.mix(&far, &effects).is_none());
    assert!(!bench.mixer.chains.any());
    assert!(bench.mix(&shown, &effects).is_none());
}

#[test]
fn an_effect_s_fade_bends_a_near_voice_only() {
    let mut bench = Bench::new();
    let effects = table(&[HALF_FADE]);
    // Straight ahead, halfway to the range.
    let halfway = scene(&[(1, [0.0, RANGE / 2.0, 0.0])]);
    let near = near(RANGE, THERE);
    let mut level = |sequence, how, id| {
        bench.give(1, sequence, how, id);
        bench.mix(&halfway, &effects).unwrap().stereo[0]
    };
    let even = level(1, near, NO_EFFECT);
    let curved = level(2, near, HALF_FADE.id);
    assert!(
        (curved / even - 2f32.sqrt()).abs() < 1e-4,
        "{even} {curved}"
    );
    let on_channel = level(3, Heard::Channel, HALF_FADE.id);
    assert_eq!(on_channel, LEVEL * CHANNEL_GAIN);
}
