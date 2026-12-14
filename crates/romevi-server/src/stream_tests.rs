//! The server's handlers over a byte stream that is not a socket (`romevi_session::memory`):
//! every conversation is a stream whose first line says what it is, whatever carries it.
use super::*;
use romevi_session::{
    datagram::{self, MOTION, Packet},
    discovery::{self, Info},
    memory::{self, Pipe},
    parse_snapshot,
    state::Sync,
};

const HOME: IpAddr = IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);

fn server() -> Server {
    Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

/// A new in-memory stream to the server, served as a connection from this PC is.
fn open_raw(server: &Server) -> (Pipe, thread::JoinHandle<Result<(), Error>>) {
    let (ours, theirs) = memory::pipe();
    let shared = Arc::clone(&server.shared);
    let side = thread::spawn(move || shared.serve_wire(Wire::over(theirs)?, HOME));
    (ours, side)
}

fn open(server: &Server) -> (Wire<Pipe>, thread::JoinHandle<Result<(), Error>>) {
    let (ours, side) = open_raw(server);
    (Wire::over(ours).unwrap(), side)
}

/// `JOINED <id> <token>`, read.
fn joined(frame: &str) -> (u64, String) {
    let fields: Vec<&str> = frame.split_whitespace().collect();
    assert_eq!(fields.first(), Some(&"JOINED"), "{frame}");
    (fields[1].parse().unwrap(), fields[2].to_owned())
}

fn ended_quietly(side: thread::JoinHandle<Result<(), Error>>) {
    assert!(matches!(
        side.join().unwrap(),
        Err(Error::Io(error)) if error.kind() == io::ErrorKind::UnexpectedEof
    ));
}

#[test]
fn a_look_at_the_server_works_over_any_stream() {
    let server = server();
    let (mut wire, side) = open(&server);
    wire.write("PUBLIC 1").unwrap();
    let answer = wire.read().unwrap();
    let info: Info = discovery::decode(answer.strip_prefix("SERVER 1 ").unwrap()).unwrap();
    assert!(info.valid());
    assert_eq!((info.protocol.as_str(), info.capacity), (VERSION, 4));
    side.join().unwrap().unwrap();

    let (mut wire, side) = open(&server);
    wire.write(&format!("INSPECT {VERSION} -")).unwrap();
    assert!(
        parse_snapshot(&wire.read().unwrap())
            .unwrap()
            .players
            .is_empty()
    );
    side.join().unwrap().unwrap();

    let (mut wire, side) = open(&server);
    wire.write("INSPECT 1 -").unwrap();
    assert_eq!(wire.read().unwrap(), "ERROR version");
    side.join().unwrap().unwrap();
}

#[test]
fn a_game_plays_over_in_memory_streams() {
    let server = server();
    let (mut session, side) = open(&server);
    session
        .write(&format!("JOIN {VERSION} {PLAYER_ROLE} alpha -"))
        .unwrap();
    let (id, token) = joined(&session.read().unwrap());

    session.write("POLL").unwrap();
    let roster = parse_snapshot(&session.read().unwrap()).unwrap();
    assert_eq!(roster.players.len(), 1);
    assert_eq!(roster.players[0].id.get(), id);
    session
        .write(&format!("LOADED {} {FREE_ROAM}", roster.world_epoch))
        .unwrap();
    assert_eq!(session.read().unwrap(), "OK");

    // A sync and its view: raw bytes after a frame, both ways.
    let sync = Sync {
        epoch: roster.world_epoch,
        sequence: 1,
        ack: 0,
        base: 0,
        sample: None,
        reports: Vec::new(),
    }
    .encode(None);
    session
        .write_with_bytes(&format!("SYNC {}", sync.len()), &sync)
        .unwrap();
    let view = session.read().unwrap();
    let length: usize = view.strip_prefix("VIEW ").unwrap().parse().unwrap();
    assert!(!session.read_bytes(length).unwrap().is_empty());

    // The push stream, on a stream of its own.
    let (mut push, pushing) = open(&server);
    push.write(&format!("LISTEN {VERSION} {token}")).unwrap();
    assert_eq!(push.read().unwrap(), "LISTENING");

    // The seat's datagrams must come from where its session stream came from.
    let datagram = |sequence| {
        datagram::encode(
            &Packet {
                lane: MOTION,
                response: false,
                player: id,
                sequence,
                part: 0,
                count: 1,
                payload: &sync,
            },
            &datagram::key(&token),
        )
        .unwrap()
    };
    let now = Instant::now();
    assert!(matches!(
        server
            .shared
            .datagram_answer("192.0.2.1:45000".parse().unwrap(), &datagram(1), now),
        Err(Error::Key)
    ));
    assert!(
        !server
            .shared
            .datagram_answer((HOME, 45000).into(), &datagram(1), now)
            .unwrap()
            .is_empty()
    );

    // The session stream ends: the seat is kept, and taken back on a new stream.
    drop(session);
    ended_quietly(side);
    {
        let lobby = server.shared.lobby.lock().unwrap();
        assert!(lobby.seats[&PlayerId::new(id)].left.is_some());
    }
    let (mut session, side) = open(&server);
    session.write(&format!("RESUME {VERSION} {token}")).unwrap();
    let (again, renewed) = joined(&session.read().unwrap());
    assert_eq!(again, id);
    assert_ne!(renewed, token);
    // The old push stream's seat is held on another connection now: it ends.
    drop(push);
    let _ = pushing.join().unwrap();
    drop(session);
    ended_quietly(side);
}

#[test]
fn voice_attaches_over_any_stream() {
    let server = server();
    server.set_voice(30.0).unwrap();
    let (mut session, side) = open(&server);
    session
        .write(&format!("JOIN {VERSION} {PLAYER_ROLE} alpha -"))
        .unwrap();
    let (id, token) = joined(&session.read().unwrap());
    let (stream, voicing) = open_raw(&server);
    let mut voice = romevi_voice::client::Client::attach_over(
        stream,
        romevi_voice::client::VoiceIdentity {
            version: VERSION.into(),
            token,
        },
    )
    .unwrap();
    assert_eq!(voice.player, id);
    // Not in the world yet: no position to hear from.
    assert!(matches!(
        voice.exchange(None),
        Err(romevi_voice::VoiceError::Position)
    ));
    drop(voice);
    ended_quietly(voicing);
    drop(session);
    ended_quietly(side);
}
