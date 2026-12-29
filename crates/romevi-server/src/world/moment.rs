// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! When something happens in the world, as its rules are told it.

use std::time::Instant;

/// When a rule runs, and what the server outside the world says at that time. The server makes
/// one for each call (`Hub::moment`); a test makes its own.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Moment {
    /// The time.
    pub(crate) now: Instant,
    /// The server's clock: milliseconds since it started, wrapping. What views and claims carry.
    pub(crate) clock: u32,
    /// Players enter the world only once a resource spawned them (an account server, or one
    /// running resources).
    pub(crate) requires_spawn: bool,
}
