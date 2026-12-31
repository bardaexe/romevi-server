// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The roster: seats taken, placed in the world, taken back and freed.
use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::departures::Took;
use crate::world::respawns::{Fallen, Place};
use crate::world::roster::{GRACE, Handover};
use romevi_session::entity::player_flag;
use romevi_session::order::{Condition, Order};
use romevi_session::{FREE_ROAM_WITHIN, Motion, PlayerId};
use std::time::{Duration, Instant};

/// A full turn, in degrees: headings given to resources are at least 0 and less than this.
const FULL_TURN: f32 = 360.0;

impl<L> World<L> {
    /// A fresh connection number. Numbers wrap but skip 0, which means "no connection".
    pub(crate) fn connect(&mut self) -> u64 {
        let number = self.next_connection;
        self.next_connection = self.next_connection.wrapping_add(1).max(1);
        number
    }

    /// The player's last accepted transform.
    pub(crate) fn pose(&self, id: PlayerId) -> Option<romevi_session::Transform> {
        self.players.get(&id)?.motion?.transform
    }

    /// Which way player `id` faces, in degrees ([`compass`]), and their velocity in metres a
    /// second (their vehicle's while they ride one), by their last accepted pose. None before
    /// they have one.
    pub(crate) fn heading_and_velocity(&self, id: PlayerId) -> Option<(f32, [f32; 3])> {
        let pose = self.pose(id)?;
        let velocity = pose
            .ride()
            .map_or(pose.action().velocity, |ride| ride.velocity);
        Some((compass(pose.heading()), velocity))
    }

    /// How long player `id`'s game has held its seat at `now`, since it joined: a seat taken
    /// back after a dropped connection keeps its time. None when no connection holds it.
    pub(crate) fn time_online(&self, id: PlayerId, now: Instant) -> Option<Duration> {
        let seat = self.seats.get(&id).filter(|seat| seat.left.is_none())?;
        Some(now.saturating_duration_since(seat.joined))
    }

    /// A resource took `id` out of the world until their game confirms a spawn again: their
    /// motion is gone and the movement check starts over, and their next report of the weapon in
    /// hand is a new starting point. The seat keeps their model.
    pub(crate) fn despawned(&mut self, id: PlayerId) {
        if let Some(seat) = self.seats.get_mut(&id) {
            seat.spawned = false;
            seat.held = None;
            seat.fallen.handled();
            seat.motion.restart();
        }
        if let Some(player) = self.players.get_mut(&id) {
            player.motion = None;
        }
        self.file_player(id);
        self.pose_changed();
    }

    /// Where a spawn ordered for `id` at `now` puts them instead of its own place: back to where they were
    /// when their game lost the connection, once ([`crate::world::roster::Seat::put_back`]).
    pub(crate) fn put_back(&mut self, id: PlayerId, now: Instant) -> Option<Place> {
        self.seats.get_mut(&id)?.put_back(now)
    }

    /// A confirmed spawn puts `id` at `spawn` if they are out of the world: their first pose,
    /// in the model of their last accepted sample, so the other games make them in it at once.
    /// One already in the world stays where they are. False when the movement check refuses the
    /// place or the seat is gone.
    pub(crate) fn placed(
        &mut self,
        id: PlayerId,
        spawn: romevi_session::Transform,
        now: Instant,
    ) -> bool {
        let Some(seat) = self.seats.get_mut(&id) else {
            return false;
        };
        // Their game gives the body of this spawn the server's money again.
        seat.money.again(now);
        if seat.spawned {
            return true;
        }
        let authorized = if std::mem::take(&mut seat.resumed) {
            seat.motion.authorize_return(spawn, now)
        } else {
            seat.motion.authorize_teleport(spawn, now)
        };
        if !authorized {
            return false;
        }
        seat.spawned = true;
        seat.standing.respawn();
        // A death from now on is a new one, with a wait of its own.
        seat.fallen = Fallen::Up;
        let place = Place {
            position: spawn.position(),
            heading: spawn.heading(),
        };
        // Where they were is no place a resource gave them, and may be in mid-air.
        if seat.returned.take().map(|back| back.position) != Some(place.position) {
            seat.trail.placed(place, now);
        }
        seat.returns = None;
        let first = spawn.with_model(seat.model);
        if let Some(player) = self.players.get_mut(&id) {
            player.motion = Some(Motion {
                sequence: 0,
                transform: Some(first),
            });
        }
        self.file_player(id);
        self.pose_changed();
        true
    }

