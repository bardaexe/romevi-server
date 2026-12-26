// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The playback worker: decodes what arrives, keeps a short queue per speaker, and mixes every
//! audible speaker into one stereo frame: a voice near the player placed where the game shows
//! its speaker (or where the server says they are) and faded out at its range, a voice on a
//! channel at full volume in the middle; each through the effect the server names, as loud as
//! the server and this game's scripts say, and none a script muted here. While the game is recorded, a
//! second frame beside it holds only the speakers who let the server record them.
use std::{
    collections::{HashMap, VecDeque},
    sync::mpsc::{Receiver, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

use super::{STALE, TICK, Worker, output::Output};
use crate::{
    FRAME_SAMPLES, VoiceError,
    codec::{Decoder, EVEN_CURVE, gains_curved},
    device::Speakers,
    effects::{Chains, Table},
    packet::{Heard, Received, is_newer},
    speech::Spoken,
    stages::PlaybackStage,
    state::{Choice, Counters, Hearing, Scene},
};
use romevi_session::voice_effect::{EVEN_FADE, VoiceEffect};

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

/// A decoded frame waiting to be played.
struct Queued {
    /// When its packet arrived.
    at: Instant,
    samples: Vec<f32>,
    recordable: bool,
}

struct Speaker {
    decoder: Decoder,
    last: Option<u32>,
    /// When their last packet arrived.
    arrived: Instant,
    /// How their last packet was heard.
    heard: Heard,
    /// How loud the server says this game hears them, in percent.
    volume: u8,
    /// The effect their last packet is heard through, by id.
    effect: u8,
    /// Whether their last packet, and the last frame played, may be recorded.
    recordable: bool,
    played_recordable: bool,
    /// Decoded frames, oldest first.
    frames: VecDeque<Queued>,
}

impl Speaker {
    fn queue(&mut self, at: Instant, samples: Vec<f32>, recordable: bool) {
        if self.frames.len() >= JITTER_FRAMES {
            self.frames.pop_front();
        }
        self.frames.push_back(Queued {
            at,
            samples,
            recordable,
        });
    }

    /// How loud they are on each side, as `hearing` and `scene` have it, their voice near
    /// fading by `curve`; none when this game does not hear them. `place`: where the game shows
    /// them; else they are where the server says, so one behind a wall is heard from there with
    /// no stand-in.
    fn loudness(
        &self,
        hearing: Hearing,
        scene: &Scene,
        place: Option<&[f32; 3]>,
        curve: f32,
    ) -> Option<[f32; 2]> {
        if hearing.muted {
            return None;
        }
        let sides = match self.heard {
            Heard::Channel => [CHANNEL_GAIN; 2],
            Heard::Near { range, at } => {
                let position = *place.unwrap_or(&at);
                gains_curved((scene.position, scene.facing), position, range, curve)
            }
        };
        let loudness = f32::from(self.volume) / PERCENT * f32::from(hearing.volume) / PERCENT;
        let audible = loudness > 0.0 && sides.iter().any(|side| *side > 0.0);
        audible.then(|| sides.map(|side| side * loudness))
    }
}

/// How the volume of a voice heard near falls over distance: the exponent of `effect`'s fade.
fn curve(effect: Option<&VoiceEffect>) -> f32 {
    effect.map_or(EVEN_CURVE, |effect| {
        f32::from(effect.fade) / f32::from(EVEN_FADE)
    })
}

/// Adds `samples` to the `stereo` frame, as loud on each side as `sides` says.
fn add(stereo: &mut [f32], samples: &[f32], [left, right]: [f32; 2]) {
    for ([l, r], sample) in stereo.as_chunks_mut::<2>().0.iter_mut().zip(samples) {
        *l += sample * left;
        *r += sample * right;
    }
}

/// One mixed stereo frame (left and right interleaved), and who speaks in it (not those of whom
/// only an effect's tail is left).
pub(crate) struct Mixed {
    pub(crate) stereo: Vec<f32>,
    /// The same with only the speakers who let the server record them; empty while the game is not
    /// recorded ([`Mixer::recorded`]).
    pub(crate) recorded: Vec<f32>,
    /// Who was heard, and with what.
    pub(crate) speakers: Vec<Spoken>,
}

pub(crate) struct Mixer {
    speakers: HashMap<u64, Speaker>,
    /// The voices heard through an effect.
    chains: Chains,
    /// The game is recorded: a second frame is mixed beside the one that plays.
    pub(crate) recorded: bool,
}

impl Default for Mixer {
    /// Everything the effects need is set aside here, before any voice plays.
    fn default() -> Self {
        Self {
            speakers: HashMap::new(),
            chains: Chains::new(MAX_SPEAKERS),
            recorded: false,
        }
    }
}

impl Mixer {
    /// Whether a frame waits, or an effect's tail is still to play.
    fn has_frames(&self) -> bool {
        self.chains.any() || self.speakers.values().any(|s| !s.frames.is_empty())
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
            effect,
            recordable,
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
                arrived: arrival.at,
                heard,
                volume,
                effect,
                recordable,
                played_recordable: false,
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
            // Made from the frames on both its sides: recorded only if both may be.
            state.queue(arrival.at, filled, state.recordable && recordable);
            Counters::add(&counters.concealed);
        } else if missing > RESET_AFTER_MISSING {
            state.decoder.reset()?;
            state.frames.clear();
        }
        state.last = Some(sequence);
        state.arrived = arrival.at;
        state.heard = heard;
        state.volume = volume;
        state.effect = effect;
        state.recordable = recordable;
        let frame = state.decoder.decode(&packet)?;
        state.queue(arrival.at, frame, recordable);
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
                    && now.saturating_duration_since(speaker.arrived) >= FORGET_SILENT
            })
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            self.speakers.remove(&id);
            self.chains.release(id);
            stage.forget(id);
        }
    }

    /// The next frame, or none when nothing is audible. Without a scene nothing can be placed:
    /// everything queued is dropped.
    fn mix(
        &mut self,
        scene: Option<&Scene>,
        hearings: &HashMap<u64, Hearing>,
        effects: &Table,
        stage: &mut dyn PlaybackStage,
        now: Instant,
    ) -> Option<Mixed> {
        let Some(scene) = scene else {
            for speaker in self.speakers.values_mut() {
                speaker.frames.clear();
            }
            self.chains.release_all();
            return None;
        };
        self.forget_silent(now, stage);
        let mut stereo = vec![0.0f32; FRAME_SAMPLES * 2];
        let mut recorded = vec![0.0f32; if self.recorded { FRAME_SAMPLES * 2 } else { 0 }];
        let mut speakers = Vec::new();
        let mut audible = false;
        for (id, speaker) in &mut self.speakers {
            speaker
                .frames
                .retain(|frame| now.saturating_duration_since(frame.at) < STALE);
            let frame = speaker.frames.pop_front();
            if frame.is_none() && !self.chains.holds(*id) {
                continue;
            }
            let hearing = hearings.get(id).copied().unwrap_or_default();
            let effect = effects.get(speaker.effect);
            let place = scene.speakers.get(id);
            let Some(sides) = speaker.loudness(hearing, scene, place, curve(effect)) else {
                self.chains.release(*id);
                continue;
            };
            if let Some(Queued {
                mut samples,
                recordable,
                ..
            }) = frame
            {
                let spoken = Spoken::of(*id, self.recorded && recordable, &samples);
                stage.speaker(*id, &mut samples);
                self.chains.speak(*id, effect, &mut samples);
                speakers.push(spoken);
                add(&mut stereo, &samples, sides);
                speaker.played_recordable = recordable;
                if recordable {
                    add(&mut recorded, &samples, sides);
                }
                audible = true;
            } else if let Some(tail) = self
                .chains
                .tail(*id, now.saturating_duration_since(speaker.arrived))
            {
                add(&mut stereo, tail, sides);
                if speaker.played_recordable {
                    add(&mut recorded, tail, sides);
                }
                audible = true;
            }
        }
        audible.then_some(Mixed {
            stereo,
            recorded,
            speakers,
        })
    }
}

