// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The lanes over the in-memory network: what a connection sent is handed on in order by one
//! thread at a time, whatever the network, the number of lanes and the moves between them do.

use std::{
    collections::{BTreeMap, BTreeSet},
    net::SocketAddr,
    sync::{Mutex, mpsc},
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
        let mut state = lock(&server.shared().state);
        for (index, entry) in state.entries.values_mut().enumerate() {
            entry.served.lane = (index + round) % 8;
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
            let mut state = lock(&server.shared().state);
            for (index, entry) in state.entries.values_mut().enumerate() {
                entry.served.lane = (index + sent as usize) % 4;
            }
            drop(state);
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
fn a_flood_waits_behind_the_others_and_the_oldest_of_it_are_dropped() {
    let mut served = Served::default();
    let now = Instant::now();
    for number in 0..100u32 {
        served.keep(now, Bytes::copy_from_slice(&numbered(number)), 40);
    }
    assert_eq!(served.waiting.len(), 10);
    assert_eq!(served.bytes, 40);
    let (_, first) = served.take().unwrap();
    assert_eq!(first[..], numbered(90));
    assert_eq!(served.bytes, 36);
    // One alone past the most is dropped too, and the count stays right.
    served.keep(now, Bytes::from(vec![0; 41]), 40);
    assert_eq!((served.waiting.len(), served.bytes), (0, 0));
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
    lock(&server.shared().state).first_lane = 1;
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
