// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The playback worker: decodes what arrives, keeps a short queue per speaker, and mixes every
//! audible speaker into one stereo frame: a voice near the player placed where the game shows
//! its speaker (or where the server says they are) and faded out at its range, a voice on a channel at full volume in the middle; each as loud as the
//! server and this game's scripts say, and none a script muted here.
use std::{
    collections::{HashMap, VecDeque},
    sync::mpsc::{Receiver, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

use super::{STALE, TICK, Worker};
use crate::{
    FRAME_SAMPLES, VoiceError,
    codec::{Decoder, gains},
    device::Speakers,
    packet::{Heard, Received, is_newer},
    stages::PlaybackStage,
    state::{Choice, Counters, Hearing, Scene},
};

/// Frames kept per speaker to ride out uneven arrival; a fourth pushes out the oldest.
const JITTER_FRAMES: usize = 3;
/// Speakers played at once; a packet from one more new speaker is ignored.
const MAX_SPEAKERS: usize = 64;
/// Packets taken after the first before a frame is mixed.
const MORE_PER_FRAME: usize = 12;
/// How long to wait for a packet while a speaker still has frames to play.
const BUSY_WAIT: Duration = Duration::from_millis(1);
/// How loud a voice on a channel plays, on each side.
const CHANNEL_GAIN: f32 = 0.8;
/// The speakers close once nothing was audible for this long.
const CLOSE_AFTER: Duration = Duration::from_secs(1);
/// Past this many frames lost in a row a speaker's decoder starts afresh: what it remembers is
/// too old to help.
const RESET_AFTER_MISSING: u32 = 10;
/// The whole of a percentage.
const PERCENT: f32 = 100.0;
/// A speaker silent this long is forgotten, decoder and all: the next frame starts afresh.
const FORGET_SILENT: Duration = Duration::from_secs(5);

/// A packet as the network worker received it.
pub(crate) struct Arrival {
    pub(crate) at: Instant,
    pub(crate) received: Received,
}

struct Speaker {
    decoder: Decoder,
    last: Option<u32>,
    /// How their last packet was heard.
    heard: Heard,
    /// How loud the server says this game hears them, in percent.
    volume: u8,
    /// When their last packet arrived.
    heard_at: Instant,
    /// Decoded frames and when their packets arrived, oldest first.
    frames: VecDeque<(Instant, Vec<f32>)>,
}

impl Speaker {
    fn queue(&mut self, at: Instant, frame: Vec<f32>) {
        if self.frames.len() >= JITTER_FRAMES {
            self.frames.pop_front();
        }
        self.frames.push_back((at, frame));
    }
}

/// One mixed stereo frame (left and right interleaved), and who is in it.
pub(crate) struct Mixed {
    pub(crate) stereo: Vec<f32>,
    pub(crate) speakers: Vec<u64>,
}

#[derive(Default)]
pub(crate) struct Mixer {
    speakers: HashMap<u64, Speaker>,
}

impl Mixer {
    fn has_frames(&self) -> bool {
        self.speakers.values().any(|s| !s.frames.is_empty())
    }

    /// Takes one packet: decoded into its speaker's queue unless it is late, not newer than
    /// that speaker's last, or from one speaker too many. A single frame lost before it is
    /// filled in by the codec.
    fn accept(
        &mut self,
        arrival: Arrival,
        now: Instant,
        counters: &Counters,
    ) -> Result<(), VoiceError> {
        if now.saturating_duration_since(arrival.at) >= STALE {
            Counters::add(&counters.late);
            return Ok(());
        }
        let Received {
            speaker,
            heard,
            volume,
            packet,
        } = arrival.received;
        if !self.speakers.contains_key(&speaker) {
            if self.speakers.len() >= MAX_SPEAKERS {
                return Ok(());
            }
            let decoder = Decoder::new()?;
            let fresh = Speaker {
                decoder,
                last: None,
                heard,
                volume,
                heard_at: arrival.at,
                frames: VecDeque::new(),
            };
            self.speakers.insert(speaker, fresh);
            Counters::add(&counters.speakers_heard);
        }
        let Some(state) = self.speakers.get_mut(&speaker) else {
            return Ok(());
        };
        let sequence = packet.sequence();
        if state.last.is_some_and(|last| !is_newer(last, sequence)) {
            Counters::add(&counters.late);
            return Ok(());
        }
        let missing = state
            .last
            .map_or(0, |last| sequence.wrapping_sub(last).wrapping_sub(1));
        if missing == 1 {
            let filled = state.decoder.conceal()?;
            state.queue(arrival.at, filled);
            Counters::add(&counters.concealed);
        } else if missing > RESET_AFTER_MISSING {
            state.decoder.reset()?;
            state.frames.clear();
        }
        state.last = Some(sequence);
        state.heard = heard;
        state.volume = volume;
        state.heard_at = arrival.at;
        let frame = state.decoder.decode(&packet)?;
        state.queue(arrival.at, frame);
        Ok(())
    }

    /// Waits for the next packet, then takes those already waiting behind it, so that speakers
    /// whose packets arrived together play in the same frame. Returns the packets that could
    /// not be decoded.
    fn collect(&mut self, arrivals: &Receiver<Arrival>, counters: &Counters) -> Vec<VoiceError> {
        let wait = if self.has_frames() { BUSY_WAIT } else { TICK };
        let first = match arrivals.recv_timeout(wait) {
            Ok(arrival) => arrival,
            Err(RecvTimeoutError::Timeout) => return Vec::new(),
            Err(RecvTimeoutError::Disconnected) => {
                // Nothing will arrive any more; keep the pace of the frames still queued.
                thread::sleep(wait);
                return Vec::new();
            }
        };
        let now = Instant::now();
        std::iter::once(first)
            .chain(arrivals.try_iter().take(MORE_PER_FRAME))
            .filter_map(|arrival| self.accept(arrival, now, counters).err())
            .collect()
    }

    /// Forgets the speakers silent for [`FORGET_SILENT`] with nothing left to play.
    fn forget_silent(&mut self, now: Instant, stage: &mut dyn PlaybackStage) {
        let gone: Vec<u64> = self
            .speakers
            .iter()
            .filter(|(_, speaker)| {
                speaker.frames.is_empty()
                    && now.saturating_duration_since(speaker.heard_at) >= FORGET_SILENT
            })
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            self.speakers.remove(&id);
            stage.forget(id);
        }
    }

    /// The next frame, or none when nothing is audible. Without a scene nothing can be placed:
    /// everything queued is dropped.
    fn mix(
        &mut self,
        scene: Option<&Scene>,
        hearings: &HashMap<u64, Hearing>,
        stage: &mut dyn PlaybackStage,
        now: Instant,
    ) -> Option<Mixed> {
        let Some(scene) = scene else {
            for speaker in self.speakers.values_mut() {
                speaker.frames.clear();
            }
            return None;
        };
        self.forget_silent(now, stage);
        let mut stereo = vec![0.0f32; FRAME_SAMPLES * 2];
        let mut speakers = Vec::new();
        for (id, speaker) in &mut self.speakers {
            speaker
                .frames
                .retain(|(at, _)| now.saturating_duration_since(*at) < STALE);
            let Some((_, mut frame)) = speaker.frames.pop_front() else {
                continue;
            };
            let hearing = hearings.get(id).copied().unwrap_or_default();
            if hearing.muted {
                continue;
            }
            let [left, right] = match speaker.heard {
                Heard::Channel => [CHANNEL_GAIN; 2],
                // Where the game shows the speaker, else where the server says they are: one
                // behind a wall is heard from there with no stand-in.
                Heard::Near { range, at } => {
                    let position = scene.speakers.get(id).copied().unwrap_or(at);
                    gains((scene.position, scene.facing), position, range)
                }
            };
            let loudness =
                f32::from(speaker.volume) / PERCENT * f32::from(hearing.volume) / PERCENT;
            if (left <= 0.0 && right <= 0.0) || loudness <= 0.0 {
                continue;
            }
            stage.speaker(*id, &mut frame);
            speakers.push(*id);
            for ([l, r], sample) in stereo.as_chunks_mut::<2>().0.iter_mut().zip(&frame) {
                *l += sample * left * loudness;
                *r += sample * right * loudness;
            }
        }
        (!speakers.is_empty()).then_some(Mixed { stereo, speakers })
    }
}

/// The open speakers and the device the player had chosen when they opened.
struct Output {
    device: Speakers,
    chosen: Option<Choice>,
}

/// Plays `stereo` on the speakers `chosen`, opening them (again) when they are not open or the
/// player chose others since; why not, as a line for the player.
fn emit(output: &mut Option<Output>, chosen: Option<Choice>, stereo: &[f32]) -> Result<(), String> {
    if output.as_ref().is_some_and(|open| open.chosen != chosen) {
        *output = None;
    }
    let open = match output {
        Some(open) => open,
        None => match Speakers::open(chosen.as_ref()) {
            Ok(device) => output.insert(Output { device, chosen }),
            Err(error) => return Err(format!("Voice cannot play: {error}.")),
        },
    };
    open.device
        .play(stereo)
        .map_err(|error| format!("Voice playback stopped: {error}."))
}

pub(super) fn play(
    worker: &Worker,
    arrivals: &Receiver<Arrival>,
    mut stage: Box<dyn PlaybackStage>,
) {
    let mut mixer = Mixer::default();
    let mut output: Option<Output> = None;
    let mut last_audible = Instant::now();
    let counters = worker.voice.counting();
    while !worker.stopping() {
        for error in mixer.collect(arrivals, counters) {
            tracing::debug!("dropped a voice packet: {error}");
        }
        let now = Instant::now();
        let scene = worker.voice.fresh_scene(now);
        let hearings = worker.voice.hearings();
        let Some(mut mixed) = mixer.mix(scene.as_deref(), &hearings, stage.as_mut(), now) else {
            if now.saturating_duration_since(last_audible) >= CLOSE_AFTER {
                output = None;
            }
            continue;
        };
        last_audible = now;
        for speaker in &mixed.speakers {
            worker.voice.heard(*speaker, now);
        }
        let settings = worker.voice.settings().0;
        stage.output(&mut mixed.stereo, settings.volume_percent);
        if let Err(message) = emit(&mut output, settings.output, &mixed.stereo) {
            if !worker.stopping() {
                worker.say(message);
            }
            return;
        }
    }
}

#[cfg(test)]
mod tests {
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
        let far = [RANGE, 0.0, 0.0];
        let shown = scene(&[(1, [2.0, 0.0, 0.0])]);
        // Silence 5 m away is audible (the gains count, not the samples): speaker 1 where the
        // game shows them, speaker 2 (not shown) where the server says.
        let mixed = mixer.mix(Some(&shown), &none, &mut stage, now).unwrap();
        assert_eq!(mixed.stereo.len(), FRAME_SAMPLES * 2);
        let mut speakers = mixed.speakers;
        speakers.sort_unstable();
        assert_eq!(speakers, [1, 2]);
        // Nothing left to play.
        assert!(mixer.mix(Some(&shown), &none, &mut stage, now).is_none());

        // Out of range where the server says the speaker is: not audible.
        give(
            &mut mixer,
            heard(2, packet(&mut encoder, 3), near(RANGE, far)),
        );
        assert!(mixer.mix(Some(&shown), &none, &mut stage, now).is_none());

        // Out of range for one range, within a longer one the server says it carries.
        give(
            &mut mixer,
            heard(2, packet(&mut encoder, 4), near(60.0, far)),
        );
        assert!(mixer.mix(Some(&shown), &none, &mut stage, now).is_some());

        // Silent long enough: forgotten, by the stage too.
        let later = Instant::now() + FORGET_SILENT;
        assert!(mixer.mix(Some(&shown), &none, &mut stage, later).is_none());
        assert!(mixer.speakers.is_empty());
        stage.0.sort_unstable();
        assert_eq!(stage.0, [1, 2]);
        let far = scene(&[]);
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
}
