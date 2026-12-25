// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources and admins say a player may do (`AntiCheat.Exempt`, `anticheat exempt`), and
//! what the resources' in-game code does while it runs. Told to the anti-cheat and to nothing
//! else: the server's own rules refuse what they refused before.
use std::time::{Duration, Instant};

use romevi_guard_api::Fact;
use romevi_guard_api::facts::name_key;
use romevi_natives::effects::Effects;
use romevi_session::PlayerId;
use romevi_session::packet::Function;

use crate::app::Hub;
use crate::guard::functions::told;
use crate::guard::holds::{Key, Stated, What};
use crate::guard::orders;

impl Hub {
    /// Exempts player `player` for `what`, for `lasts` or until it is ended: the exemption's
    /// number. `resource` gives it, or an admin. A length past what the clock can count lasts
    /// until it is ended or the player leaves. Refused, with a word why, when the player is
    /// gone or whoever gives it holds too many.
    pub(crate) fn exempt(
        &self,
        (player, what): (u64, What),
        resource: Option<&str>,
        lasts: Option<Duration>,
    ) -> Result<u64, &'static str> {
        let here = self.world(|world| {
            let seat = world.seats.get(&PlayerId::new(player));
            seat.is_some_and(|seat| seat.left.is_none())
        });
        if !here {
            return Err("gone");
        }
        let stated = Stated {
            player,
            what,
            resource: resource.map(str::to_owned),
            until: lasts.and_then(|lasts| Instant::now().checked_add(lasts)),
        };
        let (id, news) = self.guard.holds().state(stated).ok_or("limit")?;
        self.observe_all(vec![news]);
        Ok(id)
    }

    /// Ends exemption `id` of `resource`: whether it was still on.
    pub(crate) fn end_exemption(&self, id: u64, resource: &str) -> bool {
        let ended = self.guard.holds().end(id, Some(resource));
        let was_on = ended.is_some();
        self.observe_all(ended.into_iter().collect());
        was_on
    }

    /// Player `player`'s exemptions now, whoever gave them: number and what for.
    pub(crate) fn exemptions_of(&self, player: u64) -> Vec<(u64, &'static str)> {
        let holds = self.guard.holds();
        let stated = holds.stated(player).into_iter();
        stated
            .map(|(id, stated)| (id, stated.what.word()))
            .collect()
    }

    pub(crate) fn exemption_active(&self, id: u64) -> bool {
        self.guard.holds().exemption(id).is_some()
    }

    /// `resource` stopped: its exemptions and the runs of its functions end.
    pub(crate) fn guard_resource_stopped(&self, resource: &str) {
        let mut ended = self.guard.holds().resource_stopped(resource);
        let runs = self.guard.functions().forget(resource);
        let mut holds = self.guard.holds();
        ended.extend(
            runs.into_iter()
                .filter_map(|(player, task)| holds.set(player, Key::Run(task), 0)),
        );
        drop(holds);
        self.observe_all(ended);
    }

    /// `resource` has in-game function `function`.
    pub(crate) fn guard_define(&self, resource: &str, function: &Function) {
        self.guard.functions().define(resource, function);
    }

    /// `player`'s game runs an in-game function: what it may do to them goes on until it ends.
    pub(crate) fn guard_run(&self, player: u64, task: u64, function: (&str, &str)) {
        let effects = self.guard.functions().run(player, task, function);
        let news = self
            .guard
            .holds()
            .set(player, Key::Run(task), told(effects));
        self.observe_all(news.into_iter().collect());
    }

    /// Run `task` in `player`'s game is over.
    pub(crate) fn guard_run_ended(&self, player: u64, task: u64) {
        if self.guard.functions().ended(player, task) {
            let news = self.guard.holds().set(player, Key::Run(task), 0);
            self.observe_all(news.into_iter().collect());
        }
    }

    /// `player`'s game started over: every run in it is over.
    pub(crate) fn guard_runs_void(&self, player: u64) {
        let runs = self.guard.functions().left(player);
        let mut holds = self.guard.holds();
        let news = runs
            .into_iter()
            .filter_map(|(player, task)| holds.set(player, Key::Run(task), 0))
            .collect();
        drop(holds);
        self.observe_all(news);
    }

    /// A resource runs the native `hash` in `player`'s game.
    pub(crate) fn guard_native(&self, player: u64, hash: u64) {
        let native = romevi_natives::table().by_hash(hash);
        let effects = native.map_or(Effects::ALL, |native| native.effects());
        if !effects.is_none() {
            self.observe(player, &orders::expected(told(effects), None));
        }
    }

    /// `player`'s game called back `resource`'s page as `name`, which the resource answers
    /// (`known`), or says its page never calls (`tripwire`).
    pub(crate) fn observe_callback(
        &self,
        player: u64,
        (resource, name): (&str, &str),
        (known, tripwire): (bool, bool),
        size: usize,
    ) {
        let fact = Fact::Callback {
            resource: name_key(resource),
            name: name_key(name),
            known,
            tripwire,
            size: u32::try_from(size).unwrap_or(u32::MAX),
        };
        self.observe(player, &fact);
    }
}
