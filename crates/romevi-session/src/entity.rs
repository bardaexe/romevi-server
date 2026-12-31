// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared entities (protocol 15): the things besides players that every game near them shows,
//! each simulated by one game the server chose.
//!
//! The server keeps the registry: every shared entity has an id the server issued
//! ([`EntityId`], never a game's handle), a kind, a model, the game that simulates it and a
//! `generation` the server raises each time that changes or it overrides the state, so a report
//! from a former simulator, or one from before the override, is dropped. Each game maps ids to
//! its own handles.
//!
//! Three kinds share the registry. **Vehicles** (phase 2): their state ([`Body`]) is what the
//! simulating game reads of its vehicle: where it is, its rotation and velocity, its engine and
//! body health and a few [`status`] flags. **Peds** (phase 4) that resources create: the same
//! body, where `engine` is the ped's health and `body` its armour ([`ped`]), and what the server
//! decided of them ([`PedDetail`]: weapon, relationship group, task). **Objects** (phase 4):
//! props, doors and pickups ([`ObjectDetail`]). A body travels packed ([`PackedBody`]), as a
//! player's state does; the detail travels with it in the views.

use crate::Error;
use crate::inputs::{Inputs, PackedInputs};

mod fall;
mod task;
pub use fall::*;
pub use task::*;

/// Entity ids start here, so a script can tell them from player ids: a player id is always
/// below it.
pub const ENTITY_BASE: u32 = 1 << 20;

/// A shared entity's id, issued by the server and never reused while it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId(u32);

impl EntityId {
    /// The id `value` stands for, if it is one: entity ids are [`ENTITY_BASE`] and up.
    pub const fn new(value: u64) -> Option<Self> {
        if value >= ENTITY_BASE as u64 && value <= u32::MAX as u64 {
            Some(Self(value as u32))
        } else {
            None
        }
    }

    pub const fn get(self) -> u32 {
        self.0
    }
}

impl std::fmt::Display for EntityId {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{}", self.0)
    }
}

/// The bit of a view's kind byte ([`PackedEntity::kind`]) that says the entity is the
/// streets' own (phase 5): a pedestrian or a car of the shared population.
pub const STREET: u8 = 0x80;
/// The bit of a view's kind byte that says the entity is a running street event's (protocol 42):
/// its host's game simulates it with the event's own script.
pub const EVENT: u8 = 0x40;
/// The bits of a view's kind byte that are no part of [`Kind::code`].
const KIND_FLAGS: u8 = STREET | EVENT;

/// What an entity is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Vehicle,
    Ped,
    Object,
}

impl Kind {
    pub const fn code(self) -> u8 {
        match self {
            Self::Vehicle => 1,
            Self::Ped => 2,
            Self::Object => 3,
        }
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Vehicle),
            2 => Some(Self::Ped),
            3 => Some(Self::Object),
            _ => None,
        }
    }

    /// The word scripts and the log use.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Vehicle => "vehicle",
            Self::Ped => "ped",
            Self::Object => "object",
        }
    }
}

/// A ped's state, as a [`Body`] carries it: `engine` is its health (0 to 1000), `body` its
/// armour (0 to 1000), and these flags.
pub mod ped {
    /// Dead. The same bit as a vehicle's wreck, and as sticky.
    pub const DEAD: u16 = super::status::DESTROYED;
    /// Lies limp, knocked down, as its simulating game has it: every copy lies too.
    pub const LIMP: u16 = 1 << 1;
    /// Out of the seat the server gave it, as its simulating game has it (thrown off, or got out):
    /// the server frees the seat. Only in a report.
    pub const UNSEATED: u16 = 1 << 2;
    /// The most health or armour a ped's body carries.
    pub const MAX_HEALTH: f32 = 1000.0;
    /// A ped's maximum health unless a resource sets another.
    pub const DEFAULT_MAX_HEALTH: u16 = 200;
}

