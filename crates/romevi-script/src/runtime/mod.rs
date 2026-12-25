// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The runtime: the running resources of a server on one instruction budget, their lifecycle,
//! the players they see, what they send out, and the server's tick.

#[cfg(test)]
mod lifecycle_tests;
mod outbound;
#[cfg(test)]
mod outbound_tests;
mod permitted;
mod players;
pub(crate) mod rate;
mod resource;
#[allow(clippy::module_inception)]
mod runtime;
mod tick;
#[cfg(test)]
mod tick_tests;

pub use outbound::*;
pub use players::*;
pub(crate) use resource::*;
pub use runtime::*;
