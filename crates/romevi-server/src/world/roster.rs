// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The world side of a seat ([`Seat`]), who is asking ([`Requester`]) and what the world asks of
//! the connection that holds a seat ([`Sight`]).
use crate::world::ammo::Pouch;
use crate::world::fights::Standing;
use crate::world::fights::held::Held;
use crate::world::motion::{IdlePose, MotionCheck};
use crate::world::respawns::{Fallen, Place, Trail};
use crate::world::sight::{Reason, Subject};
use romevi_session::{
    PlayerId,
    entity::{EntityId, PedSupport},
};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

/// How long a seat whose connection ended stays, for its game to take it back (`RESUME`). It is
/// the game's own reconnect window: the game never gives up while its seat is kept, and never
/// comes back to find it already freed.
pub(crate) const GRACE: Duration = romevi_session::RECONNECT_WINDOW;

/// How long after a game took its seat back a spawn puts the player where they were. A resource spawns
/// a player as they join; a spawn ordered later (a character chosen first) means its own place.
pub(crate) const RETURNS_FOR: Duration = Duration::from_secs(30);

/// Who is asking (a datagram, a packet, a files request), without owning the seat.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Requester {
    pub(crate) id: PlayerId,
    /// The number of the connection the request came on.
    pub(crate) connection: u64,
}

/// What the world asks of the server's side of a seat (`crate::app::lobby::SeatLink`, which
/// holds the player's viewer under its own lock): what the player's game has in view.
pub(crate) trait Sight {
    /// The game has player `id` in view.
    fn shows(&self, id: PlayerId) -> bool;
    /// The game has entity `id` in range.
    fn in_range(&self, id: EntityId) -> bool;
    /// The game had `subject` at `now` or within `within` before: in view, or dropped from it
    /// that lately (`crate::world::sight`).
    fn saw(&self, subject: Subject, now: Instant, within: Duration) -> bool;
    /// Sight's last verdict of `subject` for this game, if it was judged.
    fn reason(&self, subject: Subject) -> Option<Reason>;
}

/// A seat whose server side sees nothing: the world's own tests. It has seen every target, so
/// a hit is never refused as unseen there.
#[cfg(test)]
impl Sight for () {
    fn shows(&self, _: PlayerId) -> bool {
        false
    }

    fn in_range(&self, _: EntityId) -> bool {
        false
    }

    fn saw(&self, _: Subject, _: Instant, _: Duration) -> bool {
        true
    }

    fn reason(&self, _: Subject) -> Option<Reason> {
        None
    }
}

/// One seat as the world keeps it, beside the [`romevi_session::Player`] every game sees. `link`
/// is the server's side of it (the connection's own state), which the world does not look into
/// but through [`Sight`].
pub(crate) struct Seat<L> {
    /// A resource spawned the player and the game confirmed it.
    pub(crate) spawned: bool,
    /// The number of the connection holding the seat; 0 while none does.
    pub(crate) connection: u64,
    /// When the holding connection ended: the seat is kept for [`GRACE`] from then.
    pub(crate) left: Option<Instant>,
    /// The world epoch the game last reported in free roam.
    pub(crate) loaded: Option<u64>,
    /// Since when the server waits for the game to reach free roam.
    pub(crate) waiting: Instant,
    /// When the game took the seat (`JOIN`); kept when it takes the seat back (`RESUME`).
    pub(crate) joined: Instant,
    /// What judges the motion the game reports.
    pub(crate) motion: MotionCheck,
    /// What the others are shown of the player while they stand still.
    pub(crate) idle: IdlePose,
    /// The model of the player's last accepted sample (0 before any): the first pose of a
    /// spawn shows them in it.
    pub(crate) model: u64,
    /// Health as the server keeps it.
    pub(crate) standing: Standing,
    /// The wait of a dead player for the default respawn (`crate::world::respawns`).
    pub(crate) fallen: Fallen,
    /// Where they lately stood safely on foot, to come back to.
    pub(crate) trail: Trail,
    /// Their last accepted place, for one who has no pose any more (their game reconnected).
    pub(crate) died_at: Option<Place>,
    /// Where they were when their game lost its connection, alive and in the world: their first
    /// spawn after that puts them there ([`Seat::put_back`]).
    pub(crate) returns: Option<Place>,
    /// Where [`Seat::put_back`] said, until a spawn is confirmed.
    pub(crate) returned: Option<Place>,
    /// The game took the seat back and was not spawned since.
    pub(crate) resumed: bool,
    /// Whether resources made the player invincible or frozen
    /// (`romevi_session::entity::player_flag` bits): kept with the seat, through spawns and a
    /// `RESUME`.
    pub(crate) condition: u8,
    /// The resources that keep the player cuffed (`crate::world::rules::cuffs`): the
    /// condition's cuff bit is on while any does. Kept with the seat like `condition`.
    pub(crate) cuffed_by: BTreeSet<String>,
    /// The shared thing (a player's id or an entity's) their game last said they aim at, as the
    /// server took it (`crate::world::fights::aim`).
    pub(crate) aim: Option<u64>,
    /// The weapon in their hand as their game reported it since their spawn, and what the
    /// resources were told of it (`crate::world::fights::held`); none before the first report.
    pub(crate) held: Option<Held>,
    /// The player's ammunition.
    pub(crate) pouch: Pouch,
    /// What their game was told of their money.
    pub(crate) money: crate::world::money::Written,
    /// When a sync of this seat was last read.
    pub(crate) heard: Option<Instant>,
    /// The profile a sign-in ticket proved.
    pub(crate) profile: Option<u64>,
    /// That profile's portal account.
    pub(crate) account: Option<String>,
    /// What the game said it can do with shared peds (`ped.support`), none before it
    /// did; it says it again each session, so a seat taken back starts without it.
    pub(crate) ped_support: Option<PedSupport>,
    /// Whether the game said it can read and fit everything on a vehicle (`vehicle.parts.support`), this
    /// session.
    pub(crate) fits_parts: bool,
    /// The server's side of the seat.
    pub(crate) link: L,
}

