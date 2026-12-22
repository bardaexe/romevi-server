// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A relay a game server's owner hosts on a machine with a public address.
//!
//! Players connect to the relay's players' port; the game server connects out to the relay's
//! link port from its own game socket, so the home needs no open port and its address is never
//! shown. Players' UDP datagrams are forwarded opaquely in sealed tunnel frames that carry the
//! player's real address ([`romevi_quic::tunnel`]); the relay runs no QUIC for players and holds
//! none of their keys. A flow table limits what reaches the home line ([`flows`]).
//!
//! The game server uses this library for its side of the link ([`link::dial`]) and the secret's
//! derivations ([`secret`]), so both ends share one definition.

pub mod budget;
pub mod config;
pub mod flows;
pub mod forward;
pub mod link;
pub mod log;
pub mod quic_look;
pub mod run;
pub mod secret;

pub use config::RelaySettings;
pub use run::Relay;
pub use secret::Secret;
