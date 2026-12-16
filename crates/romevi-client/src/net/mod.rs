// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Being online: the session thread ([`session`]), getting back on after the connection drops
//! ([`reconnect`]), and telemetry's batches to the portal ([`telemetry`]).

pub(crate) mod reconnect;
pub mod session;
pub(crate) mod telemetry;
