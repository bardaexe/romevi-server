// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Connections and streams: the accept loop, each connection, its control, push and files
//! streams, the players' datagrams, voice, the answers about the server, and what the syncs cost.
pub(crate) mod accept;
pub(crate) mod connection;
pub(crate) mod control;
pub(crate) mod datagrams;
mod discovery;
pub(crate) mod files;
mod launcher;
pub(crate) mod load;
pub(crate) mod push;
pub(crate) mod voice;
pub(crate) use connection::Link;

#[cfg(test)]
mod tests;
