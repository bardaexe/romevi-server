// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's side of the anti-cheat's interface (`romevi_guard_api`). The anti-cheat is a
//! library of its own that this repository does not hold, and this server loads none yet: it
//! runs on its own rules alone and says so.

/// What the log says once at start.
pub use romevi_guard_api::stub::NOTICE;

/// What `status` says.
pub(crate) const STATUS: &str = "no detection: only the server's own rules apply";
