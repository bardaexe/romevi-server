// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Packets: what the server and a player's game tell each other beyond events.
//!
//! A packet is one JSON document of up to [`MAX_PACKET`] bytes on one line, sent as raw bytes
//! after its frame: the server pushes its own on the player's push stream (`DATA`, see
//! [`crate::push`]) and the game sends its own with `PUSH`. One `DATA` or `PUSH` carries
//! several, a line each, up to [`MAX_PACKET`] bytes. They carry
//! what a page (NUI) is told and what it calls back with, the natives the server runs in a
//! player's game with their results, and in-game functions: their definitions, the runs the
//! server starts, and what the runs give back.
use crate::{Error, blast};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest packet, encoded.
pub const MAX_PACKET: usize = 256 * 1024;
/// The most packets kept for a player who has not taken them yet.
pub const MAX_PENDING: usize = 1024;
/// The most bytes kept for a player who has not taken them yet.
pub const MAX_PENDING_BYTES: usize = 4 * 1024 * 1024;
/// The most callbacks a game may send in a second. (A native's result is not counted: the
/// server only takes the ones it asked for.)
pub const MAX_PER_SECOND: usize = 60;
/// The most reports (`Report(data)` in an in-game function) a game sends in a second, all
/// runs together; the server drops the rest.
pub const MAX_REPORTS_PER_SECOND: usize = 30;
/// The largest report's data, as JSON.
pub const MAX_REPORT: usize = 16 * 1024;
/// The longest in-game function, as source text.
pub const MAX_FUNCTION: usize = 64 * 1024;

/// An in-game function as the server defines it to a player's game: its source text (never
/// bytecode) and where it was written, so that an error names the server script's file and line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Function {
    /// The BLAKE3 hash of `file`, `line` and `source`: what a run names.
    pub hash: String,
    /// `function(...) ... end`, as written.
    pub source: String,
    /// The script it is in, as `resource/path`.
    pub file: String,
    /// The line its first word is on.
    pub line: u32,
    /// The globals of the resource's server scripts that hold it: other in-game functions of the
    /// resource call it by these names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
}

impl Function {
    /// The hash a function with this text, in this place, has.
    pub fn hash_of(file: &str, line: u32, source: &str) -> String {
        crate::resource::hash(format!("{file}\n{line}\n{source}").as_bytes())
    }
}

/// The keys and mouse buttons of one frame in a player's game, as Windows virtual keys (1, 2
/// and 4 are the mouse buttons), for in-game functions. Never on the wire. Empty while the game
/// is not in front, its menu is open, or a page has the keyboard.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keys {
    /// Held now.
    #[serde(default)]
    pub held: Vec<u32>,
    /// Went down since the frame before.
    #[serde(default)]
    pub pressed: Vec<u32>,
    /// Went up since the frame before.
    #[serde(default)]
    pub released: Vec<u32>,
}

/// What code running in a player's game (legacy client scripts, in-game functions) does with its
/// own resource's page. Never on the wire: the Lua runtime hands it to the framework.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Page {
    /// `SendNUIMessage(data)`.
    Message { resource: String, data: Value },
    /// `SetNuiFocus(hasFocus, hasCursor)`.
    Focus {
        resource: String,
        focus: bool,
        cursor: bool,
    },
    /// The answer to a page's callback that a handler in the game took.
    Reply { id: u64, status: u16, body: Value },
    /// `RegisterNUICallback(name, ...)` in the game: the page's calls to `name` are this game's
    /// to answer, not the server's.
    Callback { resource: String, name: String },
    /// The resource's code in this game is gone: its page's calls go to the server again.
    Release { resource: String },
}

/// The packets in the bytes of one `DATA` or `PUSH`: one a line.
pub fn lines(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
}

