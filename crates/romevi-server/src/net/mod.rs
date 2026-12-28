// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Connections and streams: the accept loop, each connection, its control, push and files
//! streams, the players' datagrams, voice, the answers about the server, what the syncs cost, the
//! bytes each lane carried, and reaching the server: the home network's answers, the router's
//! forward, the owner's relays and reach's settings.
pub(crate) mod accept;
pub(crate) mod address_limit;
mod capture;
pub(crate) mod connection;
pub(crate) mod control;
pub(crate) mod datagrams;
mod discovery;
pub(crate) mod files;
pub(crate) mod lan;
mod launcher;
pub(crate) mod load;
mod mods;
pub(crate) mod owner_relay;
pub(crate) mod push;
pub(crate) mod reach;
pub(crate) mod server_list;
pub(crate) mod shared_addresses;
pub(crate) mod socket_buffers;
pub(crate) mod traffic;
pub(crate) mod unused;
pub(crate) mod upnp;
pub(crate) mod voice;
pub(crate) mod vouched;

#[cfg(test)]
mod tests;
