// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Games that take what the server pushes too slowly, over QUIC on an in-memory network: one
//! that stops reading its push stream, and one that reads all of it on a slow, lossy line. What
//! waits for either stays bounded, its stream ends and is opened again, and the player beside
//! them is told everything meanwhile.
use super::*;
use crate::resources::push_queue::MAX_WAITING_BYTES;
use crate::world::decisions::Outgoing;
use romevi_link::Connection;
use romevi_quic::{Conditions, Config, MemoryNetwork, Stream, Trust};

/// One message of the flood, in bytes: a full packet of a resource that sends without end.
const MESSAGE: usize = 64 * 1024;
/// Longer than any step here takes (a write that cannot go on ends after five seconds).
const WAIT: Duration = Duration::from_secs(60);
/// What a slow line takes of each datagram's way, and how many it loses.
const SLOW: Conditions = Conditions {
    loss: 0.05,
    duplicate: 0.0,
    reorder: 0.0,
    delay: Duration::from_millis(60),
    jitter: Duration::ZERO,
    mtu: 1452,
};

struct Table {
    network: MemoryNetwork,
    server: Server,
    address: SocketAddr,
}

fn table() -> Table {
    let network = MemoryNetwork::new(7);
    let address = "10.1.0.1:46060".parse().unwrap();
    let options = ServerOptions {
        listen: address,
        capacity: 4,
        key: String::new(),
    };
    let server = Server::bind_on(options, network.link(address));
    server.serve_in_background();
    Table {
        network,
        server,
        address,
    }
}

impl Table {
    /// A game in the world, and the QUIC connection it plays on.
    fn game(&self, port: u16, name: &str) -> (Connection, romevi_quic::Connection) {
        let link = self.network.link(([10, 1, 0, 2], port).into());
        let endpoint = romevi_quic::Endpoint::client_on(link, Config::game()).unwrap();
        let trust = Trust::Key(self.server.server_key());
        let quic = endpoint.connect(self.address, trust).unwrap();
        let mut game = Connection::join_over(quic.clone(), name, "").unwrap();
        game.report_loaded(0).unwrap();
        (game, quic)
    }

    /// Sends player `id` one message after another until its stream takes no more; how many
    /// bytes it took. Each send returns at once, so this never waits for the game.
    fn flood(&self, id: PlayerId) -> usize {
        let to = self.server.shared.streams.lock().unwrap()[&id].1.clone();
        let mut taken = 0;
        while to.send(Outgoing::Packets(vec![b'x'; MESSAGE])).is_ok() {
            taken += MESSAGE;
            assert!(taken < 4 * MAX_WAITING_BYTES, "the queue has no bound");
        }
        taken
    }

    /// Waits until the server let go of player `id`'s push stream.
    fn stream_ended(&self, id: PlayerId) {
        let until = Instant::now() + WAIT;
        while self.server.shared.streams.lock().unwrap().contains_key(&id) {
            assert!(Instant::now() < until, "the push stream was not ended");
            thread::sleep(Duration::from_millis(5));
        }
    }
}

/// A push stream of `quic`'s seat that nobody reads past its first line.
fn listen_raw(quic: &romevi_quic::Connection) -> Stream {
    const OPENED: &[u8] = b"LISTENING\n";
    let until = Some(Instant::now() + WAIT);
    let stream = quic.open_bi(until).unwrap();
    let hello = format!("LISTEN {VERSION}\n");
    stream.write_all(hello.as_bytes(), until).unwrap();
    let mut first = [0; OPENED.len()];
    let mut read = 0;
    while read < first.len() {
        read += stream.read(&mut first[read..], until).unwrap();
    }
    assert_eq!(first, OPENED);
    stream
}

/// Whether `listener` is told an armour order of `amount`, whatever else comes before it.
fn told(listener: &romevi_link::Listener, amount: i64) -> bool {
    let until = Instant::now() + WAIT;
    while Instant::now() < until {
        if let Some(romevi_session::Pushed::Packets(packets)) = listener.wait(WAIT)
            && packets.iter().any(|packet| {
                matches!(packet, romevi_session::packet::ToClient::Order(
                    romevi_session::Order::Armour(armour)) if armour.amount == amount)
            })
        {
            return true;
        }
    }
    false
}

/// An armour order of `amount` for player `id`, on its push stream.
fn tell(server: &Server, id: PlayerId, amount: i64) {
    let order = romevi_session::Order::Armour(romevi_session::order::Armour { amount });
    let line = romevi_session::packet::ToClient::Order(order)
        .encode()
        .unwrap();
    let to = server.shared.streams.lock().unwrap()[&id].1.clone();
    assert!(to.send(Outgoing::Packets(line)).is_ok());
}

#[test]
fn a_game_that_stops_reading_is_cut_off_and_can_listen_again() {
    let table = table();
    let (mut stuck, quic) = table.game(50000, "stuck");
    let (beside, _) = table.game(50001, "beside");
    let listener = beside.listen().unwrap();
    // Kept open and never read again.
    let unread = listen_raw(&quic);
    let taken = table.flood(stuck.player_id);
    assert!(taken >= MAX_WAITING_BYTES, "{taken} bytes");
    // The player beside is told what is theirs while the other's stream is stuck.
    tell(&table.server, beside.player_id, 7);
    assert!(told(&listener, 7));
    table.stream_ended(stuck.player_id);
    // Still seated on the same connection, and told what comes from now on.
    let again = stuck.listen().unwrap();
    tell(&table.server, stuck.player_id, 9);
    assert!(told(&again, 9));
    assert_eq!(stuck.snapshot().unwrap().players.len(), 2);
    drop(unread);
}

#[test]
fn a_game_on_a_slow_line_that_reads_everything_is_cut_off_when_too_much_waits() {
    let table = table();
    let (slow, quic) = table.game(50000, "slow");
    let stream = listen_raw(&quic);
    table.network.set_conditions(SLOW);
    // It reads all that comes until the stream ends.
    let reader = thread::spawn(move || {
        let mut buffer = vec![0; MESSAGE];
        let mut read = 0;
        while let Ok(bytes @ 1..) = stream.read(&mut buffer, Some(Instant::now() + WAIT)) {
            read += bytes;
        }
        read
    });
    let taken = table.flood(slow.player_id);
    assert!(taken >= MAX_WAITING_BYTES, "{taken} bytes");
    table.stream_ended(slow.player_id);
    let read = reader.join().unwrap();
    assert!(read > 0 && read < taken, "{read} of {taken} bytes");
    // The line is as slow as before: the player is still here and listens again.
    let again = slow.listen().unwrap();
    tell(&table.server, slow.player_id, 9);
    assert!(told(&again, 9));
}
