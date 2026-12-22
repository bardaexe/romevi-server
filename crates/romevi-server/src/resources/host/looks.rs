// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Looks on the host (the rules are `crate::world::looks`): a joining player's kept look, the
//! game's answers, every game told who is drawn as what, the looks kept for accounts, and the
//! spawns that waited for a look or a hold sent once they may go.
use super::Host;
use crate::resources::api::player::{LOOK_MADE, with_looks};
use crate::world::looks::{Asked, Outcome, Settled};
use romevi_session::Look;
use romevi_session::order::{Order, SpawnHeld};
use romevi_session::packet::ToServer;
use serde_json::{Value, json};
use std::time::Instant;

/// The reason a script's promise is rejected with when its look order ended unanswered.
fn reason(outcome: &Outcome) -> Option<&'static str> {
    match outcome {
        Outcome::Answered { .. } | Outcome::Replaced => None,
        Outcome::TimedOut => Some("timeout"),
        Outcome::Gone => Some("gone"),
    }
}

impl Host {
    /// Player `id`'s portal account, as the stores key it; none without one.
    fn account_of(&self, id: u64) -> Option<String> {
        let account = self.players.get(&id)?.account.as_deref()?;
        crate::world::money::account_key(account).map(str::to_owned)
    }

    /// The look kept for player `id`'s account, if the server keeps one.
    fn kept_look(&self, id: u64) -> Option<Look> {
        let shared = self.world.as_ref()?.upgrade()?;
        shared.looks().load(&self.account_of(id)?).ok().flatten()
    }

    /// Player `id` joined (or their game came back): their kept look is theirs from now, and
    /// every game hears it.
    pub(super) fn look_joined(&mut self, id: u64) {
        let kept = self.kept_look(id);
        let known = kept.is_some();
        with_looks(&self.book, |looks| looks.joined(id, kept));
        if known {
            debug!("player", "{} · #{id} has a kept look", self.name(id));
            self.tell_everyone_the_look_of(id);
        }
    }

    /// Every game hears player `id`'s look.
    fn tell_everyone_the_look_of(&mut self, id: u64) {
        let order = with_looks(&self.book, |looks| looks.entry(id));
        let everyone: Vec<u64> = self.queues.keys().copied().collect();
        for player in everyone {
            self.enqueue(player, order.clone());
        }
    }

    /// Player `id`'s game is in free roam: it makes their look first, when they have one.
    pub(super) fn look_entered(&mut self, id: u64, now: Instant) {
        if let Some(order) = with_looks(&self.book, |looks| looks.entered(id, now)) {
            debug!(
                "player",
                "{} · #{id} is in free roam: their look is made before the spawn",
                self.name(id)
            );
            self.enqueue(id, order);
        }
    }

    /// Whether a spawn ordered for player `id` waits for a look or a hold.
    pub(super) fn spawn_waits(&self, id: u64) -> bool {
        with_looks(&self.book, |looks| looks.spawn_waits(id))
    }

    /// Player `source`'s game answered a look order (`packet`, a [`ToServer::LookMade`]).
    pub(super) fn look_made(&mut self, source: u64, packet: ToServer) {
        let ToServer::LookMade {
            token,
            made,
            missing,
            heightless,
        } = packet
        else {
            return;
        };
        let answer = (made, missing, heightless);
        let settled = with_looks(&self.book, |looks| looks.answered(source, token, answer));
        match settled {
            Some(settled) => self.settle(vec![settled]),
            None => debug!(
                "player",
                "player {source}'s game answered look {token}, which nothing waits for"
            ),
        }
    }

    /// The looks' clock: orders not answered in time end, and spawns that waited may go.
    pub fn look_maintain(&mut self, now: Instant) {
        let late = with_looks(&self.book, |looks| looks.expired(now));
        if !late.is_empty() {
            self.settle(late);
        }
        self.send_released(now);
        self.send_hold_changes();
    }

    /// Tell each game whose spawn hold changed whether it is held now (`spawnHeld`).
    fn send_hold_changes(&mut self) {
        let changes = with_looks(&self.book, |looks| looks.take_hold_changes());
        for (id, held) in changes {
            debug!(
                "player",
                "{} · #{id}: their game is told their spawn is {}",
                self.name(id),
                if held { "held" } else { "no longer held" }
            );
            self.enqueue(id, Order::SpawnHeld(SpawnHeld { held }));
        }
    }

