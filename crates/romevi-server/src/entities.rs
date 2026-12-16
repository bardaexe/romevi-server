// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The registry of shared entities: what exists besides players, which player's game simulates
//! each, who sits where, and when one leaves the world. Phase 2 filled it with vehicles; phase 4
//! adds the peds and objects resources create (props, doors, pickups).
//!
//! Rules (`docs/design/SERVER-AUTHORITY.md`, sections 3.3 and 3.8):
//!
//! - **Ids** are the server's ([`EntityId`], from [`ENTITY_BASE`]), never reused while it runs.
//! - **One simulating game an entity.** Whoever has the driver's seat simulates it. After the
//!   driver leaves, their game keeps it until they are farther than [`HANDOVER_DISTANCE`] or
//!   gone; then the nearest player within [`SIMULATE_RADIUS`] takes it, or nobody and it rests
//!   where it is. A player whose game is silent for [`SILENT`] loses what it simulated.
//! - **Peds** are simulated by a nearby game: their simulator keeps them while within
//!   [`PED_KEEP`], then the nearest player within [`SIMULATE_RADIUS`] takes them. A ped in a
//!   vehicle is simulated with it: by the vehicle's player driver, or, when a ped drives, the
//!   vehicle goes with its driver. Seats hold peds by their entity id.
//! - **Objects**: a physical prop is simulated as a vehicle nobody drives; a frozen prop, a
//!   door and a pickup by nobody (the server's state is all there is).
//! - **Health of a ped** is the server's: a hit is decided here (`crate::creatures`), and its
//!   simulating game's report counts only when it is lower (its own world hurt it: a fall, a
//!   fight between its peds). A death stays one.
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
//! - **Streets** (phase 5, `crate::streets`): pedestrians and traffic a game's own population
//!   made, in a cell the server gave that game to populate ([`Origin::Street`]). Their
//!   simulator is kept as any entity's, but one is handed to a game near it that simulates
//!   [`SPREAD_MARGIN`] fewer (under its limits, [`SPREAD_PER_ROUND`] a round), so a crowd's
//!   streets are spread over its games; one whose simulator is gone goes to the least-loaded
//!   game near it, the cell's populator when as loaded. Nobody near them for
//!   [`crate::streets::GRACE`]: they leave the world. A
//!   player who takes the wheel of one makes it theirs, as a car they brought in.
//!
//! - **Routing buckets** (`crate::buckets`): every entity is in one, as every player is. Only the
//!   players of its bucket simulate it, sit in it, keep it from being abandoned or are near it;
//!   the streets' cells are each bucket's own. An entity a player's game brings in is in that
//!   player's bucket, one a resource makes in bucket 0.
//!
//! Interest uses a grid of [`CELL`]-metre squares, so finding what is near a player does not
//! walk every entity.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, Instant};

use romevi_session::entity::{
    Body, Detail, ENTITY_BASE, EntityId, Kind, ObjectDetail, PackedBody, PackedEntity, PedDetail,
    Report, Role, STREET, object_flag, ped, ped_flag, status,
};
use romevi_session::{DRIVER, MAX_SEAT, PlayerId};

use crate::fights::History;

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
/// How long a dead ped lies there, unless the owner sets `ped_dead_remove_seconds`.
pub(crate) const DEFAULT_DEAD: Duration = Duration::from_secs(60);
/// How often the registry hands entities over and lets abandoned ones go.
pub(crate) const MAINTAIN_EVERY: Duration = Duration::from_millis(100);
/// A ped's simulating player keeps it while this near; farther, the nearest player takes it.
pub(crate) const PED_KEEP: f32 = 80.0;
/// The most entities one resource has in the world at once, unless the owner sets
/// `resource_entity_limit`; and the most peds (`resource_ped_limit`).
pub(crate) const DEFAULT_RESOURCE_LIMIT: usize = 1024;
pub(crate) const DEFAULT_RESOURCE_PEDS: usize = 128;
/// The side of a grid cell, in metres.
pub(crate) const CELL: f32 = 128.0;
/// A game hands one of the streets' own to a game near it that simulates at least this many
/// fewer entities: a crowd's streets spread over its games, and nothing flips back and forth.
pub(crate) const SPREAD_MARGIN: usize = 4;
/// The most of the streets' own handed over in one round only to spread them.
pub(crate) const SPREAD_PER_ROUND: usize = 16;

/// A player in the world and where they are.
type Placed = (PlayerId, [f32; 3]);

/// The players in the world placed on the grid for one round of [`Registry::maintain`], so that
/// finding those near an entity does not walk every player. Each routing bucket has its own
/// grid: a player is near only what is in their bucket.
struct Nearby {
    positions: BTreeMap<PlayerId, (u32, [f32; 3])>,
    by_cell: HashMap<(u32, i32, i32), Vec<Placed>>,
}

impl Nearby {
    fn new(players: &[Presence], routing: &crate::buckets::Routing) -> Self {
        let positions: BTreeMap<PlayerId, (u32, [f32; 3])> = players
            .iter()
            .filter(|p| p.active)
            .filter_map(|p| Some((p.id, (routing.bucket_of(p.id), p.position?))))
            .collect();
        let mut by_cell: HashMap<(u32, i32, i32), Vec<Placed>> = HashMap::new();
        for (id, (bucket, at)) in &positions {
            let (x, y) = cell(*at);
            by_cell.entry((*bucket, x, y)).or_default().push((*id, *at));
        }
        Self { positions, by_cell }
    }

