// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Packets: what a player's game pushes to the resources, and what the resources send a game.

use super::Host;
use crate::world::budgets::for_resources;
use crate::world::gameui::pause::{Pause, Reported};
use romevi_session::{
    Error, PlayerId,
    packet::{self, ToClient, ToServer},
};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// The target of what every player's game is sent.
pub(super) const EVERYONE: i64 = -1;
/// How far back the rates of a game's callbacks and reports count.
const RATE_WINDOW: Duration = Duration::from_secs(1);
/// The most characters of a resource's or a native's name a game's last words are logged with.
const ENDED_NAME_CHARS: usize = 64;
/// The most characters of the reason a game's last words are logged with.
const ENDED_REASON_CHARS: usize = 512;

/// `times` without what is older than [`RATE_WINDOW`] before `now`.
fn forget_old(times: &mut VecDeque<Instant>, now: Instant) {
    while times
        .front()
        .is_some_and(|at| now.duration_since(*at) >= RATE_WINDOW)
    {
        times.pop_front();
    }
}

/// `text` (`unknown` when none) without control characters, at most `length` of them.
pub(super) fn short(text: Option<&str>, length: usize) -> String {
    text.unwrap_or("unknown")
        .chars()
        .filter(|c| !c.is_control())
        .take(length)
        .collect()
}

/// One report on the pause menu's pages from `source`'s game.
fn pause_report(pause: &mut Pause, now: Instant, source: u64, packet: &ToServer) {
    match *packet {
        ToServer::UiPauseSelected { page, serial, row } => {
            pause.selected(now, source, Reported { page, serial, row });
        }
        ToServer::UiPauseChanged {
            page,
            serial,
            row,
            value,
        } => pause.set_by_player(now, source, Reported { page, serial, row }, value),
        // Which version is on screen does not matter: the game has one.
        ToServer::UiPauseOpened { page, serial: _ } => pause.opened(now, source, page),
        ToServer::UiPauseClosed { page, reason } => pause.game_closed(now, source, page, reason),
        _ => {}
    }
}

impl Host {
    /// Packets from `source`'s game, one a line (`PUSH`). One that is refused takes none of the
    /// others along; the answer is the first refusal.
    pub fn push(&mut self, source: u64, bytes: &[u8]) -> Result<(), Error> {
        if !self.players.contains_key(&source) {
            return Err(Error::BadFrame);
        }
        let mut answer = Ok(());
        for line in packet::lines(bytes) {
            let taken = match ToServer::decode(line) {
                Ok(packet) if for_resources(&packet) && !self.within_budget(source, &packet) => {
                    continue;
                }
                Ok(packet) => {
                    self.runtime.arriving(line.len());
                    self.take(source, packet)
                }
                Err(error) => Err(error),
            };
            answer = answer.and(taken);
        }
        answer
    }

    /// Whether the server takes one more packet of this kind from `source`'s game.
    fn within_budget(&self, source: u64, packet: &ToServer) -> bool {
        self.world
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .is_none_or(|server| server.within_budget(PlayerId::new(source), packet))
    }

    /// One packet from `source`'s game.
    fn take(&mut self, source: u64, packet: ToServer) -> Result<(), Error> {
        match packet {
            ToServer::NuiCallback {
                resource,
                name,
                id,
                body,
            } => self.nui_callback(source, &resource, &name, id, &body)?,
            ToServer::NuiReleased { resource } => self.nui_released(source, &resource),
            packet @ (ToServer::NativeResult { .. }
            | ToServer::Done { .. }
            | ToServer::Failed { .. }
            | ToServer::Report { .. }) => self.take_run(source, packet),
            ToServer::Ended {
                reason,
                resource,
                native,
            } => self.ended(source, &reason, resource.as_deref(), native.as_deref()),
            ToServer::Spawned(spawned) => self.spawned(source, &spawned)?,
            packet @ ToServer::LookMade { .. } => self.look_made(source, packet),
            packet => self.take_shown(source, packet),
        }
        Ok(())
    }

