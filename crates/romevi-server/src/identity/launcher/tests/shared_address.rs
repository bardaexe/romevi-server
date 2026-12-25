// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players behind one address, over QUIC on an in-memory network: who the limit per address
//! holds, who it lets in, and that they come back.
use super::*;
use romevi_quic::{Config, Connection, Endpoint, MemoryNetwork, Reason, Trust};
use romevi_session::Wire;
use std::net::SocketAddr;

/// Longer than any step here takes.
const WAIT: Duration = Duration::from_secs(30);
/// The address the players share.
const SHARED: [u8; 4] = [203, 0, 113, 7];

struct Table {
    network: MemoryNetwork,
    server: crate::Server,
    address: SocketAddr,
    /// Each player's ticket.
    tickets: Vec<String>,
}

/// A server with `players` accounts, and the settings of `variables`.
fn table(players: usize, variables: &[(&str, &str)]) -> Table {
    let network = MemoryNetwork::new(41);
    let address = "10.1.0.1:46060".parse().unwrap();
    let options = crate::ServerOptions {
        listen: address,
        capacity: players,
        key: String::new(),
    };
    let server = crate::Server::bind_on(options, network.link(address));
    let store = crate::store::accounts::Store::in_memory();
    let key = crate::identity::ticket::Key::stored_in(&store).unwrap();
    let tickets = (0..players)
        .map(|number| {
            let name = format!("player_{number}");
            let profile = store.sign_in(&format!("account-{name}"), &name, 1).unwrap();
            key.issue(profile.id, u64::MAX / 2)
        })
        .collect();
    let keys = crate::identity::auth::portal::testing::keys();
    server.set_accounts(crate::identity::auth::Auth::new(store, keys).unwrap());
    let variables: Vec<(String, String)> = variables
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    server.limit_connections_per_address(&variables);
    server.share_addresses(&variables).unwrap();
    server.serve_in_background();
    Table {
        network,
        server,
        address,
        tickets,
    }
}

