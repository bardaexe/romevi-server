// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The capture worker with a made-up PC's microphones: what a recording hears, and that it never
//! hears a microphone the player did not choose. No device is opened.

use std::sync::{
    Arc, Mutex, MutexGuard, PoisonError,
    atomic::{AtomicBool, Ordering},
};

use super::*;
use crate::{
    FRAME_SAMPLES, VoiceError,
    microphone::Lost,
    stages::{HeardSink, Plain, RecordSink},
    state::{Settings, Talk, Voice},
};

/// How long the tests wait for the worker.
const WAIT: Duration = Duration::from_secs(5);
/// Long enough for the worker to look at what it does many times.
const A_WHILE: Duration = Duration::from_millis(150);

/// A PC whose microphones each give a value of their own as every sample.
#[derive(Default)]
struct Pc {
    there: Vec<&'static str>,
    default: &'static str,
    /// Every microphone that was opened, in turn.
    opened: Vec<String>,
}

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Pc>>);

impl Shared {
    fn pc(&self) -> MutexGuard<'_, Pc> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the microphone `name` gives.
fn sample(name: &str) -> i16 {
    match name {
        "desk" => 1000,
        "headset" => 2000,
        _ => 3000,
    }
}

struct MadeUp(Shared, Opened);

impl OpenMicrophone for MadeUp {
    fn read(&mut self) -> Result<Vec<i16>, VoiceError> {
        thread::sleep(Duration::from_millis(2));
        let pc = self.0.pc();
        let name = match &self.1 {
            Opened::Chosen(name) => name.as_str(),
            Opened::Default | Opened::StandIn => pc.default,
        };
        if !pc.there.contains(&name) {
            return Err(VoiceError::Frame);
        }
        Ok(vec![sample(name); FRAME_SAMPLES])
    }

    fn opened(&self) -> &Opened {
        &self.1
    }
}

impl Microphones for Shared {
    fn named(&mut self, choice: Option<&Choice>) -> Option<String> {
        let pc = self.pc();
        let name = choice.map_or(pc.default, |choice| choice.name.as_str());
        pc.there.contains(&name).then(|| name.to_owned())
    }

    fn open(
        &mut self,
        choice: Option<&Choice>,
        stand_in: bool,
    ) -> Result<Box<dyn OpenMicrophone>, VoiceError> {
        let opened = match (choice, self.named(choice)) {
            (None, _) => Opened::Default,
            (Some(_), Some(name)) => Opened::Chosen(name),
            (Some(_), None) if stand_in => Opened::StandIn,
            (Some(_), None) => return Err(VoiceError::Frame),
        };
        let mut pc = self.pc();
        let name = match &opened {
            Opened::Chosen(name) => name.clone(),
            Opened::Default | Opened::StandIn => pc.default.to_owned(),
        };
        pc.opened.push(name);
        drop(pc);
        Ok(Box::new(MadeUp(self.clone(), opened)))
    }
}

/// A server that takes everything and says nothing.
struct Nobody;

impl Transport for Nobody {
    fn send(&self, _datagram: &[u8]) -> std::io::Result<()> {
        Ok(())
    }

