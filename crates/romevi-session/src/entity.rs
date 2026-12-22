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

/// The longest animation dictionary or clip name a task carries: the game's longest dictionary
/// name is 120 characters and its longest clip name 108.
pub const MAX_ANIMATION_TEXT: usize = 128;

/// Whether `text` may name an animation: 1 to [`MAX_ANIMATION_TEXT`] printable ASCII characters.
pub fn animation_text(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= MAX_ANIMATION_TEXT
        && text.bytes().all(|b| b.is_ascii_graphic())
}

/// What a resource tells a ped to do, run by its simulating game. Coordinates travel as f32
/// bits, speeds in centimetres a second, so a task compares exactly on both ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Task {
    /// Stand where it is (no task).
    Stand,
    /// Walk about.
    Wander,
    /// Go to a point.
    GoTo { to: [u32; 3], speed: u16 },
    /// Follow a player (their id) or an entity (its id), keeping an offset in centimetres.
    Follow {
        target: u64,
        offset: [i16; 3],
        speed: u16,
    },
    /// Get into a seat of a shared vehicle.
    EnterVehicle { vehicle: EntityId, seat: i8 },
    /// Get out of a shared vehicle.
    LeaveVehicle { vehicle: EntityId },
    /// Play an animation: `duration` in milliseconds (-1: as long as it lasts), the game's three
    /// flag sets as they are: `flags` its animation flags (`eAnimFlags`), `ai_flags` its
    /// animation task's (`eTaskAnimationAiFlags`, the game's `AiFlags`; 0 none) and `ik_flags`
    /// its IK flags (`eIkControlFlags`; 0 none), and how long it blends in and out, in
    /// milliseconds (at most [`crate::clip::MAX_BLEND_MS`]).
    Animation {
        dictionary: String,
        name: String,
        flags: i32,
        duration: i32,
        ai_flags: i32,
        ik_flags: i32,
        blend_in_ms: u16,
        blend_out_ms: u16,
    },
    /// Fight a player (their id) or a ped (its id).
    Combat { target: u64 },
}

impl Task {
    pub const fn code(&self) -> u8 {
        match self {
            Self::Stand => 0,
            Self::Wander => 1,
            Self::GoTo { .. } => 2,
            Self::Follow { .. } => 3,
            Self::EnterVehicle { .. } => 4,
            Self::LeaveVehicle { .. } => 5,
            Self::Animation { .. } => 6,
            Self::Combat { .. } => 7,
        }
    }

    /// The word scripts and the log use.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Stand => "stand",
            Self::Wander => "wander",
            Self::GoTo { .. } => "goTo",
            Self::Follow { .. } => "follow",
            Self::EnterVehicle { .. } => "enterVehicle",
            Self::LeaveVehicle { .. } => "leaveVehicle",
            Self::Animation { .. } => "animation",
            Self::Combat { .. } => "combat",
        }
    }

    /// Go to `to` at `speed` metres a second; `None` for a point off the map.
    pub fn go_to(to: [f32; 3], speed: f32) -> Option<Self> {
        on_map(to).then(|| Self::GoTo {
            to: to.map(f32::to_bits),
            speed: speed_code(speed),
        })
    }

    /// Follow `target` at `offset` metres from it.
    pub fn follow(target: u64, offset: [f32; 3], speed: f32) -> Option<Self> {
        (target != 0 && offset.iter().all(|v| v.is_finite())).then(|| Self::Follow {
            target,
            offset: offset.map(centi),
            speed: speed_code(speed),
        })
    }

    /// Whether every part stands for a real task.
    pub fn valid(&self) -> bool {
        match self {
            Self::GoTo { to, .. } => on_map(to.map(f32::from_bits)),
            Self::Follow { target, .. } | Self::Combat { target } => *target != 0,
            Self::EnterVehicle { seat, .. } => (crate::DRIVER..=crate::MAX_SEAT).contains(seat),
            Self::Animation {
                dictionary,
                name,
                blend_in_ms,
                blend_out_ms,
                ..
            } => {
                animation_text(dictionary)
                    && animation_text(name)
                    && (*blend_in_ms).max(*blend_out_ms) <= crate::clip::MAX_BLEND_MS
            }
            Self::Stand | Self::Wander | Self::LeaveVehicle { .. } => true,
        }
    }
}

fn on_map(at: [f32; 3]) -> bool {
    at.iter().all(|v| v.is_finite() && v.abs() <= MAP_LIMIT)
}

/// The speed code of a speed that is not a number: 1 m/s.
const DEFAULT_SPEED_CODE: u16 = 100;

/// Metres a second as centimetres a second, at most 65 m/s; a speed that is not a number is 1.
fn speed_code(speed: f32) -> u16 {
    if speed.is_finite() {
        (speed * HUNDREDTHS).round().clamp(0.0, f32::from(u16::MAX)) as u16
    } else {
        DEFAULT_SPEED_CODE
    }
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
    pub const KNOWN: u8 = (1 << 3) - 1;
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
}

impl ObjectDetail {
    /// An object of `role` with `flags`, not a door of the door system.
    pub const fn new(role: Role, flags: u8) -> Self {
        Self {
            role,
            flags,
            door: 0,
        }
    }
}

/// What the server decided of a vehicle besides its seats: the station its radio plays
/// ([`crate::radio`], protocol 20) and its [`vehicle_flag`]s (protocol 27). A vehicle with nothing
/// decided has [`Detail::None`], which views carry as a radio of [`crate::radio::UNKNOWN`] and no
/// flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VehicleDetail {
    /// [`crate::radio`]: the station's hash, `OFF`, `SERVER`, or `UNKNOWN` when only flags were
    /// decided.
    pub radio: u32,
    /// [`vehicle_flag`] bits.
    pub flags: u8,
}

