// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the rules decide for the players' games.

/// What a player's push stream sends next (`LISTEN`).
pub(crate) enum Outgoing {
    /// Event tokens, oldest first, as many as fit in one frame.
    Events(Vec<String>),
    /// Packets, one a line, at most `packet::MAX_PACKET` bytes.
    Packets(Vec<u8>),
    /// The player's world changed (their routing bucket, or its time, weather or population):
    /// the stream sends `romevi:world` again (`crate::buckets`).
    World,
}
