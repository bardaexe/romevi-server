// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*; // B-f stub
use crate::{Server, ServerOptions};
use romevi_session::{Connection, Transform, datagram::MOTION, state::Sync};

fn server() -> Server {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 2,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    server
}

const WAIT: Duration = Duration::from_secs(5);

/// A sync's bytes: no pose, in full.
fn sync(sequence: u32) -> Vec<u8> {
    Sync {
        epoch: 0,
        sequence,
        ack: 0,
        base: 0,
        sample: None,
        reports: Vec::new(),
    }
    .encode(None)
}

/// The seat a game holds, as the state thread names it.
fn member(server: &Server, game: &Connection) -> Requester {
    let lobby = server.shared.lobby.lock().unwrap();
    Requester {
        id: game.player_id,
        connection: lobby.seats[&game.player_id].connection,
    }
}
