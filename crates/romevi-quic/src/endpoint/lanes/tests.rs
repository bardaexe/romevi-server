// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The lanes over the in-memory network: what a connection sent is handed on in order by one
//! thread at a time, whatever the network, the number of lanes and the moves between them do.

use std::{
    collections::{BTreeMap, BTreeSet},
    net::SocketAddr,
    sync::{Mutex, atomic::AtomicBool, mpsc},
    time::Duration,
};

use super::*;
use crate::{Conditions, Config, Identity, MemoryNetwork, Trust};

const SERVER: &str = "10.0.0.1:46060";
/// Longer than any step here takes.
const WAIT: Duration = Duration::from_secs(30);

/// A server on `network` whose connections are accepted and kept.
fn server(network: &MemoryNetwork) -> (Endpoint, Identity) {
    let identity = Identity::from_seed(&[1; 32]).unwrap();
    let mut config = Config::server();
    config.idle_timeout = WAIT;
    // Everyone comes from one address here.
    config.limits.connections_per_ip = config.limits.max_connections;
    config.limits.handshakes_per_ip = config.limits.max_connections;
    let link = network.link(SERVER.parse().unwrap());
    let server = Endpoint::server_on(link, &identity, config).unwrap();
    (server, identity)
}

fn client(network: &MemoryNetwork) -> Endpoint {
    let address: SocketAddr = "10.0.0.2:0".parse().unwrap();
    let mut config = Config::game();
    config.connect_timeout = WAIT;
    config.idle_timeout = WAIT;
    // Room for everything a test sends at once.
    config.datagram_send_buffer = 1024 * 1024;
    Endpoint::client_on(network.link(address), config).unwrap()
}

/// `count` connections from one client, each with the server's end of it.
fn connected(
    (server, identity): (&Endpoint, &Identity),
    client: &Endpoint,
    count: usize,
) -> Vec<(Connection, Connection)> {
    (0..count)
        .map(|_| {
            let trust = Trust::Key(identity.fingerprint());
            let ours = client.connect(SERVER.parse().unwrap(), trust).unwrap();
            let theirs = server.accept(Some(Instant::now() + WAIT)).unwrap();
            (ours, theirs)
        })
        .collect()
}

/// A number as a datagram.
fn numbered(number: u32) -> [u8; 4] {
    number.to_le_bytes()
}

fn number(datagram: &Datagram) -> u32 {
    u32::from_le_bytes(datagram.bytes[..].try_into().unwrap())
}

