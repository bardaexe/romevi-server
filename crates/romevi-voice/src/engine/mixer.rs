// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The playback worker: decodes what arrives, keeps a short queue per speaker, and mixes every
//! audible speaker into one stereo frame: a voice near the player placed by the scene and faded
//! out at its range, a voice on a channel at full volume in the middle.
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
    state::Scene,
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
    /// Decoded frames and when their packets arrived, oldest first.
    frames: VecDeque<(Instant, Vec<f32>)>,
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
    /// that speaker's last, or from one speaker too many.
    fn accept(&mut self, arrival: Arrival, now: Instant) -> Result<(), VoiceError> {
        if now.saturating_duration_since(arrival.at) >= STALE {
            return Ok(());
        }
        let Received {
            speaker,
            heard,
            packet,
        } = arrival.received;
        if !self.speakers.contains_key(&speaker) {
            if self.speakers.len() >= MAX_SPEAKERS {
                return Ok(());
            }
            let decoder = Decoder::new()?;
            self.speakers.insert(
                speaker,
                Speaker {
                    decoder,
                    last: None,
                    heard,
                    frames: VecDeque::new(),
                },
            );
        }
        let Some(state) = self.speakers.get_mut(&speaker) else {
            return Ok(());
        };
        if state
            .last
            .is_some_and(|last| !is_newer(last, packet.sequence()))
        {
            return Ok(());
        }
        state.last = Some(packet.sequence());
        state.heard = heard;
        let frame = state.decoder.decode(&packet)?;
        if state.frames.len() >= JITTER_FRAMES {
            state.frames.pop_front();
        }
        state.frames.push_back((arrival.at, frame));
        Ok(())
    }

    /// Waits for the next packet, then takes those already waiting behind it, so that speakers
    /// whose packets arrived together play in the same frame. Returns the packets that could
    /// not be decoded.
    fn collect(&mut self, arrivals: &Receiver<Arrival>) -> Vec<VoiceError> {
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
            .filter_map(|arrival| self.accept(arrival, now).err())
            .collect()
    }

    /// The next stereo frame (left and right interleaved), or none when nothing is audible.
    /// Without a scene nothing can be placed: everything queued is dropped. A speaker heard near
    /// who is not in the scene is forgotten; one heard on a channel needs no place.
    fn mix(&mut self, scene: Option<&Scene>, now: Instant) -> Option<Vec<f32>> {
        let Some(scene) = scene else {
            for speaker in self.speakers.values_mut() {
                speaker.frames.clear();
            }
            return None;
        };
        self.speakers.retain(|id, speaker| {
            speaker.heard == Heard::Channel || scene.speakers.contains_key(id)
        });
        let mut out = vec![0.0f32; FRAME_SAMPLES * 2];
        let mut audible = false;
        for (id, speaker) in &mut self.speakers {
            speaker
                .frames
                .retain(|(at, _)| now.saturating_duration_since(*at) < STALE);
            let Some((_, frame)) = speaker.frames.pop_front() else {
                continue;
            };
            let [left, right] = match speaker.heard {
                Heard::Channel => [CHANNEL_GAIN; 2],
                Heard::Near { range } => match scene.speakers.get(id) {
                    Some(&position) => gains((scene.position, scene.heading), position, range),
                    None => continue,
                },
            };
            if left <= 0.0 && right <= 0.0 {
                continue;
            }
            audible = true;
            for ([l, r], sample) in out.as_chunks_mut::<2>().0.iter_mut().zip(&frame) {
                *l += sample * left;
                *r += sample * right;
            }
        }
        if !audible {
            return None;
        }
        for sample in &mut out {
            *sample = sample.clamp(-1.0, 1.0);
        }
        Some(out)
    }
}

