// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What to apply to the local ped and the vehicle it drives, from the condition the server last
//! told and what this game applied: pure, with the game behind [`Body`].

use std::time::{Duration, Instant};

use romevi_session::entity::player_flag::{CUFFED, FROZEN, INVINCIBLE, KNOWN};

/// How often the condition is applied again: what the game undid on its own (a spawn's travel,
/// a cutscene) is back within this.
pub(super) const CHECK_EVERY: Duration = Duration::from_millis(250);

/// The game, as the condition needs it. Entities are their two cells' number.
pub(super) trait Body {
    /// Make the local `ped` (and the local player) take no damage, or take it again.
    fn invincible(&mut self, ped: u128, on: bool);
    /// Hold `entity` where it is, or let it go.
    fn freeze(&mut self, entity: u128, on: bool);
    /// Whether the game has `ped` in handcuffs; `None` when it does not say.
    fn cuffed(&mut self, ped: u128) -> Option<bool>;
    /// Put `ped` in the game's own handcuffs, or take them off.
    fn cuff(&mut self, ped: u128, on: bool);
}

/// What the frame read of the local player: their ped, the vehicle they drive, and whether they
/// are dead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Here {
    pub(super) ped: Option<u128>,
    pub(super) driven: Option<u128>,
    pub(super) dead: bool,
}

/// The condition the server told, and what this game applied of it.
#[derive(Debug, Default)]
pub(crate) struct Kept {
    /// The bits the server last told.
    wanted: u8,
    /// Told since the last check: applied at once.
    changed: bool,
    /// The ped this game last applied to, and the bits it applied.
    applied: Option<(u128, u8)>,
    /// The vehicle this game froze: let go once it is no longer wanted, never left frozen.
    frozen_vehicle: Option<u128>,
    /// The ped this game put in cuffs: they come off it once they are no longer wanted.
    cuffed_ped: Option<u128>,
    last_check: Option<Instant>,
}

impl Kept {
    /// The server said the condition is `flags` (unknown bits dropped).
    pub(super) fn told(&mut self, flags: u8) {
        self.wanted = flags & KNOWN;
        self.changed = true;
    }

    /// Whether a condition is on the player, or a vehicle is frozen.
    pub(super) fn holds(&self) -> bool {
        self.wanted != 0
            || self.applied.is_some_and(|(_, bits)| bits != 0)
            || self.frozen_vehicle.is_some()
            || self.cuffed_ped.is_some()
    }

    /// Whether the server said resources keep the player cuffed.
    pub(super) fn cuffs(&self) -> bool {
        self.wanted & CUFFED != 0
    }

    /// At `now`, with `here` read this frame: every [`CHECK_EVERY`], when told, and at once on a
    /// new ped, the condition applied.
    pub(super) fn frame(&mut self, body: &mut impl Body, here: Here, now: Instant) {
        let new_ped = here.ped.is_some() && here.ped != self.applied.map(|(ped, _)| ped);
        let due = self.changed
            || new_ped
            || self
                .last_check
                .is_none_or(|last| now.saturating_duration_since(last) >= CHECK_EVERY);
        if !due {
            return;
        }
        self.last_check = Some(now);
        self.changed = false;
        if let Some(ped) = here.ped {
            self.handcuffs(body, ped, here.dead);
            self.person(body, ped);
        }
        self.vehicle(body, here.driven);
    }

    /// The bits wanted on `ped`, again; a bit this game applied to the same ped and is no longer
    /// wanted is undone. A ped this game never applied to is left as it is for a bit not wanted
    /// (the framework holds its own peds still while it moves them).
    fn person(&mut self, body: &mut impl Body, ped: u128) {
        let before = match self.applied {
            Some((applied, bits)) if applied == ped => bits,
            _ => 0,
        };
        let wanted = self.wanted;
        let undo = |bit: u8| wanted & bit == 0 && before & bit != 0;
        if wanted & INVINCIBLE != 0 || undo(INVINCIBLE) {
            body.invincible(ped, wanted & INVINCIBLE != 0);
        }
        if wanted & FROZEN != 0 || undo(FROZEN) {
            body.freeze(ped, wanted & FROZEN != 0);
        }
        self.applied = Some((ped, wanted));
    }

    /// The cuffs on `ped` while they are wanted: put on a new ped at once (a dead one once it is
    /// up), and again when the game says they came off. When they are no longer wanted they come
    /// off once, and only the ped this game cuffed.
    fn handcuffs(&mut self, body: &mut impl Body, ped: u128, dead: bool) {
        if !self.cuffs() {
            if self.cuffed_ped.take() == Some(ped) {
                body.cuff(ped, false);
            }
            return;
        }
        if dead {
            return;
        }
        let again = self.cuffed_ped != Some(ped) || body.cuffed(ped) == Some(false);
        if again {
            body.cuff(ped, true);
            self.cuffed_ped = Some(ped);
        }
    }

    /// The vehicle `driven` frozen while the player is; the one frozen before let go when it is
    /// another, the player left the driver's seat or is let go.
    fn vehicle(&mut self, body: &mut impl Body, driven: Option<u128>) {
        let wanted = driven.filter(|_| self.wanted & FROZEN != 0);
        if let Some(before) = self.frozen_vehicle.filter(|before| Some(*before) != wanted) {
            body.freeze(before, false);
        }
        if let Some(vehicle) = wanted {
            body.freeze(vehicle, true);
        }
        self.frozen_vehicle = wanted;
    }
}