#[test]
fn each_connections_datagrams_stay_in_order_on_many_lanes_and_a_bad_network() {
    const CONNECTIONS: usize = 24;
    const EACH: u32 = 300;
    let network = MemoryNetwork::new(7);
    let (server, identity) = server(&network);
    let (send, heard) = mpsc::channel();
    // Which lane works on which connection now: never two on one.
    let working: Arc<Mutex<BTreeMap<u64, usize>>> = Arc::default();
    server
        .serve_datagrams((8, "lane"), |lane| {
            let (send, working) = (send.clone(), Arc::clone(&working));
            move |turn: &[Datagram]| {
                let ids: BTreeSet<u64> = turn.iter().map(|one| one.connection.id()).collect();
                for id in &ids {
                    let other = working.lock().unwrap().insert(*id, lane);
                    assert_eq!(other, None, "two lanes on one connection");
                }
                for one in turn {
                    send.send((one.connection.id(), number(one))).unwrap();
                }
                std::thread::yield_now();
                for id in &ids {
                    working.lock().unwrap().remove(id);
                }
            }
        })
        .unwrap();
    let client = client(&network);
    let connections = connected((&server, &identity), &client, CONNECTIONS);
    // Spread by hand over all lanes, and moved again and again while they send.
    let spread = |round: usize| {
        for (index, slot) in server.shared().slots().iter().enumerate() {
            slot.lane.store((index + round) % 8, Ordering::Release);
        }
    };
    spread(0);
    network.set_conditions(Conditions {
        loss: 0.05,
        duplicate: 0.05,
        reorder: 0.3,
        delay: Duration::from_millis(2),
        jitter: Duration::from_millis(5),
        ..Conditions::default()
    });
    for sent in 1..=EACH {
        for (ours, _) in &connections {
            ours.send_datagram(&numbered(sent)).unwrap();
        }
        if sent % 10 == 0 {
            spread(sent as usize / 10);
            // The network's pace, so that not all is one packet.
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    // A reordering network may bring an older one later; each arrives at most once, and what
    // one lane handed on is what came. The last of all says a connection is through.
    network.set_conditions(Conditions::default());
    let last = u32::MAX;
    for (ours, _) in &connections {
        ours.send_datagram(&numbered(last)).unwrap();
    }
    let mut through = 0;
    let mut all: BTreeMap<u64, Vec<u32>> = BTreeMap::new();
    while through < CONNECTIONS {
        let (id, number) = heard.recv_timeout(WAIT).expect("everyone's last");
        through += usize::from(number == last);
        all.entry(id).or_default().push(number);
    }
    assert_eq!(all.len(), CONNECTIONS);
    for numbers in all.values() {
        let once: BTreeSet<u32> = numbers.iter().copied().collect();
        assert_eq!(once.len(), numbers.len(), "handed on twice");
        assert!(numbers.len() > EACH as usize / 2, "{} came", numbers.len());
    }
}

#[test]
fn a_perfect_network_keeps_every_order_while_connections_move() {
    const EACH: u32 = 2_000;
    let network = MemoryNetwork::new(8);
    let (server, identity) = server(&network);
    let (send, heard) = mpsc::channel();
    server
        .serve_datagrams((4, "lane"), |_| {
            let send = send.clone();
            move |turn: &[Datagram]| {
                for one in turn {
                    send.send((one.connection.id(), number(one), one.at))
                        .unwrap();
                }
            }
        })
        .unwrap();
    let client = client(&network);
    let connections = connected((&server, &identity), &client, 6);
    let mut last: BTreeMap<u64, (u32, Option<Instant>)> = BTreeMap::new();
    for sent in 1..=EACH {
        for (ours, _) in &connections {
            ours.send_datagram(&numbered(sent)).unwrap();
        }
        if sent % 50 == 0 {
            for (index, slot) in server.shared().slots().iter().enumerate() {
                let lane = (index + sent as usize) % 4;
                slot.lane.store(lane, Ordering::Release);
            }
            // Up to here all is taken: nothing overflows, so nothing may be missing.
            for _ in 0..50 * connections.len() {
                let (id, number, at) = heard.recv_timeout(WAIT).expect("every datagram");
                let (before, came) = last.entry(id).or_default();
                assert_eq!(number, *before + 1, "in order, none missing");
                assert!(came.is_none_or(|came| at >= came), "its times rise");
                (*before, *came) = (number, Some(at));
            }
        }
    }
    assert!(last.values().all(|(number, _)| *number == EACH));
}

#[test]
fn few_connections_wake_one_lane_and_a_panicking_handler_stops_nobody() {
    let network = MemoryNetwork::new(9);
    let (server, identity) = server(&network);
    let (send, heard) = mpsc::channel();
    server
        .serve_datagrams((8, "lane"), |lane| {
            let send = send.clone();
            move |turn: &[Datagram]| {
                for one in turn {
                    send.send((lane, number(one))).unwrap();
                }
                assert!(turn.iter().all(|one| number(one) != 13), "thirteen");
            }
        })
        .unwrap();
    let client = client(&network);
    let connections = connected((&server, &identity), &client, 10);
    for sent in 1..=20 {
        for (ours, _) in &connections {
            ours.send_datagram(&numbered(sent)).unwrap();
        }
    }
    let mut lanes = BTreeSet::new();
    let mut last = 0;
    while last < connections.len() {
        let (lane, number) = heard.recv_timeout(WAIT).expect("also after the panic");
        lanes.insert(lane);
        last += usize::from(number == 20);
    }
    assert_eq!(lanes, BTreeSet::from([0]), "the others slept");
    let loads = server.lanes();
    assert_eq!(loads.len(), 8);
    assert_eq!(loads[0].connections, 10);
    assert!(loads[1..].iter().all(|load| load.connections == 0));
}

#[test]
fn a_connection_that_ends_while_its_turn_is_on_leaves_nothing_behind() {
    let network = MemoryNetwork::new(10);
    let (server, identity) = server(&network);
    let (entered, at_work) = mpsc::channel();
    let (go_on, wait) = mpsc::channel::<()>();
    let wait = Arc::new(Mutex::new(wait));
    server
        .serve_datagrams((2, "lane"), |_| {
            let (entered, wait) = (entered.clone(), Arc::clone(&wait));
            move |turn: &[Datagram]| {
                entered.send(number(&turn[0])).unwrap();
                wait.lock().unwrap().recv_timeout(WAIT).unwrap();
            }
        })
        .unwrap();
    let client = client(&network);
    let (ours, theirs) = connected((&server, &identity), &client, 1).remove(0);
    ours.send_datagram(&numbered(1)).unwrap();
    assert_eq!(at_work.recv_timeout(WAIT), Ok(1));
    // More comes while the lane works, then the connection goes.
    ours.send_datagram(&numbered(2)).unwrap();
    ours.close(0, "left");
    drop(theirs);
    // The next one may get the same handle: it is served from its own start, by the lane that is
    // free.
    server.shared().routing.lock().first_lane = 1;
    let (next, _kept) = connected((&server, &identity), &client, 1).remove(0);
    next.send_datagram(&numbered(3)).unwrap();
    go_on.send(()).unwrap();
    let mut heard = Vec::new();
    while heard.last() != Some(&3) {
        heard.push(at_work.recv_timeout(WAIT).expect("the next one's"));
        go_on.send(()).unwrap();
    }
    assert!(heard.len() <= 2, "{heard:?}");
}

#[test]
fn the_lanes_end_with_their_endpoint() {
    let network = MemoryNetwork::new(11);
    let (server, _) = server(&network);
    let alive = Arc::new(());
    server
        .serve_datagrams((3, "lane"), |_| {
            let alive = Arc::clone(&alive);
            move |_: &[Datagram]| drop(Arc::clone(&alive))
        })
        .unwrap();
    assert!(
        server
            .serve_datagrams((1, "lane"), |_| |_: &[Datagram]| ())
            .is_err()
    );
    assert_eq!(Arc::strong_count(&alive), 4);
    drop(server);
    let until = Instant::now() + WAIT;
    while Arc::strong_count(&alive) > 1 {
        assert!(
            Instant::now() < until,
            "a lane goes on without its endpoint"
        );
        std::thread::yield_now();
    }
}

/// Says so when it is dropped, also when its holder failed.
struct Done<'a>(&'a AtomicBool);

impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// Runs `body` while every connection of `server` gets another lane of `lanes`, again and again.
/// The moves end with `body`, also when it fails: a scope waits for all its threads before it
/// lets a failure out, so they would go on for ever and nobody would hear of the failure.
fn while_shuffled<T>(server: &Endpoint, lanes: usize, body: impl FnOnce() -> T) -> T {
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let _done = Done(&done);
        scope.spawn(|| shuffle(server, lanes, &done));
        body()
    })
}

