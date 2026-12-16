// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the game and the voice workers share: push to talk, where everyone is, and a status
//! to show. Every call takes a short lock and returns; nothing here waits on a device or the
//! network, so the game's own threads may call it freely.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// How long a scene counts once set: after this the workers act as if there were none.
pub const SCENE_FRESH: Duration = Duration::from_secs(2);

/// The highest level a status shows: a frame at full scale.
const FULL_LEVEL: u8 = 100;
/// The magnitude of the loudest 16-bit sample (`i16::MIN`'s), the level's full scale.
const SAMPLE_FULL_SCALE: u32 = 32_768;

/// Where the listener is and where the voices are, as the game sees it now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    /// The listener's position, in metres.
    pub position: [f32; 3],
    /// The listener's heading, in radians.
    pub heading: f32,
    /// Each speaker the game can place, by player id.
    pub speakers: HashMap<u64, [f32; 3]>,
}

/// What the microphone is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Capture {
    #[default]
    Idle,
    Opening,
    /// Capturing; the frame's peak level, 0 to 100.
    Recording(u8),
    Unavailable,
}

/// A snapshot for the game to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// Voice is running.
    pub enabled: bool,
    /// The player's speech is going out now.
    pub transmitting: bool,
    /// Push to talk is held.
    pub held: bool,
    pub capture: Capture,
    /// A line for the player.
    pub message: String,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            enabled: false,
            transmitting: false,
            held: false,
            capture: Capture::Idle,
            message: "Voice is off.".to_owned(),
        }
    }
}

#[derive(Default)]
struct Inner {
    status: Status,
    scene: Option<(Instant, Arc<Scene>)>,
    /// Counts starts and stops, so a worker still winding down after a stop cannot change
    /// what the next run shows.
    run: u64,
}

/// The state the game and the voice workers share.
#[derive(Default)]
pub struct Voice {
    inner: Mutex<Inner>,
}

impl Voice {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Push to talk pressed or released. A press opens the microphone (if voice runs); a
    /// release stops sending at once.
    pub fn set_push_to_talk(&self, held: bool) {
        let mut inner = self.lock();
        let status = &mut inner.status;
        if held && !status.held && status.enabled {
            status.capture = Capture::Opening;
        }
        if !held {
            status.transmitting = false;
            status.capture = Capture::Idle;
        }
        status.held = held;
    }

    /// Where everyone is now.
    pub fn update_scene(&self, scene: Scene) {
        self.lock().scene = Some((Instant::now(), Arc::new(scene)));
    }

    /// The game no longer knows where the listener is. Push to talk is left alone: losing the
    /// position must not let go of a held microphone.
    pub fn clear_scene(&self) {
        self.lock().scene = None;
    }

    pub fn status(&self) -> Status {
        self.lock().status.clone()
    }

    /// The scene, if it was set less than [`SCENE_FRESH`] before `now`.
    pub(crate) fn fresh_scene(&self, now: Instant) -> Option<Arc<Scene>> {
        let inner = self.lock();
        let (at, scene) = inner.scene.as_ref()?;
        (now.saturating_duration_since(*at) < SCENE_FRESH).then(|| Arc::clone(scene))
    }

    /// Push to talk is held and voice runs: the microphone should be open.
    pub(crate) fn wants_capture(&self) -> bool {
        let inner = self.lock();
        inner.status.enabled && inner.status.held
    }

    pub(crate) fn is_held(&self) -> bool {
        self.lock().status.held
    }

    /// A frame was captured at peak `level`: if push to talk is still held and voice runs, it
    /// shows as recording and transmitting, and the frame may go out.
    pub(crate) fn captured(&self, run: u64, level: u8) -> bool {
        let mut inner = self.lock();
        if inner.run != run {
            return false;
        }
        let status = &mut inner.status;
        if !(status.enabled && status.held) {
            return false;
        }
        status.capture = Capture::Recording(level.min(FULL_LEVEL));
        status.transmitting = true;
        true
    }

    /// The microphone failed: nothing goes out until push to talk is pressed again.
    pub(crate) fn capture_failed(&self, run: u64, message: String) {
        let mut inner = self.lock();
        if inner.run == run {
            inner.status.capture = Capture::Unavailable;
            inner.status.transmitting = false;
            inner.status.message = message;
        }
    }

    pub(crate) fn say(&self, run: u64, message: String) {
        let mut inner = self.lock();
        if inner.run == run {
            inner.status.message = message;
        }
    }

    /// Voice starts: enabled, with `message` to show. Returns the run's number.
    pub(crate) fn started(&self, message: String) -> u64 {
        let mut inner = self.lock();
        inner.run = inner.run.wrapping_add(1);
        inner.status.enabled = true;
        inner.status.message = message;
        inner.run
    }

    /// Voice stops: nothing is held, sent or placed any more.
    pub(crate) fn stopped(&self) {
        let mut inner = self.lock();
        inner.run = inner.run.wrapping_add(1);
        inner.scene = None;
        inner.status = Status::default();
    }
}

/// The peak level of a frame of samples, 0 to 100.
pub(crate) fn level(samples: &[i16]) -> u8 {
    let peak = samples
        .iter()
        .map(|s| u32::from(s.unsigned_abs()))
        .max()
        .unwrap_or(0);
    (peak * u32::from(FULL_LEVEL) / SAMPLE_FULL_SCALE).min(u32::from(FULL_LEVEL)) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_to_talk_survives_position_loss() {
        let voice = Voice::new();
        let run = voice.started("talk".into());
        voice.set_push_to_talk(true);
        assert_eq!(voice.status().capture, Capture::Opening);
        assert!(voice.captured(run, 42));
        for i in 0..100 {
            voice.update_scene(Scene {
                position: [i as f32, 0.0, 0.0],
                ..Scene::default()
            });
            assert!(voice.fresh_scene(Instant::now()).is_some());
            voice.clear_scene();
        }
        let status = voice.status();
        assert!(status.held && status.transmitting && status.enabled);
        assert_eq!(status.capture, Capture::Recording(42));
        assert!(voice.fresh_scene(Instant::now()).is_none());

        voice.set_push_to_talk(false);
        let status = voice.status();
        assert!(!status.held && !status.transmitting);
        assert_eq!(status.capture, Capture::Idle);
        // A frame captured after the release does not go out.
        assert!(!voice.captured(run, 10));

        // After a stop, a late worker changes nothing.
        voice.set_push_to_talk(true);
        voice.stopped();
        voice.say(run, "late".into());
        assert!(!voice.captured(run, 10));
        assert_eq!(voice.status(), Status::default());
    }

    #[test]
    fn a_scene_goes_stale() {
        let voice = Voice::new();
        voice.update_scene(Scene::default());
        let now = Instant::now();
        assert!(voice.fresh_scene(now).is_some());
        assert!(voice.fresh_scene(now + SCENE_FRESH).is_none());
    }

    #[test]
    fn levels_are_peaks() {
        assert_eq!(level(&[0, 0]), 0);
        assert_eq!(level(&[100, -16384]), 50);
        assert_eq!(level(&[i16::MIN]), 100);
        assert_eq!(level(&[i16::MAX]), 99);
    }
}