/// From the server to a player's game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum ToClient {
    /// `SendNUIMessage`: hand `data` to the resource's page as a `message` event.
    #[serde(rename = "nui.message")]
    NuiMessage { resource: String, data: Value },
    /// `SetNuiFocus`: whether the resource's page has the keyboard (and the game does not),
    /// and whether it has the mouse, with a cursor.
    #[serde(rename = "nui.focus")]
    NuiFocus {
        resource: String,
        focus: bool,
        cursor: bool,
    },
    /// The answer to a page's callback (`fetch('https://<resource>/<name>')`).
    #[serde(rename = "nui.reply")]
    NuiReply { id: u64, status: u16, body: Value },
    /// Run a game native in this player's game. `id` 0: no result is wanted. `resource` is
    /// the resource whose script asked, for the game's errors and log.
    #[serde(rename = "native")]
    Native {
        id: u64,
        name: String,
        args: Vec<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resource: Option<String>,
    },
    /// An in-game function of the resource (sent at join, and when the resource starts).
    #[serde(rename = "fn.define")]
    Define {
        resource: String,
        function: Function,
    },
    /// The resource stopped: its in-game functions, and their runs, are gone.
    #[serde(rename = "fn.forget")]
    Forget { resource: String },
    /// Run an in-game function: one of the resource's by its hash, or one of the framework's
    /// (`romevi:preload`, `romevi:keys`, `romevi:controls`). `task` names the run.
    #[serde(rename = "fn.run")]
    Run {
        resource: String,
        task: u64,
        function: String,
        args: Vec<Value>,
    },
    /// New data for a running function (`task:send(data)`).
    #[serde(rename = "fn.send")]
    Send {
        resource: String,
        task: u64,
        data: Value,
    },
    /// Stop a run (`task:cancel()`); nothing is answered.
    #[serde(rename = "fn.cancel")]
    Cancel { resource: String, task: u64 },
}

