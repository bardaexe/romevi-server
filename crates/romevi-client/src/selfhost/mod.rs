// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The framework in another game runtime, as a mod (`docs/design/ROMEVI-MOD.md`): it finds the
//! title as the runtime maps it, attaches on its entry point, and does for itself what ROME VI's own
//! game client does for it: the same [`romevi_abi::HostV1`], `Present` and `Input`, so the features
//! do not change. ROME VI's own client still attaches it with `romevi_attach_host_v1`, and wins.
//!
//! What is plain is tested anywhere: the PE reading ([`pe`]), the title's name and build and the
//! input's gates ([`gate`]). The rest is Windows: `start`, what a runtime needs of its own code
//! ([`family`]), `attach`, `host` (the table), `present` and `ring` (DXGI), `window` (the window and
//! the runtime's input imports), `gameinput` (the title's input interface), `look` (what else is in the
//! game), `companion` (a launcher for a game that another launcher started), `unjoined` (a join ROME VI
//! cannot start for), `os`.

pub mod family;
pub mod gate;
pub mod pe;

#[cfg(all(windows, target_arch = "x86_64"))]
mod attach;
#[cfg(all(windows, target_arch = "x86_64"))]
mod companion;
#[cfg(all(windows, target_arch = "x86_64"))]
mod gameinput;
#[cfg(all(windows, target_arch = "x86_64"))]
mod host;
#[cfg(all(windows, target_arch = "x86_64"))]
mod look;
#[cfg(all(windows, target_arch = "x86_64"))]
mod os;
#[cfg(all(windows, target_arch = "x86_64"))]
mod present;
#[cfg(all(windows, target_arch = "x86_64"))]
mod ring;
#[cfg(all(windows, target_arch = "x86_64"))]
mod start;
#[cfg(all(windows, target_arch = "x86_64"))]
mod unjoined;
#[cfg(all(windows, target_arch = "x86_64"))]
mod window;

#[cfg(all(windows, target_arch = "x86_64"))]
pub use start::{romevi_selfhost_files_v1, romevi_selfhost_signed_v1, romevi_selfhost_v1};