/// A connection with its endpoint, which must live as long.
struct Dialled(Connection, #[allow(dead_code)] Endpoint);

/// A game with its seat: its connection and its control stream.
struct Game {
    dialled: Dialled,
    wire: Wire<romevi_link::Stream>,
    id: String,
    token: String,
}

impl Table {
    /// Dials the server from `port` of the shared address.
    fn dial(&self, port: u16) -> std::io::Result<Dialled> {
        let link = self.network.link((SHARED, port).into());
        let endpoint = Endpoint::client_on(link, Config::game())?;
        let quic = endpoint.connect(self.address, Trust::Key(self.server.server_key()));
        Ok(Dialled(quic.map_err(std::io::Error::from)?, endpoint))
    }

    /// The launcher of player `number`, signed in and holding its lease.
    fn launcher(&self, number: usize, port: u16) -> (LeaseClient, Dialled) {
        let dialled = self.dial(port).expect("the launcher is let in");
        let key = self.server.shared.accounts.get().unwrap().public_key();
        let stream = dialled.0.open_bi(Some(Instant::now() + WAIT)).unwrap();
        let seed = u8::try_from(number + 1).unwrap();
        let mut launcher = LeaseClient::over(Box::new(stream), None, &key, seed);
        let opened = launcher.call(json!({ "op": "open", "ticket": self.tickets[number] }));
        assert!(opened["lease"].is_string(), "{opened}");
        (launcher, dialled)
    }

    /// A control stream from `port` that starts with `frame`, answered `JOINED`.
    fn control(&self, port: u16, frame: &str) -> Game {
        let dialled = self.dial(port).expect("the game is let in");
        let stream = dialled.0.open_bi(Some(Instant::now() + WAIT)).unwrap();
        let mut wire = Wire::over(romevi_link::Stream::from(stream)).unwrap();
        wire.write(frame).unwrap();
        let answer = wire.read().unwrap();
        let fields: Vec<&str> = answer.split(' ').collect();
        let ["JOINED", id, token] = fields[..] else {
            panic!("{answer}");
        };
        Game {
            id: id.to_owned(),
            token: token.to_owned(),
            dialled,
            wire,
        }
    }

    /// The game of player `number`, in its seat.
    fn game(&self, number: usize, port: u16) -> Game {
        let ticket = &self.tickets[number];
        self.control(port, &format!("JOIN {VERSION} guest player - {ticket}"))
    }
}

/// Asks for the roster on a game's control stream: it is served.
fn plays(game: &mut Game) {
    game.wire.write("POLL").unwrap();
    let answer = game.wire.read().unwrap();
    assert!(!answer.starts_with("ERROR"), "{answer}");
}

#[test]
fn a_second_launcher_past_the_limit_is_refused() {
    let table = table(2, &[("sv_connections_per_address", "1")]);
    // The first has not signed in yet: it holds the address's one connection.
    let _first = table.dial(50000).unwrap();
    // One more is refused, which a launcher and a game read as a full server.
    let refused = table.dial(50001).err().expect("one more is refused");
    assert_eq!(Reason::of(&refused), Some(&Reason::Refused));
}

#[test]
fn signed_in_players_share_an_address_and_come_back_to_their_seats() {
    let table = table(2, &[("sv_connections_per_address", "1")]);
    let _first = table.launcher(0, 50000);
    let mut one = table.game(0, 50001);
    let _second = table.launcher(1, 50002);
    let mut two = table.game(1, 50003);
    plays(&mut one);
    plays(&mut two);
    // The first game loses its connection: a new one from the same address takes the seat back.
    one.dialled.0.close(0, "");
    let mut back = table.control(50004, &format!("RESUME {VERSION} {}", one.token));
    assert_eq!(back.id, one.id);
    plays(&mut back);
    plays(&mut two);
    // Neither counts toward the address, so a third connection there is still let in.
    table.dial(50005).unwrap();
}

#[test]
fn one_account_does_not_carry_connections_without_end() {
    let table = table(1, &[("sv_connections_per_address", "1")]);
    let limit = crate::net::vouched::PROFILE_CONNECTIONS;
    let mut held = Vec::new();
    // As many as an account may hold, and one more that its address holds.
    for port in 0..=u16::try_from(limit).unwrap() {
        held.push(table.launcher(0, 50000 + port));
    }
    let refused = table.dial(51000).err().expect("the address is full");
    assert_eq!(Reason::of(&refused), Some(&Reason::Refused));
}

#[test]
fn a_listed_proxy_carries_more_than_the_limit_and_no_one_elses_does() {
    const PLAYERS: usize = 24;
    let table = table(PLAYERS, &[("sv_shared_addresses", "203.0.113.0/28")]);
    // Nobody signed in: every one of them counts toward the address, at the default limit's pace
    // and size were it not listed.
    let most = 2 * PLAYERS + 64;
    let held: Vec<Dialled> = (0..most)
        .map(|number| table.dial(50000 + u16::try_from(number).unwrap()).unwrap())
        .collect();
    assert!(held.len() > romevi_quic::CONNECTIONS_PER_IP);
    let refused = table.dial(52000).err().expect("the list has its own end");
    assert_eq!(Reason::of(&refused), Some(&Reason::Refused));
    // An address beside the listed network keeps the ordinary limit.
    let trust = Trust::Key(table.server.server_key());
    let mut beside = Vec::new();
    let refused = loop {
        let port = 50000 + u16::try_from(beside.len()).unwrap();
        let link = table.network.link(([203, 0, 113, 200], port).into());
        let endpoint = Endpoint::client_on(link, Config::game()).unwrap();
        match endpoint.connect(table.address, trust) {
            Ok(quic) => beside.push((quic, endpoint)),
            Err(reason) => break reason,
        }
        assert!(beside.len() <= romevi_quic::CONNECTIONS_PER_IP);
    };
    assert_eq!(refused, Reason::Refused);
}
