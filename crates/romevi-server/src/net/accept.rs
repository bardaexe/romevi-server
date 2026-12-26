// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The accept loop: one thread takes every connection's arrival, and each stream a peer opens
//! is served on a thread of its own ([`serve_stream_on`]); a connection costs no thread until
//! it opens a stream. The loop also closes connections nobody uses ([`unused`]) and, once a
//! minute, tells the log when the limits per address turned connections away. It never waits
//! on a stream: it only starts their threads.
use crate::{
    app::Hub,
    net::{
        address_limit::refusal_note,
        connection::{Link, serve_stream_on},
        unused::unused,
    },
};
use romevi_quic::{Arrival, Close, Reason};
use std::{
    collections::HashMap,
    io,
    sync::Arc,
    time::{Duration, Instant},
};

/// How often the log is told about connections the limits per address refused.
const REFUSALS_NOTED_EVERY: Duration = Duration::from_secs(60);

/// How often the loop looks for unused connections.
const SWEEP_EVERY: Duration = Duration::from_secs(5);

/// Take every arrival until the endpoint stops.
pub(crate) fn accept(shared: &Arc<Hub>) -> io::Result<()> {
    let mut open: HashMap<u64, Arc<Link>> = HashMap::new();
    let mut refused = shared.endpoint.refused_per_address();
    let mut next_note = Instant::now() + REFUSALS_NOTED_EVERY;
    let mut next_sweep = Instant::now() + SWEEP_EVERY;
    loop {
        match shared.endpoint.arrival(Some(next_sweep.min(next_note))) {
            Ok(arrival) => take(shared, &mut open, arrival),
            Err(error) if Reason::of(&error) == Some(&Reason::Stopped) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::TimedOut => {}
            Err(error) => return Err(error),
        }
        let now = Instant::now();
        if now >= next_sweep {
            next_sweep = now + SWEEP_EVERY;
            close_unused(&open, now);
        }
        if now >= next_note {
            next_note = now + REFUSALS_NOTED_EVERY;
            let count = shared.endpoint.refused_per_address();
            if let Some(line) = refusal_note(refused, count) {
                warn!("server", "{line}");
            }
            refused = count;
        }
    }
}

/// One arrival: a connection gets its [`Link`], a stream its thread, and a connection gone
/// lets go of its link (its count toward a profile with it).
fn take(shared: &Arc<Hub>, open: &mut HashMap<u64, Arc<Link>>, arrival: Arrival) {
    match arrival {
        Arrival::Connected(quic) => {
            open.insert(quic.id(), Arc::new(Link::new(Some(quic))));
        }
        Arrival::Stream(quic, stream) => {
            let link = open
                .entry(quic.id())
                .or_insert_with(|| Arc::new(Link::new(Some(quic))));
            serve_stream_on(shared, link, stream);
        }
        Arrival::Closed(id) => {
            open.remove(&id);
        }
    }
}

/// Closes the connections no stream was served on for [`crate::net::unused::UNUSED_LIFE`].
/// They stay in `open` until they are gone.
fn close_unused(open: &HashMap<u64, Arc<Link>>, now: Instant) {
    let activity: Vec<_> = open.iter().map(|(id, link)| link.activity(*id)).collect();
    for id in unused(now, &activity) {
        if let Some(quic) = open.get(&id).and_then(|link| link.quic.as_ref()) {
            // The plain end of a connection: no new code goes over the wire.
            quic.close(Close::Left.code(), "unused");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Server, ServerOptions, net::unused::UNUSED_LIFE};
    use romevi_quic::{Config, Endpoint, MemoryNetwork, Trust};
    use std::sync::atomic::Ordering;

    /// Longer than any step here takes.
    const WAIT: Duration = Duration::from_secs(30);

    /// Takes arrivals until `done` says so.
    fn take_until(
        server: &Server,
        open: &mut HashMap<u64, Arc<Link>>,
        done: impl Fn(&HashMap<u64, Arc<Link>>) -> bool,
    ) {
        while !done(open) {
            let until = Some(Instant::now() + WAIT);
            let arrival = server.shared.endpoint.arrival(until).expect("an arrival");
            take(&server.shared, open, arrival);
        }
    }

    #[test]
    fn only_a_connection_without_a_stream_is_closed_and_it_may_dial_again() {
        let network = MemoryNetwork::new(31);
        let address = "10.1.0.1:46060".parse().unwrap();
        let options = ServerOptions {
            listen: address,
            capacity: 4,
            key: String::new(),
        };
        let server = Server::bind_on(options, network.link(address));
        let trust = Trust::Key(server.server_key());
        let player = |port: u16| {
            let link = network.link(([10, 1, 0, 2], port).into());
            Endpoint::client_on(link, Config::game()).unwrap()
        };
        let mut open = HashMap::new();
        let (playing, looking) = (player(50000), player(50001));
        let looks = looking.connect(address, trust).unwrap();
        let plays = playing.connect(address, trust).unwrap();
        let quic = plays.clone();
        let joining = std::thread::spawn(move || {
            romevi_link::Connection::join_over(quic, "player", "").unwrap()
        });
        take_until(&server, &mut open, |open| {
            let served = |link: &Arc<Link>| link.streams.load(Ordering::Acquire) == 1;
            open.len() == 2 && open.values().any(served)
        });
        let mut game = joining.join().unwrap();

        // Nothing is closed before its time, however often the loop looks.
        close_unused(&open, Instant::now());
        assert!(looks.closed().is_none());
        // Long after: the game with its control stream stays, the one without a stream goes.
        close_unused(&open, Instant::now() + 10 * UNUSED_LIFE);
        take_until(&server, &mut open, |open| open.len() == 1);
        looks.wait_closed(Some(Instant::now() + WAIT));
        assert!(looks.closed().is_some());
        assert!(plays.closed().is_none());
        assert_eq!(game.snapshot().unwrap().players.len(), 1);
        // The one closed comes back with a new connection, as a launcher does.
        let _again = looking.connect(address, trust).unwrap();
        take_until(&server, &mut open, |open| open.len() == 2);
    }
}