    /// How far player `id` is from `at` in `bucket`, if they are in the world and that bucket.
    fn distance(&self, id: PlayerId, bucket: u32, at: [f32; 3]) -> Option<f32> {
        self.positions
            .get(&id)
            .filter(|(theirs, _)| *theirs == bucket)
            .map(|(_, p)| distance(*p, at))
    }

    /// The players of `bucket` in the cells within `radius` of `at`.
    fn around(&self, bucket: u32, at: [f32; 3], radius: f32) -> impl Iterator<Item = &Placed> {
        let (low, high) = (
            cell([at[0] - radius, at[1] - radius, 0.0]),
            cell([at[0] + radius, at[1] + radius, 0.0]),
        );
        (low.0..=high.0)
            .flat_map(move |x| (low.1..=high.1).map(move |y| (bucket, x, y)))
            .filter_map(|key| self.by_cell.get(&key))
            .flatten()
    }

    /// The players of `bucket` within `radius` of `at`, with how far each is.
    fn within(&self, bucket: u32, at: [f32; 3], radius: f32) -> Vec<(PlayerId, f32)> {
        self.around(bucket, at, radius)
            .map(|(id, position)| (*id, distance(*position, at)))
            .filter(|(_, d)| *d <= radius)
            .collect()
    }

    /// Whether a player of `bucket` is within `radius` of `at`.
    fn any_within(&self, bucket: u32, at: [f32; 3], radius: f32) -> bool {
        self.around(bucket, at, radius)
            .any(|(_, position)| distance(*position, at) <= radius)
    }
}

/// What one game simulates, as a round of [`Registry::maintain`] counts it.
#[derive(Clone, Copy, Debug, Default)]
struct Load {
    all: usize,
    peds: usize,
    vehicles: usize,
}

impl Load {
    /// Count `entity` in (`by` 1) or out (`by` -1).
    fn add(&mut self, entity: &Entity, by: isize) {
        let step = |n: &mut usize| *n = n.saturating_add_signed(by);
        step(&mut self.all);
        if entity.ambient() {
            match entity.kind {
                Kind::Ped => step(&mut self.peds),
                Kind::Vehicle => step(&mut self.vehicles),
                Kind::Object => {}
            }
        }
    }
}

/// How long what nobody uses stays, and how full the streets may be: the owner's convars.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Lifetimes {
    /// An abandoned entity (`vehicle_abandon_seconds`); none: for ever.
    pub abandon: Option<Duration>,
    /// A dead ped, and a wrecked car of the streets (`ped_dead_remove_seconds`); none: for ever.
    pub dead: Option<Duration>,
    /// The streets' limits, which games are told with their cells.
    pub streets: crate::streets::Limits,
}

impl From<Option<Duration>> for Lifetimes {
    /// Abandonment alone; the dead stay, and the streets are empty.
    fn from(abandon: Option<Duration>) -> Self {
        Self {
            abandon,
            ..Self::default()
        }
    }
}

/// What becomes of an entity nobody uses (`entity:SetLifetime`'s modes).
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
    /// The streets' own (phase 5): that player's game populated the cell it appeared in.
    Street(PlayerId),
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
    /// Another game populates that part of the streets (phase 5).
    NotYours = 11,
    /// The streets have it already: one of its kind is there.
    Duplicate = 12,
    /// The player and the entity, or the two entities, are in different routing buckets.
    Bucket = 13,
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
    /// The resource that made it stopped.
    ResourceStopped,
    /// A pickup that does not come back was taken.
    Collected,
    /// A ped was dead for the owner's `ped_dead_remove_seconds` (or a car of the streets a
    /// wreck).
    Dead,
    /// One of the streets' own had nobody near it.
    Unseen,
    /// Its routing bucket was closed (`DeleteRoutingBucket`, or nobody was in it).
    BucketClosed,
}

impl Removal {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Deleted => "deleted",
            Self::Abandoned => "abandoned",
            Self::OwnerLeft => "owner-left",
            Self::ResourceStopped => "resource-stopped",
            Self::Collected => "collected",
            Self::Dead => "dead",
            Self::Unseen => "unseen",
            Self::BucketClosed => "bucket-closed",
        }
    }
}

/// A ped's fight, as the server keeps it beside its body.
#[derive(Clone, Debug, Default)]
pub(crate) struct Life {
    /// Where it was, by the server's clock: for judging hits on it.
    pub history: History,
    /// The last to hurt it (a player's or a ped's id), with what, when: a death that follows is
    /// theirs within `fights::KILL_CREDIT`.
    pub last_hurt: Option<(u64, u32, Instant)>,
    /// Its shots in the current second.
    pub shots: Option<(Instant, u32)>,
}

/// A pickup's own state.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pickup {
    /// How long after it is taken it comes back; none: it leaves the world.
    pub respawn: Option<Duration>,
    /// When it was taken, while hidden.
    pub taken: Option<Instant>,
}

