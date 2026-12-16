// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The launcher's lease: while a player plays, their launcher keeps a lease open on an encrypted
//! stream of its own and renews it. The game joins with the lease (`JOIN ... <ticket> <lease>`);
//! when the lease ends (closed, expired, its stream lost, or the account banned) the game on it
//! is closed with [`Close::Launcher`] and asks its launcher to join again.
//!
//! Each request is `LAUNCHER 1 <launcher key> <nonce> <sealed JSON>` and each answer
//! `LEASE <nonce> <sealed JSON>` or `ERROR launcher`, sealed with a key derived as for `AUTH`
//! (info `romevi-launcher-presence-1`).

pub(crate) mod leases;
pub(crate) mod seal;

pub(crate) use leases::Registry;

/// What a launcher that shows profile prompts says it has, opening its lease.
pub(crate) const PROFILE_ASK: &str = "profile-ask";

#[cfg(test)]
mod tests;
