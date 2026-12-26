// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A voice recording end to end over the loopback: one game sends it on its capture stream, the
//! server keeps it, and plays it to another game, which hears what the first one said.
use super::recordings::{Done, Of, Table, lock};
use super::tests::Fixture;
use crate::world::voice::playback::{Asked, Audience};
use crate::{Server, ServerOptions};
use romevi_link::Connection;
use romevi_session::Transform;
use romevi_session::datagram::voice::{self, Heard};
use romevi_voice::clip::ClipWriter;
use romevi_voice::codec::Decoder;
use romevi_voice::packet::Packet;
use romevi_voice::{FRAME_SAMPLES, SAMPLE_RATE};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long the test waits for each step.
const WAIT: Duration = Duration::from_secs(8);
/// What the first player says: a tone, in Hz, for this many frames.
const TONE: f32 = 1000.0;
const FRAMES: usize = 40;
/// How far the tone the other one hears may be from it.
const NEAR: f32 = 10.0;

fn enter(server: &Server, name: &str, x: f32) -> Connection {
    let address = server.local_addr().unwrap();
    let mut game = Connection::join(address, name, "").unwrap();
    game.report_loaded(0).unwrap();
    let pose = Some(Transform::new([x, 0.0, 0.0], 0.0).unwrap());
    game.synchronize_waiting(0, 1, pose, &[], WAIT).unwrap();
    game
}

/// The parts of the first player's recording.
fn said() -> Vec<Vec<u8>> {
    let mut writer = ClipWriter::new().unwrap();
    let mut parts = vec![writer.take()];
    for frame in 0..FRAMES {
        let first = frame * FRAME_SAMPLES;
        let samples: Vec<f32> = (first..first + FRAME_SAMPLES)
            .map(|at| {
                let turns = at as f32 * TONE / SAMPLE_RATE as f32;
                (turns.fract() * std::f32::consts::TAU).sin() * 0.25
            })
            .collect();
        writer.frame(&samples).unwrap();
        parts.push(writer.take());
    }
    parts.push(writer.finish().unwrap());
    parts.retain(|part| !part.is_empty());
    parts
}

/// The tone in `samples`, in Hz, past the codec's beginning.
fn tone_of(samples: &[f32]) -> f32 {
    let steady = &samples[FRAME_SAMPLES * 2..];
    let rises = steady
        .windows(2)
        .filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0)
        .count();
    rises as f32 * SAMPLE_RATE as f32 / steady.len() as f32
}

#[test]
fn a_recorded_voice_is_kept_and_played_to_another_player() {
    let fixture = Fixture::new();
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.set_voice(30.0).unwrap();
    server.serve_in_background();
    let hub = &server.shared;
    let table = Table::new(fixture.0.join("recordings"), Default::default());
    let kept = Arc::new(Mutex::new(table));
    assert!(hub.recordings.set(Arc::clone(&kept)).is_ok());
    let speaker = enter(&server, "speaker", 0.0);
    let listener = enter(&server, "listener", 500.0);
    let player = speaker.player_id.get();

    let id = 7;
    lock(&kept)
        .begin(
            (id, player, Of::Voice),
            "voicemail",
            "hello",
            Instant::now(),
        )
        .unwrap();
    lock(&kept).started(player, id, Instant::now());
    let mut stream = speaker.capture_link().open().unwrap();
    let parts = said();
    let size: usize = parts.iter().map(Vec::len).sum();
    for part in &parts {
        stream.part(id, part).unwrap();
    }
    let end = Instant::now() + WAIT;
    while lock(&kept)
        .progress("voicemail", id)
        .map(|(bytes, _, _)| bytes)
        != Some(size as u64)
    {
        assert!(Instant::now() < end, "the server did not keep it");
        std::thread::sleep(Duration::from_millis(5));
    }
    lock(&kept).ended(player, id, "stopped", Instant::now());
    drop(stream);
    let whole = loop {
        let (_, done) = lock(&kept).due(Instant::now() + WAIT);
        if let Some(Done::Ended { file, .. }) = done.into_iter().next() {
            break file.expect("a file was kept").name;
        }
        assert!(Instant::now() < end, "the recording does not end");
    };

    let file = lock(&kept).shelf().voice_file("voicemail", &whole).unwrap();
    let asked = Asked {
        resource: "voicemail".into(),
        file,
        audience: Audience::Players(vec![listener.player_id.get()]),
        volume: 100,
        effect: None,
        recordable: false,
        from_seconds: 0.0,
    };
    let playback = hub.voice_play(asked).unwrap();
    let mut decoder = Decoder::new().unwrap();
    let mut heard = Vec::new();
    let end = Instant::now() + WAIT;
    while hub.voice_playing(playback) || heard.is_empty() {
        assert!(Instant::now() < end, "it does not play to its end");
        let wait = Instant::now() + Duration::from_millis(50);
        for datagram in listener.voice_lane().wait(wait).unwrap() {
            let frame = voice::relayed(&datagram).unwrap();
            assert_ne!(frame.speaker, player, "not as the player speaking now");
            assert!(matches!(frame.heard, Heard::Channel));
            assert!(!frame.recordable, "unless the script says so");
            let packet = Packet::new(frame.sequence, frame.speech.to_vec()).unwrap();
            heard.extend(decoder.decode(&packet).unwrap());
        }
    }
    // Datagrams may be lost, also on this PC: most of them came.
    assert!(heard.len() > FRAMES * FRAME_SAMPLES * 3 / 4);
    let hz = tone_of(&heard);
    assert!((hz - TONE).abs() < NEAR, "{hz} Hz");
    assert!(
        speaker.voice_lane().take().is_empty(),
        "nobody else hears it"
    );
}
