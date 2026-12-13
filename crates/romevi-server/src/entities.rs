//! The registry of shared entities: what exists besides players, which player's game simulates
//! each, who sits where, and when one leaves the world. Phase 2 fills it with vehicles.
//!
//! Rules (`docs/design/SERVER-AUTHORITY.md`, section 3.3):
//!
//! - **Ids** are the server's ([`EntityId`], from [`ENTITY_BASE`]), never reused while it runs.
//! - **One simulating game an entity.** Whoever has the driver's seat simulates it. After the
//!   driver leaves, their game keeps it until they are farther than [`HANDOVER_DISTANCE`] or
//!   gone; then the nearest player within [`SIMULATE_RADIUS`] takes it, or nobody and it rests
//!   where it is. A player whose game is silent for [`SILENT`] loses what it simulated.
//! - **Generations.** Each hand-over, and each change a resource makes to its state, raises the
//!   generation; a report carrying an older one is dropped.
//! - **Wrecks.** A vehicle's health and wreck are its simulating game's word, from its reports
//!   and its explosion claims (phase 3); a wreck stays one (only a resource's change undoes it).
//! - **Seats** are the server's decisions ([`Registry::sit`], [`Registry::leave`]). A seat is
//!   given up when its player's game shows them out of every vehicle for [`UNSEATED`], once
//!   [`SEAT_GRACE`] after it was given has passed, or when the player leaves the world.
//! - **Leaving the world.** An entity nobody sits in, with no player within [`RELEVANT_RADIUS`],
//!   is abandoned; after the owner's `vehicle_abandon_seconds` it leaves the world, unless a
//!   resource keeps it ([`Orphan::Keep`]). Saving across restarts is the resources' business.
//!
//! Interest uses a grid of [`CELL`]-metre squares, so finding what is near a player does not
//! walk every entity.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, Instant};

use romevi_session::entity::{
    Body, ENTITY_BASE, EntityId, Kind, PackedBody, PackedEntity, Report, status,
};
use romevi_session::{DRIVER, MAX_SEAT, PlayerId};

/// The most shared entities a server keeps.
pub(crate) const MAX_ENTITIES: usize = 4096;
/// The most vehicles one player's game brought into the world that are in it at once.
pub(crate) const MAX_PROPOSED: usize = 4;
/// An entity nobody simulates is taken by the nearest player this near.
pub(crate) const SIMULATE_RADIUS: f32 = 150.0;
/// A simulating player who does not drive it gives it up when farther than this.
pub(crate) const HANDOVER_DISTANCE: f32 = 200.0;
/// No player this near, and nobody in it: the entity is abandoned.
pub(crate) const RELEVANT_RADIUS: f32 = 300.0;
/// A player whose game sent nothing for this long loses what it simulated and its seat.
pub(crate) const SILENT: Duration = Duration::from_secs(2);
/// A seat is asked for, and a vehicle proposed, from within this of it.
pub(crate) const SEAT_REACH: f32 = 10.0;
/// After a seat is given, its player has this long to get in.
pub(crate) const SEAT_GRACE: Duration = Duration::from_secs(5);
/// A seated player whose game shows them in no vehicle this long has left it.
pub(crate) const UNSEATED: Duration = Duration::from_secs(1);
/// How long an abandoned vehicle stays, unless the owner sets `vehicle_abandon_seconds`.
pub(crate) const DEFAULT_ABANDON: Duration = Duration::from_secs(600);
/// How often the registry hands entities over and lets abandoned ones go.
pub(crate) const MAINTAIN_EVERY: Duration = Duration::from_millis(100);
/// The side of a grid cell, in metres.
pub(crate) const CELL: f32 = 128.0;

/// What becomes of an entity nobody uses (FiveM's `SetEntityOrphanMode` numbers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Orphan {
    /// It leaves the world once abandoned (the default).
    WhenAbandoned = 0,
    /// As `WhenAbandoned`, and also when the player who brought it in leaves the server.
    WithOwner = 1,
    /// It stays until a resource deletes it.
    Keep = 2,
}