/// Gives every connection of `server` another lane of `lanes`, again and again until `done`.
fn shuffle(server: &Endpoint, lanes: usize, done: &AtomicBool) {
    let mut round = 0;
    while !done.load(Ordering::Acquire) {
        round += 1;
        for (index, slot) in server.shared().slots().iter().enumerate() {
            slot.lane.store((index + round) % lanes, Ordering::Release);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn what_fails_while_connections_move_is_told() {
    let (told, heard) = mpsc::channel();
    std::thread::spawn(move || {
        let (server, _) = server(&MemoryNetwork::new(19));
        let failing = || while_shuffled(&server, 4, || panic!("told"));
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(failing));
        told.send(failed.is_err()).unwrap();
    });
    assert_eq!(heard.recv_timeout(WAIT), Ok(true));
}

#[test]
fn downloads_stay_whole_while_their_connections_move() {
    const SIZE: usize = 2_000_000;
    let network = MemoryNetwork::new(12);
    let (server, identity) = server(&network);
    server
        .serve_datagrams((4, "lane"), |_| {
            |turn: &[Datagram]| {
                for one in turn {
                    // Answered while the same connection sends its file.
                    let _ = one.connection.send_datagram(&one.bytes);
                }
            }
        })
        .unwrap();
    let client = client(&network);
    let connections = connected((&server, &identity), &client, 4);
    network.set_conditions(Conditions {
        loss: 0.01,
        reorder: 0.1,
        jitter: Duration::from_millis(2),
        ..Conditions::default()
    });
    let byte = |at: usize, of: usize| (at.wrapping_mul(31) + of) as u8;
    let downloads = || {
        std::thread::scope(|scope| {
            let readers: Vec<_> = connections
                .iter()
                .enumerate()
                .map(|(of, (ours, theirs))| {
                    scope.spawn(move || {
                        let stream = theirs.open_bi(Some(Instant::now() + WAIT)).unwrap();
                        let file: Vec<u8> = (0..SIZE).map(|at| byte(at, of)).collect();
                        stream
                            .write_all(&file, Some(Instant::now() + 4 * WAIT))
                            .unwrap();
                        stream.finish().unwrap();
                        stream
                            .wait_finished(Some(Instant::now() + 4 * WAIT))
                            .unwrap();
                    });
                    scope.spawn(move || {
                        let stream = ours.accept_bi(Some(Instant::now() + WAIT)).unwrap();
                        let (mut read, mut room) = (0, vec![0; 64 * 1024]);
                        loop {
                            let deadline = Some(Instant::now() + 4 * WAIT);
                            let count = stream.read(&mut room, deadline).unwrap();
                            if count == 0 {
                                return read;
                            }
                            for (at, got) in room[..count].iter().enumerate() {
                                assert_eq!(*got, byte(read + at, of), "byte {}", read + at);
                            }
                            read += count;
                            ours.send_datagram(b"here").unwrap();
                        }
                    })
                })
                .collect();
            for reader in readers {
                assert_eq!(reader.join().unwrap(), SIZE);
            }
        })
    };
    while_shuffled(&server, 4, downloads);
}

#[test]
fn a_stuck_reader_holds_nobody_up() {
    let network = MemoryNetwork::new(13);
    let (server, identity) = server(&network);
    let (send, heard) = mpsc::channel();
    server
        .serve_datagrams((1, "lane"), |_| {
            let send = send.clone();
            move |turn: &[Datagram]| {
                for one in turn {
                    send.send(number(one)).unwrap();
                }
            }
        })
        .unwrap();
    let client = client(&network);
    let connections = connected((&server, &identity), &client, 2);
    let (stuck, live) = (&connections[0], &connections[1]);
    // One player never reads: its stream fills up to the peer's window, and it is sent far more
    // datagrams than its buffer holds.
    let stream = stuck.1.open_bi(Some(Instant::now() + WAIT)).unwrap();
    let much = vec![7; 64 * 1024];
    let soon = || Some(Instant::now() + Duration::from_millis(200));
    while stream.write_all(&much, soon()).is_ok() {}
    for _ in 0..2_000 {
        stuck.1.send_datagram(&much[..1000]).unwrap();
    }
    // The other, on the same lane, is served as ever.
    for sent in 1..=100 {
        live.0.send_datagram(&numbered(sent)).unwrap();
        assert_eq!(heard.recv_timeout(WAIT), Ok(sent));
    }
    assert!(stuck.0.closed().is_none(), "nor is the stuck one dropped");
}

#[test]
fn a_moved_connections_timer_still_fires() {
    let network = MemoryNetwork::new(14);
    let identity = Identity::from_seed(&[1; 32]).unwrap();
    let mut config = Config::server();
    config.idle_timeout = Duration::from_millis(800);
    config.keep_alive = None;
    let link = network.link(SERVER.parse().unwrap());
    let server = Endpoint::server_on(link, &identity, config).unwrap();
    server
        .serve_datagrams((3, "lane"), |_| |_: &[Datagram]| ())
        .unwrap();
    let mut config = Config::game();
    config.keep_alive = None;
    let link = network.link("10.0.0.2:0".parse().unwrap());
    let client = Endpoint::client_on(link, config).unwrap();
    let (_ours, theirs) = connected((&server, &identity), &client, 1).remove(0);
    // Nothing is heard of the game any more. The timer that ends its connection is with the
    // lane that served it last; another serves it from now on.
    network.set_conditions(Conditions {
        loss: 1.0,
        ..Conditions::default()
    });
    for slot in server.shared().slots() {
        slot.lane.store(2, Ordering::Release);
    }
    let ended = theirs.wait_closed(Some(Instant::now() + WAIT));
    assert_eq!(ended, Some(crate::Reason::TimedOut));
    // And once it is gone nobody keeps a timer of it.
    assert!(server.wait_idle(Some(Instant::now() + WAIT)));
    let shared = server.shared();
    let until = Instant::now() + WAIT;
    while (0..3).any(|index| shared.lane(Some(index)).deadline().is_some()) {
        assert!(Instant::now() < until, "a gone connection's timer is kept");
        std::thread::yield_now();
    }
}

#[test]
fn closing_tells_every_connection_why() {
    let network = MemoryNetwork::new(15);
    let (server, identity) = server(&network);
    server
        .serve_datagrams((4, "lane"), |_| |_: &[Datagram]| ())
        .unwrap();
    let client = client(&network);
    let connections = connected((&server, &identity), &client, 40);
    for (index, slot) in server.shared().slots().iter().enumerate() {
        slot.lane.store(index % 4, Ordering::Release);
    }
    for (ours, _) in &connections {
        ours.send_datagram(&numbered(1)).unwrap();
    }
    server.close(6, "stopping");
    for (ours, _) in &connections {
        let ended = ours.wait_closed(Some(Instant::now() + WAIT));
        let reason = "stopping".to_owned();
        assert_eq!(ended, Some(crate::Reason::Closed { code: 6, reason }));
    }
    assert!(server.wait_idle(Some(Instant::now() + WAIT)));
}

#[test]
fn a_handler_may_send_to_every_other_connection_at_once() {
    const CONNECTIONS: usize = 16;
    const EACH: usize = 200;
    let network = MemoryNetwork::new(16);
    let (server, identity) = server(&network);
    let everyone: Arc<Mutex<Vec<Connection>>> = Arc::default();
    server
        .serve_datagrams((4, "lane"), |_| {
            let everyone = Arc::clone(&everyone);
            move |turn: &[Datagram]| {
                let everyone = everyone.lock().unwrap().clone();
                for one in turn {
                    for other in &everyone {
                        // Every lane to every connection: none may wait for another.
                        let _ = other.send_datagram(&one.bytes);
                    }
                }
            }
        })
        .unwrap();
    let client = client(&network);
    let connections = connected((&server, &identity), &client, CONNECTIONS);
    *everyone.lock().unwrap() = connections
        .iter()
        .map(|(_, theirs)| theirs.clone())
        .collect();
    for (index, slot) in server.shared().slots().iter().enumerate() {
        slot.lane.store(index % 4, Ordering::Release);
    }
    std::thread::scope(|scope| {
        for (ours, _) in &connections {
            scope.spawn(move || {
                for _ in 0..EACH {
                    ours.send_datagram(b"said").unwrap();
                    // Someone's is always on its way while all still speak.
                    let _ = ours.recv_datagram(Some(Instant::now() + WAIT)).unwrap();
                }
            });
        }
    });
    everyone.lock().unwrap().clear();
}

/// Gives the pieces it is sent, one at a time; says when it is dropped.
struct Pieces {
    from: mpsc::Receiver<Option<Vec<u8>>>,
    dropped: mpsc::Sender<()>,
}

impl crate::Feed for Pieces {
    fn fill(&mut self, out: &mut Vec<u8>) -> bool {
        match self.from.try_recv() {
            Ok(Some(piece)) => out.extend(piece),
            Ok(None) => return false,
            Err(_) => {}
        }
        true
    }
}

impl Drop for Pieces {
    fn drop(&mut self) {
        let _ = self.dropped.send(());
    }
}

/// A stream from the server that a feed writes: the game's end of it, what gives the feed its
/// pieces, what wakes it, and what hears it dropped.
type FedStream = (
    crate::Stream,
    mpsc::Sender<Option<Vec<u8>>>,
    crate::Feeder,
    mpsc::Receiver<()>,
);

fn fed((ours, theirs): &(Connection, Connection), patience: Duration) -> FedStream {
    let soon = Some(Instant::now() + WAIT);
    let game = ours.open_bi(soon).unwrap();
    game.write_all(b"listen", soon).unwrap();
    let stream = theirs.accept_bi(soon).unwrap();
    let ((pieces, from), (dropped, gone)) = (mpsc::channel(), mpsc::channel());
    let feeder = stream.feed(Box::new(Pieces { from, dropped }), patience);
    (game, pieces, feeder, gone)
}

#[test]
fn a_fed_stream_carries_every_piece_in_order_and_ends_with_its_feed() {
    let network = MemoryNetwork::new(17);
    let (server, identity) = server(&network);
    server
        .serve_datagrams((2, "lane"), |_| |_: &[Datagram]| ())
        .unwrap();
    let client = client(&network);
    let connection = connected((&server, &identity), &client, 1).remove(0);
    let (game, pieces, feeder, gone) = fed(&connection, WAIT);
    // Many more bytes than the game's window, and pieces of every size.
    let piece = |number: usize| vec![number as u8; number * 97 % 60_000 + 1];
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for number in 0..300 {
                pieces.send(Some(piece(number))).unwrap();
                feeder.wake();
            }
            pieces.send(None).unwrap();
            feeder.wake();
        });
        let mut read = Vec::new();
        let mut room = vec![0; 64 * 1024];
        loop {
            let count = game.read(&mut room, Some(Instant::now() + WAIT)).unwrap();
            if count == 0 {
                break;
            }
            read.extend_from_slice(&room[..count]);
        }
        let sent: Vec<u8> = (0..300).flat_map(piece).collect();
        assert!(read == sent, "{} of {} bytes", read.len(), sent.len());
    });
    assert_eq!(gone.recv_timeout(WAIT), Ok(()));
}

#[test]
fn a_feed_is_dropped_when_its_peer_takes_nothing_or_is_gone() {
    let network = MemoryNetwork::new(18);
    let (server, identity) = server(&network);
    server
        .serve_datagrams((1, "lane"), |_| |_: &[Datagram]| ())
        .unwrap();
    let client = client(&network);
    let mut connections = connected((&server, &identity), &client, 2);
    // No patience: given up at the first piece that does not fit the window.
    let (_stuck, pieces, feeder, gone) = fed(&connections[0], Duration::ZERO);
    while gone.try_recv().is_err() {
        let _ = pieces.send(Some(vec![1; 64 * 1024]));
        feeder.wake();
        std::thread::yield_now();
    }
    assert!(connections[0].0.closed().is_none(), "its connection stays");
    // One whose connection ends goes with it, though nothing is written.
    let (_game, _pieces, feeder, gone) = fed(&connections[1], WAIT);
    let (ours, _theirs) = connections.remove(1);
    ours.close(0, "left");
    assert_eq!(gone.recv_timeout(WAIT), Ok(()));
    feeder.wake();
}