/// From a player's game to the server.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum ToServer {
    /// A page called `fetch('https://<resource>/<name>', { body })`.
    #[serde(rename = "nui.callback")]
    NuiCallback {
        resource: String,
        name: String,
        id: u64,
        body: Value,
    },
    /// The player took the keyboard and mouse back from the resource's page (held Escape): the
    /// page no longer has the focus in this game.
    #[serde(rename = "nui.released")]
    NuiReleased { resource: String },
    /// What a native the server ran gave back, or why it could not run.
    #[serde(rename = "native.result")]
    NativeResult {
        id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        #[serde(default)]
        results: Vec<Value>,
    },
    /// A run of an in-game function ended with what it returned.
    #[serde(rename = "fn.done")]
    Done {
        task: u64,
        #[serde(default)]
        results: Vec<Value>,
    },
    /// A run failed: its error (naming the server script's file and line), or the limit it
    /// went past.
    #[serde(rename = "fn.failed")]
    Failed { task: u64, error: String },
    /// `Report(data)` from a running function.
    #[serde(rename = "fn.report")]
    Report { task: u64, data: Value },
    /// A shot or blow of this player's, as its game saw it: when (`seen`, the server's time of
    /// what the game was showing, from the views), with what, along which ray, and what it hit
    /// if anything. The server judges the hit and decides the damage; the game never names an
    /// amount.
    /// `shooter` names a shared ped this game simulates when the ped shot, not the player
    /// (phase 4); absent, the shot is the player's.
    #[serde(rename = "fight.shot")]
    Shot {
        seen: u32,
        weapon: u32,
        origin: [f32; 3],
        direction: [f32; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hit: Option<Hit>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shooter: Option<u32>,
    },
    /// The game proposes the vehicle its player drives for the shared world (a car taken from
    /// traffic, say): its model and state, and the seat its player has in it (the driver's).
    /// `reference` is the game's own number for it, which the answer (`romevi:proposal`) names.
    /// The server decides, and resources can refuse; until it is accepted the vehicle is this
    /// game's alone.
    #[serde(rename = "vehicle.propose")]
    Propose {
        reference: u32,
        model: u64,
        position: [f32; 3],
        rotation: [f32; 3],
        velocity: [f32; 3],
        #[serde(default = "full_health")]
        engine: f32,
        #[serde(default = "full_health")]
        body: f32,
        #[serde(default)]
        flags: u16,
        seat: i8,
    },
    /// The game's player is getting into `seat` of shared entity `entity` (or moving to it
    /// within it). The server answers `romevi:seat`.
    #[serde(rename = "vehicle.seat")]
    Seat { entity: u32, seat: i8 },
    /// The game's player left shared entity `entity`.
    #[serde(rename = "vehicle.leave")]
    Leave { entity: u32 },
    /// The task numbered `number` of shared ped `entity`, which this game simulates, ended
    /// (reached its point, finished its animation, lost its target).
    #[serde(rename = "ped.task")]
    TaskEnded { entity: u32, number: u16 },
    /// The game's player takes shared pickup `entity`: the server answers `romevi:pickup`.
    #[serde(rename = "pickup.take")]
    Take { entity: u32 },
    /// Pedestrians and traffic this game's own population made in the cells the server gave it
    /// to populate (phase 5, `romevi:streets`), proposed for the shared streets: at most
    /// [`MAX_STREET_PROPOSALS`]. The server answers `romevi:street`; until then, and when
    /// refused, they are this game's alone.
    #[serde(rename = "street.propose")]
    Street { entities: Vec<Ambient> },
    /// How shared street entities look, for the copies this game makes of them: at most
    /// [`MAX_APPEARANCES`] ids. The server answers `romevi:appearance` with what it has.
    #[serde(rename = "street.appearance")]
    Appearance { entities: Vec<u32> },
    /// An explosion that went off in this game, not by the server's order ([`blast`]).
    #[serde(rename = "blast.explosion")]
    Explosion(blast::Explosion),
    /// A projectile this game's player launched.
    #[serde(rename = "blast.projectile")]
    Projectile(blast::Launch),
    /// A fire that started in this game, not by the server's order.
    #[serde(rename = "blast.fire")]
    Fire(blast::Ignition),
    /// This game's player started burning (`burning` true) or stopped: the game's own burn
    /// damage to them is withheld (with its hooks on), and the server burns them while it lasts,
    /// fire it never heard of included (fire that spread in this game).
    #[serde(rename = "blast.burning")]
    Burning { burning: bool },
    /// Whether this game's hooks are on (`ROMEVI_GAME_HOOKS`): sent once a session. Without
    /// them the game cannot withhold its own fire damage to its player, so the server does not
    /// add its burn damage on top.
    #[serde(rename = "game.hooks")]
    Hooks { on: bool },
    /// The game is ending itself, and why: its memory for natives ran out, or a native faulted
    /// (it may hold the game's native lock, and the game would freeze), while `resource` ran
    /// `native` (both when known). Sent once, if the connection allows, before the game leaves
    /// the server and closes.
    #[serde(rename = "game.ended")]
    Ended {
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resource: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        native: Option<String>,
    },
}

/// The most ambient entities one `street.propose` carries.
pub const MAX_STREET_PROPOSALS: usize = 32;
/// The most entities one `street.appearance` asks about.
pub const MAX_APPEARANCES: usize = 64;

/// How one of the streets' own looks, as the game that proposed it read it, so that the other
/// games' copies look the same. Each part is optional: what the game could not read is left to
/// the copy's game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Appearance {
    /// A pedestrian's outfit (`_GET_EQUIPPED_OUTFIT_FOR_PED`, put on with
    /// `_SET_PRESET_OUTFIT_FOR_PED`); 0 unknown.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub outfit: u32,
    /// A car's dirt, 0 (clean) to 15 (`GET_VEHICLE_DIRT_LEVEL`, `SET_VEHICLE_DIRT_LEVEL`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dirt: Option<f32>,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

/// The most dirt a car has.
pub const MAX_DIRT: f32 = 15.0;

impl Appearance {
    /// Nothing known.
    pub fn is_empty(&self) -> bool {
        self.outfit == 0 && self.dirt.is_none()
    }

    /// The appearance with what is not one dropped (dirt that is not a number from 0 to 15).
    pub fn checked(self) -> Self {
        Self {
            dirt: self
                .dirt
                .filter(|dirt| dirt.is_finite() && (0.0..=MAX_DIRT).contains(dirt)),
            ..self
        }
    }
}