    /// A resource makes player `id` invincible or frozen (`flag`, a
    /// [`player_flag`] bit), or not: one value per player, the last call wins. Their game alone is
    /// ordered, and only when the value changed. Refused for a player not seated. The cuff bit is
    /// not this one's: the resources' asks decide it (`set_player_cuffed`).
    pub(crate) fn set_player_condition(
        &mut self,
        id: PlayerId,
        flag: u8,
        on: bool,
    ) -> Result<Decisions, &'static str> {
        let mut decisions = Decisions::default();
        // A seat in its grace keeps it too: the game hears it when its push stream opens again.
        let seat = self.seats.get_mut(&id).ok_or("no such player")?;
        let flag = flag & (player_flag::INVINCIBLE | player_flag::FROZEN);
        let flags = if on {
            seat.condition | flag
        } else {
            seat.condition & !flag
        } & player_flag::KNOWN;
        if flags != seat.condition {
            seat.condition = flags;
            decisions.order([id], &Order::Condition(Condition { flags }));
        }
        Ok(decisions)
    }

    /// Player `id`'s condition bits; 0 for a player not here.
    pub(crate) fn player_condition(&self, id: PlayerId) -> u8 {
        self.seats.get(&id).map_or(0, |seat| seat.condition)
    }

    /// Whether player `id` is invincible: nothing in the world hurts them.
    pub(crate) fn player_invincible(&self, id: PlayerId) -> bool {
        self.player_condition(id) & player_flag::INVINCIBLE != 0
    }

    /// What player `id`'s game is told when its push stream opens: their condition, when a
    /// resource set any (a new session starts with none).
    pub(crate) fn condition_order(&self, id: PlayerId) -> Option<Order> {
        let flags = self.player_condition(id);
        (flags != 0).then_some(Order::Condition(Condition { flags }))
    }

    /// Free `id`'s seat: the seat, its routing bucket, the game-system rules resources set for
    /// them, its spectating and its place on the roster.
    pub(crate) fn remove(&mut self, id: PlayerId) {
        self.seats.remove(&id);
        self.spectators.forget(id);
        self.findings.forget(id);
        self.budgets.forget(id);
        self.fight_rules.forget(id);
        self.fastenings.left(id.get());
        self.entities.routing.forget(id);
        self.player_grid.file(id, None);
        self.sight.marks_mut().left(id);
        self.system_rules
            .forget(crate::world::features::rules::Scope::Player(id));
        self.item_rules.forget(id);
        if self.players.remove(&id).is_some() {
            let said = self.departures.unheard.get(&id).copied();
            self.departures.counted.count(said);
            self.roster_changed();
        }
    }

    /// Free every seat whose connection ended at least [`GRACE`] before `now`.
    pub(crate) fn expire(&mut self, now: Instant) {
        let over: Vec<PlayerId> = self
            .seats
            .iter()
            .filter(|(_, seat)| {
                seat.left
                    .is_some_and(|left| now.saturating_duration_since(left) >= GRACE)
            })
            .map(|(id, _)| *id)
            .collect();
        for id in over {
            info!(
                "player",
                "{} (player {}) did not come back: the seat is free",
                self.name(id),
                id.get()
            );
            self.remove(id);
        }
    }

    /// Whether the seats are to be walked for expiry at `now`: a seat may be due to be freed.
    pub(crate) fn expiry_due(&self, now: Instant) -> bool {
        self.next_expiry.is_none_or(|next| now >= next)
    }

    /// After every seat was walked for expiry at `now`: the earliest time one can be due next.
    /// A seat left is freed [`GRACE`] after it was left; a game not yet in free roam is let go
    /// [`FREE_ROAM_WITHIN`] after the seat began to wait. Both count from a time set under the
    /// world's lock, so one set after this walk counts from `now` or later: no walk is needed
    /// before the earliest of the seats' times and `now` plus the shorter of the two.
    pub(crate) fn plan_expiry(&mut self, now: Instant) {
        let latest = now + GRACE.min(FREE_ROAM_WITHIN);
        let due = self.seats.values().flat_map(|seat| {
            let grace = seat.left.map(|left| left + GRACE);
            let free_roam = seat
                .loaded
                .is_none()
                .then(|| seat.waiting + FREE_ROAM_WITHIN);
            [grace, free_roam]
        });
        self.next_expiry = Some(due.flatten().fold(latest, Instant::min));
        #[cfg(test)]
        {
            self.expiry_walks += 1;
        }
    }

    /// The roster side of a `RESUME`: the player's old motion no longer counts, who holds the
    /// seat changed, and the game, which starts outside the world again, is no spectator.
    pub(crate) fn retake(&mut self, handover: &Handover) {
        self.spectators.forget(handover.id);
        if let Some(player) = self.players.get_mut(&handover.id) {
            player.motion = None;
        }
        self.file_player(handover.id);
        self.roster_changed();
        info!(
            "player",
            "{} came back{}",
            self.who(handover.id),
            handover
                .away
                .map_or_else(String::new, |away| format!(" after {}", Took(away)))
        );
    }

    /// The player's name, for the log.
    pub(crate) fn name(&self, id: PlayerId) -> String {
        self.players
            .get(&id)
            .map_or_else(|| format!("player {}", id.get()), |p| p.name.clone())
    }
}

/// A pose's heading (radians, within a turn either way) in degrees, at least 0 and less than
/// [`FULL_TURN`].
fn compass(radians: f32) -> f32 {
    let degrees = radians.to_degrees().rem_euclid(FULL_TURN);
    // A heading a hair below 0 rounds up to a whole turn.
    if degrees >= FULL_TURN { 0.0 } else { degrees }
}

#[cfg(test)]
impl<L> World<L> {
    /// Move every departure `by` into the past, so tests need not wait out the grace time. The
    /// next expiry is walked for at once.
    pub(crate) fn rewind_departures(&mut self, by: std::time::Duration) {
        for seat in self.seats.values_mut() {
            if let Some(earlier) = seat.left.and_then(|left| left.checked_sub(by)) {
                seat.left = Some(earlier);
            }
        }
        self.next_expiry = None;
    }

    /// Move every seat's wait for free roam `by` into the past, so tests need not wait it out.
    /// The next expiry is walked for at once.
    pub(crate) fn rewind_waits(&mut self, by: std::time::Duration) {
        for seat in self.seats.values_mut() {
            seat.waiting -= by;
        }
        self.next_expiry = None;
    }
}
