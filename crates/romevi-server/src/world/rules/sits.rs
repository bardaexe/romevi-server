// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' sits (`crate::world::sits`): a game's `player.sit` checked against the state the
//! server keeps of its player, and sits that state no longer holds ended.
use std::time::Instant;

use romevi_session::sit::Sit;
use romevi_session::{Error, PlayerId};

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::roster::Requester;
use crate::world::sits::Refusal;

impl<L> World<L> {
    /// `player.sit`: `member`'s game says its player sits at `sit` (none: they stood up). Taken
    /// only from the game that holds the seat; a sit the checks refuse is let go without an
    /// answer (the game says the next one when it changes), and the one before stays.
    pub(crate) fn sat(
        &mut self,
        member: &Requester,
        sit: Option<Sit>,
        now: Instant,
    ) -> Result<Decisions, Error> {
        let held = self
            .seats
            .get(&member.id)
            .is_some_and(|seat| seat.connection == member.connection);
        if !held {
            return Err(Error::Key);
        }
        let pose = self.pose(member.id);
        let mut decisions = Decisions::default();
        match self.sits.report(member.id, sit, pose, now) {
            Ok(told) => decisions.everyone.extend(told),
            Err(refusal) => self.sit_refused(member.id, refusal),
        }
        Ok(decisions)
    }

    /// A sit of `id`'s refused, for the log.
    fn sit_refused(&self, id: PlayerId, refusal: Refusal) {
        debug!(
            "player",
            "{}'s sit was not taken: {} · #{}",
            self.name(id),
            match refusal {
                Refusal::Shape(problem) => problem.to_string(),
                Refusal::NotOnFoot => "not on foot".to_owned(),
                Refusal::Far => "too far from where their state puts them".to_owned(),
                Refusal::TooOften => "too many new seats lately".to_owned(),
            },
            id.get()
        );
    }

    /// After `id`'s sync: their sit ends when their state no longer holds it, and the sits of
    /// players who are gone are forgotten. Told to every game in `decisions`.
    pub(crate) fn follow_sits(&mut self, id: PlayerId, decisions: &mut Decisions) {
        let pose = self.pose(id);
        decisions.everyone.extend(self.sits.follow(id, pose));
        let players = &self.players;
        decisions.everyone.extend(
            self.sits
                .forget_gone(|player| players.contains_key(&player)),
        );
    }
}
