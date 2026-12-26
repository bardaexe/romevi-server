// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Voice recordings played to players, carried out: the files read a packet at a time (never
//! whole into memory), the frames sent as the relay sends a
//! player's, and the resources told when one ends. One thread, started with the first playback,
//! sleeps while nothing plays. The rules are `super::playback`'s.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use romevi_session::datagram::voice::{self, Relayed};
use romevi_session::resource::Event;
use romevi_voice::clip::ClipReader;

use super::playback::{Playbacks, Shape, speaker_of};
use super::relay::Presence;
use super::whereabouts::Picture;
use crate::app::Hub;
use crate::net::traffic::Lane;
use crate::world::voice::playback::{Asked, PLAYBACK_ENDED};

/// The longest the thread sleeps before it looks again, while something plays.
const MOST_SLEEP: Duration = Duration::from_millis(40);
/// How long the thread waits for a playback while nothing plays, before it looks whether the
/// server is still there.
const IDLE: Duration = Duration::from_secs(1);
/// Frames of voice a second, to start a playback some seconds in.
const FRAMES_PER_SECOND: f64 = 25.0;

type Reader = ClipReader<BufReader<File>>;
/// The frames due in a turn, each with the player it goes to; and the playbacks that ended, and
/// why.
type Due = (Vec<(u64, Vec<u8>)>, Vec<(u64, &'static str)>);

#[derive(Default)]
struct State {
    playbacks: Playbacks,
    readers: BTreeMap<u64, Reader>,
    /// The next sequence of each playback's frames.
    sequences: BTreeMap<u64, u32>,
    /// The thread runs.
    started: bool,
}

impl State {
    /// Playback `id` is over: its file is closed.
    fn forget(&mut self, id: u64) {
        self.readers.remove(&id);
        self.sequences.remove(&id);
    }
}

/// The playbacks under way and their files, shared by the resources' calls and the thread.
#[derive(Default)]
pub(crate) struct Playing {
    state: Mutex<State>,
    wake: Condvar,
}

impl Playing {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Hub {
    /// Plays a voice recording as `asked` says: its number, or why not (no voice on this server,
    /// an effect not defined, a file that is not a clip, too many playing).
    pub(crate) fn voice_play(self: &Arc<Self>, asked: Asked) -> Result<u64, String> {
        let effects = self
            .voice_talk(|talk| talk.effects.defined().keys().cloned().collect::<Vec<_>>())
            .ok_or("the server has no voice (set voice_radius)")?;
        if let Some(effect) = &asked.effect
            && !effects.contains(effect)
        {
            return Err(format!("`{effect}` is not a voice effect"));
        }
        let file = File::open(&asked.file).map_err(|_| "the recording could not be read")?;
        let mut reader = ClipReader::new(BufReader::new(file))
            .map_err(|_| "that file is not a voice recording")?;
        let skip = (asked.from_seconds.max(0.0) * FRAMES_PER_SECOND) as u64;
        for _ in 0..skip {
            if !matches!(reader.next_packet(), Ok(Some(_))) {
                break;
            }
        }
        let mut state = self.playing.lock();
        let shape = Shape {
            volume: asked.volume,
            effect: asked.effect,
            recordable: asked.recordable,
        };
        let id = state
            .playbacks
            .add(&asked.resource, asked.audience, shape, Instant::now())?;
        state.readers.insert(id, reader);
        if !std::mem::replace(&mut state.started, true) {
            let hub = Arc::downgrade(self);
            let started = std::thread::Builder::new()
                .name("romevi-voice-playback".into())
                .spawn(move || run(&hub));
            state.started = started.is_ok();
        }
        drop(state);
        self.playing.wake.notify_one();
        Ok(id)
    }

    /// Ends playback `id` of `resource`: whether it was playing. The resources hear it ended.
    pub(crate) fn voice_stop_playback(&self, resource: &str, id: u64) -> bool {
        let stopped = {
            let mut state = self.playing.lock();
            let stopped = state.playbacks.stop(resource, id);
            state.forget(id);
            stopped
        };
        if stopped {
            self.tell_ended(&[(id, "stopped")]);
        }
        stopped
    }

    /// Whether playback `id` is playing.
    pub(crate) fn voice_playing(&self, id: u64) -> bool {
        self.playing.lock().playbacks.playing(id)
    }

    /// `resource` stopped: its playbacks end.
    pub(crate) fn voice_playbacks_stopped(&self, resource: &str) {
        let mut state = self.playing.lock();
        for id in state.playbacks.resource_stopped(resource) {
            state.forget(id);
        }
    }

    fn tell_ended(&self, ended: &[(u64, &'static str)]) {
        let events = ended
            .iter()
            .filter_map(|(id, reason)| {
                let args = vec![serde_json::json!(id), serde_json::json!(reason)];
                Some((0, Event::new(PLAYBACK_ENDED, args).ok()?))
            })
            .collect();
        if let Some(service) = self.resources.get() {
            service.events(events);
        }
    }

    /// One turn: the frames due now, read, routed and sent. Without any nobody is looked at.
    pub(in crate::net) fn play_turn(&self, now: Instant) {
        let next = self.playing.lock().playbacks.next_due();
        if next.is_none_or(|at| at > now) {
            return;
        }
        // Before the playbacks are locked: making the picture takes the world's lock.
        let picture = self.picture_at(now, false);
        let (frames, ended) = self.due_frames(&mut self.playing.lock(), now, &picture.placed());
        self.send_frames(frames, &picture);
        self.tell_ended(&ended);
    }

    /// The frames due at `now`, each with the player it goes to; and the playbacks that ended.
    fn due_frames(&self, state: &mut State, now: Instant, roster: &[Presence]) -> Due {
        let (mut packets, mut ended) = (BTreeMap::new(), Vec::new());
        for owed in state.playbacks.due(now) {
            let Some(reader) = state.readers.get_mut(&owed.id) else {
                continue;
            };
            match read(reader, owed.skip, owed.send) {
                Ok(read) if read.is_empty() => ended.push((owed.id, "finished")),
                Ok(read) => {
                    packets.insert(owed.id, read);
                }
                Err(()) => ended.push((owed.id, "missing")),
            }
        }
        for (id, _) in &ended {
            state.playbacks.end(*id);
            state.forget(*id);
        }
        let ids: Vec<u64> = packets.keys().copied().collect();
        let routed = state.playbacks.listeners(&ids, roster);
        let mut frames = Vec::new();
        for (id, read) in packets {
            let Some(playback) = state.playbacks.get(id) else {
                continue;
            };
            let effect = self.effect_id(playback.effect.as_deref());
            let sequence = state.sequences.entry(id).or_insert(1);
            for speech in read {
                for (player, heard) in routed.get(&id).into_iter().flatten() {
                    let frame = Relayed {
                        speaker: speaker_of(id),
                        heard: *heard,
                        sequence: *sequence,
                        volume: playback.volume,
                        effect,
                        recordable: playback.recordable,
                        speech: &speech,
                    };
                    if let Ok(bytes) = voice::relay(&frame) {
                        frames.push((*player, bytes));
                    }
                }
                *sequence = sequence.wrapping_add(1).max(1);
            }
        }
        (frames, ended)
    }

    /// The id a frame carries for effect `name`.
    fn effect_id(&self, name: Option<&str>) -> u8 {
        let Some(name) = name else {
            return romevi_session::voice_effect::NO_EFFECT;
        };
        self.voice_talk(|talk| talk.effects.defined().get(name).map(|effect| effect.id))
            .flatten()
            .unwrap_or(romevi_session::voice_effect::NO_EFFECT)
    }

    /// Sends each frame to its player's connection.
    fn send_frames(&self, frames: Vec<(u64, Vec<u8>)>, picture: &Picture) {
        let sends: Vec<(romevi_quic::Connection, Vec<u8>)> = {
            let links = self.links.read().unwrap_or_else(PoisonError::into_inner);
            frames
                .into_iter()
                .filter_map(|(player, frame)| {
                    let number = picture.seated(player)?.connection;
                    Some((links.by_number.get(&number)?.clone(), frame))
                })
                .collect()
        };
        for (quic, frame) in sends {
            if quic.send_datagram(&frame).is_ok() {
                self.traffic.sent(Lane::Voice, frame.len());
            }
        }
    }
}

/// Skips `skip` packets of `reader`, then reads up to `send`: none at the end of the file.
fn read(reader: &mut Reader, skip: u64, send: u64) -> Result<Vec<Vec<u8>>, ()> {
    for _ in 0..skip {
        if reader.next_packet().map_err(|_| ())?.is_none() {
            return Ok(Vec::new());
        }
    }
    let mut read = Vec::new();
    for _ in 0..send {
        match reader.next_packet().map_err(|_| ())? {
            Some(packet) => read.push(packet),
            None => break,
        }
    }
    Ok(read)
}

/// The thread: a turn whenever a frame is due, asleep while nothing plays; it ends with the
/// server.
fn run(hub: &Weak<Hub>) {
    while let Some(server) = hub.upgrade() {
        server.play_turn(Instant::now());
        // Asked with the lock that waits, so a playback that starts meanwhile is not missed.
        let state = server.playing.lock();
        let wait = match state.playbacks.next_due() {
            Some(at) => at.saturating_duration_since(Instant::now()).min(MOST_SLEEP),
            None => IDLE,
        };
        let woken = server.playing.wake.wait_timeout(state, wait);
        drop(woken);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_voice::clip::ClipWriter;

    /// A clip of `frames` frames, written to a file of its own, removed afterwards.
    struct Clip(std::path::PathBuf);

    impl Clip {
        fn new(frames: usize) -> Self {
            let path = std::env::temp_dir().join(format!(
                "romevi-playback-test-{}-{frames}.ogg",
                std::process::id()
            ));
            let mut writer = ClipWriter::new().unwrap();
            let mut bytes = writer.take();
            for _ in 0..frames {
                writer.frame(&[0.1; romevi_voice::FRAME_SAMPLES]).unwrap();
                bytes.extend(writer.take());
            }
            bytes.extend(writer.finish().unwrap());
            std::fs::write(&path, bytes).unwrap();
            Self(path)
        }

        fn reader(&self) -> Reader {
            ClipReader::new(BufReader::new(File::open(&self.0).unwrap())).unwrap()
        }
    }

    impl Drop for Clip {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn a_file_is_read_a_few_packets_at_a_time_and_skipped_when_late() {
        let clip = Clip::new(10);
        let mut reader = clip.reader();
        assert_eq!(read(&mut reader, 0, 3).unwrap().len(), 3);
        assert_eq!(read(&mut reader, 4, 3).unwrap().len(), 3, "four skipped");
        assert!(read(&mut reader, 0, 3).unwrap().is_empty(), "the end");
    }
}