    /// One packet of what the game shows: its own UI, its phone, its assets and photos.
    fn take_shown(&mut self, source: u64, packet: ToServer) {
        match packet {
            // The game's own UI: what the player used, chose, answered; the registry decides
            // whether it counts (`crate::world::gameui`).
            packet @ (ToServer::UiUsed { .. }
            | ToServer::UiMenuSelected { .. }
            | ToServer::UiMenuHighlighted { .. }
            | ToServer::UiMenuClosed { .. }
            | ToServer::UiDialogAnswer { .. }
            | ToServer::UiPauseSelected { .. }
            | ToServer::UiPauseChanged { .. }
            | ToServer::UiPauseOpened { .. }
            | ToServer::UiPauseClosed { .. }
            | ToServer::UiSwitcherSupport { .. }
            | ToServer::UiSwitcherOpened
            | ToServer::UiSwitcherClosed { .. }
            | ToServer::UiSupport(_)) => self.take_ui(source, packet),
            // The phone: what the registry checks before resources hear it
            // (`crate::world::phone`).
            packet @ (ToServer::PhoneSupport(_)
            | ToServer::PhoneState { .. }
            | ToServer::PhoneEvent(_)
            | ToServer::PhoneAppsSupport { .. }
            | ToServer::PhoneAct(_)) => {
                self.phone_report(source, &packet);
            }
            packet @ (ToServer::SkySupport { .. } | ToServer::SkyTold(_)) => {
                self.sky_report(source, &packet);
            }
            ToServer::AssetsState(report) => self.assets_state(source, report),
            ToServer::ScreenUsed {
                resource,
                model,
                position,
                on,
            } => self.screen_used(source, resource, model, position, on),
            ToServer::PhotoPart(part) => self.photo_part(source, &part),
            ToServer::PhotoFailed(failed) => self.photo_failed(source, &failed),
            ToServer::RecordStarted { id, silent } => {
                self.record_started(source, id, silent.as_deref());
            }
            ToServer::RecordRefused { id, why } => self.record_refused(source, id, &why),
            ToServer::RecordEnded { id, end } => self.record_ended(source, id, end),
            ToServer::Model(facts) => self.model_told(source, facts),
            ToServer::Check {
                runtime,
                build,
                findings,
            } => self.other_runtime(source, &runtime, &build, &findings),
            // The server takes these itself, before the resources see them (`Hub::own_packet`).
            ToServer::Shot { .. }
            | ToServer::Aim { .. }
            | ToServer::Propose { .. }
            | ToServer::Street { .. }
            | ToServer::Appearance { .. }
            | ToServer::Seat { .. }
            | ToServer::Leave { .. }
            | ToServer::VoiceRecordable { .. }
            | ToServer::ConsoleSupport { .. }
            | ToServer::ConsoleSignIn { .. }
            | ToServer::Radio { .. }
            | ToServer::Alarm { .. }
            | ToServer::Dirt { .. }
            | ToServer::Condition { .. }
            | ToServer::Plate { .. }
            | ToServer::Fitted(_)
            | ToServer::FittedSupport
            | ToServer::FilledUp { .. }
            | ToServer::Repaired { .. }
            | ToServer::Fuel { .. }
            | ToServer::Sit { .. }
            | ToServer::TaskEnded { .. }
            | ToServer::RideSeat { .. }
            | ToServer::PedSupport(_)
            | ToServer::Take { .. }
            | ToServer::Lost { .. }
            | ToServer::Explosion(_)
            | ToServer::Projectile(_)
            | ToServer::Fire(_)
            | ToServer::Burning { .. }
            | ToServer::Hooks { .. }
            | ToServer::MoneyMoved { .. }
            | ToServer::MapObject(_)
            | ToServer::EventReport(_)
            | ToServer::GuardNote { .. }
            | ToServer::ScriptEffect { .. }
            | ToServer::AmmoType { .. }
            | ToServer::AmmoGained { .. }
            | ToServer::AmmoReport { .. } => {}
            // And these were taken before (`take`).
            ToServer::NuiCallback { .. }
            | ToServer::NuiReleased { .. }
            | ToServer::NativeResult { .. }
            | ToServer::Done { .. }
            | ToServer::Failed { .. }
            | ToServer::Report { .. }
            | ToServer::Ended { .. }
            | ToServer::Spawned(_)
            | ToServer::LookMade { .. } => {}
        }
    }