/// What the server decided of a ped, as bits of [`PedDetail::flags`].
pub mod ped_flag {
    /// Takes no damage from anyone (`SetEntityInvincible`).
    pub const INVINCIBLE: u8 = 1 << 0;
    /// Does not move (`FreezeEntityPosition`).
    pub const FROZEN: u8 = 1 << 1;
    /// Its simulating game said the task ended: a new simulator does not start it again.
    pub const TASK_ENDED: u8 = 1 << 2;
    pub const KNOWN: u8 = (1 << 3) - 1;
}

/// What the server holds of a player's own body, as bits of the order `condition`
/// ([`crate::order::Condition`]): the ped's bit values, for the same meaning.
pub mod player_flag {
    /// Nothing in the world hurts them: the referee refuses every hit, explosion and fire on
    /// them, and their own game takes no damage.
    pub const INVINCIBLE: u8 = super::ped_flag::INVINCIBLE;
    /// Their game holds them where they are, and the vehicle they drive.
    pub const FROZEN: u8 = super::ped_flag::FROZEN;
    /// Resources keep them in the game's own handcuffs (protocol 43). Players have no
    /// [`super::ped_flag::TASK_ENDED`], and its bit stays free here.
    pub const CUFFED: u8 = 1 << 3;
    pub const KNOWN: u8 = INVINCIBLE | FROZEN | CUFFED;
}

/// A ped as the server decided it: what views carry beside its body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PedDetail {
    /// The weapon in its hands (its hash; 0 none).
    pub weapon: u32,
    /// Its relationship group (the group's hash; 0 the game's own for the model).
    pub group: u32,
    pub max_health: u16,
    /// [`ped_flag`] bits.
    pub flags: u8,
    pub task: Task,
    /// Raised with every task a resource gives, so the simulating game starts the new one.
    pub task_number: u16,
}

impl Default for PedDetail {
    fn default() -> Self {
        Self {
            weapon: 0,
            group: 0,
            max_health: ped::DEFAULT_MAX_HEALTH,
            flags: 0,
            task: Task::Stand,
            task_number: 0,
        }
    }
}

/// What an object is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    /// A prop a resource placed: frozen, or physical and simulated by a nearby game.
    Prop,
    /// A door of the map (its model, near its position) whose lock the server holds.
    Door,
    /// A pickup: taken once, as the server decides.
    Pickup,
}

impl Role {
    pub const fn code(self) -> u8 {
        match self {
            Self::Prop => 0,
            Self::Door => 1,
            Self::Pickup => 2,
        }
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Prop),
            1 => Some(Self::Door),
            2 => Some(Self::Pickup),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Prop => "prop",
            Self::Door => "door",
            Self::Pickup => "pickup",
        }
    }
}

