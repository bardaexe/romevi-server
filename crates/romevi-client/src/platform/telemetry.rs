// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Player telemetry's records: the player's consent, what is recorded and of which entity, and the
//! records kept until the session's telemetry thread (`crate::net::telemetry`) batches them.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use romevi_session::{PlayerId, action};

/// Records one batch may hold, and its span.
pub(crate) const MAX_RECORDS: usize = 100_000;
/// The farthest distance a hit record carries, in metres.
pub(crate) const MAX_DISTANCE: f32 = 10_000.0;
/// How far a shot's direction may be from a unit vector.
const UNIT_TOLERANCE: f32 = 0.01;

/// Whether the player allows telemetry: their launcher's choice when the session started, then
/// its answers to `telemetry-consent`.
pub(crate) static PLAYER: AtomicBool = AtomicBool::new(true);

/// The player's choice from `ROMEVI_TELEMETRY` (`crate::platform::target::TELEMETRY`): only an explicit `0` (or `off`, `false`)
/// declines.
pub(crate) fn player_allows(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim(), "0" | "off" | "false"))
}

/// The launcher's answer to `telemetry-consent`: `{"telemetry": bool}`.
pub(crate) fn consent_answer(value: &serde_json::Value) -> Option<bool> {
    value.get("telemetry")?.as_bool()
}

/// Whether telemetry is off for now: the portal or the launcher said so for the session
/// (`disabled`), the player declined, or the server said it is off (`server`: what it said, if
/// it said anything yet).
pub(crate) fn off(disabled: bool, player: bool, server: Option<bool>) -> bool {
    disabled || !player || server == Some(false)
}

/// `entity_kind` of a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code, reason = "peds are named once entities have ids")]
pub(crate) enum Entity {
    None,
    Player(PlayerId),
    /// A ped: the server's id for a shared one (phase 4), 0 for one that is not.
    Ped(u32),
    /// A vehicle: the server's id for a shared one, 0 for one that is not.
    Vehicle(u32),
    /// An object: the server's id for a shared one (phase 4: props, doors, pickups).
    Object(u32),
}

impl Entity {
    pub(crate) fn kind(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Player(_) => 1,
            Self::Ped(_) => 2,
            Self::Vehicle(_) => 3,
            Self::Object(_) => 4,
        }
    }

    pub(crate) fn id(self) -> u32 {
        match self {
            Self::Player(id) => id.get() as u32,
            Self::Ped(id) | Self::Vehicle(id) | Self::Object(id) => id,
            Self::None => 0,
        }
    }
}

/// Action codes (`docs/telemetry.md`).
pub(crate) mod act {
    pub const SHOOT: u16 = 1;
    pub const AIM_START: u16 = 2;
    pub const AIM_STOP: u16 = 3;
    pub const MELEE: u16 = 4;
    pub const RELOAD: u16 = 5;
    pub const ENTER_VEHICLE: u16 = 6;
    pub const EXIT_VEHICLE: u16 = 7;
    pub const WEAPON_SWITCH: u16 = 9;
    pub const JUMP: u16 = 10;
    pub const CLIMB: u16 = 11;
    pub const RAGDOLL: u16 = 14;
    /// The player launched a projectile (`arg`: its speed, metres a second).
    pub const LAUNCH: u16 = 15;
    /// An explosion went off in this game and was claimed (`arg`: its type).
    pub const EXPLOSION: u16 = 16;
    /// A fire started in this game and was claimed (`arg`: 0 the ground, 1 the player, 2 a
    /// shared vehicle, 3 anything else).
    pub const FIRE: u16 = 17;
    /// The player reached a shared pickup and this game claimed it (`entity`: the pickup).
    pub const PICKUP: u16 = 18;
    /// The player opened or went through a shared door (`entity`: the door; `arg`: 1 it was
    /// locked here, 0 not).
    pub const DOOR: u16 = 19;
    /// The player dealt with one of the shared streets' own (phase 5; `entity`: it; `arg`: 1
    /// got into a street car, 2 hurt a street pedestrian).
    pub const STREET: u16 = 20;
}