pub(crate) struct Entity {
    pub id: EntityId,
    pub kind: Kind,
    pub model: u64,
    pub origin: Origin,
    /// The routing bucket it is in (`crate::buckets`).
    pub bucket: u32,
    pub simulator: Option<PlayerId>,
    pub generation: u32,
    pub body: PackedBody,
    pub seats: BTreeMap<i8, PlayerId>,
    pub locked: bool,
    pub orphan: Orphan,
    /// A resource set its orphan mode (`SetEntityOrphanMode`): only then does
    /// [`Orphan::Keep`] keep it past its resource's stop and a ped past its death.
    pub orphan_chosen: bool,
    /// What the server decided of a ped or an object (none for a vehicle).
    pub detail: Detail,
    /// A ped's fight.
    pub life: Life,
    pub pickup: Pickup,
    /// The number of the sync its simulator last reported it in.
    reported: Option<u32>,
    /// Since when nobody sat in it or came near.
    idle_since: Option<Instant>,
    /// Since when a ped is dead, as maintenance saw it.
    dead_since: Option<Instant>,
    cell: (i32, i32),
    /// How one of the streets' own looks, as its game proposed it (`crate::streets`).
    pub appearance: romevi_session::packet::Appearance,
}

impl Entity {
    pub(crate) fn position(&self) -> [f32; 3] {
        self.body.position()
    }

    /// Who has the driver's seat: a player, or a ped by its id.
    pub(crate) fn driver(&self) -> Option<PlayerId> {
        self.seats.get(&DRIVER).copied()
    }

    /// The player at the wheel, if a player drives it.
    pub(crate) fn player_driver(&self) -> Option<PlayerId> {
        self.driver().filter(|driver| !is_ped(*driver))
    }

    pub(crate) fn ped(&self) -> Option<&PedDetail> {
        self.detail.ped()
    }

    pub(crate) fn object(&self) -> Option<&ObjectDetail> {
        self.detail.object()
    }

    /// Whether this is a dead ped or a wreck.
    pub(crate) fn dead(&self) -> bool {
        self.body.flags & status::DESTROYED != 0
    }

    /// A ped's health and its maximum, as the server keeps them.
    pub(crate) fn health(&self) -> (f32, f32) {
        let max = f32::from(self.ped().map_or(ped::DEFAULT_MAX_HEALTH, |p| p.max_health));
        let health = if self.dead() {
            0.0
        } else {
            f32::from(self.body.engine.max(0))
        };
        (health, max)
    }

    /// Whether a resource keeps it (orphan mode 2, set by a resource): it stays when its
    /// resource stops, and a dead ped stays dead in the world.
    pub(crate) fn kept(&self) -> bool {
        self.orphan == Orphan::Keep && self.orphan_chosen
    }

    /// Whether some game simulates an entity like this one: not a frozen prop, a door or a
    /// pickup.
    pub(crate) fn simulated(&self) -> bool {
        match self.object() {
            Some(object) => object.role == Role::Prop && object.flags & object_flag::FROZEN == 0,
            None => true,
        }
    }

    /// The resource that made it, if one did.
    pub(crate) fn resource(&self) -> Option<&str> {
        match &self.origin {
            Origin::Resource(name) => Some(name),
            Origin::Player(_) | Origin::Street(_) => None,
        }
    }

    /// The player who brought it in, if one did.
    pub(crate) fn owner(&self) -> Option<PlayerId> {
        match self.origin {
            Origin::Player(player) => Some(player),
            Origin::Resource(_) | Origin::Street(_) => None,
        }
    }

    /// Whether it is the streets' own: a pedestrian or a car of the shared population.
    pub(crate) fn ambient(&self) -> bool {
        matches!(self.origin, Origin::Street(_))
    }

