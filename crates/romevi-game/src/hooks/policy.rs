// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the hooks do with a call: the framework's policy, decided without the game so it can be
//! tested. Nothing here reads memory; the hooks decode first ([`super::decode`]) and ask after.

use std::collections::BTreeSet;

use super::decode::{Damage, EntityKind, Explosion, Fire};

/// What to do with every call of one kind that nothing more specific decides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rule {
    Allow,
    Block,
    /// Multiply the amount (damage) or the damage scale (explosions). Fires cannot be scaled:
    /// any scale other than 0 allows them, 0 blocks them.
    Scale(f32),
}

/// What happens to one call.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Allow,
    Block,
    /// Go ahead with this amount (damage) or damage scale (explosions) instead.
    Amount(f32),
}

/// Which calls are recorded for [`super::drain`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Observe {
    pub damage: bool,
    pub explosion: bool,
    pub fire: bool,
    pub projectile: bool,
    pub shot: bool,
}

impl Observe {
    pub const ALL: Observe = Observe {
        damage: true,
        explosion: true,
        fire: true,
        projectile: true,
        shot: true,
    };
}

/// What the hook knows besides the call.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Context {
    /// The local player's ped (0: none).
    pub local_player: u64,
    /// The call happens inside [`super::ordered`]: the framework is carrying out a server order.
    pub ordered: bool,
    /// The framework's frame count ([`super::frame`]).
    pub frame: u64,
}

/// A damage decision, with what the observer needs to know about it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageDecision {
    pub verdict: Verdict,
    /// The local player hurt someone else: a hit the server should hear about.
    pub claim: bool,
    /// The victim or the inflictor is a stand-in.
    pub stand_in: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pass {
    victim: u64,
    until: u64,
    remaining: u32,
}

/// The framework's rules. The default allows everything and records nothing: installed hooks with
/// a default policy change nothing in the game.
#[derive(Clone, Debug, PartialEq)]
pub struct Policy {
    pub damage: Rule,
    pub explosion: Rule,
    pub fire: Rule,
    pub observe: Observe,
    /// Stand-ins also deal no damage, start no blamed explosion: whatever they do in this game is
    /// only a picture of what their player did in theirs.
    pub harmless_stand_ins: bool,
    /// Damage to the local player from explosions and fire is withheld: the server computes it
    /// and orders it (phase 3). Such damage is known by its weapon ([`Policy::blast_weapons`]),
    /// or by coming soon after an explosion or fire near the player ([`Policy::blast_near`]) from
    /// no other ped.
    pub withhold_blasts: bool,
    /// The weapon keys the game gives explosion and fire damage: withheld whenever they hurt the
    /// local player.
    pub blast_weapons: BTreeSet<u32>,
    /// Until this frame an explosion or fire near the local player is recent.
    blast_until: u64,
    stand_ins: BTreeSet<u64>,
    /// Copies of shared vehicles this game does not simulate: like stand-ins they take no damage
    /// and catch no fire here except by order (their health is their simulating game's), but
    /// what they do, a collision, stays the game's.
    vehicle_copies: BTreeSet<u64>,
    /// Shared peds this game simulates (phase 4). Their fights with players and with each
    /// other are the server's to judge: damage the local player does to one, and damage one
    /// does to the local player, a stand-in or another of them, is blocked and claimed. Their
    /// own falls and the like stay the game's. (The copies of shared peds another game simulates
    /// are stand-ins.)
    simulated_peds: BTreeSet<u64>,
    passes: Vec<Pass>,
}

impl Default for Policy {
    fn default() -> Self {
        Policy {
            damage: Rule::Allow,
            explosion: Rule::Allow,
            fire: Rule::Allow,
            observe: Observe::default(),
            harmless_stand_ins: true,
            withhold_blasts: false,
            blast_weapons: BTreeSet::new(),
            blast_until: 0,
            stand_ins: BTreeSet::new(),
            vehicle_copies: BTreeSet::new(),
            simulated_peds: BTreeSet::new(),
            passes: Vec::new(),
        }
    }
}