/// Decision codes (`docs/telemetry.md`).
pub(crate) mod decision {
    pub const DAMAGE: u16 = 1;
    pub const DEATH: u16 = 2;
    pub const RESPAWN: u16 = 3;
    pub const HIT_REFUSED: u16 = 4;
    pub const SEAT_GRANTED: u16 = 5;
    pub const SEAT_REFUSED: u16 = 6;
    pub const POSITION_SET: u16 = 7;
    /// An explosion shown by order (`entity`: who is blamed; `value`: its scale; `code`: its
    /// type).
    pub const EXPLOSION: u16 = 11;
    /// A copy of another player's projectile flown by order (`value`: its speed).
    pub const PROJECTILE: u16 = 12;
    /// A fire started by order (`entity`: the player burning, or who lit it; `code`: 0 the
    /// ground, 1 a player, 2 a shared vehicle).
    pub const FIRE: u16 = 13;
    /// Claims the server refused (`code`: its reason).
    pub const EXPLOSION_REFUSED: u16 = 14;
    pub const PROJECTILE_REFUSED: u16 = 15;
    pub const FIRE_REFUSED: u16 = 16;
    /// A car this game proposed was brought into the shared world (`entity`: the vehicle).
    pub const VEHICLE_ACCEPTED: u16 = 17;
    /// A car this game proposed was refused (`code`: the reason).
    pub const VEHICLE_REFUSED: u16 = 18;
    /// A resource put the player in a seat (`value`: the seat) or took them out (`value` -2).
    pub const SEAT_ORDERED: u16 = 19;
    /// [`SEAT_ORDERED`]'s `value` when the player was taken out.
    pub const SEAT_LEFT: f32 = -2.0;
    /// This game took a vehicle's simulation (`value` 1) or gave it up (`value` 0).
    pub const SIMULATION: u16 = 20;
    /// The server gave the player a pickup (`entity`: the pickup).
    pub const PICKUP_GRANTED: u16 = 21;
    /// The server refused the player a pickup (`entity`: the pickup; `code`: the reason).
    pub const PICKUP_REFUSED: u16 = 22;
    /// A shared door's lock applied here by the server's word (`entity`: the door; `value` 1
    /// locked, 0 unlocked).
    pub const DOOR_STATE: u16 = 23;
    /// This game took a shared ped's simulation (`value` 1) or gave it up (`value` 0).
    pub const PED_SIMULATION: u16 = 24;
    /// This game started a resource's task on a shared ped it simulates (`entity`: the ped;
    /// `code`: the task, 0 stand to 7 combat).
    pub const PED_TASK: u16 = 25;
    /// This game took a shared object's simulation (`value` 1) or gave it up (`value` 0).
    pub const OBJECT_SIMULATION: u16 = 26;
    /// The server gave this game the cells of the streets it populates (phase 5; `value`: how
    /// many; `code`: 1 the streets are shared, 0 not).
    pub const STREET_CELLS: u16 = 27;
    /// Pedestrians and cars of this game's population taken for the shared streets (`value`:
    /// how many in one answer).
    pub const STREET_ACCEPTED: u16 = 28;
    /// One this game proposed for the streets was refused (`code`: the reason, 11 another
    /// game's cell, 12 a double, 5 over the limits).
    pub const STREET_REFUSED: u16 = 29;
}

/// One record, without its time.
#[derive(Clone, Debug, PartialEq)]
#[allow(
    dead_code,
    reason = "hits, damage and deaths are the fight's (phase 1)"
)]
pub(crate) enum Record {
    Position {
        at: [f32; 3],
        heading: f32,
    },
    Action {
        action: u16,
        weapon: u32,
        entity: Entity,
        arg: i32,
    },
    Shot {
        weapon: u32,
        origin: [f32; 3],
        direction: [f32; 3],
    },
    Hit {
        entity: Entity,
        weapon: u32,
        bone: u32,
        distance: f32,
    },
    Damage {
        given: bool,
        entity: Entity,
        weapon: u32,
        bone: u32,
        amount: f32,
        health_after: f32,
        fatal: bool,
    },
    Death {
        killer: Entity,
        weapon: u32,
        bone: u32,
    },
    Decision {
        decision: u16,
        entity: Entity,
        weapon: u32,
        value: f32,
        code: u32,
    },
}

