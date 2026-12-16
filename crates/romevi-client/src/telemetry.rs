// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Player telemetry: what the player does in the game, recorded and sent straight to the portal,
//! never through the game server (`romevi-portal` `docs/telemetry.md` is the contract: the batch
//! format, the endpoint and the answers).
//!
//! On by default, and only with both sides' agreement: a server's owner turns it off for their
//! server (`telemetry`, which the server tells the game in `romevi:world`), and the player turns
//! it off for themselves in the launcher (Settings › Privacy, which the launcher passes as
//! `ROMEVI_TELEMETRY=0` and answers live on its pipe, `{"op":"telemetry-consent"}`). Either off:
//! nothing is recorded, no token is asked for and nothing is sent.
//!
//! The frame records ([`frame`], and the fight's records through [`record`]); a background thread
//! ([`start`]) makes a batch about every minute (sooner at [`BATCH_RECORDS`]), compresses it and
//! sends it with a telemetry token the launcher gets from the portal (`{"op":"telemetry"}`).
//! Telemetry never waits on the game, and the game never waits on it.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use romevi_session::{PlayerId, action};

use crate::local::Reading;
use crate::platform::launcher::{self, Link, Request};
use crate::session::Session;

/// A batch is made this often...
const BATCH_EVERY: Duration = Duration::from_secs(60);
/// ...or when it holds this many records.
pub(crate) const BATCH_RECORDS: usize = 20_000;
/// Records one batch may hold, and its span.
const MAX_RECORDS: usize = 100_000;
const MAX_SPAN_MS: u64 = 600_000;
/// Unsent batches kept; the oldest goes first.
const KEPT_BATCHES: usize = 10;
/// Positions a second.
const POSITION_EVERY_MS: u64 = 100;
/// Tries after the first, and the waits between them.
const BACKOFF: [Duration; 3] = [
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(120),
];
/// A token is asked for again this long before it ends.
const RENEW_BEFORE: Duration = Duration::from_secs(300);
const CONTENT_TYPE: &str = "application/vnd.romevi.telemetry+zstd";
/// The launcher's variable with the player's choice when the game started: `0` when they turned
/// telemetry off in Settings › Privacy. Missing (an older launcher, which has no such setting):
/// allowed.
pub(crate) const PLAYER_VARIABLE: &str = "ROMEVI_TELEMETRY";
/// How often the launcher is asked whether the player still allows it (they may turn it off
/// while they play). Before a batch leaves, it is asked again.
const CONSENT_EVERY: Duration = Duration::from_secs(5);

/// Whether the player allows telemetry: their launcher's choice when the session started, then
/// its answers to `telemetry-consent`.
static PLAYER: AtomicBool = AtomicBool::new(true);

/// The player's choice from [`PLAYER_VARIABLE`]: only an explicit `0` (or `off`, `false`)
/// declines.
fn player_allows(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim(), "0" | "off" | "false"))
}

/// The launcher's answer to `telemetry-consent`: `{"telemetry": bool}`.
fn consent_answer(value: &serde_json::Value) -> Option<bool> {
    value.get("telemetry")?.as_bool()
}

