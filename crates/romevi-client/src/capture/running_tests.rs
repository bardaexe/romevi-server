// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A recording of the voice on its whole way through the game, with a made-up microphone that gives
//! a tone: the order, the launcher's answer and list, the voice engine, and the file that goes to the
//! server. No device records.

use super::*;
use crate::pages::capture::listed::tests::{ended_now, listed_now};
use crate::pages::permissions::tests::heard;
use romevi_session::record::Stop;
use romevi_voice::clip::ClipReader;
use romevi_voice::codec::Decoder;
use romevi_voice::engine::{self, Options};
use romevi_voice::microphone::{Microphones, OpenMicrophone, Opened};
use romevi_voice::packet::Packet;
use romevi_voice::stages::Plain;
use romevi_voice::state::Choice;
use romevi_voice::{FRAME_SAMPLES, SAMPLE_RATE, VoiceError};
use std::sync::atomic::{AtomicBool, Ordering};

const MICROPHONE: &str = "microphone";
/// The tone the microphone gives, in Hz.
const TONE: f32 = 1000.0;
/// How far the tone in the file may be from it.
const NEAR: f32 = 10.0;
/// How long the test waits for a step.
const WAIT: Duration = Duration::from_secs(8);

/// The PC's one microphone: whether it is plugged in, and whether it is open.
#[derive(Clone, Default)]
struct Plug {
    there: Arc<AtomicBool>,
    open: Arc<AtomicBool>,
}

struct Tone(Plug, Opened, usize);

impl Microphones for Plug {
    fn named(&mut self, _choice: Option<&Choice>) -> Option<String> {
        self.there
            .load(Ordering::Acquire)
            .then(|| "made up".to_owned())
    }

    fn open(
        &mut self,
        _choice: Option<&Choice>,
        _stand_in: bool,
    ) -> Result<Box<dyn OpenMicrophone>, VoiceError> {
        self.open.store(true, Ordering::Release);
        Ok(Box::new(Tone(self.clone(), Opened::Default, 0)))
    }
}

impl OpenMicrophone for Tone {
    fn read(&mut self) -> Result<Vec<i16>, VoiceError> {
        std::thread::sleep(Duration::from_millis(5));
        if !self.0.there.load(Ordering::Acquire) {
            return Err(VoiceError::Frame);
        }
        let first = self.2;
        self.2 += FRAME_SAMPLES;
        let sample = |at: usize| {
            let turns = at as f32 * TONE / SAMPLE_RATE as f32;
            ((turns.fract() * std::f32::consts::TAU).sin() * 8000.0) as i16
        };
        Ok((first..first + FRAME_SAMPLES).map(sample).collect())
    }

    fn opened(&self) -> &Opened {
        &self.1
    }
}

impl Drop for Tone {
    fn drop(&mut self) {
        self.0.open.store(false, Ordering::Release);
    }
}

/// Nobody else on the server.
struct Nobody;

impl romevi_voice::client::Transport for Nobody {
    fn send(&self, _datagram: &[u8]) -> std::io::Result<()> {
        panic!("a recording sends nothing to other players");
    }

    fn receive(&self, wait: Duration) -> std::io::Result<Vec<Vec<u8>>> {
        std::thread::sleep(wait);
        Ok(Vec::new())
    }
}

/// The game's frames until it says something to the server about a recording: that.
#[track_caller]
fn told() -> ToServer {
    let end = Instant::now() + WAIT;
    loop {
        run_a_frame();
        if let Some(told) = with(|state| state.outbox.pop_front()) {
            return told;
        }
        assert!(Instant::now() < end, "the game says nothing");
    }
}

fn run_a_frame() {
    let now = Instant::now();
    sight::polled(true, now);
    frame(now);
    std::thread::sleep(Duration::from_millis(2));
}

/// Recording `id` is ordered, and the launcher lists it.
fn ordered(id: u64) {
    let ask = Ask {
        id,
        kind: Kind::Microphone,
        video: None,
        sound: false,
    };
    receive(&[Order::Record(ask)]);
    listed::list(id, Kind::Microphone, Instant::now());
    listed_now(id, Instant::now());
}

