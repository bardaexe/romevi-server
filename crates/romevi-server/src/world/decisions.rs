// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the rules decide, for the server to carry out.
use crate::world::ammo::Gain;
use crate::world::checks::Finding;
use romevi_session::order::Cause;
use romevi_session::{Order, PlayerId, resource::Event};

/// What a rule decided, carried out in this order (`crate::app::dispatch`): orders to games,
/// orders to every game with a push stream, events to resources, games sent their world or their
/// unlocks again,
/// and the harms to players put to the resources before they are taken.
#[derive(Default)]
pub(crate) struct Decisions {
    /// Orders to one game each, on its push stream.
    pub(crate) orders: Vec<(PlayerId, Order)>,
    /// Orders to every game that has a push stream.
    pub(crate) everyone: Vec<Order>,
    /// Events for the resources, each with its source (a player's id; 0 for the server).
    pub(crate) resources: Vec<(u64, Event)>,
    /// Games whose push streams send the order `world` again now (their bucket or its settings
    /// changed).
    pub(crate) worlds: Vec<PlayerId>,
    /// Games whose push streams send the order `unlocks` when they have not sent the newest.
    pub(crate) unlocks: Vec<PlayerId>,
    /// Damage to players the referee took, not yet dealt: the resources may refuse each
    /// (`Player.OnDamaged`), then the world deals it (`World::harm`).
    pub(crate) harms: Vec<Harm>,
    /// Reports of games a rule found outside its bounds, for the log.
    pub(crate) findings: Vec<Finding>,
    /// Models the server now knows an account's game has, for the world's database.
    pub(crate) models: Vec<(u64, String)>,
    /// Rounds the games' own worlds gave, put to the resources (`Player.OnAmmoChanging`).
    pub(crate) gains: Vec<Gain>,
    /// The ammunition of accounts, for the world's database: rounds by type.
    pub(crate) pouches: Vec<Kept>,
}

/// An account's ammunition as it is kept: rounds by type.
pub(crate) type Kept = (String, Vec<(u32, u32)>);

/// Damage to a player the referee took: a hit, an explosion or a fire, before it is dealt.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Harm {
    pub(crate) victim: PlayerId,
    /// Who did it, as resources hear it: a player's id or a shared ped's entity id; none for
    /// nobody (the world's own explosion or fire).
    pub(crate) attacker: Option<u64>,
    /// Who a death it causes is put to.
    pub(crate) killer: Option<PlayerId>,
    pub(crate) weapon: u32,
    /// Points of a full health bar (`crate::world::fights::FULL_HEALTH_POINTS`).
    pub(crate) points: f32,
    /// The game's tag of the bone hit; 0 when unknown, and for explosions and fire.
    pub(crate) bone: u32,
    /// None for a hit; otherwise what hurt them.
    pub(crate) cause: Option<Cause>,
    /// The other game told besides the victim's watchers: the shooter's, or the blast's owner's.
    pub(crate) other: PlayerId,
}

impl Decisions {
    /// Whether nothing was decided.
    pub(crate) fn is_empty(&self) -> bool {
        let Self {
            orders,
            everyone,
            resources,
            worlds,
            unlocks,
            harms,
            findings,
            models,
            gains,
            pouches,
        } = self;
        orders.is_empty()
            && everyone.is_empty()
            && resources.is_empty()
            && worlds.is_empty()
            && unlocks.is_empty()
            && harms.is_empty()
            && findings.is_empty()
            && models.is_empty()
            && gains.is_empty()
            && pouches.is_empty()
    }

    /// Add `other`'s decisions after these.
    pub(crate) fn extend(&mut self, other: Decisions) {
        let Decisions {
            orders,
            everyone,
            resources,
            worlds,
            unlocks,
            harms,
            findings,
            models,
            gains,
            pouches,
        } = other;
        self.orders.extend(orders);
        self.everyone.extend(everyone);
        self.resources.extend(resources);
        self.worlds.extend(worlds);
        self.unlocks.extend(unlocks);
        self.harms.extend(harms);
        self.findings.extend(findings);
        self.models.extend(models);
        self.gains.extend(gains);
        self.pouches.extend(pouches);
    }

    /// `order` to the games of `to`, once each.
    pub(crate) fn order(&mut self, to: impl IntoIterator<Item = PlayerId>, order: &Order) {
        for id in to {
            if !self
                .orders
                .iter()
                .any(|(other, given)| *other == id && given == order)
            {
                self.orders.push((id, order.clone()));
            }
        }
    }
}

/// What a player's push stream sends next (`LISTEN`).
pub(crate) enum Outgoing {
    /// Packets, one a line, at most `packet::MAX_PACKET` bytes: the server's orders among them.
    Packets(Vec<u8>),
    /// The player's world changed (their routing bucket, or its time, weather or population):
    /// the stream sends the world's order again (`crate::world::buckets`).
    World,
    /// The items opened or closed for the player changed: the stream sends them when it has not
    /// sent the newest, so many changes at once are one order.
    Unlocks,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_rules_alone_are_something_to_carry_out() {
        let mut decisions = Decisions::default();
        assert!(decisions.is_empty());
        decisions.unlocks.push(PlayerId::new(1));
        assert!(!decisions.is_empty());
    }
}