/// What the server decided of an object, as bits of [`ObjectDetail::flags`].
pub mod object_flag {
    /// Does not move: nobody simulates it.
    pub const FROZEN: u8 = 1 << 0;
    /// A door that is locked.
    pub const LOCKED: u8 = 1 << 1;
    /// A pickup that was taken and has not come back.
    pub const HIDDEN: u8 = 1 << 2;
    /// Nothing collides with it (protocol 39).
    pub const NO_COLLISION: u8 = 1 << 3;
    pub const KNOWN: u8 = (1 << 4) - 1;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectDetail {
    pub role: Role,
    /// [`object_flag`] bits.
    pub flags: u8,
    /// A door's hash in the game's door system: the one the resource chose
    /// (a hash of the name `Door.Add` gave it); 0 for an object that is not a
    /// door. The door itself is the map's: its model (the entity's) near its position.
    pub door: u32,
    /// A door the server holds open or shut (protocol 40); none: opening it is each game's own.
    pub held: Option<crate::held_door::Held>,
}

impl ObjectDetail {
    /// An object of `role` with `flags`, not a door of the door system.
    pub const fn new(role: Role, flags: u8) -> Self {
        Self {
            role,
            flags,
            door: 0,
            held: None,
        }
    }
}

/// What the server decided of a vehicle besides its seats: the station its radio plays
/// ([`crate::radio`], protocol 20), whether it is an emergency vehicle (protocol 27), and its
/// engine lock, dirt and plate (protocol 29), its broken parts (protocol 34), and whether it is
/// fireproof (protocol 36), held in place or invincible (protocol 39), how it drives
/// (protocol 40), and whether its alarm sounds and what is in
/// its tank (protocol 42). A vehicle with nothing decided
/// (every field at its default) has [`Detail::None`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VehicleDetail {
    /// [`crate::radio`]: the station's hash, `OFF`, `SERVER`, or `UNKNOWN` (nothing to follow).
    pub radio: u32,
    /// An emergency vehicle: every game's traffic gives way to it as to a car with its siren
    /// on, whether or not its siren sounds.
    pub emergency: bool,
    /// The engine stays off until a resource unlocks it.
    pub engine_locked: bool,
    /// It neither catches fire nor blows up of itself: every game keeps its copy's engine from
    /// burning and its petrol tank from bursting (protocol 36). It still takes damage.
    pub fireproof: bool,
    /// Held where it is (protocol 39): no game's physics or driver moves it.
    pub frozen: bool,
    /// Nothing damages it (protocol 39): no game's collisions, shots or blasts.
    pub invincible: bool,
    /// Its alarm sounds (protocol 42): every game that shows it sounds its copy's alarm. A game
    /// near it said one went off, or a resource started it; the server ends it.
    pub alarm: bool,
    /// How a resource changed the way it drives (protocol 40).
    pub handling: crate::handling::Handling,
    /// Dirt in steps of 1/[`DIRT_STEPS`] (0 clean, [`DIRT_STEPS`] the most); none: not known yet.
    pub dirt: Option<u8>,
    /// What is in its tank (protocol 42), in steps of 1/[`FUEL_STEPS`] (0 empty, [`FUEL_STEPS`]
    /// full); none: not known yet, or it has no tank.
    pub fuel: Option<u8>,
    /// The plate's text; none: not known yet.
    pub plate: Option<crate::plate::Plate>,
    /// Its broken doors, tyres and windows, and how often it was repaired.
    pub condition: crate::condition::VehicleCondition,
}

impl Default for VehicleDetail {
    /// Nothing decided: the radio unknown, an ordinary car, its engine free, not fireproof, its
    /// alarm silent, no dirt, fuel or plate known, every part whole and never repaired.
    fn default() -> Self {
        Self {
            radio: crate::radio::UNKNOWN,
            emergency: false,
            engine_locked: false,
            fireproof: false,
            frozen: false,
            invincible: false,
            alarm: false,
            handling: crate::handling::Handling::default(),
            dirt: None,
            fuel: None,
            plate: None,
            condition: crate::condition::VehicleCondition::default(),
        }
    }
}

pub use crate::dirt::{DIRT_STEPS, dirt_level, dirt_steps};
pub use crate::fuel::{FUEL_STEPS, fuel_level, fuel_steps};

/// What views carry of an entity beside its body: a vehicle's seats are
/// ([`PackedEntity::seats`]); its radio, emergency mark, engine lock, alarm, dirt, plate and
/// broken parts, when any was decided, are
/// [`Detail::Vehicle`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Detail {
    #[default]
    None,
    Vehicle(VehicleDetail),
    Ped(PedDetail),
    Object(ObjectDetail),
}

impl Detail {
    /// Whether some game simulates an entity decided like this: not a frozen prop, a door or a
    /// pickup, where the server's state is all there is.
    pub fn is_simulated(&self) -> bool {
        self.object().is_none_or(|object| {
            object.role == Role::Prop && object.flags & object_flag::FROZEN == 0
        })
    }

    /// Whether this is the detail an entity of `kind` has.
    pub fn fits(&self, kind: Kind) -> bool {
        matches!(
            (kind, self),
            (Kind::Vehicle, Self::None | Self::Vehicle(_))
                | (Kind::Ped, Self::Ped(_))
                | (Kind::Object, Self::Object(_))
        )
    }

