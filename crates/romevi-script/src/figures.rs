// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What each resource costs, counted all the time: a few numbers added to as things happen,
//! read by whoever shows them. Nothing here looks at a clock that the runtime did not look at anyway,
//! but for the database's calls, which take far longer than that.

use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// One resource's numbers since it started.
#[derive(Debug, Default)]
pub(crate) struct Counters {
    events_in: AtomicU64,
    events_out: AtomicU64,
    sent: AtomicU64,
    received: AtomicU64,
    database_calls: AtomicU64,
    database_nanos: AtomicU64,
    /// Its script time when the last turn ended.
    at_turn: AtomicU64,
    /// Its longest turn since the figures were last read.
    longest_turn: AtomicU64,
}

/// Adds to a counter that only this server's own work feeds: it never comes near its end.
fn add(counter: &AtomicU64, more: u64) {
    counter.fetch_add(more, Ordering::Relaxed);
}

fn nanos(time: Duration) -> u64 {
    u64::try_from(time.as_nanos()).unwrap_or(u64::MAX)
}

impl Counters {
    /// An event (or another hook) reached the resource's handlers.
    pub(crate) fn event_in(&self) {
        add(&self.events_in, 1);
    }

    /// The resource emitted `count` events.
    pub(crate) fn events_out(&self, count: usize) {
        if count > 0 {
            add(&self.events_out, count as u64);
        }
    }

    pub(crate) fn sent(&self, bytes: usize) {
        add(&self.sent, bytes as u64);
    }

    pub(crate) fn received(&self, bytes: usize) {
        add(&self.received, bytes as u64);
    }

    /// A turn ended, with `script` of script time in all.
    pub(crate) fn turn_ended(&self, script: Duration) {
        let total = nanos(script);
        let before = self.at_turn.swap(total, Ordering::Relaxed);
        self.longest_turn
            .fetch_max(total.saturating_sub(before), Ordering::Relaxed);
    }

    /// The totals; the longest turn starts again.
    fn read(&self) -> Totals {
        let count = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        Totals {
            events_in: count(&self.events_in),
            events_out: count(&self.events_out),
            sent: count(&self.sent),
            received: count(&self.received),
            database_calls: count(&self.database_calls),
            database: Duration::from_nanos(count(&self.database_nanos)),
            longest_turn: Duration::from_nanos(self.longest_turn.swap(0, Ordering::Relaxed)),
            ..Totals::default()
        }
    }
}

/// A resource's numbers, read at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    /// How long its scripts have run since it started.
    pub script: Duration,
    /// Its longest turn since the figures were read before.
    pub longest_turn: Duration,
    /// What its state holds now, in bytes.
    pub memory: usize,
    /// Events and other hooks its handlers were called for.
    pub events_in: u64,
    /// Events it emitted.
    pub events_out: u64,
    /// Bytes sent to players' games for its pages, natives and in-game functions.
    pub sent: u64,
    /// Bytes those sent back.
    pub received: u64,
    pub database_calls: u64,
    pub database: Duration,
    /// `Timer.After` and `Timer.Every` that are set now.
    pub timers: usize,
    /// Threads that wait now.
    pub waiting_threads: usize,
}

/// A piece of database work under way for a resource: counted when dropped.
#[must_use = "it measures until it is dropped"]
pub struct DatabaseCall {
    counters: Option<Arc<Counters>>,
    began: Instant,
}

/// The resource of `lua` starts one piece of database work (a statement, a transaction): hold the
/// guard while it runs.
pub fn database_call(lua: &mlua::Lua) -> DatabaseCall {
    DatabaseCall {
        counters: lua
            .app_data_ref::<Arc<Counters>>()
            .map(|counters| Arc::clone(&counters)),
        began: Instant::now(),
    }
}

impl Drop for DatabaseCall {
    fn drop(&mut self) {
        if let Some(counters) = &self.counters {
            add(&counters.database_calls, 1);
            add(&counters.database_nanos, nanos(self.began.elapsed()));
        }
    }
}

impl crate::Runtime {
    /// Every running resource's numbers, by name. The longest turns start again.
    pub fn figures(&self) -> BTreeMap<String, Totals> {
        self.resources
            .iter()
            .map(|(name, resource)| {
                let (timers, waiting_threads) = resource
                    .state
                    .lock()
                    .map_or((0, 0), |state| (state.timers.len(), state.tasks.len()));
                let totals = Totals {
                    script: resource.vm.busy(),
                    memory: resource.vm.lua.used_memory(),
                    timers,
                    waiting_threads,
                    ..resource.vm.counters().read()
                };
                (name.clone(), totals)
            })
            .collect()
    }

    /// The host's turn ended: what each resource ran since the last call was one turn's.
    pub fn end_turn(&self) {
        for resource in self.resources.values() {
            resource.vm.counters().turn_ended(resource.vm.busy());
        }
    }

    /// `bytes` were queued for players' games on behalf of `resource`.
    pub fn count_sent(&self, resource: &str, bytes: usize) {
        if let Some(resource) = self.resources.get(resource) {
            resource.vm.counters().sent(bytes);
        }
    }

    /// The size of the packet handed over next (a page's call, an answer, a run's report): counted
    /// for the resource it turns out to be for.
    pub fn arriving(&mut self, bytes: usize) {
        self.arriving = bytes;
    }

    /// The packet that arrived is for `resource`.
    pub(crate) fn count_received(&mut self, resource: &str) {
        let bytes = std::mem::take(&mut self.arriving);
        if let Some(resource) = self.resources.get(resource) {
            resource.vm.counters().received(bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_longest_turn_is_the_longest_since_the_last_look() {
        let counters = Counters::default();
        let ms = Duration::from_millis;
        counters.turn_ended(ms(2));
        counters.turn_ended(ms(9));
        counters.turn_ended(ms(10));
        assert_eq!(counters.read().longest_turn, ms(7));
        counters.turn_ended(ms(11));
        assert_eq!(counters.read().longest_turn, ms(1));
        assert_eq!(counters.read().longest_turn, Duration::ZERO);
    }
}