/// At most this many passes wait at once; more are refused.
pub const PASSES: usize = 256;

impl Policy {
    /// Mark an entity (its address) as a stand-in: it takes no damage and catches no fire here
    /// except by order.
    pub fn add_stand_in(&mut self, entity: u64) {
        if entity != 0 {
            self.stand_ins.insert(entity);
        }
    }
    pub fn remove_stand_in(&mut self, entity: u64) {
        self.stand_ins.remove(&entity);
        self.passes.retain(|p| p.victim != entity);
    }
    /// Make exactly these entities the stand-ins (waiting passes stay until they run out).
    pub fn set_stand_ins(&mut self, entities: impl IntoIterator<Item = u64>) {
        self.stand_ins = entities.into_iter().filter(|&e| e != 0).collect();
    }
    pub fn clear_stand_ins(&mut self) {
        self.stand_ins.clear();
        self.vehicle_copies.clear();
        self.simulated_peds.clear();
        self.passes.clear();
    }
    pub fn is_stand_in(&self, entity: u64) -> bool {
        entity != 0 && self.stand_ins.contains(&entity)
    }
    /// Make exactly these entities the copies of shared vehicles this game does not simulate.
    pub fn set_vehicle_copies(&mut self, entities: impl IntoIterator<Item = u64>) {
        self.vehicle_copies = entities.into_iter().filter(|&e| e != 0).collect();
    }
    pub fn is_vehicle_copy(&self, entity: u64) -> bool {
        entity != 0 && self.vehicle_copies.contains(&entity)
    }
    /// Make exactly these entities the shared peds this game simulates.
    pub fn set_simulated_peds(&mut self, entities: impl IntoIterator<Item = u64>) {
        self.simulated_peds = entities.into_iter().filter(|&e| e != 0).collect();
    }
    pub fn is_simulated_ped(&self, entity: u64) -> bool {
        entity != 0 && self.simulated_peds.contains(&entity)
    }

    /// Let the next `count` damages to `victim` through, until frame `until`: for an order whose
    /// damage the game applies later than the native call that asked for it (a queued event).
    /// False when too many passes wait.
    pub fn pass(&mut self, victim: u64, count: u32, until: u64) -> bool {
        if victim == 0 || count == 0 {
            return true;
        }
        if let Some(p) = self.passes.iter_mut().find(|p| p.victim == victim) {
            p.remaining = p.remaining.saturating_add(count);
            p.until = p.until.max(until);
            return true;
        }
        if self.passes.len() >= PASSES {
            return false;
        }
        self.passes.push(Pass {
            victim,
            until,
            remaining: count,
        });
        true
    }

    /// An explosion or fire went off near the local player: until frame `until`, damage to
    /// them that no other ped deals is taken for its doing (and withheld with
    /// [`Policy::withhold_blasts`]).
    pub fn blast_near(&mut self, until: u64) {
        self.blast_until = self.blast_until.max(until);
    }

    /// Whether this damage is an explosion's or a fire's to the local player, withheld.
    fn withholds(&self, damage: &Damage, cx: &Context) -> bool {
        let victim = damage.victim.address;
        if !self.withhold_blasts || cx.local_player == 0 || victim != cx.local_player {
            return false;
        }
        let inflictor = damage.inflictor;
        let another_ped = inflictor.kind == Some(EntityKind::Ped)
            && inflictor.address != 0
            && inflictor.address != cx.local_player;
        self.blast_weapons.contains(&damage.weapon)
            || (cx.frame <= self.blast_until && !another_ped)
    }

    /// Drop passes that ran out of time.
    pub fn expire(&mut self, frame: u64) {
        self.passes.retain(|p| p.until >= frame);
    }

    fn take_pass(&mut self, victim: u64, frame: u64) -> bool {
        let Some(i) = self
            .passes
            .iter()
            .position(|p| p.victim == victim && p.until >= frame)
        else {
            return false;
        };
        self.passes[i].remaining -= 1;
        if self.passes[i].remaining == 0 {
            self.passes.swap_remove(i);
        }
        true
    }

