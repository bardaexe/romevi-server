//! Shared entities (protocol 15): the things besides players that every game near them shows,
//! each simulated by one game the server chose.
//!
//! The server keeps the registry: every shared entity has an id the server issued
//! ([`EntityId`], never a game's handle), a kind, a model, the game that simulates it and a
//! `generation` the server raises each time that changes or it overrides the state, so a report
//! from a former simulator, or one from before the override, is dropped. Each game maps ids to
//! its own handles.
//!
//! Phase 2 has one kind, vehicles. Their state ([`Body`]) is what the simulating game reads of
//! its vehicle: where it is, its rotation and velocity, its engine and body health and a few
//! [`status`] flags. It travels packed ([`PackedBody`]), as a player's state does.

use crate::Error;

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

/// What an entity is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Vehicle,
}

impl Kind {
    pub const fn code(self) -> u8 {
        match self {
            Self::Vehicle => 1,
        }
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Vehicle),
            _ => None,
        }
    }

    /// The word scripts and the log use.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Vehicle => "vehicle",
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
    /// Every flag this protocol knows; others are dropped when a body is read.
    pub const KNOWN: u16 = (1 << 4) - 1;
}

/// The farthest from the map's centre a coordinate may be.
pub const MAP_LIMIT: f32 = 30_000.0;

/// An entity's state as its simulating game has it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub position: [f32; 3],
    /// In degrees, as the game's script commands give it (rotation order 2): pitch, roll, yaw.
    pub rotation: [f32; 3],
    /// World velocity in metres a second.
    pub velocity: [f32; 3],
    /// The engine's health (the game's -4000 to 1000) and the body's (0 to 1000).
    pub engine: f32,
    pub body: f32,
    pub flags: u16,
}

impl Body {
    /// At rest at `position`, turned `heading` degrees, undamaged.
    pub fn at(position: [f32; 3], heading: f32) -> Self {
        Self {
            position,
            rotation: [0.0, 0.0, heading],
            velocity: [0.0; 3],
            engine: 1000.0,
            body: 1000.0,
            flags: 0,
        }
    }

    /// Finite, and on the map.
    pub fn valid(&self) -> bool {
        self.position
            .iter()
            .all(|v| v.is_finite() && v.abs() <= MAP_LIMIT)
            && self
                .rotation
                .iter()
                .chain(&self.velocity)
                .chain([&self.engine, &self.body])
                .all(|v| v.is_finite())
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
}

/// Hundredths of a degree, wrapped into ±180°.
pub(crate) fn centidegrees(value: f32) -> i16 {
    let wrapped = (value + 180.0).rem_euclid(360.0) - 180.0;
    (wrapped * 100.0).round().clamp(-18000.0, 18000.0) as i16
}

/// Centimetres a second, saturating at ±327 m/s.
pub(crate) fn centi(value: f32) -> i16 {
    (value * 100.0).round().clamp(-32767.0, 32767.0) as i16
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
            engine: body.engine.round().clamp(-4000.0, 1000.0) as i16,
            body: body.body.round().clamp(0.0, 1000.0) as u16,
            flags: body.flags & status::KNOWN,
        })
    }

    /// The body this stands for; a non-finite or off-map position is refused.
    pub fn unpack(&self) -> Result<Body, Error> {
        let body = Body {
            position: self.position.map(f32::from_bits),
            rotation: self.rotation.map(|v| f32::from(v) / 100.0),
            velocity: self.velocity.map(|v| f32::from(v) / 100.0),
            engine: f32::from(self.engine),
            body: f32::from(self.body),
            flags: self.flags & status::KNOWN,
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

/// Who sits where: the seat ([`crate::DRIVER`] or a passenger seat from 0) and the player.
pub type Seats = Vec<(i8, u64)>;

/// An entity as a game is told of it: everything a view can carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackedEntity {
    pub kind: u8,
    pub model: u64,
    pub body: PackedBody,
    /// The player whose game simulates it; 0 for none (it rests where it is).
    pub simulator: u64,
    pub generation: u32,
    /// Seat by seat, in order.
    pub seats: Seats,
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
    pub seats: Vec<(i8, crate::PlayerId)>,
}

impl Shared {
    /// Read what a view carried.
    pub fn read(id: EntityId, packed: &PackedEntity) -> Result<Self, Error> {
        Ok(Self {
            id,
            kind: Kind::from_code(packed.kind).ok_or(Error::BadFrame)?,
            model: packed.model,
            body: packed.body.unpack()?,
            simulator: (packed.simulator != 0).then(|| crate::PlayerId::new(packed.simulator)),
            generation: packed.generation,
            seats: packed
                .seats
                .iter()
                .map(|(seat, player)| (*seat, crate::PlayerId::new(*player)))
                .collect(),
        })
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
            flags: status::ENGINE | status::LIGHTS | 0x8000,
        };
        let packed = PackedBody::pack(&body).unwrap();
        let back = packed.unpack().unwrap();
        assert_eq!(back.position, body.position);
        assert!((back.rotation[2] - 179.99).abs() < 0.01);
        assert!((back.velocity[1] + 3.33).abs() < 0.01);
        assert_eq!((back.engine, back.body), (1000.0, 512.0));
        assert_eq!(back.flags, status::ENGINE | status::LIGHTS);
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
}
