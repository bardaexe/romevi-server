// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_script::Game;
pub type NativeBridge = unsafe extern "C" fn(u32, u64, *const u8, usize, *mut u8, usize) -> isize; // B-g §9.10 NativeBridge