    /// A vehicle's radio as views carry it: [`crate::radio::UNKNOWN`] when nothing was decided.
    pub fn radio(&self) -> u32 {
        self.vehicle_detail().radio
    }

    /// What the server decided of a vehicle: the defaults for [`Detail::None`] (and for a ped's
    /// or an object's detail).
    pub fn vehicle_detail(&self) -> VehicleDetail {
        match self {
            Self::Vehicle(vehicle) => *vehicle,
            _ => VehicleDetail::default(),
        }
    }

    /// The detail of a vehicle with `vehicle` decided: none when every field is at its default.
    pub fn vehicle(vehicle: VehicleDetail) -> Self {
        if vehicle == VehicleDetail::default() {
            Self::None
        } else {
            Self::Vehicle(vehicle)
        }
    }

    pub fn ped(&self) -> Option<&PedDetail> {
        match self {
            Self::Ped(detail) => Some(detail),
            _ => None,
        }
    }

    pub fn object(&self) -> Option<&ObjectDetail> {
        match self {
            Self::Object(detail) => Some(detail),
            _ => None,
        }
    }
}

/// A vehicle's state, as bits of [`Body::flags`].
pub mod status {
    /// The engine runs.
    pub const ENGINE: u16 = 1 << 0;
    /// The headlights are on.
    pub const LIGHTS: u16 = 1 << 1;
    /// The siren is on: its lights and, unless [`SIREN_MUTED`], its sound.
    pub const SIREN: u16 = 1 << 2;
    /// Wrecked: it does not drive any more.
    pub const DESTROYED: u16 = 1 << 3;
    /// Parked: nobody in it, the engine off, at rest. Set by the game that proposed it from the
    /// streets, and kept by the game that simulates it while that holds.
    pub const PARKED: u16 = 1 << 4;
    /// The high beams are on.
    pub const HIGH_BEAMS: u16 = 1 << 5;
    /// The brake lights are on.
    pub const BRAKE_LIGHTS: u16 = 1 << 6;
    /// The left indicator flashes; with [`INDICATOR_RIGHT`] too, the hazard lights.
    pub const INDICATOR_LEFT: u16 = 1 << 7;
    /// The right indicator flashes.
    pub const INDICATOR_RIGHT: u16 = 1 << 8;
    /// Both indicators: the hazard lights.
    pub const HAZARD: u16 = INDICATOR_LEFT | INDICATOR_RIGHT;
    /// The horn sounds.
    pub const HORN: u16 = 1 << 9;
    /// With [`SIREN`]: the siren's lights are on and its sound is off. An older game or server drops it.
    pub const SIREN_MUTED: u16 = 1 << 10;
    /// What the driver's game shows of the car (lights, siren, horn), as opposed to what the
    /// server decides or keeps (engine, wreck, parked). The server relays these and decides
    /// nothing by them.
    pub const SHOWN: u16 = LIGHTS | SIREN | SIREN_MUTED | HIGH_BEAMS | BRAKE_LIGHTS | HAZARD | HORN;
    /// Every flag this protocol knows; others are dropped when a body is read.
    pub const KNOWN: u16 = (1 << 11) - 1;
}

/// A vehicle's doors, as bits of [`Body::doors`]: bit `n` is the game's door `n` open. The game
/// numbers them front left 0, rear left 1, front right 2, rear right 3, the hood 4 and the boot 5
/// (as read on one car: needs checking on others); 6 and up are a vehicle's further doors, of which
/// the game's own missions open 17 most often. Protocol 42 carries every number there is: the game
/// keeps a set of doors in 32 bits too, and stops at 32 where it walks them all. A game touches only
/// the doors its copy has.
pub mod door {
    /// The doors a body carries: 0 to 31.
    pub const COUNT: u8 = 32;
    /// Every door bit this protocol knows: all of them.
    pub const KNOWN: u32 = u32::MAX;
}

pub mod take;
pub use take::Take;

