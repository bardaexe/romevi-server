// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! For the development probe (`crate::probe`, the word `unlocks`): the first ids of no known
//! kind the game asked about. Without the probe nothing is kept.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// At most this many ids are kept.
pub const MOST: usize = 64;

/// The ids so far, and how many of them [`take_new`] handed out.
struct Asked {
    ids: Vec<u32>,
    reported: usize,
}

static KEEPING: AtomicBool = AtomicBool::new(false);
static ASKED: Mutex<Asked> = Mutex::new(Asked {
    ids: Vec::new(),
    reported: 0,
});

/// Keep the ids from now on (the probe is on).
pub fn keep() {
    KEEPING.store(true, Ordering::Release);
}

/// The game asked about `id`, on any thread. An id asked about while another thread is here is
/// kept the next time.
pub(super) fn note(id: u32) {
    if !KEEPING.load(Ordering::Relaxed) {
        return;
    }
    let Ok(mut asked) = ASKED.try_lock() else {
        return;
    };
    if asked.ids.len() < MOST && !asked.ids.contains(&id) {
        asked.ids.push(id);
        if asked.ids.len() == MOST {
            KEEPING.store(false, Ordering::Release);
        }
    }
}

/// The ids kept since the last call.
pub fn take_new() -> Vec<u32> {
    let Ok(mut asked) = ASKED.lock() else {
        return Vec::new();
    };
    let new = asked.ids[asked.reported..].to_vec();
    asked.reported = asked.ids.len();
    new
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_id_is_kept_once_up_to_the_most() {
        let _alone = super::super::tests::alone();
        note(7);
        assert!(take_new().is_empty(), "nothing is kept without the probe");
        keep();
        for id in [7, 8, 7] {
            note(id);
        }
        assert_eq!(take_new(), [7, 8]);
        assert!(take_new().is_empty());
        for id in 0..200 {
            note(1000 + id);
        }
        assert_eq!(take_new().len(), MOST - 2);
        note(9);
        assert!(take_new().is_empty());
    }
}
