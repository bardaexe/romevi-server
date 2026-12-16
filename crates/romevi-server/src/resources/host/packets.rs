// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Packets: what a player's game pushes to the resources, and what the resources send a game.

use super::Host;
use romevi_session::{
    Error,
    packet::{self, ToClient, ToServer},
};
use std::time::{Duration, Instant};

impl Host {
    /// Packets from `source`'s game, one a line (`PUSH`).
    pub fn push(&mut self, source: u64, bytes: &[u8]) -> Result<(), Error> {
        if !self.players.contains_key(&source) {
            return Err(Error::BadFrame);
        }
        for line in packet::lines(bytes) {
            match ToServer::decode(line)? {
                ToServer::NuiCallback {
                    resource,
                    name,
                    id,
                    body,
                } => {
                    let now = Instant::now();
                    let rate = self.pushes.entry(source).or_default();
                    while rate
                        .front()
                        .is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(1))
                    {
                        rate.pop_front();
                    }
                    if rate.len() >= packet::MAX_PER_SECOND {
                        return Err(Error::Rate);
                    }
                    rate.push_back(now);
                    // Only a running resource's own page calls it back.
                    if self.bundle(&resource)?.ui.is_none() {
                        return Err(Error::Resource);
                    }
                    self.runtime
                        .nui_callback(&resource, &name, (source, id), &body);
                }
                // The player took the keyboard and mouse back from a running resource's page
                // (held Escape): the resource hears it. Within the callbacks' rate; past it, or
                // for a resource without a page, it is dropped.
                ToServer::NuiReleased { resource } => {
                    if !self
                        .bundle(&resource)
                        .is_ok_and(|bundle| bundle.ui.is_some())
                    {
                        continue;
                    }
                    let now = Instant::now();
                    let rate = self.pushes.entry(source).or_default();
                    while rate
                        .front()
                        .is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(1))
                    {
                        rate.pop_front();
                    }
                    if rate.len() >= packet::MAX_PER_SECOND {
                        continue;
                    }
                    rate.push_back(now);
                    self.runtime.nui_released(&resource, source);
                }
                // Only an answer a script waits for, from the game it asked, is taken: a game
                // cannot make one up, answer for another player, or answer twice.
                ToServer::NativeResult { id, error, results } => {
                    self.runtime
                        .native_result(source, id, error.as_deref(), &results);
                }
                // Likewise a run's end: only for a run of this player's game that is going.
                ToServer::Done { task, results } => {
                    self.runtime.function_done(source, task, &results);
                }
                ToServer::Failed { task, error } => {
                    self.runtime.function_failed(source, task, &error);
                }
                // The player's word, for the script to weigh; over the rate or the size it is
                // dropped.
                ToServer::Report { task, data } => {
                    let now = Instant::now();
                    let rate = self.reports.entry(source).or_default();
                    while rate
                        .front()
                        .is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(1))
                    {
                        rate.pop_front();
                    }
                    let size = serde_json::to_vec(&data).map_or(usize::MAX, |b| b.len());
                    if rate.len() >= packet::MAX_REPORTS_PER_SECOND || size > packet::MAX_REPORT {
                        continue;
                    }
                    rate.push_back(now);
                    self.runtime.function_report(source, task, &data);
                }
                // The game is closing itself (a native faulted, or its memory for natives ran
                // out): the player's word, logged; the player leaves as any player does.
                ToServer::Ended {
                    reason,
                    resource,
                    native,
                } => {
                    let who = self
                        .players
                        .get(&source)
                        .map_or("a player", |player| player.name.as_str());
                    let short = |text: Option<&str>, length: usize| {
                        text.unwrap_or("unknown")
                            .chars()
                            .filter(|c| !c.is_control())
                            .take(length)
                            .collect::<String>()
                    };
                    warn!(
                        "resource",
                        "{who} · #{source}'s game is ending itself (resource {}, native {}): {}",
                        short(resource.as_deref(), 64),
                        short(native.as_deref(), 64),
                        short(Some(&reason), 512)
                    );
                }
                // The game's own UI: what the player used, chose, answered; the registry decides
                // whether it counts (`crate::world::gameui`).
                ToServer::UiUsed { id } => {
                    self.ui_report(|registry, live, now| {
                        registry.used(live, now, source, id);
                    });
                }
                ToServer::UiMenuSelected { serial, row } => {
                    self.ui_report(|registry, _, _| {
                        registry.selected(source, serial, row);
                    });
                }
                ToServer::UiMenuHighlighted { serial, row } => {
                    self.ui_report(|registry, _, now| {
                        registry.highlighted(now, source, serial, row);
                    });
                }
                ToServer::UiMenuClosed { serial, reason } => {
                    self.ui_report(|registry, _, _| {
                        registry.game_closed(source, serial, reason);
                    });
                }
                ToServer::UiDialogAnswer { id, choice } => {
                    self.ui_report(|registry, _, _| {
                        registry.answered(source, id, choice);
                    });
                }
                ToServer::UiSupport(support) => {
                    if support != romevi_session::ui::Support::ALL {
                        info!(
                            "resource",
                            "#{source}'s game cannot show all of the game's own UI (interactions {}, menus {}, notices {}, objective {}): resources are told 'unsupported' for what it cannot",
                            support.interactions,
                            support.menu,
                            support.notices,
                            support.objective
                        );
                    }
                    crate::resources::ui_api::lock(&self.ui)
                        .registry
                        .support(source, support);
                }
                // The server takes shots, vehicles', peds', pickups' and the streets' packets,
                // explosions, projectiles, fire and the games' word on burning and hooks before
                // the resources see them.
                ToServer::Shot { .. }
                | ToServer::Propose { .. }
                | ToServer::Street { .. }
                | ToServer::Appearance { .. }
                | ToServer::Seat { .. }
                | ToServer::Leave { .. }
                | ToServer::TaskEnded { .. }
                | ToServer::Take { .. }
                | ToServer::Explosion(_)
                | ToServer::Projectile(_)
                | ToServer::Fire(_)
                | ToServer::Burning { .. }
                | ToServer::Hooks { .. } => {}
            }
        }
        Ok(())
    }

    /// Queue `packet` for `target`'s game (-1: every player's).
    pub(super) fn send(&mut self, target: i64, packet: &ToClient) {
        let Ok(bytes) = packet.encode() else {
            warn!("resource", "a packet was too large to send and was dropped");
            return;
        };
        let ids: Vec<u64> = self
            .players
            .keys()
            .copied()
            .filter(|id| target == -1 || u64::try_from(target).ok() == Some(*id))
            .collect();
        let mut lost = Vec::new();
        for id in ids {
            let (queue, size) = self.packets.entry(id).or_default();
            // A game that stopped taking packets loses the oldest, never the server its memory.
            while queue.len() >= packet::MAX_PENDING
                || (*size + bytes.len() > packet::MAX_PENDING_BYTES && !queue.is_empty())
            {
                if let Some(dropped) = queue.pop_front() {
                    *size = size.saturating_sub(dropped.len());
                    if let Ok(ToClient::Run { task, .. }) = serde_json::from_slice(&dropped) {
                        lost.push((id, task));
                    }
                }
                warn!(
                    "resource",
                    "player {id}'s packet queue is full; the oldest packet was dropped"
                );
            }
            *size += bytes.len();
            queue.push_back(bytes.clone());
        }
        // A run that never reaches the game fails, rather than waiting forever.
        for (id, task) in lost {
            self.runtime.function_failed(
                id,
                task,
                "the player's game fell behind and the run was dropped before it started",
            );
        }
    }
}
