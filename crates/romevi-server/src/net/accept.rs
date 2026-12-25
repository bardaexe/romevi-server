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
