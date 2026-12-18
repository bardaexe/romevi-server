// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Rates a resource sets on what players' games send it (`Nui.SetCallbackLimit`,
//! `task:SetReportLimit`): each player at most so many of one kind in any window. One more is
//! dropped before any handler hears it. The time is the runtime's clock, passed in.

use std::{
    collections::{BTreeMap, VecDeque},
    time::Duration,
};

/// The most a limit allows in its window.
pub(crate) const MAX_COUNT: u64 = 10_000;
/// The longest window, in milliseconds: an hour.
pub(crate) const MAX_WINDOW_MS: u64 = 3_600_000;

/// At most `count` in any `window`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limit {
    pub count: usize,
    pub window: Duration,
}

impl Limit {
    /// The limit a script gave as `count` and `milliseconds` (each at least 1, at most
    /// [`MAX_COUNT`] and [`MAX_WINDOW_MS`]); none, lifting it, when `count` is none.
    pub(crate) fn of(count: Option<u64>, milliseconds: Option<u64>) -> mlua::Result<Option<Self>> {
        let Some(count) = count else {
            return Ok(None);
        };
        let milliseconds = milliseconds.unwrap_or(0);
        if !(1..=MAX_COUNT).contains(&count) || !(1..=MAX_WINDOW_MS).contains(&milliseconds) {
            return Err(mlua::Error::runtime(format!(
                "a limit is 1 to {MAX_COUNT} in 1 to {MAX_WINDOW_MS} milliseconds"
            )));
        }
        Ok(Some(Self {
            count: usize::try_from(count).unwrap_or(usize::MAX),
            window: Duration::from_millis(milliseconds),
        }))
    }
}

/// What a page's callback `name` is limited as.
pub(crate) fn callback(name: &str) -> String {
    format!("callback {name}")
}

/// What the reports of run or group `id` are limited as.
pub(crate) fn run(id: u64) -> String {
    format!("run {id}")
}

/// A resource's limits by what they limit (`callback <name>`, `task <id>`, `group <id>`), and
/// when each player's recent ones came.
#[derive(Debug, Default)]
pub(crate) struct Rates {
    limits: BTreeMap<String, Limit>,
    seen: BTreeMap<(String, u64), VecDeque<Duration>>,
}

impl Rates {
    /// Limit `what` from now on; none lifts its limit.
    pub(crate) fn set(&mut self, what: &str, limit: Option<Limit>) {
        match limit {
            Some(limit) => {
                self.limits.insert(what.to_owned(), limit);
            }
            None => {
                self.limits.remove(what);
                self.seen.retain(|(limited, _), _| limited != what);
            }
        }
    }

    /// Whether one more `what` from `player` at `now` is within its limit; counted when it is.
    /// What has no limit is always allowed, and not counted.
    pub(crate) fn allow(&mut self, what: &str, player: u64, now: Duration) -> bool {
        let Some(limit) = self.limits.get(what).copied() else {
            return true;
        };
        let times = self.seen.entry((what.to_owned(), player)).or_default();
        while times
            .front()
            .is_some_and(|at| now.saturating_sub(*at) >= limit.window)
        {
            times.pop_front();
        }
        if times.len() >= limit.count {
            return false;
        }
        times.push_back(now);
        true
    }

    /// `player` left: what was counted of them goes.
    pub(crate) fn forget_player(&mut self, player: u64) {
        self.seen.retain(|(_, counted), _| *counted != player);
    }

    /// `what` ended (a task, a group): its limit and counts go.
    pub(crate) fn forget(&mut self, what: &str) {
        self.set(what, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn millis(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    #[test]
    fn each_player_gets_the_count_in_any_window() {
        let mut rates = Rates::default();
        assert!(
            rates.allow("callback buy", 1, millis(0)),
            "no limit, no count"
        );
        rates.set(
            "callback buy",
            Some(Limit {
                count: 2,
                window: millis(1000),
            }),
        );
        assert!(rates.allow("callback buy", 1, millis(0)));
        assert!(rates.allow("callback buy", 1, millis(10)));
        assert!(!rates.allow("callback buy", 1, millis(999)));
        // Another player and another name count on their own.
        assert!(rates.allow("callback buy", 2, millis(999)));
        assert!(rates.allow("callback sell", 1, millis(999)));
        // The first one is a window old: one more fits, and then not.
        assert!(rates.allow("callback buy", 1, millis(1000)));
        assert!(!rates.allow("callback buy", 1, millis(1009)));
        assert!(rates.allow("callback buy", 1, millis(1010)));

        rates.forget_player(1);
        assert!(rates.allow("callback buy", 1, millis(1011)));
        assert!(rates.allow("callback buy", 1, millis(1012)));
        assert!(!rates.allow("callback buy", 1, millis(1013)));
        rates.forget("callback buy");
        for at in 0..10 {
            assert!(rates.allow("callback buy", 1, millis(1014 + at)));
        }
    }
}
