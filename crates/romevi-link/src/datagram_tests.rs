// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The datagram lane over QUIC.

use crate::connection::{MAX_OTHERS, lane_over};
use romevi_quic::{Conditions, Config, Endpoint, Identity, MemoryNetwork, Trust};
use romevi_session::datagram::{BODY_POSE, CHUNK, Lane, MOTION, Packet, decode, encode, voice};
use std::time::{Duration, Instant};

/// A game's connection and the server's end of it, on a link that loses nothing.
fn linked(
    seed: u64,
) -> (
    romevi_quic::Connection,
    romevi_quic::Connection,
    Endpoint,
    Endpoint,
) {
    let network = MemoryNetwork::new(seed);
    let server_address = "10.0.0.1:46060".parse().unwrap();
    let identity = Identity::from_seed(&[3; 32]).unwrap();
    let server =
        Endpoint::server_on(network.link(server_address), &identity, Config::server()).unwrap();
    let client = Endpoint::client_on(
        network.link("10.0.0.2:50000".parse().unwrap()),
        Config::game(),
    )
    .unwrap();
    let game = client
        .connect(server_address, Trust::Key(identity.fingerprint()))
        .unwrap();
    let accepted = server
        .accept(Some(Instant::now() + Duration::from_secs(3)))
        .unwrap();
    (game, accepted, server, client)
}

/// A datagram of `lane` the server sends a game.
fn answer(lane: u8, sequence: u32) -> Vec<u8> {
    encode(&Packet {
        lane,
        response: true,
        sequence,
        part: 0,
        count: 1,
        payload: b"x",
    })
    .unwrap()
}