/// What the server decided of a vehicle, as bits of [`VehicleDetail::flags`].
pub mod vehicle_flag {
    /// An emergency vehicle: every game's traffic gives way to it as to a car with its siren
    /// on, whether or not its siren sounds.
    pub const EMERGENCY: u8 = 1 << 0;
    /// Every flag this protocol knows; others are dropped when a detail is read.
    pub const KNOWN: u8 = (1 << 1) - 1;
}

/// What views carry of an entity beside its body: a vehicle's seats are
/// ([`PackedEntity::seats`]); its radio, when one was decided, is [`Detail::Vehicle`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Detail {
    #[default]
    None,
    Vehicle(VehicleDetail),
    Ped(PedDetail),
    Object(ObjectDetail),
}

impl Detail {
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
        match self {
            Self::Vehicle(vehicle) => vehicle.radio,
            _ => crate::radio::UNKNOWN,
        }
    }

    /// A vehicle's [`vehicle_flag`]s: none when nothing was decided.
    pub fn vehicle_flags(&self) -> u8 {
        match self {
            Self::Vehicle(vehicle) => vehicle.flags,
            _ => 0,
        }
    }

    /// The detail of a vehicle whose radio is `radio`, with no flags.
    pub fn with_radio(radio: u32) -> Self {
        Self::vehicle(radio, 0)
    }

    /// The detail of a vehicle whose radio is `radio` and whose [`vehicle_flag`]s are `flags`
    /// (those this protocol does not know dropped): none for [`crate::radio::UNKNOWN`] and no
    /// flags.
    pub fn vehicle(radio: u32, flags: u8) -> Self {
        let flags = flags & vehicle_flag::KNOWN;
        if radio == crate::radio::UNKNOWN && flags == 0 {
            Self::None
        } else {
            Self::Vehicle(VehicleDetail { radio, flags })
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
    /// What the driver's game shows of the car (lights, siren, horn), as opposed to what the
    /// server decides or keeps (engine, wreck, parked). The server relays these and decides
    /// nothing by them.
    pub const SHOWN: u16 = LIGHTS | SIREN | HIGH_BEAMS | BRAKE_LIGHTS | HAZARD | HORN;
    /// Every flag this protocol knows; others are dropped when a body is read.
    pub const KNOWN: u16 = (1 << 10) - 1;
}

/// A vehicle's doors, as bits of [`Body::doors`]: bit `n` is the game's door `n` open. The game
/// numbers them front left 0, rear left 1, front right 2, rear right 3, the hood 4 and the boot 5
/// (as read on one car: needs checking on others).
pub mod door {
    /// The doors a body carries.
    pub const COUNT: u8 = 6;
    /// Every door bit this protocol knows; others are dropped when a body is read.
    pub const KNOWN: u8 = (1 << COUNT) - 1;
}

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
    pub doors: u8,
    /// A vehicle's broken windows, doors broken off and burst tyres
    /// ([`crate::vehicle_damage`]); 0 for peds and objects.
    pub damage: u32,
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
            damage: 0,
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
    pub doors: u8,
    pub damage: u32,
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
            damage: body.damage & crate::vehicle_damage::KNOWN,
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
            damage: self.damage & crate::vehicle_damage::KNOWN,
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
}

/// Who sits where: the seat ([`crate::DRIVER`] or a passenger seat from 0) and who: a player's
/// id, or a ped's entity id (from [`ENTITY_BASE`]).
pub type Seats = Vec<(i8, u64)>;

/// An entity as a game is told of it: everything a view can carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackedEntity {
    /// [`Kind::code`], with [`STREET`] for the streets' own.
    pub kind: u8,
    pub model: u64,
    pub body: PackedBody,
    /// The player whose game simulates it; 0 for none (it rests where it is).
    pub simulator: u64,
    pub generation: u32,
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
    /// Who sits where: a player, or a ped by its entity id as a `PlayerId` (from
    /// [`ENTITY_BASE`]).
    pub seats: Vec<(i8, crate::PlayerId)>,
    pub detail: Detail,
    /// The streets' own (phase 5): a pedestrian or a car of the shared population.
    pub street: bool,
}

impl Shared {
    /// Read what a view carried.
    pub fn read(id: EntityId, packed: &PackedEntity) -> Result<Self, Error> {
        let kind = Kind::from_code(packed.kind & !STREET).ok_or(Error::BadFrame)?;
        let valid = packed.detail.fits(kind)
            && (kind == Kind::Vehicle || packed.seats.is_empty())
            && packed
                .detail
                .ped()
                .is_none_or(|ped| ped.task.valid() && ped.flags & !ped_flag::KNOWN == 0)
            && packed
                .detail
                .object()
                .is_none_or(|object| object.flags & !object_flag::KNOWN == 0);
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
            seats: packed
                .seats
                .iter()
                .map(|(seat, player)| (*seat, crate::PlayerId::new(*player)))
                .collect(),
            detail: packed.detail.clone(),
            street: packed.kind & STREET != 0,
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
            flags: status::ENGINE | status::LIGHTS | status::PARKED | status::HAZARD | 0x8000,
            doors: 0b10_0101 | 0x80,
            damage: crate::vehicle_damage::window(3) | crate::vehicle_damage::tyre(5) | 1 << 31,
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
        assert_eq!(
            back.flags,
            status::ENGINE | status::LIGHTS | status::PARKED | status::HAZARD
        );
        // The front left and right doors and the boot; a door this protocol does not know goes.
        assert_eq!(back.doors, 0b10_0101);
        // A broken window and a burst tyre; a bit this protocol does not know goes.
        assert_eq!(
            back.damage,
            crate::vehicle_damage::window(3) | crate::vehicle_damage::tyre(5)
        );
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
}
