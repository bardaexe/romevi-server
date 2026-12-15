// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::report;
use crate::{
    DEFAULT_RADIUS, FRAME_SAMPLES,
    codec::{Decoder, gains},
    control,
    device::Output,
    packet::Received,
    speech::Utterance,
};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError},
    },
    time::{Duration, Instant},
};

pub(super) enum Audio {
    Peer(Instant, Received),
    Companion {
        speaker: u64,
        utterance: u64,
        speech: Utterance,
    },
}
struct Speaker {
    decoder: Decoder,
    frames: VecDeque<(Instant, Vec<f32>)>,
    sequence: Option<u32>,
}
struct Talking {
    speaker: u64,
    utterance: u64,
    speech: Utterance,
    cursor: usize,
    started: Option<Instant>,
}

pub(super) fn run(receiver: Receiver<Audio>, stop: Arc<AtomicBool>) {
    let mut device = None;
    let mut peers = BTreeMap::<u64, Speaker>::new();
    let mut talking: Option<Talking> = None;
    while !stop.load(Ordering::Acquire) {
        if !receive(&receiver, &mut peers, &mut talking) {
            break;
        }
        let scene = control::state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .scene
            .clone()
            .filter(|(at, _)| at.elapsed() < Duration::from_secs(2))
            .map(|(_, scene)| scene);
        let Some(scene) = scene else {
            for peer in peers.values_mut() {
                peer.frames.clear();
            }
            talking = None;
            control::state()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .lips = None;
            continue;
        };
        let mut mixed = vec![0.0f32; FRAME_SAMPLES * 2];
        let mut audible = false;
        peers.retain(|speaker, _| scene.speakers.contains_key(speaker));
        for (speaker, peer) in &mut peers {
            while peer
                .frames
                .front()
                .is_some_and(|(at, _)| at.elapsed() >= Duration::from_millis(200))
            {
                peer.frames.pop_front();
            }
            if let Some((_, samples)) = peer.frames.pop_front()
                && let Some(position) = scene.speakers.get(speaker)
            {
                let volume = gains((scene.listener, scene.heading), *position, DEFAULT_RADIUS);
                mix(&mut mixed, &samples, volume);
                audible |= volume.iter().any(|v| *v > 0.0);
            }
        }
        if let Some(speech) = &mut talking {
            if let Some(position) = scene.speakers.get(&speech.speaker) {
                let volume = gains((scene.listener, scene.heading), *position, DEFAULT_RADIUS);
                let end = (speech.cursor + FRAME_SAMPLES).min(speech.speech.samples.len());
                let samples: Vec<_> = speech.speech.samples[speech.cursor..end]
                    .iter()
                    .map(|sample| f32::from(*sample) / 32768.0)
                    .collect();
                mix(&mut mixed, &samples, volume);
                audible |= volume.iter().any(|v| *v > 0.0);
                if speech.started.is_none() {
                    let now = Instant::now();
                    speech.started = Some(now);
                    control::state()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .lips = Some(control::LipSync {
                        utterance: speech.utterance,
                        started: now,
                        visemes: speech.speech.visemes.clone(),
                    });
                }
                speech.cursor = end;
            } else {
                speech.cursor = speech.speech.samples.len();
            }
        }
        if audible {
            if device.is_none() {
                match Output::open() {
                    Ok(output) => device = Some(output),
                    Err(error) => {
                        report(format!("Voice playback unavailable: {error}"));
                        break;
                    }
                }
            }
            for sample in &mut mixed {
                *sample = sample.clamp(-1.0, 1.0);
            }
            if let Some(device) = &mut device
                && let Err(error) = device.play(&mixed)
            {
                report(format!("Voice playback failed: {error}"));
                break;
            }
        } else if talking.is_some() {
            std::thread::sleep(Duration::from_millis(crate::FRAME_MS));
        }
        if talking
            .as_ref()
            .is_some_and(|speech| speech.cursor >= speech.speech.samples.len())
        {
            talking = None;
            control::state()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .lips = None;
        }
    }
    control::state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .lips = None;
}

/// Collect the ready packets before producing one mixed output frame, so peers
/// received in the same network batch play together rather than taking turns.
fn receive(
    receiver: &Receiver<Audio>,
    peers: &mut BTreeMap<u64, Speaker>,
    talking: &mut Option<Talking>,
) -> bool {
    let first = match receiver.recv_timeout(Duration::from_millis(
        if talking.is_some() || peers.values().any(|p| !p.frames.is_empty()) {
            1
        } else {
            40
        },
    )) {
        Ok(audio) => audio,
        Err(RecvTimeoutError::Timeout) => return true,
        Err(RecvTimeoutError::Disconnected) => return false,
    };
    // The channel holds twelve messages; cap draining even if producers are busy.
    for audio in std::iter::once(first).chain(receiver.try_iter().take(12)) {
        match audio {
            Audio::Peer(at, received) if at.elapsed() < Duration::from_millis(200) => {
                if peers.len() >= 64 && !peers.contains_key(&received.speaker) {
                    continue;
                }
                if let std::collections::btree_map::Entry::Vacant(slot) =
                    peers.entry(received.speaker)
                {
                    match Decoder::new() {
                        Ok(decoder) => {
                            slot.insert(Speaker {
                                decoder,
                                frames: VecDeque::new(),
                                sequence: None,
                            });
                        }
                        Err(error) => {
                            report(error.to_string());
                            continue;
                        }
                    }
                }
                let Some(peer) = peers.get_mut(&received.speaker) else {
                    continue;
                };
                let seq = received.packet.sequence();
                if peer.sequence.is_some_and(|last| {
                    seq.wrapping_sub(last) == 0 || seq.wrapping_sub(last) >= (1 << 31)
                }) {
                    continue;
                }
                peer.sequence = Some(seq);
                match peer.decoder.decode(&received.packet) {
                    Ok(samples) => {
                        if peer.frames.len() == 3 {
                            peer.frames.pop_front();
                        }
                        peer.frames.push_back((at, samples));
                    }
                    Err(error) => report(format!("Voice decode failed: {error}")),
                }
            }
            Audio::Companion {
                speaker,
                utterance,
                speech,
            } => {
                *talking = Some(Talking {
                    speaker,
                    utterance,
                    speech,
                    cursor: 0,
                    started: None,
                });
            }
            Audio::Peer(_, _) => {}
        }
    }
    true
}

fn mix(stereo: &mut [f32], mono: &[f32], volume: [f32; 2]) {
    for (out, sample) in stereo.chunks_exact_mut(2).zip(mono) {
        out[0] += sample * volume[0];
        out[1] += sample * volume[1];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::Encoder;

    #[test]
    fn ready_speakers_are_collected_for_the_same_output_frame() {
        let (sender, receiver) = std::sync::mpsc::sync_channel(12);
        let mut encoder = Encoder::new().unwrap();
        for speaker in [10, 20] {
            let packet = encoder.encode(1, &[0; FRAME_SAMPLES]).unwrap();
            sender
                .send(Audio::Peer(Instant::now(), Received { speaker, packet }))
                .unwrap();
        }
        let mut peers = BTreeMap::new();
        assert!(receive(&receiver, &mut peers, &mut None));
        assert_eq!(peers.len(), 2);
        assert!(peers.values().all(|speaker| speaker.frames.len() == 1));
        assert!(receiver.try_recv().is_err());
    }
}