/// The farthest from the map's centre a coordinate may be.
pub const MAP_LIMIT: f32 = 30_000.0;
/// An undamaged engine's or body's health.
pub const FULL_HEALTH: f32 = 1000.0;
/// The lowest engine health a body keeps: a burning wreck's.
const MIN_ENGINE_HEALTH: f32 = -4000.0;
/// Hundredths of a unit: the scale of centimetres and centidegrees on the wire.
pub(crate) const HUNDREDTHS: f32 = 100.0;
/// Half a turn in degrees: angles are wrapped into ± this.
pub(crate) const HALF_TURN_DEGREES: f32 = 180.0;
/// A whole turn in degrees.
pub(crate) const FULL_TURN_DEGREES: f32 = 360.0;
/// The largest centidegrees: half a turn.
pub(crate) const MAX_CENTIDEGREES: f32 = HALF_TURN_DEGREES * HUNDREDTHS;
/// The largest hundredths an `i16` carries, both signs alike.
pub(crate) const MAX_CENTI: f32 = i16::MAX as f32;

/// An entity's state as its simulating game has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub position: [f32; 3],
    /// Degrees: pitch, roll and yaw, as the game's script commands take them (rotation order 2).
    pub rotation: [f32; 3],
    /// World velocity in metres a second.
    pub velocity: [f32; 3],
    /// The engine's health (the game's -4000 to 1000) and the body's (0 to 1000).
    pub engine: f32,
    pub body: f32,
    pub flags: u16,
    /// A vehicle's open doors ([`door`]); 0 for peds and objects.
    pub doors: u32,
    /// A vehicle's driver's controls ([`crate::inputs`]); all 0 for peds, objects and vehicles
    /// no one drives.
    pub inputs: Inputs,
}

impl Body {
    /// At rest at `position`, turned `heading` degrees, undamaged.
    pub fn at(position: [f32; 3], heading: f32) -> Self {
        Self {
            position,
            rotation: [0.0, 0.0, heading],
            velocity: [0.0; 3],
            engine: FULL_HEALTH,
            body: FULL_HEALTH,
            flags: 0,
            doors: 0,
            inputs: Inputs::default(),
        }
    }

    /// Finite, and on the map.
    pub fn valid(&self) -> bool {
        let finite = |values: &[f32]| values.iter().all(|value| value.is_finite());
        self.position
            .iter()
            .all(|coordinate| coordinate.is_finite() && coordinate.abs() <= MAP_LIMIT)
            && finite(&self.rotation)
            && finite(&self.velocity)
            && finite(&[self.engine, self.body])
    }

    /// The heading, in degrees.
    pub fn heading(&self) -> f32 {
        self.rotation[2]
    }
}

/// A body as it travels: what both ends compare and keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PackedBody {
    pub position: [u32; 3],
    /// Hundredths of a degree, within ±180°.
    pub rotation: [i16; 3],
    /// Centimetres a second.
    pub velocity: [i16; 3],
    pub engine: i16,
    pub body: u16,
    pub flags: u16,
    pub doors: u32,
    pub inputs: PackedInputs,
}

/// Hundredths of a degree, wrapped into ±180°.
pub(crate) fn centidegrees(value: f32) -> i16 {
    let wrapped = (value + HALF_TURN_DEGREES).rem_euclid(FULL_TURN_DEGREES) - HALF_TURN_DEGREES;
    (wrapped * HUNDREDTHS)
        .round()
        .clamp(-MAX_CENTIDEGREES, MAX_CENTIDEGREES) as i16
}

/// Centimetres a second, saturating at ±327 m/s.
pub(crate) fn centi(value: f32) -> i16 {
    (value * HUNDREDTHS).round().clamp(-MAX_CENTI, MAX_CENTI) as i16
}

impl PackedBody {
    /// Whether it has a speed, or controls a driver holds.
    pub fn moves(&self) -> bool {
        self.velocity != [0; 3] || self.inputs != PackedInputs::default()
    }

