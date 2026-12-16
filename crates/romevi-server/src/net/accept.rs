// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The accept loop: every QUIC connection on a thread of its own.
use crate::{app::Hub, net::connection::serve_connection};
use std::{io, sync::Arc, thread};

/// Take QUIC connections one after another, each served on a thread of its own, until the
/// endpoint stops.
pub(crate) fn accept(shared: &Arc<Hub>) -> io::Result<()> {
    loop {
        match shared.endpoint.accept(None) {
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
    }
}
