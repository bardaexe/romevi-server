// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Everyone on the server: the roster, the seats behind it and the shared world ([`Lobby`]).
use crate::{
    datagrams,
    fights::Standing,
    world::{entities, motion::MotionCheck, views},
};
use romevi_session::{Motion, Player, PlayerId};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// How long a seat whose connection ended stays, for its game to take it back (`RESUME`). It is
/// the game's own reconnect window: the game never gives up while its seat is kept, and never
/// comes back to find it already freed.
pub(crate) const GRACE: Duration = romevi_session::RECONNECT_WINDOW;

/// The server's own record of one seat, kept beside the [`Player`] every game sees.
pub(crate) struct Seat {
    /// The sequence and spacing of this seat's syncs (datagrams).
    pub(crate) datagram: datagrams::Peer,
    /// A resource spawned the player and the game confirmed it.
    pub(crate) spawned: bool,
    /// The launcher lease the game joined with.
    pub(crate) launcher: Option<String>,
    /// The number of the connection holding the seat; 0 while none does.
    pub(crate) connection: u64,
    /// When the holding connection ended: the seat is kept for [`GRACE`] from then.
    pub(crate) left: Option<Instant>,
    /// The world epoch the game last reported in free roam.
    pub(crate) loaded: Option<u64>,
    /// Since when the server waits for the game to reach free roam.
    pub(crate) waiting: Instant,
    /// What judges the motion the game reports.
    pub(crate) motion: MotionCheck,
    /// The model of the player's last accepted sample (0 before any): the first pose of a
    /// spawn shows them in it.
    pub(crate) model: u64,
    /// What this player is sent of the others: its own lock, so views are made side by side.
    pub(crate) viewer: Arc<Mutex<views::Viewer>>,
    /// Health as the server keeps it.
    pub(crate) standing: Standing,
    /// When a sync of this seat was last read.
    pub(crate) heard: Option<Instant>,
    /// The profile a sign-in ticket proved.
    pub(crate) profile: Option<u64>,
    /// That profile's portal account.
    pub(crate) account: Option<String>,
    /// The token that takes the seat back (`RESUME`). Compared in constant time, never logged.
    pub(crate) token: String,
}

impl Seat {
    /// A seat just taken by `JOIN`, held by `connection`.
    pub(crate) fn new(
        token: String,
        connection: u64,
        launcher: Option<String>,
        now: Instant,
    ) -> Self {
        Self {
            datagram: Default::default(),
            spawned: false,
            launcher,
            connection,
            left: None,
            loaded: None,
            waiting: now,
            motion: MotionCheck::default(),
            model: 0,
            viewer: Arc::default(),
            standing: Standing::default(),
            heard: None,
            profile: None,
            account: None,
            token,
        }
    }

    /// The seat starts over on `connection` with `token`, as at `JOIN` save for what stays with
    /// the player (lease, profile, account, health, model). The connection that held it until
    /// now (0 for none) comes back.
    pub(crate) fn restart(&mut self, token: String, connection: u64, now: Instant) -> u64 {
        let mut fresh = Seat::new(token, connection, self.launcher.take(), now);
        fresh.profile = self.profile;
        fresh.model = self.model;
        fresh.account = self.account.take();
        fresh.standing = std::mem::take(&mut self.standing);
        // The checker keeps what it learned of the player, only starting its watch again.
        fresh.motion = std::mem::take(&mut self.motion);
        fresh.motion.restart();
        // The old viewer goes with the old seat: a view still being made for the old
        // connection is made with it, not with this one.
        let old = std::mem::replace(self, fresh);
        old.connection
    }
}

/// A seat changing hands at `RESUME`: whose, and the connection numbers it goes from and to.
pub(crate) struct Handover {
    pub(crate) id: PlayerId,
    pub(crate) from: u64,
    pub(crate) to: u64,
}

