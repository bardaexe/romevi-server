// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Player.OnSightGained` and `Player.OnSightLost`: while a running resource listens to either,
//! who each player's game is shown is read from the world every
//! [`crate::world::sight::SIGHT_EVERY`] and compared with the look before
//! ([`crate::world::sight::Watch`]). The first look after a handler appears is a baseline that
//! fires nothing; once nobody listens, the watch is forgotten.

use super::Host;
use crate::world::sight::watch::{GAINED, LOST};
use crate::world::sight::{SIGHT_EVERY, Watch};
use romevi_session::PlayerId;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Weak;
use std::time::Instant;

/// Who each player's game is shown, by player.
pub(super) type Sights = BTreeMap<PlayerId, BTreeSet<PlayerId>>;

/// What the host keeps between two looks.
#[derive(Default)]
pub(super) struct Looks {
    /// Who each player's game was shown at the last look; none before the baseline.
    pub(super) watch: Option<Watch>,
    /// When that look was.
    pub(super) looked: Option<Instant>,
}

impl Host {
    /// The sight hooks' upkeep, read from the world when one is due.
    pub fn sight_maintain(&mut self, now: Instant) {
        let world = self.world.clone();
        self.sight_step(now, || {
            let hub = world.as_ref().and_then(Weak::upgrade)?;
            Some(hub.sights())
        });
    }

    /// The sight hooks' upkeep at `now`: `read` (the world's sights, none without a server) is
    /// called only while some resource listens and a look is due.
    pub(super) fn sight_step(&mut self, now: Instant, read: impl FnOnce() -> Option<Sights>) {
        if !self.runtime.listens_to(GAINED) && !self.runtime.listens_to(LOST) {
            self.sight = Looks::default();
            return;
        }
        if self
            .sight
            .looked
            .is_some_and(|at| now.saturating_duration_since(at) < SIGHT_EVERY)
        {
            return;
        }
        let Some(shown) = read() else {
            return;
        };
        self.sight.looked = Some(now);
        self.sight_look(&shown);
    }

    /// One look: of the players the resources know, who came into view and who left it, fired.
    /// The first look is the baseline.
    fn sight_look(&mut self, shown: &Sights) {
        let known: Sights = shown
            .iter()
            .filter(|(viewer, _)| self.players.contains_key(&viewer.get()))
            .map(|(viewer, targets)| (*viewer, targets.clone()))
            .collect();
        let Some(watch) = self.sight.watch.as_mut() else {
            let mut watch = Watch::default();
            watch.look(&known);
            self.sight.watch = Some(watch);
            return;
        };
        for change in watch.look(&known) {
            let (hook, args) = change.hook();
            self.runtime.fire(hook, &args);
        }
    }
}