    fn receive(&self, wait: Duration) -> std::io::Result<Vec<Vec<u8>>> {
        thread::sleep(wait);
        Ok(Vec::new())
    }
}

/// A recording: the first sample of each frame it got, and how it was lost.
#[derive(Default)]
struct Tape {
    frames: Mutex<Vec<i16>>,
    lost: Mutex<Option<Lost>>,
}

impl Tape {
    fn frames(&self) -> Vec<i16> {
        self.frames
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn lost(&self) -> Option<Lost> {
        *self.lost.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn keep(&self, samples: &[f32]) {
        self.frames
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((samples[0] * SAMPLE_FULL_SCALE).round() as i16);
    }
}

impl RecordSink for Tape {
    fn listens(&self, _now: Instant) -> bool {
        true
    }

    fn lost(&self, why: Lost) {
        *self.lost.lock().unwrap_or_else(PoisonError::into_inner) = Some(why);
    }

    fn frame(&self, _at: Instant, samples: &[f32]) {
        self.keep(samples);
    }
}

impl HeardSink for Tape {
    fn voices(&self, _at: Instant, _stereo: &[f32]) {}

    fn own(&self, _at: Instant, mono: &[f32]) {
        self.keep(mono);
    }
}

/// The worker on a PC with a microphone on the desk (the default) and a headset.
struct Bench {
    voice: Arc<Voice>,
    run: u64,
    pc: Shared,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Bench {
    fn new(chosen: Option<&str>) -> Self {
        let voice = Arc::new(Voice::new());
        let pc = Shared::default();
        *pc.pc() = Pc {
            there: vec!["desk", "headset"],
            default: "desk",
            opened: Vec::new(),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let run = voice.started("on".to_owned());
        choose(&voice, chosen);
        let worker = Worker {
            run,
            voice: Arc::clone(&voice),
            stop: Arc::clone(&stop),
        };
        let mut microphones = pc.clone();
        let worker = thread::spawn(move || {
            let client = Client::new(Nobody);
            record(&worker, &client, Box::new(Plain), &mut microphones);
        });
        Self {
            voice,
            run,
            pc,
            stop,
            worker: Some(worker),
        }
    }

    /// Holds the talk key.
    fn talks(&self) {
        let talk = Talk {
            key_held: true,
            in_front: true,
        };
        self.voice.set_talk(talk, Instant::now());
    }

    /// Whether the microphone a recording would take is there.
    fn asked(&self) -> bool {
        let mut there = None;
        until("the worker answers", || {
            there = self.voice.recording_microphone();
            there.is_some()
        });
        there.unwrap()
    }

    fn records(&self) -> Arc<Tape> {
        let tape = Arc::new(Tape::default());
        self.voice.set_recording(Some(tape.clone()));
        tape
    }

    fn opened(&self) -> Vec<String> {
        self.pc.pc().opened.clone()
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn choose(voice: &Voice, name: Option<&str>) {
    voice.set_settings(Settings {
        input: name.map(|name| Choice {
            id: String::new(),
            name: name.to_owned(),
        }),
        ..Settings::default()
    });
}

#[track_caller]
fn until(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < end, "not in time: {what}");
        thread::sleep(Duration::from_millis(1));
    }
}

/// Only the microphone `name` is on `tape`.
#[track_caller]
fn only(tape: &Tape, name: &str) {
    let frames = tape.frames();
    assert!(!frames.is_empty());
    assert!(frames.iter().all(|got| *got == sample(name)), "{frames:?}");
}

#[test]
fn a_recording_hears_the_chosen_microphone_and_ends_when_it_is_unplugged() {
    let bench = Bench::new(Some("headset"));
    assert!(bench.asked());
    assert!(bench.opened().is_empty(), "asking opens nothing");
    let tape = bench.records();
    until("frames", || tape.frames().len() > 5);
    bench.pc.pc().there.retain(|name| *name != "headset");
    until("the end", || tape.lost().is_some());
    assert_eq!(tape.lost(), Some(Lost::Microphone));
    thread::sleep(A_WHILE);
    only(&tape, "headset");
    assert_eq!(bench.opened(), ["headset"], "the default was not opened");
}

#[test]
fn a_chosen_microphone_that_is_not_there_is_never_replaced_for_a_recording() {
    let bench = Bench::new(Some("studio"));
    assert!(!bench.asked(), "it is refused before it starts");
    // Even one that starts anyway hears nothing, and nothing is opened for it.
    let tape = bench.records();
    until("the end", || tape.lost() == Some(Lost::Microphone));
    thread::sleep(A_WHILE);
    assert!(tape.frames().is_empty() && bench.opened().is_empty());
}

#[test]
fn a_new_default_ends_a_recording_of_the_default() {
    let bench = Bench::new(None);
    assert!(bench.asked());
    let tape = bench.records();
    until("frames", || tape.frames().len() > 5);
    bench.pc.pc().default = "headset";
    until("the end", || tape.lost() == Some(Lost::Microphone));
    thread::sleep(A_WHILE);
    only(&tape, "desk");
}

#[test]
fn a_chosen_microphone_does_not_mind_a_new_default_and_another_choice_ends_it() {
    let bench = Bench::new(Some("headset"));
    let tape = bench.records();
    until("frames", || tape.frames().len() > 5);
    bench.pc.pc().default = "headset";
    let so_far = tape.frames().len();
    until("more frames", || tape.frames().len() > so_far + 5);
    assert_eq!(tape.lost(), None);
    choose(&bench.voice, Some("desk"));
    until("the end", || tape.lost() == Some(Lost::Microphone));
    thread::sleep(A_WHILE);
    only(&tape, "headset");
    assert_eq!(bench.opened(), ["headset"]);
}

#[test]
fn chat_takes_the_default_in_place_of_the_chosen_one_and_no_recording_hears_it() {
    let bench = Bench::new(Some("studio"));
    let game = Arc::new(Tape::default());
    bench.voice.set_heard_sink(Some(game.clone()));
    until("chat goes on", || {
        bench.talks();
        bench.voice.counters().captured > 5
    });
    assert_eq!(bench.opened(), ["desk"], "as before");
    let tape = bench.records();
    until("the end", || {
        bench.talks();
        tape.lost() == Some(Lost::Microphone)
    });
    let after = bench.voice.counters().captured;
    until("chat goes on still", || {
        bench.talks();
        bench.voice.counters().captured > after + 5
    });
    assert!(tape.frames().is_empty());
    assert!(game.frames().is_empty(), "nor a recording of the game");
}

#[test]
fn the_players_own_voice_is_in_a_recording_of_the_game_from_their_own_microphone() {
    let bench = Bench::new(Some("headset"));
    let game = Arc::new(Tape::default());
    bench.voice.set_heard_sink(Some(game.clone()));
    until("their voice", || {
        bench.talks();
        game.frames().len() > 5
    });
    only(&game, "headset");
}

#[test]
fn a_microphone_that_stops_while_it_is_there_has_failed() {
    let bench = Bench::new(Some("headset"));
    let tape = bench.records();
    until("frames", || tape.frames().len() > 2);
    bench.voice.capture_failed(bench.run, "stopped".to_owned());
    assert_eq!(tape.lost(), Some(Lost::Failed));
}