    /// Decide one damage. An order goes through; a stand-in takes (and, when harmless, deals) none,
    /// and a vehicle's copy takes none; a shared ped this game simulates takes none from the
    /// local player and deals none to players or shared peds (both claimed, the server's to
    /// decide); everything else follows [`Policy::damage`].
    pub fn decide_damage(&mut self, damage: &Damage, cx: &Context) -> DamageDecision {
        let victim = damage.victim.address;
        let inflictor = damage.inflictor.address;
        let mine = cx.local_player != 0
            && inflictor == cx.local_player
            && victim != 0
            && victim != cx.local_player;
        // A shared ped this game simulates hurting someone the server keeps the health of.
        let by_ped = self.is_simulated_ped(inflictor)
            && victim != inflictor
            && ((cx.local_player != 0 && victim == cx.local_player)
                || self.is_stand_in(victim)
                || self.is_simulated_ped(victim));
        let claim = mine || by_ped;
        let victim_stand_in = self.is_stand_in(victim) || self.is_vehicle_copy(victim);
        let stand_in = victim_stand_in || self.is_stand_in(inflictor);
        let verdict = if cx.ordered || self.take_pass(victim, cx.frame) {
            Verdict::Allow
        } else if victim_stand_in
            || (self.harmless_stand_ins && stand_in)
            || by_ped
            || (mine && self.is_simulated_ped(victim))
            || self.withholds(damage, cx)
        {
            Verdict::Block
        } else {
            apply(self.damage, damage.amount)
        };
        DamageDecision {
            verdict,
            claim,
            stand_in,
        }
    }

    /// Decide one explosion. One blamed on a harmless stand-in is blocked; others follow
    /// [`Policy::explosion`] (a scale multiplies the damage scale).
    pub fn decide_explosion(&self, explosion: &Explosion, cx: &Context) -> Verdict {
        if cx.ordered {
            Verdict::Allow
        } else if self.harmless_stand_ins && self.is_stand_in(explosion.owner) {
            Verdict::Block
        } else {
            apply(self.explosion, explosion.damage_scale)
        }
    }

    /// Decide one fire: never on a stand-in or a vehicle's copy unless ordered; others follow
    /// [`Policy::fire`].
    pub fn decide_fire(&self, fire: &Fire, cx: &Context) -> Verdict {
        if cx.ordered {
            return Verdict::Allow;
        }
        if self.is_stand_in(fire.entity) || self.is_vehicle_copy(fire.entity) {
            return Verdict::Block;
        }
        match self.fire {
            Rule::Block => Verdict::Block,
            Rule::Scale(0.0) => Verdict::Block,
            Rule::Allow | Rule::Scale(_) => Verdict::Allow,
        }
    }
}

/// A rule applied to an amount. A scale that is not a finite number of zero or more allows the
/// call unchanged; a result is never negative.
fn apply(rule: Rule, amount: f32) -> Verdict {
    match rule {
        Rule::Allow => Verdict::Allow,
        Rule::Block => Verdict::Block,
        Rule::Scale(scale) if scale.is_finite() && scale >= 0.0 => {
            let scaled = amount * scale;
            if scaled.is_finite() {
                Verdict::Amount(scaled.max(0.0))
            } else {
                Verdict::Allow
            }
        }
        Rule::Scale(_) => Verdict::Allow,
    }
}

#[cfg(test)]
mod tests {
    use super::super::decode::{Entity, EntityKind, FireTarget};
    use super::*;

    const ME: u64 = 0x1000;
    const STAND_IN: u64 = 0x2000;
    const STRANGER: u64 = 0x3000;

    fn ped(address: u64) -> Entity {
        Entity {
            address,
            kind: Some(EntityKind::Ped),
        }
    }

    fn damage(victim: u64, inflictor: u64, amount: f32) -> Damage {
        Damage {
            info: 1,
            response: 2,
            victim: ped(victim),
            inflictor_handle: 0,
            inflictor: if inflictor == 0 {
                Entity::NONE
            } else {
                ped(inflictor)
            },
            weapon: 0,
            component: 0,
            bone: None,
            amount,
            flags: 0,
        }
    }