impl Orphan {
    pub(crate) const fn from_code(code: i64) -> Option<Self> {
        match code {
            0 => Some(Self::WhenAbandoned),
            1 => Some(Self::WithOwner),
            2 => Some(Self::Keep),
            _ => None,
        }
    }
}

/// Who brought an entity into the world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    Resource(String),
    /// A player's game proposed it (a car taken from traffic) and the server accepted.
    Player(PlayerId),
}

/// Why the server said no, as the code games and resources are told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// No such entity.
    Unknown = 1,
    /// Someone else has the seat.
    Taken = 2,
    /// Its doors are locked.
    Locked = 3,
    /// A resource refused (`CancelEvent`).
    Resource = 4,
    /// Too many entities, on the server or brought in by this player.
    Limit = 5,
    /// The player is not in the world.
    Absent = 6,
    /// The player is not near it.
    TooFar = 7,
    /// No such seat, or not the driver's seat for a proposal.
    Seat = 8,
    /// The resources could not be asked in time.
    Busy = 9,
    /// The state given is not one (an unknown model, a number that is not finite).
    State = 10,
}

/// Why an entity left the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Removal {
    /// A resource deleted it.
    Deleted,
    /// Nobody used it or came near for the owner's time.
    Abandoned,
    /// The player who brought it in left (`Orphan::WithOwner`).
    OwnerLeft,
}

impl Removal {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Deleted => "deleted",
            Self::Abandoned => "abandoned",
            Self::OwnerLeft => "owner-left",
        }
    }
}

pub(crate) struct Entity {
    pub id: EntityId,
    pub kind: Kind,
    pub model: u64,
    pub origin: Origin,
    pub simulator: Option<PlayerId>,
    pub generation: u32,
    pub body: PackedBody,
    pub seats: BTreeMap<i8, PlayerId>,
    pub locked: bool,
    pub orphan: Orphan,
    /// The number of the sync its simulator last reported it in.
    reported: Option<u32>,
    /// Since when nobody sat in it or came near.
    idle_since: Option<Instant>,
    cell: (i32, i32),
}

impl Entity {
    pub(crate) fn position(&self) -> [f32; 3] {
        self.body.position()
    }

    pub(crate) fn driver(&self) -> Option<PlayerId> {
        self.seats.get(&DRIVER).copied()
    }

    /// The player who brought it in, if one did.
    pub(crate) fn owner(&self) -> Option<PlayerId> {
        match self.origin {
            Origin::Player(player) => Some(player),
            Origin::Resource(_) => None,
        }
    }

    /// The whole entity, as a view carries it.
    pub(crate) fn packed(&self) -> PackedEntity {
        PackedEntity {
            kind: self.kind.code(),
            model: self.model,
            body: self.body,
            simulator: self.simulator.map_or(0, PlayerId::get),
            generation: self.generation,
            seats: self
                .seats
                .iter()
                .map(|(seat, player)| (*seat, player.get()))
                .collect(),
        }
    }

    /// Give it to `simulator` (or nobody): a new generation, whose reports alone count.
    fn hand_to(&mut self, simulator: Option<PlayerId>) -> Option<Happening> {
        if self.simulator == simulator {
            return None;
        }
        let from = self.simulator;
        self.simulator = simulator;
        self.generation = self.generation.wrapping_add(1).max(1);
        self.reported = None;
        Some(Happening::Simulator {
            entity: self.id,
            from,
            to: simulator,
            generation: self.generation,
        })
    }
}

/// What the registry did on its own, for the games and the resources to be told.
#[derive(Debug, PartialEq)]
pub(crate) enum Happening {
    Simulator {
        entity: EntityId,
        from: Option<PlayerId>,
        to: Option<PlayerId>,
        generation: u32,
    },
    /// A seat was given up for its player (gone, or out of the vehicle).
    Left {
        player: PlayerId,
        entity: EntityId,
        seat: i8,
    },
    Removed {
        entity: EntityId,
        reason: Removal,
    },
    /// A vehicle was wrecked by its simulating game (a report, or an explosion it claimed).
    Destroyed {
        entity: EntityId,
    },
}