    /// The game of `source` runs in another game runtime: its word, for the log alone.
    fn other_runtime(&self, source: u64, runtime: &str, build: &str, findings: &[String]) {
        let text = |text: &str| short(Some(text), packet::MAX_CHECK_TEXT);
        let found: Vec<String> = findings
            .iter()
            .take(packet::MAX_CHECK_FINDINGS)
            .map(|finding| text(finding))
            .collect();
        info!(
            "player",
            "#{source}'s game runs in {} (build {}){}{}",
            text(runtime),
            text(build),
            if found.is_empty() { "" } else { ", with " },
            found.join(", ")
        );
    }

    /// What a native or a run of an in-game function gave back in `source`'s game.
    fn take_run(&mut self, source: u64, packet: ToServer) {
        match packet {
            // Only an answer a script waits for, from the game it asked, is taken: a game
            // cannot make one up, answer for another player, or answer twice.
            ToServer::NativeResult { id, error, results } => {
                self.native_answered(source, id, error.as_deref(), &results);
            }
            // Likewise a run's end: only for a run of this player's game that is going.
            ToServer::Done { task, results } => {
                self.run_over(source, task);
                self.runtime.function_done(source, task, &results);
            }
            ToServer::Failed { task, error } => {
                self.run_over(source, task);
                self.runtime.function_failed(source, task, &error);
            }
            ToServer::Report { task, data } => self.report(source, task, &data),
            _ => {}
        }
    }

    /// The answer of `source`'s game to a native a script waits for.
    fn native_answered(
        &mut self,
        source: u64,
        id: u64,
        error: Option<&str>,
        results: &[serde_json::Value],
    ) {
        self.runtime.native_result(source, id, error, results);
    }

    /// One report of the game's own UI from `source`'s game.
    fn take_ui(&mut self, source: u64, packet: ToServer) {
        match packet {
            ToServer::UiUsed { id, at, option } => self.ui_report(|registry, live, now| {
                registry.used_option(live, now, source, (id, option, at));
            }),
            ToServer::UiMenuSelected { serial, row } => self.ui_report(|registry, _, _| {
                registry.selected(source, serial, row);
            }),
            ToServer::UiMenuHighlighted { serial, row } => self.ui_report(|registry, _, now| {
                registry.highlighted(now, source, serial, row);
            }),
            ToServer::UiMenuClosed { serial, reason } => self.ui_report(|registry, _, _| {
                registry.game_closed(source, serial, reason);
            }),
            ToServer::UiDialogAnswer { id, choice } => self.ui_report(|registry, _, _| {
                registry.answered(source, id, choice);
            }),
            ToServer::UiSupport(support) => self.ui_support(source, support),
            ToServer::UiSwitcherSupport { shows } => self.ui_report(|registry, _, _| {
                registry.switcher.supports(source, shows);
            }),
            ToServer::UiSwitcherOpened => self.ui_report(|registry, _, _| {
                registry.switcher.game_opened(source);
            }),
            ToServer::UiSwitcherClosed { reason, key } => self.ui_report(|registry, _, _| {
                registry.switcher.game_closed(source, reason, key);
            }),
            packet => self.ui_report(|registry, _, now| {
                pause_report(&mut registry.pause, now, source, &packet);
            }),
        }
    }

    /// A page's callback, within the callbacks' rate. Only a running resource's own page calls
    /// it back.
    fn nui_callback(
        &mut self,
        source: u64,
        resource: &str,
        name: &str,
        id: u64,
        body: &serde_json::Value,
    ) -> Result<(), Error> {
        let now = Instant::now();
        let rate = self.pushes.entry(source).or_default();
        forget_old(rate, now);
        if rate.len() >= packet::MAX_PER_SECOND {
            return Err(Error::Rate);
        }
        rate.push_back(now);
        if self.bundle(resource)?.ui.is_none() {
            return Err(Error::Resource);
        }
        self.told_callback(source, (resource, name), body);
        self.runtime
            .nui_callback(resource, name, (source, id), body);
        Ok(())
    }

