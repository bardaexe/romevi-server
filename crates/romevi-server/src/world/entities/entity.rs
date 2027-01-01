// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One entity: what it is, who brought it, its life, and what happens to it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use romevi_session::entity::{
    Detail, ENTITY_BASE, EVENT, EntityId, Kind, ObjectDetail, PackedBody, PackedEntity, PedDetail,
    STREET, Take, ped, status,
};
use romevi_session::{DRIVER, PlayerId};

use crate::world::fights::History;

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
    /// Running street event `event`'s (`crate::world::events`): the script in `host`'s game made
    /// it or took it over, and that game simulates it while the event runs.
    Event {
        event: u32,
        host: PlayerId,
    },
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
    /// A car of the streets that moves with nobody at the wheel: the game's traffic before it
    /// got a driver, never shared.
    Driverless = 14,
    /// Its engine is locked (`vehicle:SetEngineLocked`): it cannot be started.
    EngineLocked = 15,
    /// It is a wreck, and stays one.
    Destroyed = 16,
    /// The player is fastened to something (`player:AttachTo`): their game takes no seat.
    Attached = 17,
    /// A model the server does not know (`known_models`).
    Model = 18,
    /// The ped sits in a vehicle, and the task is one on foot.
    InVehicle = 19,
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
    /// One of the streets' own had nobody near it, or stood on foot in a place a resource
    /// keeps clear.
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
    /// Somebody took the rounds it left when it died.
    pub looted: bool,
    /// Until when a resource's fall counts: `World::knock_down` refuses another before it.
    pub down_until: Option<Instant>,
    /// The fight style a resource gave a ped (its hash; 0 the ped's own).
    pub fight_style: u32,
}

