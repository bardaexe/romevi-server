// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The datagram lane over QUIC.

use romevi_quic::{Conditions, Config, Endpoint, Identity, MemoryNetwork, Trust};
use romevi_session::datagram::{CHUNK, Lane, MOTION, Packet, decode, encode};
use std::time::{Duration, Instant};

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
