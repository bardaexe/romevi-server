// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! An order as the named event the push stream carries, and back: the names and JSON the
//! protocol has always used. Most orders carry their body as the one argument; a spawn carries
//! its place and its token, and the player's own orders (`romevi:teleport`, `romevi:giveWeapon`,
//! `romevi:armour`, `romevi:playerSpawned`) their one value.

use super::*;
use crate::Error;
use crate::resource::Event;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

/// `value` as JSON.
fn value<T: Serialize + ?Sized>(value: &T) -> Result<Value, Error> {
    serde_json::to_value(value).map_err(|_| Error::BadFrame)
}

/// `value` read as a `T`.
fn read<T: DeserializeOwned>(value: &Value) -> Option<T> {
    T::deserialize(value).ok()
}

impl Order {
    /// The order as its event. Fails when the arguments are too large for one
    /// (`resource::MAX_PAYLOAD`).
    pub fn to_event(&self) -> Result<Event, Error> {
        let args = match self {
            Self::World(world) => vec![value(world)?],
            Self::Features(features) => vec![value(features)?],
            Self::Spawn(spawn) => vec![
                json!({"x": spawn.x, "y": spawn.y, "z": spawn.z, "heading": spawn.heading}),
                Value::String(spawn.token.clone()),
            ],
            Self::SpawnTaken(taken) => vec![Value::String(taken.token.clone())],
            Self::Teleport(teleport) => vec![value(&teleport.position)?],
            Self::GiveWeapon(give) => vec![give.weapon.into()],
            Self::Armour(armour) => vec![armour.amount.into()],
            Self::Damage(body) => vec![value(body)?],
            Self::Refused(body) => vec![value(body)?],
            Self::Explosion(body) => vec![value(body)?],
            Self::Projectile(body) => vec![value(body)?],
            Self::Fire(body) => vec![value(body)?],
            Self::BlastRefused(body) => vec![value(body)?],
            Self::Proposal(body) => vec![value(body)?],
            Self::Seat(body) => vec![value(body)?],
            Self::SeatOrder(body) => vec![value(body)?],
            Self::Relationships(body) => vec![value(body)?],
            Self::Pickup(body) => vec![value(body)?],
            Self::Streets(body) => vec![value(body)?],
            Self::StreetAnswer(body) => vec![value(body)?],
            Self::Appearances(body) => vec![value(body)?],
        };
        Event::new(self.name(), args)
    }

    /// The order an event is; none for an event that is no order, or one whose arguments are
    /// not the order's.
    pub fn from_event(event: &Event) -> Option<Self> {
        let args = event.args.as_slice();
        if let [place, Value::String(token)] = args
            && event.name == SPAWN
        {
            let number = |name: &str| place.get(name)?.as_f64();
            return Some(Self::Spawn(Spawn {
                x: number("x")?,
                y: number("y")?,
                z: number("z")?,
                heading: number("heading")?,
                token: token.clone(),
            }));
        }
        let [body, ..] = args else {
            return None;
        };
        Some(match event.name.as_str() {
            WORLD => Self::World(read(body)?),
            FEATURES => Self::Features(read(body)?),
            SPAWN_TAKEN => Self::SpawnTaken(SpawnTaken {
                token: body.as_str()?.to_owned(),
            }),
            TELEPORT => Self::Teleport(Teleport {
                position: read(body)?,
            }),
            GIVE_WEAPON => Self::GiveWeapon(GiveWeapon {
                weapon: read(body)?,
            }),
            ARMOUR => Self::Armour(Armour {
                amount: read(body)?,
            }),
            _ => Self::from_body(&event.name, body)?,
        })
    }

    /// The orders whose one argument is their body.
    fn from_body(name: &str, body: &Value) -> Option<Self> {
        Some(match name {
            DAMAGE => Self::Damage(read(body)?),
            REFUSED => Self::Refused(read(body)?),
            EXPLOSION => Self::Explosion(read(body)?),
            PROJECTILE => Self::Projectile(read(body)?),
            FIRE => Self::Fire(read(body)?),
            BLAST_REFUSED => Self::BlastRefused(read(body)?),
            PROPOSAL => Self::Proposal(read(body)?),
            SEAT => Self::Seat(read(body)?),
            SEAT_ORDER => Self::SeatOrder(read(body)?),
            RELATIONSHIPS => Self::Relationships(read(body)?),
            PICKUP => Self::Pickup(read(body)?),
            STREETS => Self::Streets(read(body)?),
            STREET_ANSWER => Self::StreetAnswer(read(body)?),
            APPEARANCES => Self::Appearances(read(body)?),
            _ => return None,
        })
    }
}

impl Spawned {
    /// The answer as its event: `romevi:spawned` with the token.
    pub fn to_event(&self) -> Result<Event, Error> {
        Event::new(SPAWNED, vec![Value::String(self.token.clone())])
    }

    /// The answer an event is: `romevi:spawned` with one token and nothing else.
    pub fn from_event(event: &Event) -> Option<Self> {
        match (event.name.as_str(), event.args.as_slice()) {
            (SPAWNED, [Value::String(token)]) => Some(Self {
                token: token.clone(),
            }),
            _ => None,
        }
    }
}
