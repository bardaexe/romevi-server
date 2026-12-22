// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Rules for single ids, before their kinds: open, or the game's own lock whatever the kind says.
//!
//! The game asks on any of its threads, the server's word comes on the session's: the list is
//! replaced whole, and held only for that moment. Without a rule a question costs two atomic
//! reads.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{PoisonError, RwLock};

/// The rules, sorted by id.
static RULES: RwLock<Vec<(u32, bool)>> = RwLock::new(Vec::new());
/// There is a rule at all.
static ANY: AtomicBool = AtomicBool::new(false);
/// The rules count now: the player is in the server's world.
static IN_FORCE: AtomicBool = AtomicBool::new(false);

/// These rules, sorted by id, and no others.
pub fn replace(rules: Vec<(u32, bool)>) {
    debug_assert!(rules.is_sorted_by_key(|(id, _)| *id));
    let any = !rules.is_empty();
    let before = {
        let mut held = RULES.write().unwrap_or_else(PoisonError::into_inner);
        ANY.store(any, Ordering::Release);
        std::mem::replace(&mut *held, rules)
    };
    // Freed once the game's threads may read again.
    drop(before);
}

/// Whether the rules count.
pub fn in_force(now: bool) {
    IN_FORCE.store(now, Ordering::Release);
}

/// The rule for `id`, when the rules count and it has one.
pub(super) fn of(id: u32) -> Option<bool> {
    if !ANY.load(Ordering::Acquire) || !IN_FORCE.load(Ordering::Acquire) {
        return None;
    }
    let rules = RULES.read().unwrap_or_else(PoisonError::into_inner);
    let at = rules.binary_search_by_key(&id, |(id, _)| *id).ok()?;
    Some(rules[at].1)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{FIRST, NO_KIND, SECOND, alone};
    use super::super::{is_open, set};
    use super::*;

    #[test]
    fn a_rule_counts_before_the_kind_and_only_in_force() {
        let _alone = alone();
        set(1);
        // `SECOND` (0xC3...) is below `FIRST` (0xF2...).
        replace(vec![(SECOND, true), (FIRST, false)]);
        assert!(is_open(FIRST) && !is_open(SECOND), "not in force yet");
        in_force(true);
        assert!(!is_open(FIRST) && is_open(SECOND) && !is_open(NO_KIND));
        // With every kind closed the rule still counts.
        set(0);
        assert!(is_open(SECOND));
        in_force(false);
        assert!(!is_open(SECOND));
        in_force(true);
        replace(Vec::new());
        assert!(!is_open(SECOND));
    }
}
