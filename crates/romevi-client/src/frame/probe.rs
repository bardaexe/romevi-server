// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The development probe's lines in `framework.log`.

use std::sync::Mutex;

/// The development probe's lines (`romevi_game::probe`; nothing unless it is on): each start
/// asked in free roam, and the save requests when their count changes.
pub(super) fn probe_log() {
    static SAVES: Mutex<(u64, u64)> = Mutex::new((0, 0));
    let (starts, dropped) = romevi_game::probe::starts();
    for start in starts {
        tracing::info!(
            "world probe: start of script {:08X} {}{}",
            start.hash,
            if start.allowed { "allowed" } else { "refused" },
            if dropped > 0 {
                format!(" ({dropped} not logged so far)")
            } else {
                String::new()
            }
        );
    }
    let now = romevi_game::probe::saves();
    if let Ok(mut seen) = SAVES.lock()
        && *seen != now
    {
        *seen = now;
        tracing::warn!(
            "world probe: save requests so far: {} autosave, {} script save",
            now.0,
            now.1
        );
    }
}
