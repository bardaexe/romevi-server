// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Peds that resources create (`crate::world::peds` holds the relationship groups, the damage
//! rules and the events): hits taken on peds.
use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::entity::{EntityId, ped};
use romevi_session::resource::Event;
use serde_json::json;

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::fights;
use crate::world::peds::{Blow, PED_DAMAGED, died_event, source};
use crate::world::roster::Sight;

impl<L: Sight> World<L> {
    /// Whom an order about ped `id` goes to: its simulating game, `other`'s, and every game
    /// that has it in view.
    pub(crate) fn ped_watchers(&self, id: EntityId, other: PlayerId) -> Vec<PlayerId> {
        let mut watchers = vec![other];
        watchers.extend(self.entities.get(id).and_then(|entity| entity.simulator));
        watchers.extend(
            self.seats
                .iter()
                .filter(|(_, seat)| seat.link.in_range(id))
                .map(|(player, _)| *player),
        );
        watchers.sort();
        watchers.dedup();
        watchers
    }

    /// Lower ped `id`'s health by a hit the referee took, and order and tell it.
    pub(crate) fn hurt_ped(
        &mut self,
        id: EntityId,
        blow: Blow,
        now: Instant,
        decisions: &mut Decisions,
    ) {
        let Some(entity) = self.entities.get_mut(id) else {
            return;
        };
        let (health, max) = entity.health();
        let amount = blow.points / 100.0 * max;
        let left = (health - amount).max(0.0);
        let killed = left <= 0.0 && !entity.dead();
        entity.life.last_hurt = Some((blow.attacker, blow.weapon, now));
        let _ = self.entities.decide_body(id, |body| {
            body.engine = left;
            if killed {
                body.flags |= ped::DEAD;
            }
        });
        let watchers = self.ped_watchers(id, blow.claimant);
        if let Ok(event) = Event::new(
            fights::DAMAGE,
            vec![json!({
                "target": id.get(),
                "attacker": blow.attacker,
                "weapon": blow.weapon,
                "damage": amount,
                "health": left,
                "dead": killed,
                "bone": blow.bone,
            })],
        ) {
            decisions.order(watchers, &event);
        }
        if let Ok(event) = Event::new(
            PED_DAMAGED,
            vec![json!({
                "ped": id.get(),
                "attacker": blow.attacker,
                "weapon": blow.weapon,
                "damage": amount,
                "health": left,
                "bone": blow.bone,
                "part": fights::part(blow.bone),
            })],
        ) {
            decisions.resources.push((source(blow.attacker), event));
        }
        if killed {
            decisions
                .resources
                .extend(died_event(id, Some(blow.attacker), blow.weapon, blow.bone));
        }
    }
}