pub(super) fn play(worker: &Worker, arrivals: &Receiver<Arrival>) {
    let mut mixer = Mixer::default();
    let mut speakers: Option<Speakers> = None;
    let mut last_audible = Instant::now();
    while !worker.stopping() {
        for error in mixer.collect(arrivals) {
            tracing::debug!("dropped a voice packet: {error}");
        }
        let now = Instant::now();
        let scene = worker.voice.fresh_scene(now);
        let Some(frame) = mixer.mix(scene.as_deref(), now) else {
            if now.saturating_duration_since(last_audible) >= CLOSE_AFTER {
                speakers = None;
            }
            continue;
        };
        last_audible = now;
        let output = match &mut speakers {
            Some(output) => output,
            None => match Speakers::open() {
                Ok(output) => speakers.insert(output),
                Err(error) => {
                    if !worker.stopping() {
                        worker.say(format!("Voice cannot play: {error}."));
                    }
                    return;
                }
            },
        };
        if let Err(error) = output.play(&frame) {
            if !worker.stopping() {
                worker.say(format!("Voice playback stopped: {error}."));
            }
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{codec::Encoder, packet::Packet};
    use std::sync::mpsc::{TryRecvError, sync_channel};

    fn packet(encoder: &mut Encoder, sequence: u32) -> Packet {
        encoder.encode(&[0; FRAME_SAMPLES], sequence).unwrap()
    }

    /// How far voices carry in these tests, in metres.
    const RANGE: f32 = 30.0;

    fn arrival(speaker: u64, packet: Packet) -> Arrival {
        heard(speaker, packet, Heard::Near { range: RANGE })
    }

    fn heard(speaker: u64, packet: Packet, heard: Heard) -> Arrival {
        Arrival {
            at: Instant::now(),
            received: Received {
                speaker,
                heard,
                packet,
            },
        }
    }

    fn frames(mixer: &Mixer, speaker: u64) -> usize {
        mixer.speakers.get(&speaker).map_or(0, |s| s.frames.len())
    }

    #[test]
    fn ready_speakers_mix_together() {
        let mut encoder = Encoder::new().unwrap();
        let (send, arrivals) = sync_channel(12);
        send.try_send(arrival(1, packet(&mut encoder, 0))).unwrap();
        send.try_send(arrival(2, packet(&mut encoder, 0))).unwrap();
        let mut mixer = Mixer::default();
        assert!(mixer.collect(&arrivals).is_empty());
        assert_eq!((frames(&mixer, 1), frames(&mixer, 2)), (1, 1));
        assert!(matches!(arrivals.try_recv(), Err(TryRecvError::Empty)));
    }

    #[test]
    fn replays_are_dropped_on_arrival() {
        let mut encoder = Encoder::new().unwrap();
        let mut mixer = Mixer::default();
        let now = Instant::now();
        let mut take = |mixer: &mut Mixer, sequence| {
            mixer
                .accept(arrival(5, packet(&mut encoder, sequence)), now)
                .unwrap();
            frames(mixer, 5)
        };
        assert_eq!(take(&mut mixer, 10), 1);
        assert_eq!(take(&mut mixer, 10), 1);
        assert_eq!(take(&mut mixer, 9), 1);
        assert_eq!(take(&mut mixer, u32::MAX), 1);
        assert_eq!(take(&mut mixer, 11), 2);
        mixer.speakers.clear();
        assert_eq!(take(&mut mixer, u32::MAX), 1);
        assert_eq!(take(&mut mixer, 0), 2);
        // Only three frames wait; the oldest goes.
        assert_eq!(take(&mut mixer, 1), 3);
        assert_eq!(take(&mut mixer, 2), 3);
    }

    #[test]
    fn late_packets_and_extra_speakers_are_ignored() {
        let mut encoder = Encoder::new().unwrap();
        let mut mixer = Mixer::default();
        let now = Instant::now();
        let mut late = arrival(1, packet(&mut encoder, 0));
        late.at = now - STALE;
        mixer.accept(late, now).unwrap();
        assert_eq!(frames(&mixer, 1), 0);
        for speaker in 1..=MAX_SPEAKERS as u64 + 1 {
            mixer
                .accept(arrival(speaker, packet(&mut encoder, 0)), now)
                .unwrap();
        }
        assert_eq!(mixer.speakers.len(), MAX_SPEAKERS);
        assert_eq!(frames(&mixer, MAX_SPEAKERS as u64 + 1), 0);
    }

    #[test]
    fn the_scene_places_and_gates_every_voice() {
        let mut encoder = Encoder::new().unwrap();
        let mut mixer = Mixer::default();
        let now = Instant::now();
        for speaker in [1, 2] {
            mixer
                .accept(arrival(speaker, packet(&mut encoder, 0)), now)
                .unwrap();
        }
        // No scene: nothing plays and the queues empty.
        assert!(mixer.mix(None, now).is_none());
        assert!(!mixer.has_frames());

        for speaker in [1, 2] {
            mixer
                .accept(arrival(speaker, packet(&mut encoder, 1)), now)
                .unwrap();
        }
        let scene = Scene {
            position: [0.0; 3],
            heading: 0.0,
            speakers: HashMap::from([(1, [5.0, 0.0, 0.0])]),
        };
        // Silence placed 5 m away is audible (the gains count, not the samples); speaker 2 is
        // not in the scene and is forgotten.
        let frame = mixer.mix(Some(&scene), now).unwrap();
        assert_eq!(frame.len(), FRAME_SAMPLES * 2);
        assert!(frame.iter().all(|s| (-1.0..=1.0).contains(s)));
        assert!(!mixer.speakers.contains_key(&2));
        // Nothing left to play.
        assert!(mixer.mix(Some(&scene), now).is_none());

        // Out of range: not audible.
        mixer
            .accept(arrival(1, packet(&mut encoder, 2)), now)
            .unwrap();
        let far = Scene {
            speakers: HashMap::from([(1, [RANGE, 0.0, 0.0])]),
            ..scene
        };
        assert!(mixer.mix(Some(&far), now).is_none());

        // Out of range for one range, within a longer one the server says it carries.
        mixer
            .accept(
                heard(1, packet(&mut encoder, 3), Heard::Near { range: 60.0 }),
                now,
            )
            .unwrap();
        assert!(mixer.mix(Some(&far), now).is_some());
        // On a channel: heard from anywhere, even out of the scene.
        mixer
            .accept(heard(7, packet(&mut encoder, 1), Heard::Channel), now)
            .unwrap();
        assert!(mixer.mix(Some(&far), now).is_some());
        assert!(mixer.speakers.contains_key(&7));
    }
}