/// Whether telemetry is off for now: the portal or the launcher said so for the session
/// (`disabled`), the player declined, or the server said it is off (`server`: what it said, if
/// it said anything yet).
fn off(disabled: bool, player: bool, server: Option<bool>) -> bool {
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
    fn kind(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Player(_) => 1,
            Self::Ped(_) => 2,
            Self::Vehicle(_) => 3,
            Self::Object(_) => 4,
        }
    }

    fn id(self) -> u32 {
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
    fn valid(&self) -> bool {
        match self {
            Self::Position { at, heading } => within(*at) && heading.is_finite(),
            Self::Shot {
                origin, direction, ..
            } => {
                let length = direction.iter().map(|c| c * c).sum::<f32>().sqrt();
                within(*origin) && (length - 1.0).abs() <= 0.01
            }
            Self::Hit { distance, .. } => {
                distance.is_finite() && (0.0..=10_000.0).contains(distance)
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

    fn players(&self) -> Option<PlayerId> {
        match self {
            Self::Action { entity, .. }
            | Self::Hit { entity, .. }
            | Self::Damage { entity, .. }
            | Self::Decision { entity, .. }
            | Self::Death { killer: entity, .. } => match entity {
                Entity::Player(id) => Some(*id),
                _ => None,
            },
            _ => None,
        }
    }

    fn write(&self, t: u32, out: &mut Vec<u8>) {
        let f = |out: &mut Vec<u8>, v: f32| out.extend_from_slice(&v.to_le_bytes());
        let v3 = |out: &mut Vec<u8>, v: [f32; 3]| {
            v.iter()
                .for_each(|c| out.extend_from_slice(&c.to_le_bytes()))
        };
        let u32_ = |out: &mut Vec<u8>, v: u32| out.extend_from_slice(&v.to_le_bytes());
        let kind = match self {
            Self::Position { .. } => 1,
            Self::Action { .. } => 2,
            Self::Shot { .. } => 3,
            Self::Hit { .. } => 4,
            Self::Damage { .. } => 5,
            Self::Death { .. } => 6,
            Self::Decision { .. } => 7,
        };
        out.push(kind);
        u32_(out, t);
        match self {
            Self::Position { at, heading } => {
                v3(out, *at);
                f(out, *heading);
            }
            Self::Action {
                action,
                weapon,
                entity,
                arg,
            } => {
                out.extend_from_slice(&action.to_le_bytes());
                u32_(out, *weapon);
                out.push(entity.kind());
                u32_(out, entity.id());
                out.extend_from_slice(&arg.to_le_bytes());
            }
            Self::Shot {
                weapon,
                origin,
                direction,
            } => {
                u32_(out, *weapon);
                v3(out, *origin);
                v3(out, *direction);
            }
            Self::Hit {
                entity,
                weapon,
                bone,
                distance,
            } => {
                out.push(entity.kind());
                u32_(out, entity.id());
                u32_(out, *weapon);
                u32_(out, *bone);
                f(out, *distance);
            }
            Self::Damage {
                given,
                entity,
                weapon,
                bone,
                amount,
                health_after,
                fatal,
            } => {
                out.push(u8::from(*given));
                out.push(entity.kind());
                u32_(out, entity.id());
                u32_(out, *weapon);
                u32_(out, *bone);
                f(out, *amount);
                f(out, *health_after);
                out.push(u8::from(*fatal));
            }
            Self::Death {
                killer,
                weapon,
                bone,
            } => {
                out.push(killer.kind());
                u32_(out, killer.id());
                u32_(out, *weapon);
                u32_(out, *bone);
            }
            Self::Decision {
                decision,
                entity,
                weapon,
                value,
                code,
            } => {
                out.extend_from_slice(&decision.to_le_bytes());
                out.push(entity.kind());
                u32_(out, entity.id());
                u32_(out, *weapon);
                f(out, *value);
                u32_(out, *code);
            }
        }
    }
}

/// A batch's header fields (`docs/telemetry.md`, section 2).
pub(crate) struct Header {
    pub server: [u8; 16],
    pub session: [u8; 16],
    pub sequence: u32,
    pub build: u32,
    /// The PC's clock at the session's start (Unix ms).
    pub joined_unix_ms: u64,
}

/// A batch, uncompressed: records timed in session milliseconds, in time order.
pub(crate) fn batch(header: &Header, records: &[(u64, Record)]) -> Vec<u8> {
    let base = records.first().map_or(0, |(at, _)| *at);
    let mut players: Vec<PlayerId> = records.iter().filter_map(|(_, r)| r.players()).collect();
    players.sort();
    players.dedup();
    // The server tells the game no accounts yet: players are listed without one.
    players.clear();
    let mut out = Vec::with_capacity(72 + records.len() * 24);
    out.extend_from_slice(b"RVTM");
    out.extend_from_slice(&[1, 0, 0, 0]);
    out.extend_from_slice(&header.server);
    out.extend_from_slice(&header.session);
    out.extend_from_slice(&header.sequence.to_le_bytes());
    out.extend_from_slice(&header.build.to_le_bytes());
    out.extend_from_slice(&(header.joined_unix_ms + base).to_le_bytes());
    out.extend_from_slice(&base.to_le_bytes());
    out.extend_from_slice(&(records.len() as u32).to_le_bytes());
    out.extend_from_slice(&(players.len() as u16).to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    for (at, record) in records {
        record.write((at - base) as u32, &mut out);
    }
    out
}

/// What the frame keeps between frames, and the records not yet batched.
#[derive(Default)]
struct Recorder {
    /// Recording, for the session that started at this instant.
    since: Option<Instant>,
    records: Vec<(u64, Record)>,
    last_position: Option<u64>,
    flags: u16,
    weapon: u32,
    vehicle: Option<serde_json::Value>,
    seat: i8,
}

static RECORDER: Mutex<Recorder> = Mutex::new(Recorder {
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
fn allowed() -> bool {
    PLAYER.load(Ordering::Acquire)
        && romevi_session::shared_world::current().is_some_and(|world| world.telemetry)
}

fn push(recorder: &mut Recorder, record: Record) {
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

/// Once a frame: positions, actions and shots of the local player.
pub(crate) fn frame(session: &Session, reading: Option<&Reading>) {
    let Ok(mut recorder) = RECORDER.lock() else {
        return;
    };
    if !allowed() || !matches!(session.status(), crate::session::Status::Online { .. }) {
        return;
    }
    let (Some(since), Some(reading)) = (recorder.since, reading) else {
        return;
    };
    let now = since.elapsed().as_millis() as u64;
    if recorder
        .last_position
        .is_none_or(|at| now.saturating_sub(at) >= POSITION_EVERY_MS)
    {
        recorder.last_position = Some(now);
        push(
            &mut recorder,
            Record::Position {
                at: reading.position,
                heading: reading.heading,
            },
        );
    }
    for record in actions(recorder.flags, reading.flags, reading.weapon) {
        push(&mut recorder, record);
    }
    if recorder.weapon != reading.weapon {
        push(
            &mut recorder,
            Record::Action {
                action: act::WEAPON_SWITCH,
                weapon: reading.weapon,
                entity: Entity::None,
                arg: 0,
            },
        );
    }
    // Getting in, out, or to another seat (out of one, into the other); a shared vehicle by
    // the server's id.
    let seat = reading.ride.map_or(0, |ride| ride.seat);
    if recorder.vehicle != reading.vehicle || (reading.vehicle.is_some() && recorder.seat != seat) {
        if let Some(vehicle) = &recorder.vehicle {
            let (seat, entity) = (recorder.seat, crate::vehicles::telemetry_entity(vehicle));
            push(
                &mut recorder,
                Record::Action {
                    action: act::EXIT_VEHICLE,
                    weapon: reading.weapon,
                    entity,
                    arg: i32::from(seat),
                },
            );
        }
        if let Some(vehicle) = &reading.vehicle {
            push(
                &mut recorder,
                Record::Action {
                    action: act::ENTER_VEHICLE,
                    weapon: reading.weapon,
                    entity: crate::vehicles::telemetry_entity(vehicle),
                    arg: i32::from(reading.ride.map_or(0, |ride| ride.seat)),
                },
            );
        }
    }
    // A shot each frame the game says the player is shooting, along the camera: the game
    // aims from there.
    if reading.flags & action::SHOOTING != 0
        && let Some((origin, direction)) = reading.camera
    {
        push(
            &mut recorder,
            Record::Shot {
                weapon: reading.weapon,
                origin,
                direction,
            },
        );
    }
    recorder.flags = reading.flags;
    recorder.weapon = reading.weapon;
    recorder.vehicle = reading.vehicle.clone();
    recorder.seat = reading.ride.map_or(0, |ride| ride.seat);
}

/// A random version 4 UUID.
fn uuid() -> [u8; 16] {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        bytes[..8].copy_from_slice(&(clock_unix_ms()).to_le_bytes());
    }
    bytes[6] = (bytes[6] & 0x0F) | 0x40;
    bytes[8] = (bytes[8] & 0x3F) | 0x80;
    bytes
}

fn clock_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// A UUID's 16 bytes from its text.
pub(crate) fn parse_uuid(text: &str) -> Option<[u8; 16]> {
    let hex: String = text.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    hex::decode_to_slice(hex, &mut out).ok()?;
    (out != [0; 16]).then_some(out)
}

/// The server a telemetry token names (its `srv` claim). The game only reads it, to put it in
/// the batch header; the portal checks the token.
pub(crate) fn token_server(token: &str) -> Option<[u8; 16]> {
    use base64::Engine as _;
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    let claims: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    parse_uuid(claims.get("srv")?.as_str()?)
}

/// A telemetry token from the launcher.
#[derive(serde::Deserialize)]
struct Token {
    token: String,
    expires_in: u64,
    url: String,
}

/// What the background thread sends with.
struct Sender {
    link: Link,
    counter: Arc<AtomicU64>,
    token: Option<(Token, Instant, [u8; 16])>,
    asked: Option<Instant>,
    /// The portal or the launcher said telemetry is off: nothing more this session.
    disabled: bool,
    /// When the launcher was last asked whether the player allows telemetry.
    consented: Option<Instant>,
    queue: VecDeque<(Vec<u8>, usize)>,
    retry_at: Option<Instant>,
    agent: ureq::Agent,
    logged: bool,
}

/// What a send came to.
enum Sent {
    Done,
    Renew,
    Later(Duration),
    Disabled,
    Drop(String),
}

impl Sender {
    /// Whether the player allows telemetry, asking the launcher when its last answer is older
    /// than `age`. A launcher that does not know the request (older) or does not answer leaves
    /// the last answer, or the choice the game started with, as it is.
    fn consent(&mut self, age: Duration) -> bool {
        if self.consented.is_none_or(|at| at.elapsed() >= age) {
            self.consented = Some(Instant::now());
            let counter = self.counter.fetch_add(1, Ordering::AcqRel) + 1;
            if let Some(on) = self
                .link
                .request(counter, &Request::TelemetryConsent)
                .ok()
                .as_ref()
                .and_then(consent_answer)
                && PLAYER.swap(on, Ordering::AcqRel) != on
            {
                tracing::info!(
                    "telemetry: the player turned it {} in the launcher",
                    if on { "on" } else { "off" }
                );
            }
        }
        PLAYER.load(Ordering::Acquire)
    }

    fn token(&mut self) -> Option<&(Token, Instant, [u8; 16])> {
        let fresh = self.token.as_ref().is_some_and(|(token, at, _)| {
            at.elapsed() + RENEW_BEFORE < Duration::from_secs(token.expires_in)
        });
        if !fresh
            && self
                .asked
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(60))
        {
            self.asked = Some(Instant::now());
            let counter = self.counter.fetch_add(1, Ordering::AcqRel) + 1;
            match self.link.request(counter, &Request::Telemetry) {
                Ok(value) => match serde_json::from_value::<Token>(value) {
                    // The launcher's token is always for the server the game was started
                    // with: `ROMEVI_SERVER_WORLD` names it; the token's own claim otherwise.
                    Ok(token) => match std::env::var("ROMEVI_SERVER_WORLD")
                        .ok()
                        .and_then(|id| parse_uuid(&id))
                        .or_else(|| token_server(&token.token))
                    {
                        Some(server) => self.token = Some((token, Instant::now(), server)),
                        None => tracing::warn!("telemetry: the token names no server"),
                    },
                    Err(_) => tracing::warn!("telemetry: the launcher's token was not understood"),
                },
                Err(launcher::Error::Disabled) => self.disabled = true,
                // Anything else (signed out, a launcher that does not know the request): the
                // next try is in a minute.
                Err(error) => tracing::debug!("telemetry: no token yet ({error})"),
            }
        }
        self.token.as_ref()
    }

    fn send(&self, body: &[u8]) -> Sent {
        let Some((token, _, _)) = &self.token else {
            return Sent::Later(Duration::from_secs(60));
        };
        let response = self
            .agent
            .post(&token.url)
            .header("authorization", &format!("Bearer {}", token.token))
            .header("content-type", CONTENT_TYPE)
            .send(body);
        let mut response = match response {
            Ok(response) => response,
            Err(_) => return Sent::Later(BACKOFF[0]),
        };
        let status = response.status().as_u16();
        let wait = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()?.trim().parse::<u64>().ok())
            .map_or(Duration::from_secs(15), Duration::from_secs);
        let text = response
            .body_mut()
            .with_config()
            .limit(16 * 1024)
            .read_to_string()
            .unwrap_or_default();
        match status {
            200..=299 => Sent::Done,
            401 => Sent::Renew,
            429 => Sent::Later(wait),
            503 if text.contains("telemetry_disabled") => Sent::Disabled,
            400 | 403 | 413 => Sent::Drop(text),
            _ => Sent::Later(BACKOFF[0]),
        }
    }
}

/// Start recording and sending for a session just joined; [`Stop`] ends it with a last batch.
pub(crate) fn start(link: Link, counter: Arc<AtomicU64>) -> Stop {
    let stop = Arc::new(AtomicBool::new(false));
    let joined = Instant::now();
    // The player's choice in the launcher, before the first frame records anything.
    let player = player_allows(std::env::var(PLAYER_VARIABLE).ok().as_deref());
    PLAYER.store(player, Ordering::Release);
    if !player {
        tracing::info!("telemetry: off, the player turned it off in the launcher");
    }
    if let Ok(mut recorder) = RECORDER.lock() {
        *recorder = Recorder {
            since: Some(joined),
            ..Recorder::default()
        };
    }
    let header = Header {
        server: [0; 16],
        session: uuid(),
        sequence: 0,
        build: 0,
        joined_unix_ms: clock_unix_ms(),
    };
    let flag = stop.clone();
    let worker = std::thread::Builder::new()
        .name("romevi-telemetry".into())
        .spawn(move || run(link, counter, header, &flag))
        .ok();
    Stop { stop, worker }
}

/// Ends telemetry for the session when dropped (or [`Stop::finish`]ed).
pub(crate) struct Stop {
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Stop {
    /// Stop recording, and let the last batch go (a bounded wait).
    pub(crate) fn finish(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for Stop {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn take_records() -> Vec<(u64, Record)> {
    RECORDER
        .lock()
        .map(|mut recorder| std::mem::take(&mut recorder.records))
        .unwrap_or_default()
}

fn run(link: Link, counter: Arc<AtomicU64>, mut header: Header, stop: &AtomicBool) {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .user_agent("romevi-client")
        .build()
        .into();
    let mut sender = Sender {
        link,
        counter,
        token: None,
        asked: None,
        disabled: false,
        consented: None,
        queue: VecDeque::new(),
        retry_at: None,
        agent,
        logged: false,
    };
    let mut batched = Instant::now();
    loop {
        let stopping = stop.load(Ordering::Relaxed);
        let player = sender.consent(CONSENT_EVERY);
        let server = romevi_session::shared_world::current().map(|world| world.telemetry);
        if off(sender.disabled, player, server) {
            // Off for now: nothing is kept, and no token is asked for (nor kept, when the player
            // declined).
            take_records();
            sender.queue.clear();
            if !player {
                sender.token = None;
            }
            if stopping {
                return;
            }
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        let full = RECORDER
            .lock()
            .is_ok_and(|r| r.records.len() >= BATCH_RECORDS);
        if stopping || full || batched.elapsed() >= BATCH_EVERY {
            batched = Instant::now();
            let records = take_records();
            for chunk in split(records) {
                let bytes = batch(&header, &chunk);
                header.sequence = header.sequence.wrapping_add(1);
                if sender.queue.len() == KEPT_BATCHES {
                    sender.queue.pop_front();
                }
                // The server's id goes in when the batch is sent (it comes with the token).
                sender.queue.push_back((bytes, 0));
            }
        }
        if sender.retry_at.is_none_or(|at| Instant::now() >= at) {
            sender.retry_at = None;
            if let Some(server) = sender.token().map(|(_, _, server)| *server) {
                // The player may have turned it off a moment ago: asked again before anything
                // leaves.
                if !sender.queue.is_empty() && !sender.consent(Duration::ZERO) {
                    sender.queue.clear();
                    take_records();
                }
                while let Some((mut bytes, tries)) = sender.queue.pop_front() {
                    bytes[8..24].copy_from_slice(&server);
                    let Ok(body) = zstd::bulk::compress(&bytes, 3) else {
                        continue;
                    };
                    match sender.send(&body) {
                        Sent::Done => {}
                        Sent::Renew => {
                            sender.token = None;
                            sender.asked = None;
                            if tries < BACKOFF.len() {
                                sender.queue.push_front((bytes, tries + 1));
                            }
                            break;
                        }
                        Sent::Later(wait) => {
                            if tries < BACKOFF.len() {
                                let wait = wait.max(BACKOFF[tries]);
                                sender.queue.push_front((bytes, tries + 1));
                                sender.retry_at = Some(Instant::now() + wait);
                            }
                            break;
                        }
                        Sent::Disabled => {
                            sender.disabled = true;
                            break;
                        }
                        Sent::Drop(message) => {
                            if !sender.logged {
                                sender.logged = true;
                                tracing::warn!("telemetry: the portal refused a batch: {message}");
                            }
                        }
                    }
                }
            }
        }
        if stopping {
            return;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// Records in batches the portal takes: at most [`MAX_RECORDS`], spanning at most
/// [`MAX_SPAN_MS`].
fn split(records: Vec<(u64, Record)>) -> Vec<Vec<(u64, Record)>> {
    let mut out: Vec<Vec<(u64, Record)>> = Vec::new();
    for record in records {
        match out.last_mut() {
            Some(last) if last.len() < MAX_RECORDS && record.0 - last[0].0 <= MAX_SPAN_MS => {
                last.push(record)
            }
            _ => out.push(vec![record]),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_batch_is_byte_for_byte_the_portal_s_example() {
        let header = Header {
            server: parse_uuid("0193b7d2-4c1e-7a00-8f00-00000000beef").unwrap(),
            session: parse_uuid("6f1c2a9e-0d3b-4a7e-9c55-1b2d3e4f5a6b").unwrap(),
            sequence: 3,
            build: 12,
            joined_unix_ms: 1_765_620_000_000 - 180_000,
        };
        let records = [
            (
                180_000,
                Record::Position {
                    at: [100.0, -200.0, 30.5],
                    heading: 180.0,
                },
            ),
            (
                180_120,
                Record::Shot {
                    weapon: 0x1B06_D571,
                    origin: [100.0, -200.0, 31.5],
                    direction: [0.6, 0.8, 0.0],
                },
            ),
        ];
        let bytes = batch(&header, &records);
        // The example lists one player with an account; the game knows no accounts yet, so
        // its batch lists none: the same bytes without the 20 of the player.
        let example = "52 56 54 4d 01 00 00 00 01 93 b7 d2 4c 1e 7a 00 \
            8f 00 00 00 00 00 be ef 6f 1c 2a 9e 0d 3b 4a 7e \
            9c 55 1b 2d 3e 4f 5a 6b 03 00 00 00 0c 00 00 00 \
            00 25 27 17 9b 01 00 00 20 bf 02 00 00 00 00 00 \
            02 00 00 00 00 00 00 00 \
            01 00 00 00 00 00 00 c8 42 00 00 48 c3 00 00 f4 41 00 00 34 43 \
            03 78 00 00 00 71 d5 06 1b 00 00 c8 42 00 00 48 c3 00 00 fc 41 \
            9a 99 19 3f cd cc 4c 3f 00 00 00 00";
        let expected: Vec<u8> = example
            .split_whitespace()
            .map(|b| u8::from_str_radix(b, 16).unwrap())
            .collect();
        assert_eq!(bytes, expected);
        assert_eq!(bytes.len(), 146 - 20);
    }

    #[test]
    fn records_the_portal_would_refuse_are_not_kept_and_actions_are_edges() {
        assert!(
            !Record::Shot {
                weapon: 1,
                origin: [0.0; 3],
                direction: [2.0, 0.0, 0.0],
            }
            .valid()
        );
        assert!(
            !Record::Position {
                at: [200_000.0, 0.0, 0.0],
                heading: 0.0,
            }
            .valid()
        );
        let started = actions(0, action::AIMING | action::SHOOTING, 7);
        assert_eq!(started.len(), 2);
        assert_eq!(
            actions(action::AIMING, 0, 7),
            [Record::Action {
                action: act::AIM_STOP,
                weapon: 7,
                entity: Entity::None,
                arg: 0
            }]
        );
        assert!(actions(action::AIMING, action::AIMING, 7).is_empty());
    }

    #[test]
    fn the_player_and_the_server_must_both_allow_it() {
        // The launcher's variable: only an explicit no declines; none is an older launcher.
        assert!(player_allows(None));
        assert!(player_allows(Some("1")));
        for no in ["0", "off", "false", " 0 "] {
            assert!(!player_allows(Some(no)), "{no}");
        }
        // The launcher's live answer.
        assert_eq!(
            consent_answer(&serde_json::json!({"telemetry": false})),
            Some(false)
        );
        assert_eq!(
            consent_answer(&serde_json::json!({"telemetry": true})),
            Some(true)
        );
        assert_eq!(consent_answer(&serde_json::Value::Null), None);
        // On only when nobody said no; the server not heard from yet is not a no (recording
        // waits for it in `allowed`).
        assert!(!off(false, true, Some(true)));
        assert!(!off(false, true, None));
        assert!(off(false, false, Some(true)));
        assert!(off(false, false, None));
        assert!(off(false, true, Some(false)));
        assert!(off(true, true, Some(true)));
    }

    #[test]
    fn the_token_names_its_server_and_batches_stay_within_the_portal_s_limits() {
        use base64::Engine as _;
        let claims = serde_json::json!({"srv": "0193b7d2-4c1e-7a00-8f00-00000000beef", "sub": "x"});
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(serde_json::to_vec(&claims).unwrap());
        assert_eq!(
            token_server(&format!("head.{payload}.sig")),
            parse_uuid("0193b7d2-4c1e-7a00-8f00-00000000beef")
        );
        assert_eq!(token_server("nonsense"), None);
        let id = uuid();
        assert_eq!((id[6] >> 4, id[8] >> 6), (4, 2));
        let spread = vec![
            (
                0,
                Record::Position {
                    at: [0.0; 3],
                    heading: 0.0,
                },
            ),
            (
                MAX_SPAN_MS + 1,
                Record::Position {
                    at: [0.0; 3],
                    heading: 0.0,
                },
            ),
        ];
        assert_eq!(split(spread).len(), 2);
    }
}
