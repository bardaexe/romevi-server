// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's tick: each resource's turn on the budget, and a page's callbacks.

use super::*;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// The deadline of a tick whose budget runs past the clock's end: an hour.
const FALLBACK_BUDGET: Duration = Duration::from_secs(3600);

impl Runtime {
    /// A player's page called `Nui.call(name, body)`: the resource's `Nui.OnCallback` handler
    /// answers. A page that calls what nobody registered is answered 404, and one whose
    /// handler fails, 500 (nui.rs).
    pub fn nui_callback(
        &mut self,
        resource: &str,
        name: &str,
        (player, id): (u64, u64),
        body: &serde_json::Value,
    ) {
        self.count_received(resource);
        if !self.within_rate(resource, &super::rate::callback(name), player) {
            self.nui_refuse(resource, (player, id), STATUS_LIMITED, "too many calls");
            return;
        }
        let what = super::rate::callback(name);
        let fits = self.resources.get(resource).is_none_or(|running| {
            let state = running.state.lock();
            state.map_or(true, |state| state.rates.fits(&what, body))
        });
        if !fits {
            self.nui_refuse(resource, (player, id), STATUS_TOO_LARGE, "too much data");
            return;
        }
        if self.nui_hook(resource, name, (player, id), body) {
            return;
        }
        self.nui_refuse(resource, (player, id), STATUS_NOT_FOUND, "no such callback");
    }

    /// Answer a page's call `id` of `player` with `status` and an error.
    fn nui_refuse(&self, resource: &str, (player, id): (u64, u64), status: u16, error: &str) {
        if let Some(running) = self.resources.get(resource)
            && let Ok(mut state) = running.state.lock()
            && state.outgoing.len() < RESOURCE_QUEUE
        {
            state.outgoing.push_back(Outbound::NuiReply {
                resource: resource.to_owned(),
                player,
                id,
                status,
                body: serde_json::json!({ "error": error }),
            });
        }
    }

    /// Whether one more `what` of `player`'s game for `resource` is within the rate the
    /// resource set, at the runtime's clock; counted when it is.
    pub(crate) fn within_rate(&self, resource: &str, what: &str, player: u64) -> bool {
        let now = self.now;
        self.resources.get(resource).is_none_or(|running| {
            running
                .state
                .lock()
                .map_or(true, |mut state| state.rates.allow(what, player, now))
        })
    }

    /// One server frame: HTTP answers, the clock, events and `Server.OnTick`, then the running
    /// resources' timers and waiting threads while the wall clock stays within `budget`. A tick
    /// that runs out of time goes on next time with the first resource it left out.
    pub fn tick(&mut self, now: Duration, budget: Duration) {
        let start = Instant::now();
        let deadline = start
            .checked_add(budget)
            .unwrap_or_else(|| start + FALLBACK_BUDGET);
        self.deliver_http();
        self.before_tick(now);
        self.check_areas();
        let mut errors = Vec::new();
        // The walk holds the runtime borrowed: no resource starts or stops until it ends (a
        // script's stop or start is queued for the server and carried out after the tick).
        self.cursor = round(
            &self.resources,
            self.cursor,
            || start.elapsed() < budget,
            |name, resource| {
                errors.extend(crate::classes::tick_timers(resource, name));
                errors.extend(
                    crate::scheduler::tick(resource, (now, deadline))
                        .iter()
                        .map(|error| crate::failure::in_handler(name, "thread", error)),
                );
                errors.extend(crate::classes::unhandled_rejections(resource, name));
            },
        );
        for error in errors {
            self.record(error);
        }
        self.expire_natives(now);
        self.expire_profiles(now);
        self.expire_photos(now);
    }
}

/// One round over the running resources in name order, from the `cursor`-th one round to the
/// one before it, while `go_on` allows: `visit` gets each in turn. Returns the next round's
/// cursor: the first resource this round left out, so every resource gets its turn. The names
/// are walked in place, not copied.
pub(super) fn round<Running>(
    resources: &BTreeMap<String, Running>,
    cursor: usize,
    mut go_on: impl FnMut() -> bool,
    mut visit: impl FnMut(&str, &Running),
) -> usize {
    let count = resources.len();
    if count == 0 {
        return cursor;
    }
    let first = cursor % count;
    let from_cursor = resources.iter().skip(first);
    let before_cursor = resources.iter().take(first);
    let mut visited = 0;
    for (name, resource) in from_cursor.chain(before_cursor) {
        if !go_on() {
            break;
        }
        visited += 1;
        visit(name, resource);
    }
    (first + visited) % count
}