/// The voice worker's wait returns the lane's frames and keeps the other lanes' datagrams it
/// read, a view's part and a body pose among them, for the game's thread.
#[test]
fn the_voice_wait_hands_on_its_frames_and_keeps_the_rest() {
    let (game, server_side, _server, _client) = linked(5);
    let (shared, lane) = lane_over(&game);
    let relayed = voice::relay(&voice::Relayed {
        speaker: 4,
        heard: voice::Heard::Channel,
        sequence: 9,
        volume: voice::DEFAULT_VOLUME,
        effect: romevi_session::voice_effect::NO_EFFECT,
        recordable: false,
        speech: b"opus",
    })
    .unwrap();
    for datagram in [answer(MOTION, 1), answer(BODY_POSE, 2), relayed.clone()] {
        server_side.send_datagram(&datagram).unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut heard = Vec::new();
    while heard.is_empty() && Instant::now() < deadline {
        heard = lane.wait(deadline).unwrap();
    }
    assert_eq!(heard, [relayed]);
    let kept: Vec<Vec<u8>> = shared.take_others().into_iter().map(|(_, b)| b).collect();
    assert_eq!(kept, [answer(MOTION, 1), answer(BODY_POSE, 2)]);
    // What the game's thread read for the lane comes first, without asking QUIC.
    shared.arrived(b"read by the game".to_vec());
    assert_eq!(
        lane.wait(Instant::now()).unwrap(),
        [b"read by the game".to_vec()]
    );
    // Nothing pending and no time to wait: empty.
    assert!(lane.wait(Instant::now()).unwrap().is_empty());
}

/// A frame the game's thread reads while the voice worker waits is handed on at once, not with
/// the next one: that one would come first, and this one would be too old to play.
#[test]
fn a_frame_the_game_reads_while_the_worker_waits_is_handed_on_at_once() {
    let (game, _server_side, _server, _client) = linked(7);
    let (shared, lane) = lane_over(&game);
    let start = Instant::now();
    let worker = std::thread::spawn(move || {
        let heard = lane.wait(start + Duration::from_secs(5)).unwrap();
        (heard, start.elapsed())
    });
    std::thread::sleep(Duration::from_millis(100));
    shared.arrived(b"read by the game".to_vec());
    let (heard, after) = worker.join().unwrap();
    assert_eq!(heard, [b"read by the game".to_vec()]);
    assert!(after < Duration::from_secs(3), "{after:?}");
}

/// The datagrams kept for the game's thread are bounded: the oldest goes.
#[test]
fn the_kept_datagrams_drop_their_oldest() {
    let (game, _server_side, _server, _client) = linked(6);
    let (shared, _lane) = lane_over(&game);
    let at = Instant::now();
    for index in 0..=MAX_OTHERS {
        shared.other(at, (index as u32).to_le_bytes().to_vec());
    }
    let kept = shared.take_others();
    assert_eq!(kept.len(), MAX_OTHERS);
    assert_eq!(kept[0].1, 1u32.to_le_bytes());
    assert!(shared.take_others().is_empty());
}

/// A view of nine parts, answered to every sync over QUIC datagrams on a link that loses
/// 10 % and reorders: each one the game takes is whole and newer than the last.
#[test]
fn a_nine_part_view_over_a_lossy_link_is_whole_or_skipped_and_never_older() {
    let network = MemoryNetwork::new(17);
    let server_address = "10.0.0.1:46060".parse().unwrap();
    let identity = Identity::from_seed(&[3; 32]).unwrap();
    let server =
        Endpoint::server_on(network.link(server_address), &identity, Config::server()).unwrap();
    let client = Endpoint::client_on(
        network.link("10.0.0.2:50000".parse().unwrap()),
        Config::game(),
    )
    .unwrap();
    let game = client
        .connect(server_address, Trust::Key(identity.fingerprint()))
        .unwrap();
    let _accepted = server
        .accept(Some(std::time::Instant::now() + Duration::from_secs(3)))
        .unwrap();
    network.set_conditions(Conditions {
        loss: 0.10,
        reorder: 0.20,
        jitter: Duration::from_millis(15),
        ..Conditions::default()
    });
    // The answer to sync `n`: nine parts whose every byte says `n`.
    let view = |sequence: u32| -> Vec<u8> {
        let byte = (sequence % 251) as u8;
        vec![byte; CHUNK * 8 + 100]
    };
    let mut lane = Lane::new(Instant::now());
    let mut clock = Instant::now();
    let (mut delivered, mut newest) = (0, 0u8);
    let mut order = Vec::new();
    for _ in 0..60 {
        clock += Duration::from_millis(60);
        // After a run of losses the lane sends less often: then nothing goes this round.
        if let Some((sequence, bytes)) = lane.outgoing(MOTION, b"sync", clock).unwrap() {
            lane.sent(MOTION, sequence, true, clock);
            game.send_datagram(&bytes).unwrap();
        }
        // The server answers what arrives.
        let until = std::time::Instant::now() + Duration::from_millis(40);
        while let Ok((connection, bytes)) = server.recv_datagram(Some(until)) {
            let sync = decode(&bytes).unwrap();
            let answer = view(sync.sequence);
            for (part, payload) in answer.chunks(CHUNK).enumerate() {
                let packet = encode(&Packet {
                    lane: MOTION,
                    response: true,
                    sequence: sync.sequence,
                    part: part as u8,
                    count: 9,
                    payload,
                })
                .unwrap();
                connection.send_datagram(&packet).unwrap();
            }
        }
        let until = std::time::Instant::now() + Duration::from_millis(20);
        while let Ok(bytes) = game.recv_datagram(Some(until)) {
            lane.incoming(&bytes, clock).unwrap();
        }
        for whole in lane.take() {
            assert_eq!(whole.len(), CHUNK * 8 + 100);
            assert!(
                whole.iter().all(|byte| *byte == whole[0]),
                "a corrupted view"
            );
            order.push(whole[0]);
            delivered += 1;
            newest = whole[0];
        }
    }
    // Some views arrive whole, some are skipped, and the ones taken only ever go forward.
    assert!(delivered > 5, "{delivered} views of 60");
    assert!(delivered < 60, "nothing was lost");
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    assert!(newest > 0);
    assert!(network.traffic().dropped > 0);
}