/// Everyone on the server: the roster every game sees, the seats behind it, and the shared world.
pub(crate) struct Lobby {
    /// Every seated player, connected or in grace, by id (which is join order).
    pub(crate) players: BTreeMap<PlayerId, Player>,
    /// The seats, with the same keys as `players`.
    pub(crate) seats: BTreeMap<PlayerId, Seat>,
    /// The world the games must report (`LOADED`); this module never changes it.
    pub(crate) world_epoch: u64,
    /// The shared entities and the routing buckets.
    pub(crate) entities: entities::Registry,
    /// The id the next player gets; ids are never reused.
    pub(crate) next_player: u64,
    /// The number the next holding connection gets (never 0).
    pub(crate) next_connection: u64,
    /// Goes up at every change to the roster or to who holds a seat: sent in `STATE` and in
    /// every view's header.
    pub(crate) revision: u64,
}

impl Lobby {
    pub(crate) fn new() -> Self {
        Self {
            players: BTreeMap::new(),
            seats: BTreeMap::new(),
            world_epoch: 0,
            entities: entities::Registry::default(),
            next_player: 1,
            next_connection: 1,
            revision: 0,
        }
    }

    /// A fresh connection number. Numbers wrap but skip 0, which means "no connection".
    pub(crate) fn connect(&mut self) -> u64 {
        let number = self.next_connection;
        self.next_connection = self.next_connection.wrapping_add(1).max(1);
        number
    }
}

impl Lobby {
    /// The player's last accepted transform.
    pub(crate) fn pose(&self, id: PlayerId) -> Option<romevi_session::Transform> {
        self.players.get(&id)?.motion?.transform
    }

    /// A resource took `id` out of the world until their game confirms a spawn again: their
    /// motion is gone and the movement check starts over. The seat keeps their model.
    pub(crate) fn despawned(&mut self, id: PlayerId) {
        if let Some(seat) = self.seats.get_mut(&id) {
            seat.spawned = false;
            seat.motion.restart();
        }
        if let Some(player) = self.players.get_mut(&id) {
            player.motion = None;
        }
    }

    /// A confirmed spawn puts `id` at `spawn` if they are out of the world: their first pose,
    /// in the model of their last accepted sample, so the other games make them in it at once.
    /// One already in the world stays where they are. False when the movement check refuses the
    /// place or the seat is gone.
    pub(crate) fn placed(&mut self, id: PlayerId, spawn: romevi_session::Transform) -> bool {
        let Some(seat) = self.seats.get_mut(&id) else {
            return false;
        };
        if seat.spawned {
            return true;
        }
        if !seat.motion.authorize_teleport(spawn, Instant::now()) {
            return false;
        }
        seat.spawned = true;
        seat.standing.respawn();
        let first = spawn.with_model(seat.model);
        if let Some(player) = self.players.get_mut(&id) {
            player.motion = Some(Motion {
                sequence: 0,
                transform: Some(first),
            });
        }
        true
    }

    /// Free `id`'s seat: the seat, its routing bucket and its place on the roster.
    pub(crate) fn remove(&mut self, id: PlayerId) {
        self.seats.remove(&id);
        self.entities.routing.forget(id);
        if self.players.remove(&id).is_some() {
            self.revision += 1;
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

    /// The roster side of a `RESUME`: the player's old motion no longer counts, and who holds
    /// the seat changed.
    pub(crate) fn retake(&mut self, handover: &Handover) {
        if let Some(player) = self.players.get_mut(&handover.id) {
            player.motion = None;
        }
        self.revision += 1;
        info!(
            "player",
            "player {} ({}) is back, on connection {}",
            handover.id.get(),
            self.name(handover.id),
            handover.to
        );
    }

    /// The player's name, for the log.
    pub(crate) fn name(&self, id: PlayerId) -> String {
        self.players
            .get(&id)
            .map_or_else(|| format!("player {}", id.get()), |p| p.name.clone())
    }
}

#[cfg(test)]
impl Lobby {
    /// Move every departure `by` into the past, so tests need not wait out the grace time.
    pub(crate) fn rewind_departures(&mut self, by: Duration) {
        for seat in self.seats.values_mut() {
            if let Some(earlier) = seat.left.and_then(|left| left.checked_sub(by)) {
                seat.left = Some(earlier);
            }
        }
    }
}