pub(super) fn play(
    worker: &Worker,
    arrivals: &Receiver<Arrival>,
    mut stage: Box<dyn PlaybackStage>,
) {
    let mut mixer = Mixer::default();
    let mut output = Output::default();
    let mut last_audible = Instant::now();
    let counters = worker.voice.counting();
    while !worker.stopping() {
        for error in mixer.collect(arrivals, counters) {
            tracing::debug!("dropped a voice packet: {error}");
        }
        let now = Instant::now();
        let scene = worker.voice.fresh_scene(now);
        let hearings = worker.voice.hearings();
        let effects = worker.voice.effects();
        let sink = worker.voice.heard_sink();
        mixer.recorded = sink.is_some();
        let mixed = mixer.mix(scene.as_deref(), &hearings, &effects, stage.as_mut(), now);
        let Some(mut mixed) = mixed else {
            if now.saturating_duration_since(last_audible) >= CLOSE_AFTER {
                output.close();
            }
            continue;
        };
        last_audible = now;
        for spoken in &mixed.speakers {
            worker.voice.heard(*spoken, now);
        }
        let settings = worker.voice.settings().0;
        stage.output(&mut mixed.stereo, settings.volume_percent);
        if let Some(sink) = sink {
            stage.output(&mut mixed.recorded, settings.volume_percent);
            sink.voices(now, &mixed.recorded);
        }
        let open = |chosen: Option<&Choice>| Speakers::open(chosen);
        if let Some(message) = output.play(settings.output, &mixed.stereo, now, open)
            && !worker.stopping()
        {
            worker.say(message);
        }
    }
}

#[cfg(test)]
mod tests;