/// A pedestrian or a vehicle of the game's own population, as it proposes it for the shared
/// streets: the game's number for it (`reference`, which the answer names), what it is
/// ([`crate::entity::Kind`]'s code: 1 a vehicle, 2 a ped), its model and state. A ped's `engine`
/// is its health and `body` its armour. A ped in a vehicle of the same proposal names it by its
/// reference, with its seat.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ambient {
    pub reference: u32,
    pub kind: u8,
    pub model: u64,
    pub position: [f32; 3],
    #[serde(default)]
    pub rotation: [f32; 3],
    #[serde(default)]
    pub velocity: [f32; 3],
    #[serde(default = "full_health")]
    pub engine: f32,
    #[serde(default = "full_health")]
    pub body: f32,
    #[serde(default)]
    pub flags: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seat: Option<(u32, i8)>,
    /// How it looks ([`Appearance`]).
    #[serde(default, skip_serializing_if = "Appearance::is_empty")]
    pub appearance: Appearance,
}

/// What a shot hit, as the shooter's game saw it: the player (the server's id) or the shared
/// ped (its entity id), the point hit in world coordinates, and the bone (the game's bone tag,
/// the `joaat` of the bone's name, [`crate::bones`]; 0 when unknown). No body part travels: the
/// server names it from the tag.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hit {
    pub target: u64,
    pub point: [f32; 3],
    #[serde(default)]
    pub bone: u32,
}

fn full_health() -> f32 {
    1000.0
}

fn encode<T: Serialize>(packet: &T) -> Result<Vec<u8>, Error> {
    let bytes = serde_json::to_vec(packet).map_err(|_| Error::BadFrame)?;
    if bytes.is_empty() || bytes.len() > MAX_PACKET {
        return Err(Error::BadFrame);
    }
    Ok(bytes)
}

fn decode<T: for<'a> Deserialize<'a>>(bytes: &[u8]) -> Result<T, Error> {
    if bytes.is_empty() || bytes.len() > MAX_PACKET {
        return Err(Error::BadFrame);
    }
    serde_json::from_slice(bytes).map_err(|_| Error::BadFrame)
}

impl ToClient {
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        encode(self)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        decode(bytes)
    }
}