    /// It without a speed, its driver's controls let go.
    pub fn at_rest(self) -> Self {
        Self {
            velocity: [0; 3],
            inputs: PackedInputs::default(),
            ..self
        }
    }

    /// It with the speed and the controls of `other`.
    pub fn moving_as(self, other: &Self) -> Self {
        Self {
            velocity: other.velocity,
            inputs: other.inputs,
            ..self
        }
    }

    /// Quantize a body; one that is not [`Body::valid`] is refused.
    pub fn pack(body: &Body) -> Result<Self, Error> {
        if !body.valid() {
            return Err(Error::BadFrame);
        }
        Ok(Self {
            position: body.position.map(f32::to_bits),
            rotation: body.rotation.map(centidegrees),
            velocity: body.velocity.map(centi),
            engine: body.engine.round().clamp(MIN_ENGINE_HEALTH, FULL_HEALTH) as i16,
            body: body.body.round().clamp(0.0, FULL_HEALTH) as u16,
            flags: body.flags & status::KNOWN,
            doors: body.doors & door::KNOWN,
            inputs: PackedInputs::pack(&body.inputs),
        })
    }

    /// The body this stands for; a non-finite or off-map position is refused.
    pub fn unpack(&self) -> Result<Body, Error> {
        let body = Body {
            position: self.position.map(f32::from_bits),
            rotation: self.rotation.map(|v| f32::from(v) / HUNDREDTHS),
            velocity: self.velocity.map(|v| f32::from(v) / HUNDREDTHS),
            engine: f32::from(self.engine),
            body: f32::from(self.body),
            flags: self.flags & status::KNOWN,
            doors: self.doors & door::KNOWN,
            inputs: self.inputs.unpack(),
        };
        if body.valid() {
            Ok(body)
        } else {
            Err(Error::BadFrame)
        }
    }

    pub fn position(&self) -> [f32; 3] {
        self.position.map(f32::from_bits)
    }

    /// Its velocity, in metres a second.
    pub fn velocity(&self) -> [f32; 3] {
        self.velocity.map(|v| f32::from(v) / HUNDREDTHS)
    }
}

/// Who sits where: the seat ([`crate::DRIVER`] or a passenger seat from 0) and who: a player's
/// id, or a ped's entity id (from [`ENTITY_BASE`]).
pub type Seats = Vec<(i8, u64)>;

/// An entity as a game is told of it: everything a view can carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackedEntity {
    /// [`Kind::code`], with [`STREET`] for the streets' own and [`EVENT`] for a running event's
    /// ([`packed_kind`] reads it).
    pub kind: u8,
    pub model: u64,
    pub body: PackedBody,
    /// The player whose game simulates it; 0 for none (it rests where it is).
    pub simulator: u64,
    pub generation: u32,
    /// What its simulating game takes up of `body` at this generation.
    pub take: Take,
    /// Seat by seat, in order (vehicles).
    pub seats: Seats,
    /// What the server decided of a ped or an object.
    pub detail: Detail,
}

/// What a simulating game reports of an entity it simulates: the generation it was given, and
/// the state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    pub id: EntityId,
    pub generation: u32,
    pub body: PackedBody,
}

/// An entity as a game shows it, read from the views.
#[derive(Clone, Debug, PartialEq)]
pub struct Shared {
    pub id: EntityId,
    pub kind: Kind,
    pub model: u64,
    pub body: Body,
    /// The player whose game simulates it, if any.
    pub simulator: Option<crate::PlayerId>,
    pub generation: u32,
    /// What its simulating game takes up of `body` at this generation.
    pub take: Take,
    /// Who sits where: a player, or a ped by its entity id as a `PlayerId` (from
    /// [`ENTITY_BASE`]).
    pub seats: Vec<(i8, crate::PlayerId)>,
    pub detail: Detail,
    /// The streets' own (phase 5): a pedestrian or a car of the shared population.
    pub street: bool,
    /// A running street event's (protocol 42).
    pub event: bool,
}

/// What an entity is, by a view's kind byte.
pub fn packed_kind(kind: u8) -> Option<Kind> {
    Kind::from_code(kind & !KIND_FLAGS)
}