    fn cx() -> Context {
        Context {
            local_player: ME,
            ordered: false,
            frame: 10,
        }
    }

    #[test]
    fn the_default_policy_changes_nothing() {
        let mut p = Policy::default();
        let d = p.decide_damage(&damage(STRANGER, ME, 40.0), &cx());
        assert_eq!(d.verdict, Verdict::Allow);
        assert!(d.claim && !d.stand_in);
        assert_eq!(p.observe, Observe::default());
    }

    #[test]
    fn stand_ins_take_no_damage_and_deal_none() {
        let mut p = Policy::default();
        p.add_stand_in(STAND_IN);
        let hit = p.decide_damage(&damage(STAND_IN, ME, 40.0), &cx());
        assert_eq!(hit.verdict, Verdict::Block);
        assert!(hit.claim && hit.stand_in, "my hit on a stand-in is a claim");
        let back = p.decide_damage(&damage(ME, STAND_IN, 40.0), &cx());
        assert_eq!(back.verdict, Verdict::Block);
        assert!(!back.claim);
        p.harmless_stand_ins = false;
        assert_eq!(
            p.decide_damage(&damage(ME, STAND_IN, 40.0), &cx()).verdict,
            Verdict::Allow
        );
        // Still no damage to the stand-in itself.
        assert_eq!(
            p.decide_damage(&damage(STAND_IN, STRANGER, 1.0), &cx())
                .verdict,
            Verdict::Block
        );
        p.remove_stand_in(STAND_IN);
        assert_eq!(
            p.decide_damage(&damage(STAND_IN, STRANGER, 1.0), &cx())
                .verdict,
            Verdict::Allow
        );
        p.add_stand_in(0);
        assert!(!p.is_stand_in(0));
        assert!(p.pass(STRANGER, 1, 99));
        p.set_stand_ins([STAND_IN, 0]);
        assert!(p.is_stand_in(STAND_IN) && !p.is_stand_in(0));
        assert_eq!(
            p.passes.len(),
            1,
            "setting the stand-ins keeps waiting passes"
        );
    }

    #[test]
    fn vehicle_copies_take_no_damage_and_catch_no_fire_but_still_hit() {
        const COPY: u64 = 0x4000;
        let mut p = Policy::default();
        p.set_vehicle_copies([COPY, 0]);
        assert!(p.is_vehicle_copy(COPY) && !p.is_vehicle_copy(0));
        assert!(!p.is_stand_in(COPY), "a copy is not a player's stand-in");
        let mut hit = damage(COPY, ME, 40.0);
        hit.victim.kind = Some(EntityKind::Vehicle);
        let decided = p.decide_damage(&hit, &cx());
        assert_eq!(decided.verdict, Verdict::Block);
        assert!(decided.stand_in);
        // A copy that runs the player over hurts them: collisions stay the game's.
        let mut run_over = damage(ME, COPY, 40.0);
        run_over.inflictor.kind = Some(EntityKind::Vehicle);
        assert_eq!(p.decide_damage(&run_over, &cx()).verdict, Verdict::Allow);
        // The server's orders reach it.
        let ordered = Context {
            ordered: true,
            ..cx()
        };
        assert_eq!(p.decide_damage(&hit, &ordered).verdict, Verdict::Allow);
        let fire = Fire {
            params: 1,
            target: FireTarget::Vehicle,
            entity: COPY,
            position: None,
        };
        assert_eq!(p.decide_fire(&fire, &cx()), Verdict::Block);
        assert_eq!(p.decide_fire(&fire, &ordered), Verdict::Allow);
        p.clear_stand_ins();
        assert!(!p.is_vehicle_copy(COPY));
        assert_eq!(p.decide_damage(&hit, &cx()).verdict, Verdict::Allow);
    }