    /// Look orders of player `id` ended because their game is gone (`left`: the player too).
    pub(super) fn looks_gone(&mut self, id: u64, left: bool) {
        let ended = with_looks(&self.book, |looks| {
            if left {
                looks.left(id)
            } else {
                looks.reconnected(id)
            }
        });
        self.settle(ended);
    }

    /// Carry out how look orders ended: the look kept or removed for the account and every game
    /// told when it changed, the log, and the scripts' promises.
    pub(super) fn settle(&mut self, ended: Vec<Settled>) {
        for settled in ended {
            self.log_settled(&settled);
            let made = matches!(settled.outcome, Outcome::Answered { made: true, .. });
            // A skin made (or the game's own character back) is a new character: it is given
            // the player's attribute ranks again. A preview is someone else.
            if made && settled.asked != Asked::Preview {
                crate::resources::api::player::attributes::skin_made(&self.book, settled.player);
            }
            if settled.changed {
                self.keep(settled.player, &settled.asked);
                self.tell_everyone_the_look_of(settled.player);
            }
            // The server's own order at a join: no script waits for it.
            if settled.asked == Asked::Join {
                continue;
            }
            let (made, missing, heightless) = match &settled.outcome {
                Outcome::Answered {
                    made,
                    missing,
                    heightless,
                } => (*made, missing.clone(), *heightless),
                _ => (false, Vec::new(), false),
            };
            let replaced = settled.outcome == Outcome::Replaced;
            let args: [Value; 6] = [
                json!(settled.token),
                json!(made),
                json!(missing),
                json!(reason(&settled.outcome)),
                json!(replaced),
                json!(heightless),
            ];
            self.runtime.fire(LOOK_MADE, &args);
        }
        self.send_released(Instant::now());
    }

    /// The look of `asked` kept for player `id`'s account, or removed; a player without an
    /// account has it for this visit only.
    fn keep(&self, id: u64, asked: &Asked) {
        let (Some(shared), Some(account)) = (
            self.world.as_ref().and_then(std::sync::Weak::upgrade),
            self.account_of(id),
        ) else {
            return;
        };
        let kept = match asked {
            Asked::Become(look) => shared.looks().save(&account, look).is_ok(),
            Asked::Clear => shared.looks().clear(&account).is_ok(),
            Asked::Preview | Asked::Join => true,
        };
        if !kept {
            warn!(
                "player",
                "{} · #{id}: their look could not be kept for their account",
                self.name(id)
            );
        }
    }

    fn log_settled(&self, settled: &Settled) {
        let (id, name) = (settled.player, self.name(settled.player));
        let what = match settled.asked {
            Asked::Become(_) => "look",
            Asked::Clear => "return to the game's own character",
            Asked::Preview => "preview",
            Asked::Join => "kept look",
        };
        match &settled.outcome {
            Outcome::Answered {
                made: true,
                missing,
                heightless: false,
            } if missing.is_empty() => {
                debug!("player", "{name} · #{id}: {what} made");
            }
            Outcome::Answered {
                made: true,
                missing,
                heightless,
            } => info!(
                "player",
                "{name} · #{id}: {what} made without {} piece(s) the game refused{}",
                missing.len(),
                if *heightless {
                    " and without its height, which their game cannot give"
                } else {
                    ""
                }
            ),
            Outcome::Replaced => {
                debug!(
                    "player",
                    "{name} · #{id}: the {what} was replaced by a newer one before it was made"
                );
            }
            Outcome::Answered { made: false, .. } => {
                info!("player", "{name} · #{id}: the game did not make the {what}");
            }
            Outcome::TimedOut => {
                info!("player", "{name} · #{id}: no answer in time to the {what}");
            }
            Outcome::Gone => {}
        }
    }

    /// Send the spawns that waited for a look or a hold and may go now, to games in free roam.
    pub(super) fn send_released(&mut self, now: Instant) {
        let released = with_looks(&self.book, |looks| looks.take_released());
        for id in released {
            if !self.in_world.contains(&id) {
                continue;
            }
            if let Some(order) = self.entries.send(id, now) {
                debug!(
                    "player",
                    "{} · #{id}: nothing holds their spawn any more; it is sent",
                    self.name(id)
                );
                self.enqueue(id, order);
            }
        }
    }
}