impl ToServer {
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        encode(self)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        decode(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn packets_round_trip_in_both_directions() {
        for packet in [
            ToClient::NuiMessage {
                resource: "hud".into(),
                data: json!({"action": "open", "items": [1, 2, 3]}),
            },
            ToClient::NuiFocus {
                resource: "hud".into(),
                focus: true,
                cursor: false,
            },
            ToClient::NuiReply {
                id: 7,
                status: 200,
                body: json!("ok"),
            },
            ToClient::Native {
                id: 3,
                name: "SET_PED_ARMOUR".into(),
                args: vec![json!(1), json!(100)],
                resource: Some("hud".into()),
            },
            ToClient::Native {
                id: 0,
                name: "SET_PED_ARMOUR".into(),
                args: vec![],
                resource: None,
            },
            ToClient::Define {
                resource: "hud".into(),
                function: Function {
                    hash: Function::hash_of("hud/server.lua", 3, "function() end"),
                    source: "function() end".into(),
                    file: "hud/server.lua".into(),
                    line: 3,
                    names: vec!["Draw".into()],
                },
            },
            ToClient::Forget {
                resource: "hud".into(),
            },
            ToClient::Run {
                resource: "hud".into(),
                task: 9,
                function: "romevi:preload".into(),
                args: vec![json!({"models": [1]})],
            },
            ToClient::Send {
                resource: "hud".into(),
                task: 9,
                data: json!({"health": 50}),
            },
            ToClient::Cancel {
                resource: "hud".into(),
                task: 9,
            },
        ] {
            assert_eq!(ToClient::decode(&packet.encode().unwrap()).unwrap(), packet);
        }
        for packet in [
            ToServer::NuiCallback {
                resource: "hud".into(),
                name: "close".into(),
                id: 7,
                body: json!({"x": 1}),
            },
            ToServer::NativeResult {
                id: 3,
                error: None,
                results: vec![json!(100)],
            },
            ToServer::NativeResult {
                id: 4,
                error: Some("unknown native".into()),
                results: vec![],
            },
            ToServer::Done {
                task: 9,
                results: vec![json!(true)],
            },
            ToServer::Failed {
                task: 9,
                error: "hud/server.lua:4: boom".into(),
            },
            ToServer::Report {
                task: 9,
                data: json!({"key": "E"}),
            },
            ToServer::Ended {
                reason: "out of native memory".into(),
                resource: Some("hud".into()),
                native: Some("SET_PED_ARMOUR".into()),
            },
            ToServer::Propose {
                reference: 3,
                model: 0x1234_5678_9ABC_DEF0,
                position: [1.0, 2.0, 3.0],
                rotation: [0.0, 0.0, 90.0],
                velocity: [0.0; 3],
                engine: 1000.0,
                body: 990.0,
                flags: 1,
                seat: -1,
            },
            ToServer::Seat {
                entity: 1 << 20,
                seat: 0,
            },
            ToServer::Leave { entity: 1 << 20 },
            ToServer::TaskEnded {
                entity: 1 << 20,
                number: 3,
            },
            ToServer::Take { entity: 1 << 20 },
            ToServer::Street {
                entities: vec![
                    Ambient {
                        reference: 1,
                        kind: 1,
                        model: 0xC0FFEE,
                        position: [1.0, 2.0, 3.0],
                        rotation: [0.0, 0.0, 45.0],
                        velocity: [5.0, 0.0, 0.0],
                        engine: 1000.0,
                        body: 1000.0,
                        flags: 1,
                        seat: None,
                        appearance: Appearance {
                            outfit: 0,
                            dirt: Some(4.5),
                        },
                    },
                    Ambient {
                        reference: 2,
                        kind: 2,
                        model: 0xBEEF,
                        position: [1.0, 2.0, 3.0],
                        rotation: [0.0; 3],
                        velocity: [0.0; 3],
                        engine: 200.0,
                        body: 0.0,
                        flags: 0,
                        seat: Some((1, -1)),
                        appearance: Appearance {
                            outfit: 0x1234,
                            dirt: None,
                        },
                    },
                ],
            },
            ToServer::Appearance {
                entities: vec![1 << 20, (1 << 20) + 1],
            },
            ToServer::Shot {
                seen: 5,
                weapon: 7,
                origin: [0.0; 3],
                direction: [1.0, 0.0, 0.0],
                hit: Some(Hit {
                    target: 3,
                    point: [4.0, 0.0, 0.0],
                    bone: 0,
                }),
                shooter: Some(1 << 20),
            },
            ToServer::Burning { burning: true },
            ToServer::Hooks { on: false },
            ToServer::NuiReleased {
                resource: "hud".into(),
            },
        ] {
            assert_eq!(ToServer::decode(&packet.encode().unwrap()).unwrap(), packet);
        }
        assert_eq!(
            String::from_utf8(
                ToClient::NuiFocus {
                    resource: "hud".into(),
                    focus: true,
                    cursor: true
                }
                .encode()
                .unwrap()
            )
            .unwrap(),
            r#"{"t":"nui.focus","resource":"hud","focus":true,"cursor":true}"#
        );
    }

    #[test]
    fn oversized_and_unknown_packets_are_refused() {
        let big = ToClient::NuiMessage {
            resource: "hud".into(),
            data: json!("x".repeat(MAX_PACKET)),
        };
        assert!(big.encode().is_err());
        assert!(ToClient::decode(br#"{"t":"format.disk"}"#).is_err());
        // A server that names no resource is understood all the same.
        assert!(matches!(
            ToClient::decode(br#"{"t":"native","id":1,"name":"0x1","args":[]}"#),
            Ok(ToClient::Native { resource: None, .. })
        ));
        assert!(ToServer::decode(b"").is_err());
        assert!(ToServer::decode(&vec![b' '; MAX_PACKET + 1]).is_err());
    }
}
