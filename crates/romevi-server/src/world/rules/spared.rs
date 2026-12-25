// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whom a player cannot hurt whatever the shot is like, for their game's hit marker alone
//! (`Order::Spared`). It decides no hit: `fights` does, by the same rules, when one comes.
use crate::world::World;
use crate::world::views::Candidate;
use romevi_session::{PlayerId, Transform};

impl<L> World<L> {
    /// Of the players and entities a view of `viewer` may show, the ones `viewer` cannot hurt: a
    /// teammate while friendly fire is off, and whoever is invincible. Which of them the view does
    /// show is for the caller to look at.
    pub(in crate::world) fn spared(
        &self,
        viewer: PlayerId,
        others: &[(PlayerId, Option<Transform>)],
        candidates: &[Candidate],
    ) -> Vec<u64> {
        let rules = &self.fight_rules;
        let players = others.iter().map(|(other, _)| *other).filter(|other| {
            self.player_invincible(*other)
                || !rules.friendly_fire && rules.teammates(viewer, *other)
        });
        let peds = candidates
            .iter()
            .map(|candidate| u64::from(candidate.id().get()))
            .filter(|id| crate::world::peds::invincible(&self.entities, *id));
        players.map(PlayerId::get).chain(peds).collect()
    }
}
