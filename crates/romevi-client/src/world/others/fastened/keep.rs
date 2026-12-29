// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What to attach and let go in this game, from the fastenings the server told and what this
//! game attached: pure, with the game behind [`Scene`].

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_session::order::{Fastened, Fastening};

/// How often the fastenings are checked: a copy made again, or one that came into range, is
/// attached within this.
pub(super) const CHECK_EVERY: Duration = Duration::from_millis(250);

/// The game, as the fastenings need it. Ids are the server's (a player's, or a shared entity's
/// from `ENTITY_BASE` up); entities are their two cells' number.
pub(super) trait Scene {
    /// This game's entity for `id`: the local ped for the local player, a stand-in for another,
    /// a copy for a shared entity; none when this game has none.
    fn entity(&self, id: u64) -> Option<u128>;
    /// Whether `subject` is attached to `target` in the game now.
    fn attached(&self, subject: u128, target: u128) -> bool;
    /// Attach `subject` to `target` (the server's `target_id`) as `how` says.
    fn attach(&mut self, subject: u128, target: (u128, u64), how: &Fastening);
    /// Let `subject` go where it is.
    fn detach(&mut self, subject: u128);
}

/// The fastenings the server told, and what this game attached of them.
#[derive(Debug, Default)]
pub(crate) struct Kept {
    /// By subject: what the server says it is fastened to, and how.
    wanted: BTreeMap<u64, Fastening>,
    /// By subject: the subject's and the target's entities this game attached, and how.
    applied: BTreeMap<u64, (u128, u128, Fastening)>,
    /// Told since the last check: checked at once.
    changed: bool,
    last_check: Option<Instant>,
}

impl Kept {
    /// The server's whole list: what it does not name is let go.
    pub(super) fn told(&mut self, told: &Fastened) {
        self.wanted = told
            .all
            .iter()
            .map(|fastening| (fastening.subject, *fastening))
            .collect();
        self.changed = true;
    }

    /// A new session: nothing is wanted (what was attached is let go at the next check).
    pub(super) fn forget(&mut self) {
        self.wanted.clear();
        self.changed = true;
    }

    /// Another server (a switch): nothing is wanted, and what was attached is let go now, before
    /// the copies it is attached to go.
    pub(super) fn leave(&mut self, scene: &mut impl Scene) {
        self.forget();
        self.let_go(scene);
    }

    /// Whether something this game attached, or was told to, is still kept.
    pub(super) fn holds(&self) -> bool {
        !self.wanted.is_empty() || !self.applied.is_empty()
    }

    /// At `now`: every [`CHECK_EVERY`], when told, and when one of the two is another entity here than the
    /// one attached (made again, or somebody else in other clothes), each fastening attached once both are here
    /// and let go once it is not wanted or the target is gone here. The other players and the
    /// entities attached here, when it checked.
    pub(super) fn frame(&mut self, scene: &mut impl Scene, now: Instant) -> Option<Vec<u64>> {
        let due = self.changed
            || self
                .last_check
                .is_none_or(|last| now.saturating_duration_since(last) >= CHECK_EVERY)
            || self.applied.iter().any(|(subject, (ped, target, how))| {
                let is_another = |id, was: u128| scene.entity(id).is_some_and(|now| now != was);
                is_another(*subject, *ped) || is_another(how.target, *target)
            });
        if !due {
            return None;
        }
        (self.changed, self.last_check) = (false, Some(now));
        self.let_go(scene);
        for (subject, how) in &self.wanted {
            let here = scene.entity(*subject).zip(scene.entity(how.target));
            let Some((ped, target)) = here else {
                continue;
            };
            let applied = (ped, target, *how);
            if self.applied.get(subject) == Some(&applied) && scene.attached(ped, target) {
                continue;
            }
            scene.attach(ped, (target, how.target), how);
            self.applied.insert(*subject, applied);
        }
        Some(self.applied.keys().copied().collect())
    }

    /// Let go what is attached here but no longer wanted, or whose subject or target changed or
    /// is gone here.
    fn let_go(&mut self, scene: &mut impl Scene) {
        let wanted = &self.wanted;
        let stale: BTreeSet<u64> = self
            .applied
            .iter()
            .filter(|(subject, (ped, target, _))| {
                let Some(how) = wanted.get(subject) else {
                    return true;
                };
                scene.entity(**subject) != Some(*ped) || scene.entity(how.target) != Some(*target)
            })
            .map(|(subject, _)| *subject)
            .collect();
        for subject in stale {
            if let Some((ped, ..)) = self.applied.remove(&subject) {
                scene.detach(ped);
            }
        }
    }
}
