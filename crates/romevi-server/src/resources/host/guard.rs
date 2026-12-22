// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the anti-cheat is told of the resources' work (`crate::app::guard`): the orders, natives
//! and in-game functions they send a player's game, and the calls of their pages. So whatever a
//! resource does to a player is never held against them.

use super::Host;
use crate::app::Hub;
use crate::guard::flagged::Flagged;
use crate::resources::api::{anticheat, player};
use romevi_guard_api::signal::Level;
use romevi_session::{Order, packet::Function};
use std::sync::Arc;

/// The name of the signal a call no page makes is.
const TRIPWIRE: &str = "tripwire";

impl Host {
    /// The server; none in tests without one.
    fn server(&self) -> Option<Arc<Hub>> {
        self.world.as_ref()?.upgrade()
    }

    /// `order` waits for `player`'s game.
    pub(super) fn told_order(&self, player: u64, order: &Order) {
        if let Some(server) = self.server() {
            server.observe_order(player, order);
        }
    }

    /// A native goes to `target`'s game (-1: every player's).
    pub(super) fn told_native(&self, target: i64, hash: u64) {
        let Some(server) = self.server() else {
            return;
        };
        match u64::try_from(target) {
            Ok(player) => server.guard_native(player, hash),
            Err(_) => self
                .players
                .keys()
                .for_each(|player| server.guard_native(*player, hash)),
        }
    }

    pub(super) fn told_function(&self, resource: &str, function: &Function) {
        if let Some(server) = self.server() {
            server.guard_define(resource, function);
        }
    }

    /// `player`'s game is asked to run a resource's function, by its hash.
    pub(super) fn told_run(&self, player: u64, task: u64, function: (&str, &str)) {
        if let Some(server) = self.server() {
            server.guard_run(player, task, function);
        }
    }

    pub(super) fn run_over(&self, player: u64, task: u64) {
        if let Some(server) = self.server() {
            server.guard_run_ended(player, task);
        }
    }

    /// `player`'s game reconnected: its runs are void.
    pub(super) fn runs_void(&self, player: u64) {
        if let Some(server) = self.server() {
            server.guard_runs_void(player);
        }
    }

    /// `player`'s game called back a running resource's page. A call the resource says its page
    /// never makes is that resource's own signal about the player.
    pub(super) fn told_callback(
        &self,
        player: u64,
        (resource, name): (&str, &str),
        body: &serde_json::Value,
    ) {
        let Some(server) = self.server() else {
            return;
        };
        let known = self.runtime.answers_callback(resource, name);
        let tripwire = self.runtime.is_tripwire(resource, name);
        let size = serde_json::to_vec(body).map_or(0, |bytes| bytes.len());
        server.observe_callback(player, (resource, name), (known, tripwire), size);
        if tripwire {
            let details = serde_json::json!({ "callback": name }).to_string();
            // Said too often, or by a player gone meanwhile: nothing more to do.
            let _ = server.resource_signal(
                resource,
                player,
                Level::Suspicion,
                (TRIPWIRE, Some(&details)),
            );
        }
    }

    /// A flag rose, or is dealt with again: the resources hear the first, and a player about to
    /// be removed leaves as `'kicked'`.
    pub(in crate::resources) fn flagged(&mut self, flagged: &Flagged) {
        if flagged.rose {
            anticheat::flagged(&mut self.runtime, flagged);
        }
        if flagged.action.is_some() {
            player::kicked(&self.book, flagged.seat);
        }
    }
}
