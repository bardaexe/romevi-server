//! Server and game end to end over QUIC: on loopback, and on an in-memory network that loses
//! and reorders.
use super::*;
use romevi_quic::{Conditions, MemoryNetwork, Reason, Trust};
use romevi_session::{Connection, Pushed, Transform};

const WAIT: Duration = Duration::from_secs(5);

fn serve(capacity: usize) -> Server {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    server
}

fn pose(x: f32) -> Option<Transform> {
    Some(Transform::new([x, 0.0, 0.0], 0.0).unwrap())
}

/// A game in the world, pinned to the server's key, with its first view.
fn enter(server: &Server, name: &str, x: f32) -> Connection {
    let address = server.local_addr().unwrap();
    let trust = Trust::Key(server.server_key());
    let mut game = Connection::join_with_launcher(address, trust, name, "", None, None).unwrap();
    game.report_loaded(0).unwrap();
    game.synchronize_waiting(0, 1, pose(x), &[], WAIT).unwrap();
    game
}

/// The number of the connection that holds `game`'s seat.
fn seat_connection(server: &Server, game: &Connection) -> u64 {
    server.shared.lobby.lock().unwrap().seats[&game.player_id].connection
}

/// Why the game's connection was closed, once it is (at most `within`).
fn closed_within(game: &Connection, within: Duration) -> Error {
    let until = Instant::now() + within;
    loop {
        if let Some(error) = game.closed() {
            return error;
        }
        assert!(Instant::now() < until, "the connection was not closed");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_game_joins_asks_listens_moves_talks_and_is_looked_at_over_quic() {
    let server = serve(4);
    server.set_voice(30.0).unwrap();
    let mut first = enter(&server, "first", 0.0);
    let mut second = enter(&server, "second", 2.0);
    // Requests on the control stream.
    let roster = first.snapshot().unwrap();
    assert_eq!(roster.players.len(), 2);
    // The push stream: what the server sends on its own arrives with no request.
    let stream = first.listen().unwrap();
    server
        .shared
        .set_player_health(first.player_id, 150.0)
        .unwrap();
    let until = Instant::now() + WAIT;
    loop {
        if let Some(Pushed::Events(events)) = stream.wait(Duration::from_millis(100))
            && events.iter().any(|event| event.name == referee::DAMAGE)
        {
            break;
        }
        assert!(Instant::now() < until, "nothing was pushed");
    }
    // Motion, as datagrams: each sees the other.
    let view = first
        .synchronize_waiting(0, 2, pose(0.5), &[], WAIT)
        .unwrap();
    assert!(view.players.iter().any(|(id, _)| *id == second.player_id));
    let view = second
        .synchronize_waiting(0, 2, pose(2.0), &[], WAIT)
        .unwrap();
    assert!(view.players.iter().any(|(id, _)| *id == first.player_id));
    // Voice, on a stream of the same connection: the seat is the connection's.
    let mut voice =
        romevi_voice::client::Client::attach_over(first.open_stream().unwrap(), VERSION).unwrap();
    assert_eq!(voice.player, first.player_id.get());
    assert!(voice.exchange(None).is_ok());
    // A look at the server, from a connection of its own, pinned to the server's key.
    let address = server.local_addr().unwrap();
    let snapshot = romevi_session::inspect(address, Trust::Key(server.server_key()), "").unwrap();
    assert_eq!(snapshot.players.len(), 2);
    // And the server says what it is.
    let answer =
        romevi_session::discovery::exchange(address, Trust::Key(server.server_key()), "PUBLIC 1")
            .unwrap();
    assert!(answer.starts_with("SERVER 1 "), "{answer}");
}

#[test]
fn a_game_with_the_wrong_key_sends_nothing() {
    let server = serve(4);
    let address = server.local_addr().unwrap();
    let other = romevi_quic::Fingerprint::from_bytes([7; 32]);
    assert!(matches!(
        Connection::join_with_launcher(address, Trust::Key(other), "stranger", "", None, None),
        Err(Error::Identity)
    ));
    // Nothing reached the server's streams, and no seat was taken.
    thread::sleep(Duration::from_millis(100));
    assert_eq!(server.shared.stream_workers.load(Ordering::Acquire), 0);
    assert!(server.shared.lobby.lock().unwrap().seats.is_empty());
    // The right key, or any key on this PC, joins.
    let pinned = Trust::Key(server.server_key());
    assert!(Connection::join_with_launcher(address, pinned, "friend", "", None, None).is_ok());
    assert!(Connection::join(address, "local", "").is_ok());
}

#[test]
fn another_version_and_a_full_server_are_refused() {
    let server = serve(2);
    let address = server.local_addr().unwrap();
    let quic = romevi_session::connect(address, Trust::Loopback).unwrap();
    let mut wire = Wire::over(quic.open_bi(None).unwrap()).unwrap();
    wire.write(&format!("JOIN 16 {PLAYER_ROLE} old -")).unwrap();
    assert_eq!(wire.read().unwrap(), "ERROR version");
    let _a = Connection::join(address, "a", "").unwrap();
    let _b = Connection::join(address, "b", "").unwrap();
    assert!(matches!(
        Connection::join(address, "c", ""),
        Err(Error::Full)
    ));
}

#[test]
fn a_kick_a_ban_the_story_and_the_launcher_close_the_game_with_their_code() {
    let server = serve(8);
    // Kicked by the console: the game hears it within a second, with no request in flight.
    let kicked = enter(&server, "kicked", 0.0);
    let connection = seat_connection(&server, &kicked);
    server
        .shared
        .moderate(moderation::Command {
            source: 0,
            connection: 0,
            action: moderation::Action::Remove {
                target: kicked.player_id.get(),
                connection,
                removal: moderation::Removal::Kick,
                reason: crate::accounts::moderation::Reason::parse("rude").unwrap(),
            },
        })
        .unwrap();
    assert!(matches!(
        closed_within(&kicked, Duration::from_secs(1)),
        Error::Kicked
    ));
    // Each removal's code reads as its own error.
    for (close, name) in [
        (Close::Banned, "banned"),
        (Close::Story, "story"),
        (Close::Launcher, "launcher"),
    ] {
        let game = enter(&server, name, 0.0);
        server
            .shared
            .hang_up(seat_connection(&server, &game), close);
        let error = closed_within(&game, Duration::from_secs(1));
        assert_eq!(error.code(), name, "{error}");
    }
    // A lease that ends closes the game that joined on it (code 4): it asks its launcher again.
    let leased = enter(&server, "leased", 0.0);
    server
        .shared
        .lobby
        .lock()
        .unwrap()
        .seats
        .get_mut(&leased.player_id)
        .unwrap()
        .launcher = Some("l1.lease".into());
    server.shared.lease_ended("l1.lease");
    assert!(matches!(
        closed_within(&leased, Duration::from_secs(1)),
        Error::Launcher
    ));
}

#[test]
fn a_stopping_server_closes_every_game_with_code_6() {
    let server = serve(4);
    let game = enter(&server, "player", 0.0);
    server.closer().close();
    let Error::Io(error) = closed_within(&game, Duration::from_secs(2)) else {
        panic!("not a lost connection");
    };
    assert!(
        matches!(Reason::of(&error), Some(Reason::Closed { code, .. }) if *code == u64::from(Close::Stopping.code())),
        "{error}"
    );
}

#[test]
fn a_dropped_game_takes_its_seat_back_and_a_moved_one_keeps_it() {
    let server = serve(4);
    let mut game = enter(&server, "player", 0.0);
    let id = game.player_id;
    // The game moves to a new port (a new network): the same connection, the same seat.
    let before = seat_connection(&server, &game);
    game.rebind().unwrap();
    assert_eq!(game.snapshot().unwrap().players.len(), 1);
    game.synchronize_waiting(0, 2, pose(1.0), &[], WAIT)
        .unwrap();
    assert_eq!(seat_connection(&server, &game), before);
    // The connection is lost: the seat waits, and RESUME takes it back on a new one.
    server.shared.hang_up(before, Close::Left);
    assert!(matches!(
        closed_within(&game, Duration::from_secs(1)),
        Error::Io(_)
    ));
    assert!(game.snapshot().is_err());
    let until = Instant::now() + WAIT;
    while server.shared.lobby.lock().unwrap().seats[&id]
        .left
        .is_none()
    {
        assert!(Instant::now() < until, "the seat was not let go");
        thread::sleep(Duration::from_millis(5));
    }
    game.resume().unwrap();
    assert_eq!(game.player_id, id);
    assert_ne!(seat_connection(&server, &game), before);
    assert_eq!(game.snapshot().unwrap().players.len(), 1);
    game.report_loaded(0).unwrap();
    game.synchronize_waiting(0, 3, pose(1.0), &[], WAIT)
        .unwrap();
    // Taken back while the old connection still holds it: the old one is let go.
    let mut again = enter(&server, "again", 0.0);
    let old = seat_connection(&server, &again);
    again.resume().unwrap();
    assert_ne!(seat_connection(&server, &again), old);
    assert!(
        !server
            .shared
            .links
            .lock()
            .unwrap()
            .by_number
            .contains_key(&old)
    );
    assert_eq!(again.snapshot().unwrap().players.len(), 2);
    // Gone for longer than the grace time: the seat is freed, and the game must join again.
    let connection = seat_connection(&server, &game);
    server.shared.hang_up(connection, Close::Left);
    closed_within(&game, Duration::from_secs(1));
    let until = Instant::now() + WAIT;
    while server.shared.lobby.lock().unwrap().seats[&id]
        .left
        .is_none()
    {
        assert!(Instant::now() < until, "the seat was not let go");
        thread::sleep(Duration::from_millis(5));
    }
    server
        .shared
        .lobby
        .lock()
        .unwrap()
        .rewind_departures(Duration::from_secs(120));
    assert!(matches!(game.resume(), Err(Error::Key)));
}

#[test]
fn a_server_back_with_a_new_key_is_not_resumed() {
    let server = serve(4);
    let address = server.local_addr().unwrap();
    let mut game = enter(&server, "player", 0.0);
    drop(server);
    // The same port, another key (its db folder was lost).
    let until = Instant::now() + WAIT;
    let again = loop {
        match Server::bind(ServerOptions {
            listen: address,
            capacity: 4,
            key: String::new(),
        }) {
            Ok(server) => break server,
            Err(error) => {
                assert!(Instant::now() < until, "{error}");
                thread::sleep(Duration::from_millis(20));
            }
        }
    };
    again.serve_in_background();
    assert!(matches!(game.resume(), Err(Error::Identity)));
}

#[test]
fn the_ninth_stream_of_a_connection_waits() {
    let server = serve(4);
    let quic = romevi_session::connect(server.local_addr().unwrap(), Trust::Loopback).unwrap();
    let open: Vec<_> = (0..8)
        .map(|_| quic.open_bi(Some(Instant::now() + WAIT)).unwrap())
        .collect();
    let ninth = quic.open_bi(Some(Instant::now() + Duration::from_millis(300)));
    assert!(matches!(&ninth, Err(error) if error.kind() == io::ErrorKind::TimedOut));
    drop(open);
}

#[test]
fn games_play_on_a_network_that_loses_and_reorders() {
    let network = MemoryNetwork::new(5);
    let address = "10.1.0.1:46060".parse().unwrap();
    let server = Server::bind_on(
        ServerOptions {
            listen: address,
            capacity: 4,
            key: String::new(),
        },
        network.link(address),
    );
    server.serve_in_background();
    let game = |port: u16, name: &str| {
        let endpoint = romevi_quic::Endpoint::client_on(
            network.link(([10, 1, 0, 2], port).into()),
            romevi_quic::Config::game(),
        )
        .unwrap();
        let quic = endpoint
            .connect(address, Trust::Key(server.server_key()))
            .unwrap();
        let mut game = Connection::join_over(quic, name, "").unwrap();
        game.report_loaded(0).unwrap();
        game
    };
    let mut first = game(50000, "first");
    let mut second = game(50001, "second");
    network.set_conditions(Conditions {
        loss: 0.10,
        reorder: 0.20,
        jitter: Duration::from_millis(20),
        delay: Duration::from_millis(5),
        ..Conditions::default()
    });
    // Requests still answer in order; views keep coming, each newer than the last.
    for sequence in 1..=20 {
        assert_eq!(first.snapshot().unwrap().players.len(), 2);
        let view = second
            .synchronize_waiting(0, sequence, pose(2.0), &[], WAIT)
            .unwrap();
        assert!(view.players.len() <= 2);
        first
            .synchronize_waiting(0, sequence, pose(sequence as f32), &[], WAIT)
            .unwrap();
    }
    assert!(network.traffic().dropped > 0);
    // The second player saw the first move.
    let view = second
        .synchronize_waiting(0, 21, pose(2.0), &[], WAIT)
        .unwrap();
    assert!(
        view.players.iter().any(|(id, pose)| *id == first.player_id
            && pose.is_some_and(|pose| pose.position()[0] > 1.0))
    );
}

#[test]
fn a_launcher_asks_signs_in_and_holds_its_lease_on_one_connection() {
    // The launcher opens PUBLIC, AUTH and LAUNCHER as streams of one connection, and keeps the
    // lease's stream open while it lives.
    let server = serve(4);
    let quic = romevi_session::connect(
        server.local_addr().unwrap(),
        Trust::Key(server.server_key()),
    )
    .unwrap();
    let ask = |line: &str| {
        let mut wire = Wire::over(quic.open_bi(Some(Instant::now() + WAIT)).unwrap()).unwrap();
        wire.write(line).unwrap();
        (wire.read().unwrap(), wire)
    };
    let (public, _) = ask("PUBLIC 1");
    assert!(public.starts_with("SERVER 1 "), "{public}");
    let (auth, _) = ask("AUTH 1 x");
    assert!(auth.starts_with("ERROR "), "{auth}");
    let (lease, held) = ask("LAUNCHER 1 x y z");
    assert!(!lease.is_empty());
    // With the lease's stream still open, the connection answers more.
    let (again, _) = ask("PUBLIC 1");
    assert!(again.starts_with("SERVER 1 "), "{again}");
    drop(held);
}