/// A seat taken.
pub(crate) struct Sat {
    /// The seat the player had before, if any.
    pub from: Option<(EntityId, i8)>,
    pub happenings: Vec<Happening>,
}

/// A player as the registry needs them: where they are, and whether their game is in the world
/// and heard from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Presence {
    pub id: PlayerId,
    pub position: Option<[f32; 3]>,
    pub active: bool,
}

struct Occupant {
    entity: EntityId,
    seat: i8,
    since: Instant,
    away: Option<Instant>,
}

#[derive(Default)]
pub(crate) struct Registry {
    entities: BTreeMap<EntityId, Entity>,
    grid: HashMap<(i32, i32), BTreeSet<EntityId>>,
    occupants: BTreeMap<PlayerId, Occupant>,
    issued: u32,
    maintained: Option<Instant>,
}

fn cell(position: [f32; 3]) -> (i32, i32) {
    (
        (position[0] / CELL).floor() as i32,
        (position[1] / CELL).floor() as i32,
    )
}

pub(crate) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Whether wrapping counter `a` is ahead of `b`.
fn newer(a: u32, b: u32) -> bool {
    let distance = a.wrapping_sub(b);
    distance > 0 && distance < (1 << 31)
}

impl Registry {
    pub(crate) fn len(&self) -> usize {
        self.entities.len()
    }

    pub(crate) fn get(&self, id: EntityId) -> Option<&Entity> {
        self.entities.get(&id)
    }

    pub(crate) fn all(&self) -> impl Iterator<Item = &Entity> {
        self.entities.values()
    }

    /// Bring an entity into the world, at rest, simulated by nobody until the next
    /// maintenance (or a driver) gives it a game.
    pub(crate) fn create(
        &mut self,
        kind: Kind,
        model: u64,
        body: &Body,
        origin: Origin,
    ) -> Result<EntityId, Refusal> {
        if model == 0 {
            return Err(Refusal::State);
        }
        let body = PackedBody::pack(body).map_err(|_| Refusal::State)?;
        if self.entities.len() >= MAX_ENTITIES {
            return Err(Refusal::Limit);
        }
        if let Origin::Player(player) = origin
            && self.brought_by(player) >= MAX_PROPOSED
        {
            return Err(Refusal::Limit);
        }
        let number = ENTITY_BASE.checked_add(self.issued).ok_or(Refusal::Limit)?;
        let id = EntityId::new(u64::from(number)).ok_or(Refusal::Limit)?;
        self.issued += 1;
        let cell = cell(body.position());
        self.grid.entry(cell).or_default().insert(id);
        self.entities.insert(
            id,
            Entity {
                id,
                kind,
                model,
                origin,
                simulator: None,
                generation: 1,
                body,
                seats: BTreeMap::new(),
                locked: false,
                orphan: Orphan::WhenAbandoned,
                reported: None,
                idle_since: None,
                cell,
            },
        );
        Ok(id)
    }

    /// How many entities `player` brought in that are in the world.
    pub(crate) fn brought_by(&self, player: PlayerId) -> usize {
        self.entities
            .values()
            .filter(|entity| entity.owner() == Some(player))
            .count()
    }

    /// Take an entity out of the world; who sat in it, and where.
    pub(crate) fn remove(&mut self, id: EntityId) -> Option<(Entity, Vec<(PlayerId, i8)>)> {
        let entity = self.entities.remove(&id)?;
        if let Some(cell) = self.grid.get_mut(&entity.cell) {
            cell.remove(&id);
            if cell.is_empty() {
                self.grid.remove(&entity.cell);
            }
        }
        let seated: Vec<(PlayerId, i8)> = entity
            .seats
            .iter()
            .map(|(seat, player)| (*player, *seat))
            .collect();
        for (player, _) in &seated {
            self.occupants.remove(player);
        }
        Some((entity, seated))
    }

