// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The accept loop: every QUIC connection on a thread of its own, and once a minute a line in
//! the log when the limits per address turned connections away.
use crate::{
    app::Hub,
    net::{address_limit::refusal_note, connection::serve_connection},
};
use std::{
    io,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

/// How often the log is told about connections the limits per address refused.
const REFUSALS_NOTED_EVERY: Duration = Duration::from_secs(60);

/// Take QUIC connections one after another, each served on a thread of its own, until the
/// endpoint stops.
pub(crate) fn accept(shared: &Arc<Hub>) -> io::Result<()> {
    let mut refused = shared.endpoint.refused_per_address();
    let mut next_note = Instant::now() + REFUSALS_NOTED_EVERY;
    loop {
        match shared.endpoint.accept(Some(next_note)) {
            Ok(quic) => {
                let serving = Arc::clone(shared);
                let started = thread::Builder::new()
                    .name("romevi-connection".into())
                    .spawn(move || serve_connection(&serving, quic));
                if let Err(error) = started {
                    error!("server", "could not start a connection's thread: {error}");
                }
            }
            Err(error)
                if romevi_quic::Reason::of(&error) == Some(&romevi_quic::Reason::Stopped) =>
            {
                return Ok(());
            }
            Err(error) if error.kind() == io::ErrorKind::TimedOut => {}
            Err(error) => return Err(error),
        }
        if Instant::now() >= next_note {
            next_note = Instant::now() + REFUSALS_NOTED_EVERY;
            let now = shared.endpoint.refused_per_address();
            if let Some(line) = refusal_note(refused, now) {
                warn!("server", "{line}");
            }
            refused = now;
        }
    }
}
