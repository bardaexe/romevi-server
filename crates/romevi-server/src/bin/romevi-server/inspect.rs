// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `inspect`: who is on a running server.
use anyhow::{Context, Result};
use romevi_quic::{Fingerprint, Trust};
use std::net::SocketAddr;

/// Lists who is on a running server. Without a key, only a server on this PC is trusted as it
/// is; any other must be named by its key, as a game checks it.
pub(crate) fn inspect(server: SocketAddr, key: Option<Fingerprint>) -> Result<()> {
    let trust = key.map_or(Trust::Loopback, Trust::Key);
    let context = if key.is_none() && !server.ip().is_loopback() {
        "requesting the player list (a server on another PC needs --server-key)"
    } else {
        "requesting the player list"
    };
    let snapshot = romevi_session::inspect(server, trust, "").context(context)?;
    println!("{}/{} connected", snapshot.players.len(), snapshot.capacity);
    for player in &snapshot.players {
        let mut line = format!("{}  {}", player.id, player.name);
        if let Some(transform) = player.motion.and_then(|motion| motion.transform) {
            let [x, y, z] = transform.position();
            line.push_str(&format!("  ({x:.2}, {y:.2}, {z:.2})"));
        }
        println!("{line}");
    }
    Ok(())
}