impl<L> Seat<L> {
    /// A seat just taken by `JOIN`, held by `connection`.
    pub(crate) fn new(link: L, connection: u64, now: Instant) -> Self {
        Self {
            spawned: false,
            connection,
            left: None,
            loaded: None,
            waiting: now,
            joined: now,
            motion: MotionCheck::default(),
            idle: IdlePose::default(),
            model: 0,
            standing: Standing::default(),
            fallen: Fallen::default(),
            trail: Trail::default(),
            died_at: None,
            returns: None,
            returned: None,
            resumed: false,
            condition: 0,
            cuffed_by: Default::default(),
            aim: None,
            held: None,
            pouch: Pouch::default(),
            money: Default::default(),
            heard: None,
            profile: None,
            account: None,
            ped_support: None,
            fits_parts: false,
            link,
        }
    }

    /// How long this game has been loading at `now`, since it joined; none once it was in the
    /// server's world, and for a seat taken back.
    pub(crate) fn loading(&self, now: Instant) -> Option<Duration> {
        (self.loaded.is_none() && self.waiting == self.joined)
            .then(|| now.saturating_duration_since(self.joined))
    }

    /// Where a spawn ordered at `now` puts the player instead of its own place, once: back to where
    /// they were when the connection was lost, for [`RETURNS_FOR`] after their game took the seat back.
    pub(crate) fn put_back(&mut self, now: Instant) -> Option<Place> {
        let lately = now.saturating_duration_since(self.waiting) < RETURNS_FOR;
        self.returned = self.returns.take().filter(|_| lately);
        self.returned
    }

    /// The seat starts over on `connection` with a new `link`, as at `JOIN` save for what stays
    /// with the player (profile, account, health and a dead
    /// one's wait, condition and who cuffed them, model, the weapon in hand, when they joined). The
    /// connection that held it until now (0 for none) comes back.
    pub(crate) fn restart(&mut self, link: L, connection: u64, now: Instant) -> u64 {
        let mut fresh = Seat::new(link, connection, now);
        fresh.profile = self.profile;
        fresh.joined = self.joined;
        fresh.model = self.model;
        fresh.account = self.account.take();
        fresh.fallen = self.fallen.reconnected();
        // Lost again before they were spawned: they still come back to where they were first.
        fresh.returns = if self.spawned && !self.standing.dead() {
            self.trail.stood()
        } else {
            self.returns
        };
        fresh.resumed = true;
        fresh.standing = std::mem::take(&mut self.standing);
        fresh.trail = std::mem::take(&mut self.trail);
        fresh.died_at = self.died_at;
        fresh.condition = self.condition;
        fresh.cuffed_by = std::mem::take(&mut self.cuffed_by);
        fresh.held = self.held;
        fresh.pouch = std::mem::take(&mut self.pouch);
        // The checker keeps what it learned of the player, only starting its watch again.
        fresh.motion = std::mem::take(&mut self.motion);
        fresh.motion.restart();
        // The old link goes with the old seat: a view still being made for the old connection
        // is made with its viewer, not with this one.
        let old = std::mem::replace(self, fresh);
        old.connection
    }

    /// `requester` holds this seat, and its connection has not ended.
    pub(crate) fn held_by(&self, requester: &Requester) -> bool {
        self.connection == requester.connection && self.left.is_none()
    }
}

/// A seat changing hands at `RESUME`: whose, and the connection numbers it goes from and to.
pub(crate) struct Handover {
    pub(crate) id: PlayerId,
    pub(crate) from: u64,
    pub(crate) to: u64,
    /// How long no connection held it; none when one still did.
    pub(crate) away: Option<Duration>,
}
