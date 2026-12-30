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
            recordable: false,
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

/// A frame of silence of `speaker`, not recorded.
fn silent(speaker: u64) -> Spoken {
    Spoken {
        speaker,
        recorded: false,
        voice: false,
    }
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
    assert_eq!(speakers, [silent(1), silent(2)]);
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
    assert_eq!(mixed.speakers, [silent(2)]);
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

#[test]
fn a_voice_muted_here_never_counts_as_talking_here() {
    let mut encoder = Encoder::new().unwrap();
    let mut mixer = Mixer::default();
    let counters = Counters::default();
    let voice = crate::state::Voice::new();
    voice.started("talk".into());
    let now = Instant::now();
    for speaker in [1, 2] {
        let arrival = arrival(speaker, packet(&mut encoder, 1));
        mixer.accept(arrival, now, &counters).unwrap();
    }
    voice.set_hearing(
        1,
        Hearing {
            muted: true,
            volume: FULL,
        },
    );
    let near = scene(&[(1, [2.0, 0.0, 0.0]), (2, [3.0, 0.0, 0.0])]);
    let mixed = mixer
        .mix(
            Some(&near),
            &voice.hearings(),
            &Table::default(),
            &mut Plain,
            now,
        )
        .unwrap();
    // As the playback worker does: only who was mixed is heard.
    for spoken in &mixed.speakers {
        voice.heard(*spoken, now);
    }
    assert_eq!(voice.talking_here(now), [2]);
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
    assert_eq!(bench.mix(&nowhere, &effects).unwrap().speakers, [silent(1)]);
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

/// A tone at `step` radians a sample, so that two speakers sound different.
fn tone(encoder: &mut Encoder, sequence: u32, step: f32) -> Packet {
    let samples: Vec<f32> = (0..FRAME_SAMPLES)
        .map(|n| ((sequence as usize * FRAME_SAMPLES + n) as f32 * step).sin() * 0.3)
        .collect();
    encoder.encode_float(&samples, sequence).unwrap()
}

/// `frames` frames of the speakers of `voices` (id, tone, how they are heard), speaking at once, each
/// recordable in the frames its rule says: what plays and what is recorded.
fn together(
    voices: &[(u64, f32, Heard)],
    recorded: bool,
    frames: u32,
    may: impl Fn(u64, u32) -> bool,
) -> Vec<(Vec<f32>, Vec<f32>)> {
    let mut mixer = Mixer {
        recorded,
        ..Mixer::default()
    };
    let counters = Counters::default();
    let mut encoders: Vec<Encoder> = voices.iter().map(|_| Encoder::new().unwrap()).collect();
    let (scene, hearings) = (scene(&[]), HashMap::new());
    (1..=frames)
        .map(|sequence| {
            for ((id, step, how), encoder) in voices.iter().zip(&mut encoders) {
                let mut arrival = heard(*id, tone(encoder, sequence, *step), *how);
                arrival.received.recordable = may(*id, sequence);
                mixer.accept(arrival, Instant::now(), &counters).unwrap();
            }
            let effects = Table::default();
            let now = Instant::now();
            let mixed = mixer.mix(Some(&scene), &hearings, &effects, &mut Plain, now);
            let mixed = mixed.unwrap();
            (mixed.stereo, mixed.recorded)
        })
        .collect()
}

const ALLOWED: (u64, f32, Heard) = (1, 0.13, Heard::Channel);
const REFUSED: (u64, f32, Heard) = (
    2,
    0.22,
    Heard::Near {
        range: RANGE,
        at: THERE,
    },
);

/// The one that matters: two speak at once, one lets the server record them. The recorded frames are,
/// sample for sample, those of that one alone, and what plays is what played without a recording.
#[test]
fn a_recording_holds_the_one_who_allows_it_and_not_a_sample_of_the_other() {
    const FRAMES: u32 = 12;
    let both = together(&[ALLOWED, REFUSED], true, FRAMES, |id, _| id == ALLOWED.0);
    let alone = together(&[ALLOWED], true, FRAMES, |_, _| true);
    let unrecorded = together(&[ALLOWED, REFUSED], false, FRAMES, |_, _| false);
    for ((both, alone), unrecorded) in both.iter().zip(&alone).zip(&unrecorded) {
        assert!(both.1 == alone.0, "the recording is the allowed one alone");
        assert!(both.0 != alone.0, "the player hears both");
        let played = both.0.iter().zip(&unrecorded.0);
        // The order the speakers are added in may differ, and with it the last bit.
        assert!(played.into_iter().all(|(a, b)| (a - b).abs() < 1e-6));
        assert!(unrecorded.1.is_empty(), "nothing is mixed for nobody");
    }
}

#[test]
fn a_yes_given_or_taken_back_counts_from_the_very_frame() {
    let frames = together(&[ALLOWED], true, 9, |_, sequence| {
        (4..=6).contains(&sequence)
    });
    for (number, (played, recorded)) in frames.iter().enumerate() {
        if (3..=5).contains(&number) {
            assert!(recorded == played, "frame {number}");
        } else {
            assert!(
                recorded.iter().all(|sample| *sample == 0.0),
                "frame {number}"
            );
        }
    }
}

#[test]
fn a_frame_filled_in_beside_a_refused_one_is_not_recorded() {
    let mut encoder = Encoder::new().unwrap();
    let mut mixer = Mixer::default();
    let counters = Counters::default();
    // 2 is lost between an allowed frame and one that is not, 5 between two that are.
    for (sequence, recordable) in [(1, true), (3, false), (4, true), (6, true)] {
        let mut arrival = arrival(5, tone(&mut encoder, sequence, 0.1));
        arrival.received.recordable = recordable;
        mixer.accept(arrival, Instant::now(), &counters).unwrap();
        let kept: Vec<bool> = mixer.speakers[&5]
            .frames
            .iter()
            .map(|f| f.recordable)
            .collect();
        match sequence {
            3 => assert_eq!(kept, [true, false, false]),
            6 => assert_eq!(kept, [true, true, true]),
            _ => {}
        }
    }
}