/// What the server watches of a vehicle's tank beside its level, which is in its detail.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Tank {
    /// When its level last changed: how much may have been used since then.
    pub since: Option<Instant>,
    /// Since when a fill-up waits for its payment.
    pub filling: Option<Instant>,
    /// When the game's own Repair at a station last counted for the vehicle
    /// (`world::rules::vehicles::repair_service`): kept with the pumps' other stop.
    pub repaired: Option<Instant>,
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
    /// The routing bucket it is in (`crate::world::buckets`).
    pub bucket: u32,
    pub simulator: Option<PlayerId>,
    pub generation: u32,
    /// What its simulator takes up of `body` at this generation: everything a resource changed
    /// since that game last reported it, or the whole body when it was handed over.
    pub take: Take,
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
    /// A door on its way to where a resource holds it.
    pub(super) door_move: Option<super::door_moves::DoorMove>,
    /// The number of the sync its simulator last reported it in.
    pub(super) reported: Option<u32>,
    /// Since when nobody sat in it or came near.
    pub(super) idle_since: Option<Instant>,
    /// Since when a ped is dead, as maintenance saw it.
    pub(super) dead_since: Option<Instant>,
    pub(super) cell: (i32, i32),
    /// How one of the streets' own looks, as its game proposed it (`crate::world::streets`).
    pub appearance: romevi_session::packet::Appearance,
    /// When a resource last set a vehicle's dirt (`World::set_dirt`): its simulator's reading
    /// is not taken for a moment after.
    pub dirt_decided: Option<Instant>,
    /// A vehicle's tank.
    pub tank: Tank,
    /// The games that lost it lately, and when (`Registry::lost`).
    pub(super) lost: Vec<(PlayerId, Instant)>,
    /// The rounds left of a vehicle's own weapons, where a resource set a number.
    pub weapon_ammo: BTreeMap<u32, u32>,
    /// How it was reported lately (`bounds`).
    pub(super) track: super::bounds::Track,
    /// How its simulator's game is heard, and what waits for one (`silence`).
    pub(super) watch: super::silence::Watch,
    /// Fastened to a player or an entity (`crate::world::fastenings`): nobody simulates it.
    pub(super) fastened: bool,
    /// Who may take a seat, by the keys of `crate::world::rules::vehicles::owners`; none:
    /// everyone (`personalvehicle:SetAccess`).
    pub(crate) admitted: Option<Arc<BTreeSet<String>>>,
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

    /// A ped's armour as the server keeps it; 0 when dead.
    pub(crate) fn armour(&self) -> f32 {
        if self.dead() {
            0.0
        } else {
            f32::from(self.body.body)
        }
    }

    /// Whether a resource keeps it (orphan mode 2, set by a resource): it stays when its
    /// resource stops, and a dead ped stays dead in the world.
    pub(crate) fn kept(&self) -> bool {
        self.orphan == Orphan::Keep && self.orphan_chosen
    }

    /// Whether some game simulates an entity like this one: not a frozen prop, a door, a
    /// pickup or what is fastened to something.
    pub(crate) fn simulated(&self) -> bool {
        if self.fastened {
            return false;
        }
        self.detail.is_simulated()
    }

    /// The resource that made it, if one did.
    pub(crate) fn resource(&self) -> Option<&str> {
        match &self.origin {
            Origin::Resource(name) => Some(name),
            Origin::Player(_) | Origin::Street(_) | Origin::Event { .. } => None,
        }
    }

    /// The player who brought it in, if one did.
    pub(crate) fn owner(&self) -> Option<PlayerId> {
        match self.origin {
            Origin::Player(player) => Some(player),
            Origin::Resource(_) | Origin::Street(_) | Origin::Event { .. } => None,
        }
    }

    /// Whether it is the streets' own: a pedestrian or a car of the shared population.
    pub(crate) fn ambient(&self) -> bool {
        matches!(self.origin, Origin::Street(_))
    }

    /// The running street event it belongs to.
    pub(crate) fn event(&self) -> Option<u32> {
        match self.origin {
            Origin::Event { event, .. } => Some(event),
            _ => None,
        }
    }

    /// The game that keeps it while its event runs.
    pub(super) fn event_host(&self) -> Option<PlayerId> {
        match self.origin {
            Origin::Event { host, .. } => Some(host),
            _ => None,
        }
    }

    /// Whether the game itself made it: the streets' own, or a street event's. Resources are not
    /// told of those as they come, change hands and go: there are many.
    pub(crate) fn of_the_game(&self) -> bool {
        self.ambient() || self.event().is_some()
    }

    /// Its event is over: it is the streets' own from now on.
    pub(crate) fn join_streets(&mut self) {
        if let Origin::Event { host, .. } = self.origin {
            self.origin = Origin::Street(host);
            self.idle_since = None;
        }
    }

    /// What it counts against among the streets' limits: a car's lane follows its parked flag.
    pub(crate) fn lane(&self) -> Option<super::limits::Lane> {
        super::limits::Lane::of(self.kind, self.body.flags)
    }

    /// Whether `player`'s game lost it within [`LOST_BLOCK`](super::lost::LOST_BLOCK) (`Registry::lost`): it is not
    /// handed back to that game until then.
    pub(crate) fn lost_by(&self, player: PlayerId) -> bool {
        self.lost.iter().any(|(by, _)| *by == player)
    }

    /// The whole entity, as a view carries it.
    pub(crate) fn packed(&self) -> PackedEntity {
        PackedEntity {
            kind: self.kind.code() | self.kind_flags(),
            model: self.model,
            body: self.body,
            simulator: self.simulator.map_or(0, PlayerId::get),
            generation: self.generation,
            take: self.take,
            seats: self
                .seats
                .iter()
                .map(|(seat, player)| (*seat, player.get()))
                .collect(),
            detail: self.detail.clone(),
        }
    }

    /// What a view's kind byte says besides the kind.
    fn kind_flags(&self) -> u8 {
        match self.origin {
            Origin::Street(_) => STREET,
            Origin::Event { .. } => EVENT,
            Origin::Resource(_) | Origin::Player(_) => 0,
        }
    }

    /// Give it to `simulator` (or nobody): a new generation, whose reports alone count.
    pub(super) fn hand_to(&mut self, simulator: Option<PlayerId>) -> Option<Happening> {
        if self.simulator == simulator {
            return None;
        }
        let from = self.simulator;
        self.simulator = simulator;
        self.generation = self.generation.wrapping_add(1).max(1);
        self.take = Take::ALL;
        self.reported = None;
        self.track.restart();
        self.watch.restart();
        if simulator.is_some() {
            self.go_on();
        }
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
    /// The cells of the streets `player`'s game populates changed, their limits did or the
    /// places kept clear did: its game is told (the order `streets`).
    Populate {
        player: PlayerId,
        cells: Vec<(i32, i32)>,
        limits: crate::world::entities::limits::Limits,
        clear: Vec<romevi_session::order::ClearZone>,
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