    fn set_body(&mut self, id: EntityId, body: PackedBody) {
        let Some(entity) = self.entities.get_mut(&id) else {
            return;
        };
        entity.body = body;
        let now = cell(body.position());
        if now != entity.cell {
            let before = std::mem::replace(&mut entity.cell, now);
            if let Some(cell) = self.grid.get_mut(&before) {
                cell.remove(&id);
                if cell.is_empty() {
                    self.grid.remove(&before);
                }
            }
            self.grid.entry(now).or_default().insert(id);
        }
    }

    /// A resource changes an entity's state: the server's word over its simulator's, which
    /// a new generation makes its game take up.
    pub(crate) fn change(
        &mut self,
        id: EntityId,
        edit: impl FnOnce(&mut Body),
    ) -> Result<(), Refusal> {
        let entity = self.entities.get(&id).ok_or(Refusal::Unknown)?;
        let mut body = entity.body.unpack().map_err(|_| Refusal::State)?;
        edit(&mut body);
        let packed = PackedBody::pack(&body).map_err(|_| Refusal::State)?;
        self.set_body(id, packed);
        if let Some(entity) = self.entities.get_mut(&id) {
            entity.generation = entity.generation.wrapping_add(1).max(1);
            entity.reported = None;
        }
        Ok(())
    }

    pub(crate) fn set_locked(&mut self, id: EntityId, locked: bool) -> Result<(), Refusal> {
        self.entities.get_mut(&id).ok_or(Refusal::Unknown)?.locked = locked;
        Ok(())
    }

    pub(crate) fn set_orphan(&mut self, id: EntityId, orphan: Orphan) -> Result<(), Refusal> {
        self.entities.get_mut(&id).ok_or(Refusal::Unknown)?.orphan = orphan;
        Ok(())
    }

    /// The entity and seat `player` has, if any.
    pub(crate) fn seat_of(&self, player: PlayerId) -> Option<(EntityId, i8)> {
        self.occupants
            .get(&player)
            .map(|occupant| (occupant.entity, occupant.seat))
    }

    /// What `player`'s game simulates.
    pub(crate) fn simulated_by(&self, player: PlayerId) -> Vec<EntityId> {
        self.entities
            .values()
            .filter(|entity| entity.simulator == Some(player))
            .map(|entity| entity.id)
            .collect()
    }

    /// The entities whose cell is within `radius` of `at` (a superset of those within it).
    pub(crate) fn near(&self, at: [f32; 3], radius: f32) -> impl Iterator<Item = &Entity> {
        let (low, high) = (
            cell([at[0] - radius, at[1] - radius, 0.0]),
            cell([at[0] + radius, at[1] + radius, 0.0]),
        );
        (low.0..=high.0)
            .flat_map(move |x| (low.1..=high.1).map(move |y| (x, y)))
            .filter_map(|key| self.grid.get(&key))
            .flatten()
            .filter_map(|id| self.entities.get(id))
    }

    /// Seat `player` in `seat` of `id`. Unless `forced` (a resource's order), [`Registry::may_sit`]
    /// must allow it. A player in another seat leaves it; the driver's seat makes their
    /// game the simulator.
    pub(crate) fn sit(
        &mut self,
        player: PlayerId,
        id: EntityId,
        seat: i8,
        at: Option<[f32; 3]>,
        forced: bool,
        now: Instant,
    ) -> Result<Sat, Refusal> {
        if forced {
            if !(DRIVER..=MAX_SEAT).contains(&seat) {
                return Err(Refusal::Seat);
            }
            self.entities.get(&id).ok_or(Refusal::Unknown)?;
        } else {
            self.may_sit(player, id, seat, at)?;
        }
        if self
            .entities
            .get(&id)
            .is_some_and(|entity| entity.seats.get(&seat) == Some(&player))
        {
            return Ok(Sat {
                from: Some((id, seat)),
                happenings: Vec::new(),
            });
        }
        let mut happenings = Vec::new();
        // A forced seat puts whoever had it out.
        if let Some(holder) = self
            .entities
            .get(&id)
            .and_then(|entity| entity.seats.get(&seat).copied())
            && holder != player
        {
            self.leave(holder);
            happenings.push(Happening::Left {
                player: holder,
                entity: id,
                seat,
            });
        }
        let from = self.leave(player);
        let entity = self.entities.get_mut(&id).ok_or(Refusal::Unknown)?;
        entity.seats.insert(seat, player);
        entity.idle_since = None;
        if seat == DRIVER {
            happenings.extend(entity.hand_to(Some(player)));
        }
        self.occupants.insert(
            player,
            Occupant {
                entity: id,
                seat,
                since: now,
                away: None,
            },
        );
        Ok(Sat { from, happenings })
    }