/// Recording `id` runs until its file has more than a page.
#[track_caller]
fn runs(id: u64) {
    assert!(matches!(told(), ToServer::RecordStarted { id: started, .. } if started == id));
    let captured = || crate::voice::VOICE.counters().captured;
    let enough = captured() + 40;
    let end = Instant::now() + WAIT;
    while captured() < enough {
        assert!(Instant::now() < end, "the microphone gives nothing");
        run_a_frame();
        heard(&[MICROPHONE], &[MICROPHONE]);
        listed_now(id, Instant::now());
    }
}

/// The frames of recording `id`'s file as it went to the server, all of them the tone.
#[track_caller]
fn file_has_the_tone(id: u64) {
    let file = with(session_upload).queued(id);
    let mut reader = ClipReader::new(file.as_slice()).unwrap();
    let mut decoder = Decoder::new().unwrap();
    let mut samples = Vec::new();
    while let Some(packet) = reader.next_packet().unwrap() {
        samples.extend(decoder.decode(&Packet::new(1, packet).unwrap()).unwrap());
    }
    // The codec takes a moment to begin.
    let steady = &samples[FRAME_SAMPLES * 2..];
    assert!(
        steady.len() > FRAME_SAMPLES * 10,
        "{} samples",
        samples.len()
    );
    let rises = steady
        .windows(2)
        .filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0)
        .count();
    let hz = rises as f32 * SAMPLE_RATE as f32 / steady.len() as f32;
    assert!((hz - TONE).abs() < NEAR, "{hz} Hz");
}

#[track_caller]
fn refused(id: u64, words: &str) {
    match told() {
        ToServer::RecordRefused { id: refused, why } => {
            assert_eq!((refused, why.as_str()), (id, words));
        }
        other => panic!("not refused: {other:?}"),
    }
}

#[track_caller]
fn over(id: u64, why: End) {
    assert_eq!(told(), ToServer::RecordEnded { id, end: why });
}

#[test]
fn a_voice_is_recorded_only_as_the_player_allows_and_ends_as_they_say() {
    let _alone = permissions::tests::ALONE
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    clear();
    permissions::clear();
    let plug = Plug::default();
    plug.there.store(true, Ordering::Release);
    let options = Options {
        transport: Nobody,
        microphones: Box::new(plug.clone()),
        capture: Box::new(Plain),
        playback: Box::new(Plain),
    };
    let engine = engine::start(Arc::clone(&crate::voice::VOICE), options).unwrap();
    let is_open = || plug.open.load(Ordering::Acquire);

    // Never asked, then said no: the microphone stays closed.
    heard(&[], &[]);
    ordered(1);
    refused(1, &Refusal::NotAsked.words(Kind::Microphone.words()));
    heard(&[], &[MICROPHONE]);
    ordered(2);
    refused(2, "the player did not allow recording their microphone");
    assert!(!is_open());

    // Allowed, and ended from the launcher's list.
    heard(&[MICROPHONE], &[MICROPHONE]);
    ordered(3);
    runs(3);
    assert!(is_open());
    ended_now(3, Instant::now());
    over(3, End::Player);
    file_has_the_tone(3);

    // The script stops it.
    ordered(4);
    runs(4);
    receive(&[Order::RecordStop(Stop { id: 4 })]);
    over(4, End::Stopped);
    file_has_the_tone(4);

    // The player takes their yes back.
    ordered(5);
    runs(5);
    heard(&[], &[MICROPHONE]);
    over(5, End::Revoked);

    // Unplugged in the middle, and not there at all.
    heard(&[MICROPHONE], &[MICROPHONE]);
    ordered(6);
    runs(6);
    plug.there.store(false, Ordering::Release);
    over(6, End::Microphone);
    file_has_the_tone(6);
    ordered(7);
    refused(7, NO_MICROPHONE);

    let closed_by = Instant::now() + WAIT;
    while is_open() {
        assert!(Instant::now() < closed_by, "the microphone stays open");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(engine);
    clear();
    permissions::clear();
    sight::polled(false, Instant::now());
}