impl Shared {
    /// Whether it waits for a game to simulate it: one would, and none does now. Its copies are
    /// held where they are. What nobody ever simulates (a frozen prop, a door, a pickup) does not
    /// wait.
    pub fn waits(&self) -> bool {
        self.simulator.is_none() && self.detail.is_simulated()
    }

    /// Read what a view carried.
    pub fn read(id: EntityId, packed: &PackedEntity) -> Result<Self, Error> {
        let kind = packed_kind(packed.kind).ok_or(Error::BadFrame)?;
        let valid = packed.detail.fits(kind)
            && (kind == Kind::Vehicle || packed.seats.is_empty())
            && packed
                .detail
                .ped()
                .is_none_or(|ped| ped.task.valid() && ped.flags & !ped_flag::KNOWN == 0)
            && packed
                .detail
                .object()
                .is_none_or(|object| object.flags & !object_flag::KNOWN == 0)
            && packed.take.valid();
        if !valid {
            return Err(Error::BadFrame);
        }
        Ok(Self {
            id,
            kind,
            model: packed.model,
            body: packed.body.unpack()?,
            simulator: (packed.simulator != 0).then(|| crate::PlayerId::new(packed.simulator)),
            generation: packed.generation,
            take: packed.take,
            seats: packed
                .seats
                .iter()
                .map(|(seat, player)| (*seat, crate::PlayerId::new(*player)))
                .collect(),
            detail: packed.detail.clone(),
            street: packed.kind & STREET != 0,
            event: packed.kind & EVENT != 0,
        })
    }

    /// The vehicle and seat ped `ped` has among `entities`, if any.
    pub fn seat_of_ped(entities: &[Shared], ped: EntityId) -> Option<(EntityId, i8)> {
        let me = crate::PlayerId::new(u64::from(ped.get()));
        entities
            .iter()
            .find_map(|entity| entity.seat_of(me).map(|seat| (entity.id, seat)))
    }