    /// Whether `player`, at `at`, may have `seat` of `id`: the seat exists and is free (or
    /// theirs), the doors are unlocked (moving within the vehicle is allowed) and they are near.
    pub(crate) fn may_sit(
        &self,
        player: PlayerId,
        id: EntityId,
        seat: i8,
        at: Option<[f32; 3]>,
    ) -> Result<(), Refusal> {
        if !(DRIVER..=MAX_SEAT).contains(&seat) {
            return Err(Refusal::Seat);
        }
        let entity = self.entities.get(&id).ok_or(Refusal::Unknown)?;
        match entity.seats.get(&seat) {
            Some(holder) if *holder == player => return Ok(()),
            Some(_) => return Err(Refusal::Taken),
            None => {}
        }
        let inside = self
            .occupants
            .get(&player)
            .is_some_and(|occupant| occupant.entity == id);
        if inside {
            return Ok(());
        }
        if entity.locked {
            return Err(Refusal::Locked);
        }
        if !at.is_some_and(|at| distance(at, entity.position()) <= SEAT_REACH) {
            return Err(Refusal::TooFar);
        }
        Ok(())
    }

    /// `player` gives up their seat: which one it was. Whoever simulates the entity keeps it.
    pub(crate) fn leave(&mut self, player: PlayerId) -> Option<(EntityId, i8)> {
        let occupant = self.occupants.remove(&player)?;
        if let Some(entity) = self.entities.get_mut(&occupant.entity)
            && entity.seats.get(&occupant.seat) == Some(&player)
        {
            entity.seats.remove(&occupant.seat);
        }
        Some((occupant.entity, occupant.seat))
    }

    /// A report from `player`'s game, in its sync numbered `sequence`: taken only from the
    /// entity's simulator, for its generation, and newer than the last one taken. A wreck stays
    /// one.
    pub(crate) fn report(&mut self, player: PlayerId, sequence: u32, report: &Report) -> bool {
        let Some(entity) = self.entities.get_mut(&report.id) else {
            return false;
        };
        if entity.simulator != Some(player)
            || entity.generation != report.generation
            || entity.reported.is_some_and(|last| !newer(sequence, last))
        {
            return false;
        }
        entity.reported = Some(sequence);
        let mut body = report.body;
        body.flags |= entity.body.flags & status::DESTROYED;
        self.set_body(report.id, body);
        true
    }

    /// Whether `id` is a wreck.
    pub(crate) fn destroyed(&self, id: EntityId) -> bool {
        self.entities
            .get(&id)
            .is_some_and(|entity| entity.body.flags & status::DESTROYED != 0)
    }

    /// Its simulating game says `id` exploded: a wreck, as that game has it. No new generation,
    /// so the game is not made to take up the server's state. Whether it was not one before.
    pub(crate) fn wreck_reported(&mut self, id: EntityId) -> Result<bool, Refusal> {
        let entity = self.entities.get(&id).ok_or(Refusal::Unknown)?;
        let mut body = entity.body;
        let was = body.flags & status::DESTROYED != 0;
        body.flags = (body.flags | status::DESTROYED) & !status::ENGINE;
        body.engine = -4000;
        body.body = 0;
        self.set_body(id, body);
        Ok(!was)
    }