    #[test]
    fn a_simulated_ped_s_fights_are_claimed_for_the_server_and_its_falls_are_not() {
        const PED: u64 = 0x5000;
        const OTHER: u64 = 0x6000;
        let mut p = Policy::default();
        p.set_simulated_peds([PED, OTHER, 0]);
        p.add_stand_in(STAND_IN);
        assert!(p.is_simulated_ped(PED) && !p.is_simulated_ped(0));
        // The local player's hit on it: blocked and claimed.
        let mine = p.decide_damage(&damage(PED, ME, 40.0), &cx());
        assert_eq!(mine.verdict, Verdict::Block);
        assert!(mine.claim);
        // Its hits on the local player, a stand-in and another shared ped: the same.
        for victim in [ME, STAND_IN, OTHER] {
            let by = p.decide_damage(&damage(victim, PED, 40.0), &cx());
            assert_eq!(by.verdict, Verdict::Block, "victim {victim:#x}");
            assert!(by.claim, "victim {victim:#x}");
        }
        // A fall, or a fight with a ped of the game's own: the game's.
        let fall = p.decide_damage(&damage(PED, 0, 40.0), &cx());
        assert_eq!(fall.verdict, Verdict::Allow);
        assert!(!fall.claim);
        let stranger = p.decide_damage(&damage(STRANGER, PED, 40.0), &cx());
        assert_eq!(stranger.verdict, Verdict::Allow);
        assert!(!stranger.claim);
        // The server's order reaches it.
        let ordered = Context {
            ordered: true,
            ..cx()
        };
        assert_eq!(
            p.decide_damage(&damage(PED, ME, 40.0), &ordered).verdict,
            Verdict::Allow
        );
        p.clear_stand_ins();
        assert!(!p.is_simulated_ped(PED));
    }

    #[test]
    fn orders_and_passes_get_through() {
        let mut p = Policy {
            damage: Rule::Block,
            ..Policy::default()
        };
        p.add_stand_in(STAND_IN);
        let ordered = Context {
            ordered: true,
            ..cx()
        };
        assert_eq!(
            p.decide_damage(&damage(STAND_IN, 0, 30.0), &ordered)
                .verdict,
            Verdict::Allow
        );
        assert!(p.pass(STAND_IN, 2, 12));
        for _ in 0..2 {
            assert_eq!(
                p.decide_damage(&damage(STAND_IN, 0, 30.0), &cx()).verdict,
                Verdict::Allow
            );
        }
        assert_eq!(
            p.decide_damage(&damage(STAND_IN, 0, 30.0), &cx()).verdict,
            Verdict::Block,
            "a pass is used up"
        );
        assert!(p.pass(STAND_IN, 1, 12));
        let late = Context { frame: 13, ..cx() };
        assert_eq!(
            p.decide_damage(&damage(STAND_IN, 0, 30.0), &late).verdict,
            Verdict::Block,
            "a pass runs out of time"
        );
        p.expire(13);
        assert!(p.passes.is_empty());
        for i in 0..PASSES as u64 {
            assert!(p.pass(0x10_0000 + i, 1, 99));
        }
        assert!(!p.pass(0x20_0000, 1, 99), "passes are bounded");
        assert!(p.pass(0x10_0000, 1, 99), "adding to a waiting pass is fine");
    }

    #[test]
    fn rules_block_and_scale() {
        let mut p = Policy {
            damage: Rule::Scale(0.5),
            ..Policy::default()
        };
        assert_eq!(
            p.decide_damage(&damage(STRANGER, ME, 40.0), &cx()).verdict,
            Verdict::Amount(20.0)
        );
        for bad in [f32::NAN, -1.0, f32::INFINITY] {
            p.damage = Rule::Scale(bad);
            assert_eq!(
                p.decide_damage(&damage(STRANGER, ME, 40.0), &cx()).verdict,
                Verdict::Allow
            );
        }
        p.damage = Rule::Scale(f32::MAX);
        assert_eq!(
            p.decide_damage(&damage(STRANGER, ME, 40.0), &cx()).verdict,
            Verdict::Allow,
            "an overflow keeps the game's own amount"
        );
        p.damage = Rule::Scale(2.0);
        assert_eq!(
            p.decide_damage(&damage(STRANGER, ME, -5.0), &cx()).verdict,
            Verdict::Amount(0.0),
            "never negative"
        );
    }