    /// The whole entity, as a view carries it.
    pub(crate) fn packed(&self) -> PackedEntity {
        PackedEntity {
            kind: self.kind.code() | if self.ambient() { STREET } else { 0 },
            model: self.model,
            body: self.body,
            simulator: self.simulator.map_or(0, PlayerId::get),
            generation: self.generation,
            seats: self
                .seats
                .iter()
                .map(|(seat, player)| (*seat, player.get()))
                .collect(),
            detail: self.detail.clone(),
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
#[derive(Clone, Debug, PartialEq)]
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
    /// A ped died in its simulating game (its report): `killer` the last to hurt it within the
    /// kill credit.
    Died {
        entity: EntityId,
        killer: Option<u64>,
        weapon: u32,
    },
    /// A pickup came back.
    Respawned {
        entity: EntityId,
    },
    /// The cells of the streets `player`'s game populates changed, or their limits did: its
    /// game is told (`romevi:streets`).
    Populate {
        player: PlayerId,
        cells: Vec<(i32, i32)>,
        limits: crate::streets::Limits,
    },
}

/// Whether a seat holder is a ped (its entity id) rather than a player.
pub(crate) fn is_ped(holder: PlayerId) -> bool {
    holder.get() >= u64::from(ENTITY_BASE)
}

/// A ped's id as seats hold it.
pub(crate) fn holder(ped: EntityId) -> PlayerId {
    PlayerId::new(u64::from(ped.get()))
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
    /// The door system: each door's hash (the resource's choice) and its entity.
    doors: BTreeMap<u32, EntityId>,
    /// What each player's game simulates.
    simulating: BTreeMap<PlayerId, BTreeSet<EntityId>>,
    /// Who populates which cell of the streets, and what each game was told.
    pub(crate) streets: crate::streets::Cells,
    /// Which routing bucket each player is in, and the open buckets' settings.
    pub(crate) routing: crate::buckets::Routing,
    issued: u32,
    maintained: Option<Instant>,
}

/// The cell of the grid `position` is in.
pub(crate) fn cell_of(position: [f32; 3]) -> (i32, i32) {
    cell(position)
}

fn cell(position: [f32; 3]) -> (i32, i32) {
    (
        (position[0] / CELL).floor() as i32,
        (position[1] / CELL).floor() as i32,
    )
}

/// The straight-line distance between two points.
pub(crate) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let [x, y, z] = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (x * x + y * y + z * z).sqrt()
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
    /// maintenance (or a driver) gives it a game; with the default detail of its kind.
    pub(crate) fn create(
        &mut self,
        kind: Kind,
        model: u64,
        body: &Body,
        origin: Origin,
    ) -> Result<EntityId, Refusal> {
        let detail = match kind {
            Kind::Vehicle => Detail::None,
            Kind::Ped => Detail::Ped(PedDetail::default()),
            Kind::Object => Detail::Object(ObjectDetail::new(Role::Prop, 0)),
        };
        self.create_with(kind, model, body, origin, detail)
    }

    /// [`Registry::create`] with its detail. A ped's health is at most its maximum; peds and
    /// objects a resource makes do not count against a player.
    pub(crate) fn create_with(
        &mut self,
        kind: Kind,
        model: u64,
        body: &Body,
        origin: Origin,
        detail: Detail,
    ) -> Result<EntityId, Refusal> {
        if model == 0 || !detail.fits(kind) {
            return Err(Refusal::State);
        }
        let mut body = *body;
        if let Detail::Ped(ped) = &detail {
            body.engine = body.engine.clamp(0.0, f32::from(ped.max_health));
            body.body = body.body.clamp(0.0, ped::MAX_HEALTH);
        }
        let body = PackedBody::pack(&body).map_err(|_| Refusal::State)?;
        if self.entities.len() >= MAX_ENTITIES {
            return Err(Refusal::Limit);
        }
        if let Origin::Player(player) = origin
            && self.brought_by(player) >= MAX_PROPOSED
        {
            return Err(Refusal::Limit);
        }
        // A door of the door system has a hash of its own, which no other door has.
        let door = detail
            .object()
            .filter(|object| object.role == Role::Door)
            .map(|object| object.door);
        match door {
            Some(0) => return Err(Refusal::State),
            Some(hash) if self.doors.contains_key(&hash) => return Err(Refusal::Taken),
            _ => {}
        }
        let number = ENTITY_BASE.checked_add(self.issued).ok_or(Refusal::Limit)?;
        let id = EntityId::new(u64::from(number)).ok_or(Refusal::Limit)?;
        self.issued += 1;
        // A player's game brings it into their bucket; a resource makes it in bucket 0.
        let bucket = match &origin {
            Origin::Player(player) | Origin::Street(player) => self.routing.bucket_of(*player),
            Origin::Resource(_) => 0,
        };
        let cell = cell(body.position());
        self.grid.entry(cell).or_default().insert(id);
        if let Some(hash) = door {
            self.doors.insert(hash, id);
        }
        self.entities.insert(
            id,
            Entity {
                id,
                kind,
                model,
                origin,
                bucket,
                simulator: None,
                generation: 1,
                body,
                seats: BTreeMap::new(),
                locked: false,
                // Peds and objects stay until deleted or their resource stops (a guard far from
                // every player is still there when one comes); vehicles leave when abandoned.
                orphan: if kind != Kind::Vehicle {
                    Orphan::Keep
                } else {
                    Orphan::WhenAbandoned
                },
                orphan_chosen: false,
                detail,
                life: Life::default(),
                pickup: Pickup::default(),
                reported: None,
                idle_since: None,
                dead_since: None,
                cell,
                appearance: Default::default(),
            },
        );
        Ok(id)
    }

    /// The door the door system has for `hash`.
    pub(crate) fn door(&self, hash: u32) -> Option<EntityId> {
        self.doors.get(&hash).copied()
    }

    /// The routing bucket a seat holder is in: a player's, or a ped's (by its entity id).
    pub(crate) fn bucket_of(&self, holder: PlayerId) -> u32 {
        match EntityId::new(holder.get()) {
            Some(ped) => self.entities.get(&ped).map_or(0, |e| e.bucket),
            None => self.routing.bucket_of(holder),
        }
    }

    /// Put entity `id` in routing bucket `bucket`: whoever sits in it, players and peds, gets
    /// out, a ped leaves its seat, and nobody simulates it until a game of the new bucket takes
    /// it (a new generation). What that made happen.
    pub(crate) fn move_entity(
        &mut self,
        id: EntityId,
        bucket: u32,
    ) -> Result<Vec<Happening>, Refusal> {
        let entity = self.entities.get(&id).ok_or(Refusal::Unknown)?;
        if entity.bucket == bucket {
            return Ok(Vec::new());
        }
        let seated: Vec<(i8, PlayerId)> = entity.seats.iter().map(|(s, p)| (*s, *p)).collect();
        let ped = entity.kind == Kind::Ped;
        let mut happenings = Vec::new();
        for (seat, holder) in seated {
            if self.leave(holder).is_some() {
                happenings.push(Happening::Left {
                    player: holder,
                    entity: id,
                    seat,
                });
            }
        }
        if ped && let Some((vehicle, seat)) = self.leave(holder(id)) {
            happenings.push(Happening::Left {
                player: holder(id),
                entity: vehicle,
                seat,
            });
        }
        let ambient = self.entities.get(&id).is_some_and(Entity::ambient);
        if let Some(handover) = self.hand(id, None)
            && !ambient
        {
            happenings.push(handover);
        }
        if let Some(entity) = self.entities.get_mut(&id) {
            entity.bucket = bucket;
            entity.idle_since = None;
        }
        Ok(happenings)
    }

    /// How many entities `player` brought in that are in the world.
    pub(crate) fn brought_by(&self, player: PlayerId) -> usize {
        self.entities
            .values()
            .filter(|entity| entity.owner() == Some(player))
            .count()
    }

    /// How many entities resource `name` made that are in the world, and how many are peds.
    pub(crate) fn made_by(&self, name: &str) -> (usize, usize) {
        self.entities
            .values()
            .filter(|entity| entity.resource() == Some(name))
            .fold((0, 0), |(all, peds), entity| {
                (all + 1, peds + usize::from(entity.kind == Kind::Ped))
            })
    }

    /// The entities resource `name` made.
    pub(crate) fn of_resource(&self, name: &str) -> Vec<EntityId> {
        self.entities
            .values()
            .filter(|entity| entity.resource() == Some(name))
            .map(|entity| entity.id)
            .collect()
    }

    /// Take an entity out of the world; who sat in it, and where. A ped in a seat gives it up.
    pub(crate) fn remove(&mut self, id: EntityId) -> Option<(Entity, Vec<(PlayerId, i8)>)> {
        if self.entities.get(&id)?.kind == Kind::Ped {
            self.leave(holder(id));
        }
        let entity = self.entities.remove(&id)?;
        self.unindex(id, entity.simulator);
        if let Some(object) = entity.object()
            && object.role == Role::Door
            && self.doors.get(&object.door) == Some(&id)
        {
            self.doors.remove(&object.door);
        }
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

    /// Change what the server decided of a ped or an object. Its body and generation stay: its
    /// simulating game is not made to take its state up, and the views carry the change.
    pub(crate) fn set_detail(
        &mut self,
        id: EntityId,
        edit: impl FnOnce(&mut Detail),
    ) -> Result<(), Refusal> {
        let entity = self.entities.get_mut(&id).ok_or(Refusal::Unknown)?;
        let kind = entity.kind;
        let mut detail = entity.detail.clone();
        edit(&mut detail);
        if !detail.fits(kind) {
            return Err(Refusal::State);
        }
        entity.detail = detail;
        Ok(())
    }

    /// Mutable access to an entity, for the decisions that keep their own rules
    /// (`crate::creatures`).
    pub(crate) fn get_mut(&mut self, id: EntityId) -> Option<&mut Entity> {
        self.entities.get_mut(&id)
    }

    /// A body the server decided (a hit, a death), without a new generation: the simulating game
    /// is ordered separately and keeps its motion.
    pub(crate) fn decide_body(
        &mut self,
        id: EntityId,
        edit: impl FnOnce(&mut Body),
    ) -> Result<(), Refusal> {
        let entity = self.entities.get(&id).ok_or(Refusal::Unknown)?;
        let mut body = entity.body.unpack().map_err(|_| Refusal::State)?;
        edit(&mut body);
        let packed = PackedBody::pack(&body).map_err(|_| Refusal::State)?;
        self.set_body(id, packed);
        Ok(())
    }

    /// Seat ped `ped` in `seat` of vehicle `id` (a resource's order). The seat must be free or
    /// the ped's; a ped in another seat leaves it. A locked vehicle is no matter to a resource.
    pub(crate) fn sit_ped(&mut self, ped: EntityId, id: EntityId, seat: i8) -> Result<(), Refusal> {
        if !(DRIVER..=MAX_SEAT).contains(&seat) {
            return Err(Refusal::Seat);
        }
        if self.entities.get(&ped).map(|e| e.kind) != Some(Kind::Ped) {
            return Err(Refusal::Unknown);
        }
        let vehicle = self.entities.get(&id).ok_or(Refusal::Unknown)?;
        if vehicle.kind != Kind::Vehicle {
            return Err(Refusal::Unknown);
        }
        if self
            .entities
            .get(&ped)
            .is_some_and(|p| p.bucket != vehicle.bucket)
        {
            return Err(Refusal::Bucket);
        }
        let me = holder(ped);
        match vehicle.seats.get(&seat) {
            Some(other) if *other != me => return Err(Refusal::Taken),
            Some(_) => return Ok(()),
            None => {}
        }
        self.leave(me);
        if let Some(vehicle) = self.entities.get_mut(&id) {
            vehicle.seats.insert(seat, me);
            vehicle.idle_since = None;
        }
        self.occupants.insert(
            me,
            Occupant {
                entity: id,
                seat,
                since: Instant::now(),
                away: None,
            },
        );
        Ok(())
    }

    /// Add a position to a ped's history, at the server's clock `at`.
    pub(crate) fn remember(&mut self, id: EntityId, at: u32) {
        if let Some(entity) = self.entities.get_mut(&id)
            && entity.kind == Kind::Ped
        {
            let position = entity.body.position();
            entity.life.history.push(at, position);
        }
    }

    pub(crate) fn set_locked(&mut self, id: EntityId, locked: bool) -> Result<(), Refusal> {
        self.entities.get_mut(&id).ok_or(Refusal::Unknown)?.locked = locked;
        Ok(())
    }

    /// A resource sets an entity's orphan mode (`SetEntityOrphanMode`).
    pub(crate) fn set_orphan(&mut self, id: EntityId, orphan: Orphan) -> Result<(), Refusal> {
        let entity = self.entities.get_mut(&id).ok_or(Refusal::Unknown)?;
        entity.orphan = orphan;
        entity.orphan_chosen = true;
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
        self.simulating
            .get(&player)
            .map(|ids| ids.iter().copied().collect())
            .unwrap_or_default()
    }

    /// Keep the index of who simulates what in step with the hand-overs among `happenings`.
    fn index(&mut self, happenings: &[Happening]) {
        for happening in happenings {
            if let Happening::Simulator {
                entity, from, to, ..
            } = happening
            {
                self.unindex(*entity, *from);
                if let Some(to) = to {
                    self.simulating.entry(*to).or_default().insert(*entity);
                }
            }
        }
    }

    fn unindex(&mut self, id: EntityId, simulator: Option<PlayerId>) {
        if let Some(player) = simulator
            && let Some(ids) = self.simulating.get_mut(&player)
        {
            ids.remove(&id);
            if ids.is_empty() {
                self.simulating.remove(&player);
            }
        }
    }

    /// Give `id` to `simulator` now (a new generation), as the registry does on its own.
    pub(crate) fn hand(&mut self, id: EntityId, simulator: Option<PlayerId>) -> Option<Happening> {
        let happening = self.entities.get_mut(&id)?.hand_to(simulator)?;
        self.index(std::slice::from_ref(&happening));
        Some(happening)
    }

    /// The entities in `cell`.
    pub(crate) fn in_cell(&self, cell: (i32, i32)) -> impl Iterator<Item = &Entity> {
        self.grid
            .get(&cell)
            .into_iter()
            .flatten()
            .filter_map(|id| self.entities.get(id))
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
            let entity = self.entities.get(&id).ok_or(Refusal::Unknown)?;
            if entity.bucket != self.bucket_of(player) {
                return Err(Refusal::Bucket);
            }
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
        // A car from the streets is the player's once they take its wheel, as one they
        // brought in themselves (within their limit).
        let taken = seat == DRIVER
            && !is_ped(player)
            && self.entities.get(&id).is_some_and(Entity::ambient)
            && self.brought_by(player) < MAX_PROPOSED;
        let entity = self.entities.get_mut(&id).ok_or(Refusal::Unknown)?;
        entity.seats.insert(seat, player);
        entity.idle_since = None;
        if taken {
            entity.origin = Origin::Player(player);
            entity.orphan = Orphan::WhenAbandoned;
            entity.orphan_chosen = false;
        }
        if seat == DRIVER {
            happenings.extend(entity.hand_to(Some(player)));
        }
        self.index(&happenings);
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
        // An entity of another routing bucket is not in this player's world.
        if entity.bucket != self.bucket_of(player) {
            return Err(Refusal::Unknown);
        }
        // A pedestrian of the streets gives a player its seat (the player pulls it out).
        let street_ped = |holder: &PlayerId| {
            EntityId::new(holder.get())
                .and_then(|ped| self.entities.get(&ped))
                .is_some_and(Entity::ambient)
        };
        match entity.seats.get(&seat) {
            Some(holder) if *holder == player => return Ok(()),
            Some(holder) if !is_ped(player) && street_ped(holder) => {}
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
    /// one, and so does a death. Of a ped only the motion is taken as it is: its health and
    /// armour only when lower (not at all when invincible), and the server's flags stay. Of an
    /// object, its motion.
    pub(crate) fn report(&mut self, player: PlayerId, sequence: u32, report: &Report) -> bool {
        let Some(entity) = self.entities.get_mut(&report.id) else {
            return false;
        };
        if entity.simulator != Some(player)
            || entity.generation != report.generation
            || entity.reported.is_some_and(|last| !newer(sequence, last))
            || !entity.simulated()
        {
            return false;
        }
        entity.reported = Some(sequence);
        let kept = entity.body;
        let mut body = report.body;
        match entity.kind {
            Kind::Vehicle => body.flags |= kept.flags & status::DESTROYED,
            Kind::Ped => {
                let invincible = entity
                    .ped()
                    .is_some_and(|p| p.flags & ped_flag::INVINCIBLE != 0);
                if invincible || kept.flags & ped::DEAD != 0 {
                    (body.engine, body.body) = (kept.engine, kept.body);
                    body.flags = kept.flags;
                } else {
                    body.engine = body.engine.clamp(0, kept.engine.max(0));
                    body.body = body.body.min(kept.body);
                    let died = body.flags & ped::DEAD != 0 || body.engine <= 0;
                    body.flags = kept.flags | if died { ped::DEAD } else { 0 };
                    if died {
                        body.engine = 0;
                    }
                }
            }
            Kind::Object => {
                (body.engine, body.body, body.flags) = (kept.engine, kept.body, kept.flags);
            }
        }
        self.set_body(report.id, body);
        true
    }

    /// Whether `id` is a wreck or a dead ped.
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

    /// Who should simulate each entity now (see the module's rules). `nearby` places the
    /// players in the world; `limits` are the streets' (what one game may simulate of them).
    fn choose(
        &self,
        nearby: &Nearby,
        limits: crate::streets::Limits,
    ) -> BTreeMap<EntityId, Option<PlayerId>> {
        let distance_of =
            |id: PlayerId, entity: &Entity| nearby.distance(id, entity.bucket, entity.position());
        let near =
            |entity: &Entity, radius: f32| nearby.within(entity.bucket, entity.position(), radius);
        // What each game simulates, kept up to date as this round decides.
        let loads: RefCell<BTreeMap<PlayerId, Load>> = RefCell::new(
            self.simulating
                .iter()
                .map(|(player, ids)| {
                    let mut load = Load::default();
                    for entity in ids.iter().filter_map(|id| self.entities.get(id)) {
                        load.add(entity, 1);
                    }
                    (*player, load)
                })
                .collect(),
        );
        let spread_moves = Cell::new(0usize);
        let mut chosen = BTreeMap::new();
        let decide = |chosen: &mut BTreeMap<EntityId, Option<PlayerId>>,
                      entity: &Entity,
                      to: Option<PlayerId>| {
            if entity.simulator != to {
                let mut loads = loads.borrow_mut();
                if let Some(from) = entity.simulator {
                    loads.entry(from).or_default().add(entity, -1);
                }
                if let Some(to) = to {
                    loads.entry(to).or_default().add(entity, 1);
                }
            }
            chosen.insert(entity.id, to);
        };
        // Any entity but the streets' own: its simulator keeps it while within `keep`; then the
        // nearest player within SIMULATE_RADIUS takes it.
        let rule = |entity: &Entity, keep: f32| -> Option<PlayerId> {
            entity
                .simulator
                .filter(|current| distance_of(*current, entity).is_some_and(|d| d <= keep))
                .or_else(|| {
                    near(entity, SIMULATE_RADIUS)
                        .into_iter()
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(id, _)| id)
                })
        };
        // The streets' own (with what goes with them, `unit`): kept as any entity, but handed to a
        // nearby game that simulates SPREAD_MARGIN fewer, within its limits, so that a crowd's
        // streets are spread over its games instead of all in the one that populates them. One
        // whose simulator is gone goes to the least-loaded game near it (the cell's populator
        // when as loaded, then the nearest).
        let spread = |entity: &Entity, keep: f32, unit: &[Kind]| -> Option<PlayerId> {
            let loads = loads.borrow();
            let load = |id: PlayerId| loads.get(&id).copied().unwrap_or_default();
            let room = |id: PlayerId| {
                let load = load(id);
                !limits.on()
                    || unit.iter().all(|kind| match kind {
                        Kind::Ped => load.peds < usize::from(limits.player_peds),
                        _ => load.vehicles < usize::from(limits.player_vehicles),
                    })
            };
            let populator = self.streets.populator(entity.bucket, entity.cell);
            let candidates = near(entity, SIMULATE_RADIUS);
            let lightest = |except: Option<PlayerId>| {
                candidates
                    .iter()
                    .filter(|(id, _)| Some(*id) != except && room(*id))
                    .min_by(|a, b| {
                        load(a.0)
                            .all
                            .cmp(&load(b.0).all)
                            .then((Some(a.0) != populator).cmp(&(Some(b.0) != populator)))
                            .then(a.1.total_cmp(&b.1))
                    })
                    .map(|(id, _)| *id)
            };
            match entity
                .simulator
                .filter(|current| distance_of(*current, entity).is_some_and(|d| d <= keep))
            {
                Some(current) => {
                    if spread_moves.get() < SPREAD_PER_ROUND
                        && let Some(other) = lightest(Some(current))
                        && load(other).all + SPREAD_MARGIN <= load(current).all
                    {
                        spread_moves.set(spread_moves.get() + 1);
                        Some(other)
                    } else {
                        Some(current)
                    }
                }
                // Every game near is at its limit: the nearest, as before the limits.
                None => lightest(None).or_else(|| {
                    candidates
                        .iter()
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(id, _)| *id)
                }),
            }
        };
        // Vehicles a player drives, then vehicles a ped drives (with their driver), then the
        // other vehicles; then peds, a seated one with its vehicle; then objects.
        for entity in self.entities.values().filter(|e| e.kind == Kind::Vehicle) {
            if let Some(driver) = entity.player_driver() {
                decide(&mut chosen, entity, Some(driver));
            } else if let Some(ped) = entity
                .driver()
                .and_then(|driver| EntityId::new(driver.get()))
                .and_then(|id| self.entities.get(&id))
            {
                let simulator = if ped.ambient() {
                    spread(ped, PED_KEEP, &[Kind::Ped, Kind::Vehicle])
                } else {
                    rule(ped, PED_KEEP)
                };
                decide(&mut chosen, ped, simulator);
                decide(&mut chosen, entity, simulator);
            }
        }
        for entity in self.entities.values().filter(|e| e.kind == Kind::Vehicle) {
            if chosen.contains_key(&entity.id) {
                continue;
            }
            let simulator = if entity.ambient() {
                spread(entity, HANDOVER_DISTANCE, &[Kind::Vehicle])
            } else {
                rule(entity, HANDOVER_DISTANCE)
            };
            decide(&mut chosen, entity, simulator);
        }
        for entity in self.entities.values() {
            if chosen.contains_key(&entity.id) {
                continue;
            }
            let simulator = match entity.kind {
                Kind::Vehicle => continue,
                Kind::Ped => match self.occupants.get(&holder(entity.id)) {
                    Some(seat) => chosen.get(&seat.entity).copied().flatten(),
                    None if entity.ambient() => spread(entity, PED_KEEP, &[Kind::Ped]),
                    None => rule(entity, PED_KEEP),
                },
                Kind::Object if entity.simulated() => rule(entity, HANDOVER_DISTANCE),
                Kind::Object => None,
            };
            decide(&mut chosen, entity, simulator);
        }
        chosen
    }

    /// Hand entities over, give up the seats of players who are gone, bring taken pickups back,
    /// and let abandoned entities and dead peds go (after their [`Lifetimes`]; never without
    /// one). `players` is everyone on the server.
    pub(crate) fn maintain(
        &mut self,
        now: Instant,
        players: &[Presence],
        lifetimes: impl Into<Lifetimes>,
    ) -> Vec<Happening> {
        let Lifetimes {
            abandon,
            dead,
            streets,
        } = lifetimes.into();
        self.maintained = Some(now);
        // Who populates which cell of the streets: games whose cells changed are told.
        let mut happenings = self.streets.assign(players, &self.routing, streets);
        let active = |id: PlayerId| players.iter().any(|p| p.id == id && p.active);
        // Seats of players who are not in the world, or not in the vehicle's routing bucket
        // (peds keep theirs while they exist).
        let gone: Vec<PlayerId> = self
            .occupants
            .iter()
            .filter(|(holder, occupant)| {
                !is_ped(**holder)
                    && (!active(**holder)
                        || self.entities.get(&occupant.entity).is_some_and(|entity| {
                            entity.bucket != self.routing.bucket_of(**holder)
                        }))
            })
            .map(|(holder, _)| *holder)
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
        let nearby = Nearby::new(players, &self.routing);
        let chosen = self.choose(&nearby, streets);
        let mut removed = Vec::new();
        // Hand-overs of the streets' own are not told to the resources: there are many.
        let mut hushed = Vec::new();
        let handed = happenings.len();
        for entity in self.entities.values_mut() {
            let at = entity.position();
            if let Some(handover) = entity.hand_to(chosen.get(&entity.id).copied().flatten()) {
                if entity.ambient() {
                    hushed.push(handover);
                } else {
                    happenings.push(handover);
                }
            }
            // A taken pickup comes back when its time is up; one that does not come back goes.
            if let Some(taken) = entity.pickup.taken {
                match entity.pickup.respawn {
                    None => {
                        removed.push((entity.id, Removal::Collected));
                        continue;
                    }
                    Some(after) if now.saturating_duration_since(taken) >= after => {
                        entity.pickup.taken = None;
                        if let Detail::Object(object) = &mut entity.detail {
                            object.flags &= !object_flag::HIDDEN;
                        }
                        happenings.push(Happening::Respawned { entity: entity.id });
                    }
                    Some(_) => {}
                }
            }
            // A dead ped lies there for the owner's time, unless a resource keeps it; so does a
            // wreck of the streets.
            if entity.dead() && (entity.kind == Kind::Ped || entity.ambient()) {
                let since = *entity.dead_since.get_or_insert(now);
                if !entity.kept()
                    && dead.is_some_and(|after| now.saturating_duration_since(since) >= after)
                {
                    removed.push((entity.id, Removal::Dead));
                    continue;
                }
            } else {
                entity.dead_since = None;
            }
            if entity.orphan == Orphan::WithOwner
                && entity
                    .owner()
                    .is_some_and(|owner| !players.iter().any(|p| p.id == owner))
            {
                removed.push((entity.id, Removal::OwnerLeft));
                continue;
            }
            // The streets' own leave soon after nobody is near: each game's population would
            // have let them go.
            if entity.ambient() {
                let relevant = crate::streets::relevant(entity.kind);
                let near = entity.kept()
                    || entity.seats.values().any(|holder| !is_ped(*holder))
                    || nearby.any_within(entity.bucket, at, relevant);
                if near {
                    entity.idle_since = None;
                } else if now.saturating_duration_since(*entity.idle_since.get_or_insert(now))
                    >= crate::streets::GRACE
                {
                    removed.push((entity.id, Removal::Unseen));
                }
                continue;
            }
            let used =
                !entity.seats.is_empty() || nearby.any_within(entity.bucket, at, RELEVANT_RADIUS);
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
        hushed.extend(happenings[handed..].iter().cloned());
        self.index(&hushed);
        for (id, reason) in removed {
            happenings.extend(self.take_out(id, reason));
        }
        happenings
    }

    /// Take an entity out of the world for `reason`: what that makes happen (who left their
    /// seat, and the removal).
    pub(crate) fn take_out(&mut self, id: EntityId, reason: Removal) -> Vec<Happening> {
        let mut happenings = Vec::new();
        // A ped's own seat goes with it.
        if let Some((vehicle, seat)) = self
            .entities
            .get(&id)
            .filter(|entity| entity.kind == Kind::Ped)
            .and_then(|_| self.seat_of(holder(id)))
        {
            happenings.push(Happening::Left {
                player: holder(id),
                entity: vehicle,
                seat,
            });
        }
        if let Some((entity, seated)) = self.remove(id) {
            for (player, seat) in seated {
                happenings.push(Happening::Left {
                    player,
                    entity: id,
                    seat,
                });
            }
            // The streets' own come and go all the time: the resources are not told.
            if !entity.ambient() {
                happenings.push(Happening::Removed { entity: id, reason });
            }
        } else {
            happenings.clear();
        }
        happenings
    }
}

#[cfg(test)]
mod tests;