    /// The seat `player` has in it, if any.
    pub fn seat_of(&self, player: crate::PlayerId) -> Option<i8> {
        self.seats
            .iter()
            .find(|(_, sitting)| *sitting == player)
            .map(|(seat, _)| *seat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_animation_takes_the_game_s_longest_names_and_blends_up_to_the_limit() {
        let animation = |dictionary: usize, name: usize, blend: u16| Task::Animation {
            dictionary: "d".repeat(dictionary),
            name: "c".repeat(name),
            flags: 0,
            duration: -1,
            ai_flags: 0,
            ik_flags: 0,
            blend_in_ms: blend,
            blend_out_ms: 0,
        };
        // The game's longest dictionary name is 120 characters, its longest clip name 108.
        assert!(animation(120, 108, crate::clip::MAX_BLEND_MS).valid());
        assert!(animation(MAX_ANIMATION_TEXT, MAX_ANIMATION_TEXT, 0).valid());
        assert!(!animation(MAX_ANIMATION_TEXT + 1, 1, 0).valid());
        assert!(!animation(1, MAX_ANIMATION_TEXT + 1, 0).valid());
        assert!(!animation(1, 1, crate::clip::MAX_BLEND_MS + 1).valid());
        assert!(!animation_text("two words"));
    }

    #[test]
    fn ids_are_apart_from_player_ids() {
        assert_eq!(EntityId::new(5), None);
        assert_eq!(
            EntityId::new(u64::from(ENTITY_BASE)).map(EntityId::get),
            Some(ENTITY_BASE)
        );
        assert_eq!(EntityId::new(u64::from(u32::MAX) + 1), None);
    }

    #[test]
    fn a_body_survives_packing_within_its_quantum() {
        let body = Body {
            position: [100.5, -2000.25, 31.0],
            rotation: [1.5, -0.25, 179.99],
            velocity: [20.0, -3.33, 0.0],
            engine: 999.6,
            body: 512.2,
            flags: status::ENGINE
                | status::LIGHTS
                | status::PARKED
                | status::HAZARD
                | status::SIREN
                | status::SIREN_MUTED
                | 1 << 11
                | 0x8000,
            doors: 0x8002_0041,
            inputs: Inputs {
                steering: 0.5,
                throttle: -1.0,
                brake: 1.0,
                handbrake: true,
            },
        };
        let packed = PackedBody::pack(&body).unwrap();
        let back = packed.unpack().unwrap();
        assert_eq!(back.position, body.position);
        assert!((back.rotation[2] - 179.99).abs() < 0.01);
        assert!((back.velocity[1] + 3.33).abs() < 0.01);
        assert_eq!((back.engine, back.body), (1000.0, 512.0));
        // The muted siren travels; bit 11 and above are dropped.
        assert_eq!(
            back.flags,
            status::ENGINE
                | status::LIGHTS
                | status::PARKED
                | status::HAZARD
                | status::SIREN
                | status::SIREN_MUTED
        );
        assert_ne!(status::SHOWN & status::SIREN_MUTED, 0, "relayed as shown");
        // The front left door, door 6, door 17 and door 31: every door id travels.
        assert_eq!(back.doors, 0x8002_0041);
        assert_eq!(back.inputs.throttle, -1.0);
        assert!(back.inputs.handbrake && (back.inputs.steering - 0.5).abs() < 0.01);
        assert_eq!(PackedBody::pack(&back).unwrap(), packed);
        for bad in [
            Body {
                position: [f32::NAN, 0.0, 0.0],
                ..body
            },
            Body {
                position: [40_000.0, 0.0, 0.0],
                ..body
            },
            Body {
                engine: f32::INFINITY,
                ..body
            },
        ] {
            assert!(PackedBody::pack(&bad).is_err());
        }
    }

    #[test]
    fn a_body_of_a_map_far_from_the_game_s_own_world_is_valid() {
        let body = Body::at([29_000.0, -29_000.0, 50.0], 0.0);
        assert!(body.valid());
    }

    #[test]
    fn a_body_is_valid_on_the_map_and_finite() {
        let body = Body::at([MAP_LIMIT, -MAP_LIMIT, 0.0], 90.0);
        assert!(body.valid());
        for axis in 0..3 {
            let mut off = body;
            off.position = [0.0; 3];
            off.position[axis] = 30_000.5;
            assert!(!off.valid(), "{axis}");
        }
        let nan = f32::NAN;
        for bad in [
            Body {
                rotation: [0.0, nan, 0.0],
                ..body
            },
            Body {
                velocity: [0.0, 0.0, nan],
                ..body
            },
            Body {
                engine: nan,
                ..body
            },
            Body { body: nan, ..body },
        ] {
            assert!(!bad.valid(), "{bad:?}");
        }
        // Flags are not looked at.
        assert!(
            Body {
                flags: 0xFFFF,
                ..body
            }
            .valid()
        );
    }
    #[test]
    fn only_what_a_game_would_simulate_waits_for_one() {
        let shared = |detail: Detail, simulator: Option<u64>| Shared {
            id: EntityId::new(u64::from(ENTITY_BASE)).unwrap(),
            kind: Kind::Object,
            model: 7,
            body: Body::at([0.0; 3], 0.0),
            simulator: simulator.map(crate::PlayerId::new),
            generation: 1,
            take: Take::ALL,
            seats: Vec::new(),
            detail,
            street: false,
            event: false,
        };
        let object = |role, flags| Detail::Object(ObjectDetail::new(role, flags));
        for detail in [
            Detail::None,
            Detail::Ped(PedDetail::default()),
            object(Role::Prop, 0),
        ] {
            assert!(shared(detail.clone(), None).waits());
            assert!(!shared(detail, Some(3)).waits());
        }
        for detail in [
            object(Role::Prop, object_flag::FROZEN),
            object(Role::Door, 0),
            object(Role::Pickup, 0),
        ] {
            assert!(!shared(detail, None).waits());
        }
    }
}