    #[test]
    fn the_local_player_s_blast_damage_is_withheld_for_the_server() {
        const LAUNCHER: u32 = 0x9C77_67FE;
        const BLAST: u32 = 0x2024_F4E8;
        let mut p = Policy::default();
        let mut mine = damage(ME, 0, 40.0);
        mine.weapon = BLAST;
        assert_eq!(
            p.decide_damage(&mine, &cx()).verdict,
            Verdict::Allow,
            "off by default"
        );
        p.withhold_blasts = true;
        p.blast_weapons.insert(BLAST);
        // By its weapon, at any time.
        assert_eq!(p.decide_damage(&mine, &cx()).verdict, Verdict::Block);
        // By its timing: soon after a blast near the player, from nobody, oneself or a vehicle;
        // never another ped's.
        let mut unknown = damage(ME, 0, 40.0);
        unknown.weapon = LAUNCHER;
        assert_eq!(p.decide_damage(&unknown, &cx()).verdict, Verdict::Allow);
        p.blast_near(12);
        assert_eq!(p.decide_damage(&unknown, &cx()).verdict, Verdict::Block);
        let own = damage(ME, ME, 40.0);
        assert_eq!(p.decide_damage(&own, &cx()).verdict, Verdict::Block);
        let shot = damage(ME, STRANGER, 40.0);
        assert_eq!(p.decide_damage(&shot, &cx()).verdict, Verdict::Allow);
        let later = Context { frame: 13, ..cx() };
        assert_eq!(p.decide_damage(&unknown, &later).verdict, Verdict::Allow);
        // Others' damage is not the local player's, and the server's orders go through.
        let mut theirs = damage(STRANGER, 0, 40.0);
        theirs.weapon = BLAST;
        assert_eq!(p.decide_damage(&theirs, &cx()).verdict, Verdict::Allow);
        let ordered = Context {
            ordered: true,
            ..cx()
        };
        assert_eq!(p.decide_damage(&mine, &ordered).verdict, Verdict::Allow);
        assert!(p.pass(ME, 1, 99));
        assert_eq!(p.decide_damage(&mine, &cx()).verdict, Verdict::Allow);
    }

    #[test]
    fn explosions_and_fires() {
        let mut p = Policy {
            explosion: Rule::Scale(0.0),
            fire: Rule::Allow,
            ..Policy::default()
        };
        p.add_stand_in(STAND_IN);
        let mut e = Explosion {
            args: 1,
            kind: 2,
            position: [0.0; 3],
            source: 0,
            owner: STRANGER,
            damage_scale: 1.0,
            camera_shake: 1.0,
            audible: true,
            invisible: false,
            projectile: 0,
        };
        assert_eq!(p.decide_explosion(&e, &cx()), Verdict::Amount(0.0));
        e.owner = STAND_IN;
        assert_eq!(p.decide_explosion(&e, &cx()), Verdict::Block);
        let ordered = Context {
            ordered: true,
            ..cx()
        };
        assert_eq!(p.decide_explosion(&e, &ordered), Verdict::Allow);

        let mut f = Fire {
            params: 1,
            target: FireTarget::Ped,
            entity: STAND_IN,
            position: None,
        };
        assert_eq!(p.decide_fire(&f, &cx()), Verdict::Block);
        assert_eq!(p.decide_fire(&f, &ordered), Verdict::Allow);
        f.entity = STRANGER;
        assert_eq!(p.decide_fire(&f, &cx()), Verdict::Allow);
        p.fire = Rule::Scale(0.0);
        assert_eq!(p.decide_fire(&f, &cx()), Verdict::Block);
        p.fire = Rule::Block;
        assert_eq!(p.decide_fire(&f, &cx()), Verdict::Block);
    }
}
