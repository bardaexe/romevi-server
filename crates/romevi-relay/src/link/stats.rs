// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a relay counts and tells its server (`STATS`).

/// The relay's counts, as of its last `STATS` line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Players' addresses that have a flow now.
    pub flows: u64,
    /// Of those, the ones the server finished a handshake with.
    pub verified: u64,
    /// New flows refused (not QUIC, over a budget, too many from one address, table full).
    pub refused_new: u64,
    /// Packets of known flows refused for their rate.
    pub refused_rate: u64,
    /// Bytes of players' packets sent on to the server.
    pub bytes_to_server: u64,
    /// Bytes of the server's packets sent on to players.
    pub bytes_to_players: u64,
}

impl Stats {
    /// The six counts, separated by spaces.
    pub fn text(&self) -> String {
        format!(
            "{} {} {} {} {} {}",
            self.flows,
            self.verified,
            self.refused_new,
            self.refused_rate,
            self.bytes_to_server,
            self.bytes_to_players
        )
    }

    /// Six counts from `words`.
    pub fn parse<'a>(words: &mut impl Iterator<Item = &'a str>) -> Option<Self> {
        let mut next = || words.next()?.parse::<u64>().ok();
        Some(Self {
            flows: next()?,
            verified: next()?,
            refused_new: next()?,
            refused_rate: next()?,
            bytes_to_server: next()?,
            bytes_to_players: next()?,
        })
    }
}