    /// The player took the keyboard and mouse back from a running resource's page (held
    /// Escape): the resource hears it. Within the callbacks' rate; past it, or for a resource
    /// without a page, it is dropped.
    fn nui_released(&mut self, source: u64, resource: &str) {
        if !self
            .bundle(resource)
            .is_ok_and(|bundle| bundle.ui.is_some())
        {
            return;
        }
        let now = Instant::now();
        let rate = self.pushes.entry(source).or_default();
        forget_old(rate, now);
        if rate.len() >= packet::MAX_PER_SECOND {
            return;
        }
        rate.push_back(now);
        self.runtime.nui_released(resource, source);
    }

    /// The player's word, for the script to weigh; over the rate or the size it is dropped.
    fn report(&mut self, source: u64, task: u64, data: &serde_json::Value) {
        let now = Instant::now();
        let rate = self.reports.entry(source).or_default();
        forget_old(rate, now);
        let size = serde_json::to_vec(data).map_or(usize::MAX, |bytes| bytes.len());
        if rate.len() >= packet::MAX_REPORTS_PER_SECOND || size > packet::MAX_REPORT {
            return;
        }
        rate.push_back(now);
        self.runtime.function_report(source, task, data);
    }

    /// The game is closing itself (a native faulted, or its memory for natives ran out): the
    /// player's word, logged; the player leaves as `'crashed'` when their seat goes.
    fn ended(&self, source: u64, reason: &str, resource: Option<&str>, native: Option<&str>) {
        let who = self
            .players
            .get(&source)
            .map_or("a player", |player| player.name.as_str());
        if self.players.contains_key(&source) {
            crate::resources::api::player::ended(&self.book, source);
        }
        warn!(
            "resource",
            "{who} · #{source}'s game is ending itself (resource {}, native {}): {}",
            short(resource, ENDED_NAME_CHARS),
            short(native, ENDED_NAME_CHARS),
            short(Some(reason), ENDED_REASON_CHARS)
        );
    }

    /// What of the game's own UI `source`'s game can show.
    fn ui_support(&mut self, source: u64, support: romevi_session::gameui::Support) {
        if !support.complete() {
            info!(
                "resource",
                "#{source}'s game cannot show all of the game's own UI (interactions {}, menus {}, notices {}, objective {}): resources are told 'unsupported' for what it cannot",
                support.interactions,
                support.menu,
                support.notices,
                support.objective
            );
        }
        crate::resources::gameui::lock(&self.ui)
            .registry
            .support(source, support);
    }

    /// [`Host::send`] for `resource`, whose bytes it counts as.
    pub(super) fn send_for(&mut self, resource: &str, target: i64, packet: &ToClient) {
        let bytes = self.send(target, packet);
        self.runtime.count_sent(resource, bytes);
    }

    /// Queue `packet` for `target`'s game (-1: every player's): the bytes queued in all.
    pub(super) fn send(&mut self, target: i64, packet: &ToClient) -> usize {
        let Ok(bytes) = packet.encode() else {
            warn!("resource", "a packet was too large to send and was dropped");
            return 0;
        };
        self.send_encoded(target, &bytes)
    }

    /// [`Self::send`] for a packet that is encoded already.
    pub(super) fn send_encoded(&mut self, target: i64, bytes: &[u8]) -> usize {
        let ids: Vec<u64> = if target == EVERYONE {
            self.players.keys().copied().collect()
        } else {
            let one = u64::try_from(target).ok();
            one.filter(|id| self.players.contains_key(id))
                .into_iter()
                .collect()
        };
        let queued = bytes.len() * ids.len();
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
            queue.push_back(bytes.to_vec());
        }
        // A run that never reaches the game fails, rather than waiting forever.
        for (id, task) in lost {
            self.run_over(id, task);
            self.runtime.function_failed(
                id,
                task,
                "the player's game fell behind and the run was dropped before it started",
            );
        }
        queued
    }
}
