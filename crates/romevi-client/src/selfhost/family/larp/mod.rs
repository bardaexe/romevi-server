// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The family of runtimes that map a prepared copy of the title with the Windows loader.

pub mod title;
#[cfg(all(windows, target_arch = "x86_64"))]
pub(in crate::selfhost) mod trigger;