    /// What `player`'s game shows of them now: in a vehicle or not. A seated player shown in
    /// none for [`UNSEATED`] (after [`SEAT_GRACE`]) gives up their seat: which one.
    pub(crate) fn observe(
        &mut self,
        player: PlayerId,
        in_vehicle: bool,
        now: Instant,
    ) -> Option<(EntityId, i8)> {
        let occupant = self.occupants.get_mut(&player)?;
        if in_vehicle {
            occupant.away = None;
            return None;
        }
        if now.saturating_duration_since(occupant.since) < SEAT_GRACE {
            return None;
        }
        let away = *occupant.away.get_or_insert(now);
        if now.saturating_duration_since(away) >= UNSEATED {
            return self.leave(player);
        }
        None
    }

    /// Whether [`Registry::maintain`] is due.
    pub(crate) fn due(&self, now: Instant) -> bool {
        self.maintained
            .is_none_or(|at| now.saturating_duration_since(at) >= MAINTAIN_EVERY)
    }

    /// Hand entities over, give up the seats of players who are gone, and let abandoned
    /// entities go (after `abandon`; never without one). `players` is everyone on the server.
    pub(crate) fn maintain(
        &mut self,
        now: Instant,
        players: &[Presence],
        abandon: Option<Duration>,
    ) -> Vec<Happening> {
        self.maintained = Some(now);
        let mut happenings = Vec::new();
        let active = |id: PlayerId| players.iter().any(|p| p.id == id && p.active);
        // Seats of players who are not in the world.
        let gone: Vec<PlayerId> = self
            .occupants
            .keys()
            .copied()
            .filter(|player| !active(*player))
            .collect();
        for player in gone {
            if let Some((entity, seat)) = self.leave(player) {
                happenings.push(Happening::Left {
                    player,
                    entity,
                    seat,
                });
            }
        }
        let mut removed = Vec::new();
        for entity in self.entities.values_mut() {
            let at = entity.position();
            let distance_of = |id: PlayerId| {
                players
                    .iter()
                    .find(|p| p.id == id && p.active)
                    .and_then(|p| p.position)
                    .map(|position| distance(position, at))
            };
            let simulator = match entity.driver() {
                Some(driver) => Some(driver),
                None => entity.simulator.filter(|current| {
                    distance_of(*current).is_some_and(|d| d <= HANDOVER_DISTANCE)
                }),
            };
            let simulator = simulator.or_else(|| {
                players
                    .iter()
                    .filter(|p| p.active)
                    .filter_map(|p| Some((p.id, distance(p.position?, at))))
                    .filter(|(_, d)| *d <= SIMULATE_RADIUS)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(id, _)| id)
            });
            happenings.extend(entity.hand_to(simulator));
            if entity.orphan == Orphan::WithOwner
                && entity
                    .owner()
                    .is_some_and(|owner| !players.iter().any(|p| p.id == owner))
            {
                removed.push((entity.id, Removal::OwnerLeft));
                continue;
            }
            let used = !entity.seats.is_empty()
                || players.iter().any(|p| {
                    p.active
                        && p.position
                            .is_some_and(|position| distance(position, at) <= RELEVANT_RADIUS)
                });
            if used {
                entity.idle_since = None;
                continue;
            }
            let idle = *entity.idle_since.get_or_insert(now);
            if entity.orphan != Orphan::Keep
                && abandon.is_some_and(|after| now.saturating_duration_since(idle) >= after)
            {
                removed.push((entity.id, Removal::Abandoned));
            }
        }
        for (id, reason) in removed {
            if let Some((_, seated)) = self.remove(id) {
                for (player, seat) in seated {
                    happenings.push(Happening::Left {
                        player,
                        entity: id,
                        seat,
                    });
                }
                happenings.push(Happening::Removed { entity: id, reason });
            }
        }
        happenings
    }
}

#[cfg(test)]
mod tests;
