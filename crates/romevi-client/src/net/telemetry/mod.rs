// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Player telemetry: what the player does in the game, recorded and sent straight to the portal,
//! never through the game server (`romevi-portal` `docs/telemetry.md` is the contract: the batch
//! format, the endpoint and the answers).
//!
//! Part of playing on servers: the player reads what is recorded and accepts it in the launcher
//! before their first join. The launcher says no until then and in its Developer mode (it passes
//! `ROMEVI_TELEMETRY=0` and answers live on its pipe, `{"op":"telemetry-consent"}`), and a server
//! of an older version may still say no in the order `world`. Either says no: nothing is
//! recorded, no token is asked for and nothing is sent.
//!
//! The frame records ([`frame`], and the fight's records through [`record`]); a background thread
//! ([`start`]) makes a batch about every minute (sooner at [`BATCH_RECORDS`]), compresses it and
//! sends it with a telemetry token the launcher gets from the portal (`{"op":"telemetry"}`).
//! Telemetry never waits on the game, and the game never waits on it.
//!
//! The records are `crate::platform::telemetry` (every layer records); the frame's are
//! `crate::frame::telemetry`; this module writes and sends the batches.

mod send;
mod write;

#[cfg(test)]
mod tests;

pub(crate) use send::start;
