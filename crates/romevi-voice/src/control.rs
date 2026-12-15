// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Small shared state for the render/input thread; audio never runs here.
use std::{
    collections::BTreeMap,
    sync::{Mutex, OnceLock},
    time::Instant,
};

#[derive(Clone, Debug)]
pub struct Status {
    pub enabled: bool,
    pub transmitting: bool,
    pub held: bool,
    pub capture: Capture,
    pub message: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capture {
    Idle,
    Opening,
    Recording { level: u8 },
    Unavailable,
}
#[derive(Clone, Debug)]
pub struct Scene {
    pub listener: [f32; 3],
    pub heading: f32,
    pub speakers: BTreeMap<u64, [f32; 3]>,
}
#[derive(Clone, Debug)]
pub struct LipSync {
    pub utterance: u64,
    pub started: Instant,
    pub visemes: Vec<crate::speech::Viseme>,
}
pub(crate) struct State {
    pub held: bool,
    pub companion: u64,
    pub scene: Option<(Instant, Scene)>,
    pub status: Status,
    pub reply: Option<String>,
    pub lips: Option<LipSync>,
}
impl State {
    fn new() -> Self {
        Self {
            held: false,
            companion: 0,
            scene: None,
            status: Status {
                enabled: false,
                transmitting: false,
                held: false,
                capture: Capture::Idle,
                message: "Voice off".into(),
            },
            reply: None,
            lips: None,
        }
    }
    fn scene(&mut self, scene: Option<Scene>) {
        self.scene = scene.map(|scene| (Instant::now(), scene));
    }
}
pub(crate) fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(State::new()))
}
pub fn set_push_to_talk(held: bool) {
    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    if held && !state.held {
        state.status.capture = Capture::Opening;
    }
    state.held = held;
    state.status.held = held;
    if !held {
        state.status.transmitting = false;
        state.status.capture = Capture::Idle;
    }
}
pub(crate) fn captured(samples: &[i16]) {
    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    if !state.held || !state.status.enabled {
        return;
    }
    let peak = samples
        .iter()
        .map(|sample| i32::from(*sample).unsigned_abs())
        .max()
        .unwrap_or(0);
    let level = u8::try_from((peak * 100 / 32768).min(100)).unwrap_or(100);
    state.status.capture = Capture::Recording { level };
    state.status.transmitting = true;
}
pub(crate) fn capture_unavailable() {
    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    state.status.capture = Capture::Unavailable;
    state.status.transmitting = false;
}
pub fn update_scene(scene: Scene) {
    state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .scene(Some(scene));
}
/// A missing server position invalidates spatial audio, not the physical key.
pub fn clear_scene() {
    state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .scene(None);
}
pub fn set_companion(companion: u64) {
    state().lock().unwrap_or_else(|e| e.into_inner()).companion = companion;
}
pub fn companion() -> u64 {
    state().lock().unwrap_or_else(|e| e.into_inner()).companion
}
pub fn status() -> Status {
    state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .status
        .clone()
}
pub fn lip_sync() -> Option<LipSync> {
    state()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .lips
        .clone()
}
pub fn speak_reply(text: &str) {
    if text.len() <= 512 && !text.trim().is_empty() {
        state().lock().unwrap_or_else(|e| e.into_inner()).reply = Some(text.into());
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn position_loss_does_not_release_a_held_microphone() {
        let mut state = State::new();
        state.held = true;
        state.status.held = true;
        state.status.enabled = true;
        state.status.capture = Capture::Recording { level: 42 };
        state.status.transmitting = true;
        for _ in 0..20 {
            state.scene(Some(Scene {
                listener: [0.0; 3],
                heading: 0.0,
                speakers: BTreeMap::new(),
            }));
            state.scene(None);
            assert!(state.held && state.status.held && state.status.transmitting);
            assert_eq!(state.status.capture, Capture::Recording { level: 42 });
            assert!(state.scene.is_none());
        }
    }
}