const LIMIT: f32 = 100_000.0;

fn within(v: [f32; 3]) -> bool {
    v.iter().all(|c| c.is_finite() && c.abs() <= LIMIT)
}

impl Record {
    /// Whether the portal takes it: finite values, coordinates near the map, unit directions.
    pub(crate) fn valid(&self) -> bool {
        match self {
            Self::Position { at, heading } => within(*at) && heading.is_finite(),
            Self::Shot {
                origin, direction, ..
            } => {
                let length = direction.iter().map(|c| c * c).sum::<f32>().sqrt();
                within(*origin) && (length - 1.0).abs() <= UNIT_TOLERANCE
            }
            Self::Hit { distance, .. } => {
                distance.is_finite() && (0.0..=MAX_DISTANCE).contains(distance)
            }
            Self::Damage {
                amount,
                health_after,
                ..
            } => amount.is_finite() && *amount >= 0.0 && health_after.is_finite(),
            Self::Decision { value, .. } => value.is_finite(),
            Self::Action { .. } | Self::Death { .. } => true,
        }
    }
}

/// What the frame keeps between frames, and the records not yet batched.
#[derive(Default)]
pub(crate) struct Recorder {
    /// Recording, for the session that started at this instant.
    pub(crate) since: Option<Instant>,
    pub(crate) records: Vec<(u64, Record)>,
    pub(crate) last_position: Option<u64>,
    pub(crate) flags: u16,
    pub(crate) weapon: u32,
    pub(crate) vehicle: Option<serde_json::Value>,
    pub(crate) seat: i8,
}

pub(crate) static RECORDER: Mutex<Recorder> = Mutex::new(Recorder {
    since: None,
    records: Vec::new(),
    last_position: None,
    flags: 0,
    weapon: 0,
    vehicle: None,
    seat: 0,
});

/// Whether telemetry may be recorded: the player allows it and the server said it does
/// (unknown counts as not yet).
pub(crate) fn allowed() -> bool {
    PLAYER.load(Ordering::Acquire)
        && crate::platform::shared_world::current().is_some_and(|world| world.telemetry)
}

pub(crate) fn push(recorder: &mut Recorder, record: Record) {
    let Some(since) = recorder.since else {
        return;
    };
    if !record.valid() || recorder.records.len() >= MAX_RECORDS {
        return;
    }
    let at = since.elapsed().as_millis() as u64;
    recorder.records.push((at, record));
}

/// Record something that happened (a hit, damage, a death, a server's decision).
pub(crate) fn record(record: Record) {
    if !allowed() {
        return;
    }
    if let Ok(mut recorder) = RECORDER.lock() {
        push(&mut recorder, record);
    }
}

/// The records an action edge makes: what changed between two frames.
pub(crate) fn actions(before: u16, after: u16, weapon: u32) -> Vec<Record> {
    let rose = |flag: u16| before & flag == 0 && after & flag != 0;
    let fell = |flag: u16| before & flag != 0 && after & flag == 0;
    let mut out = Vec::new();
    for (happened, code) in [
        (rose(action::SHOOTING), act::SHOOT),
        (rose(action::AIMING), act::AIM_START),
        (fell(action::AIMING), act::AIM_STOP),
        (rose(action::MELEE), act::MELEE),
        (rose(action::RELOADING), act::RELOAD),
        (rose(action::JUMPING), act::JUMP),
        (rose(action::CLIMBING), act::CLIMB),
        (rose(action::RAGDOLL), act::RAGDOLL),
    ] {
        if happened {
            out.push(Record::Action {
                action: code,
                weapon,
                entity: Entity::None,
                arg: 0,
            });
        }
    }
    out
}
