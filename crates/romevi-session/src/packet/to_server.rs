// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The packets from a player's game to the server.

use super::codec::{decode, encode};
use crate::{Error, blast};
use serde::{Deserialize, Serialize};
use serde_json::Value;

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
        /// Which pull of the trigger this belongs to (protocol 39), counted by the game from 1
        /// and again after 255: the pellets and the hits of one pull carry its number and take
        /// one round. 0: not said.
        #[serde(default, skip_serializing_if = "is_no_pull")]
        pull: u8,
    },
    /// The shared thing this game's player aims at changed (protocol 37): a player's id or a
    /// shared entity's; none when they aim at nothing shared or stopped aiming. Sent only on a
    /// change, at most 10 times a second.
    #[serde(rename = "fight.aim")]
    Aim {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<u64>,
    },
    /// The ammunition `weapon` takes in this game (protocol 39; 0 for a weapon that takes none),
    /// said once for each weapon the player holds, before it is fired.
    #[serde(rename = "ammo.type")]
    AmmoType { weapon: u32, ammo: u32 },
    /// The game's own world gave the player `rounds` of ammunition type `ammo` (protocol 39): from
    /// a fallen person's weapon, a shop, a crate. The server lets the player keep them or takes
    /// them back with the order `ammo`.
    #[serde(rename = "ammo.gained")]
    AmmoGained { ammo: u32, rounds: u32 },
    /// The player has `rounds` of ammunition type `ammo` in this game, fewer than the shots it
    /// reported leave (protocol 39): a weapon dropped, rounds the game took.
    #[serde(rename = "ammo.report")]
    AmmoReport { ammo: u32, rounds: u32 },
    /// The game proposes the vehicle its player drives for the shared world (a car taken from
    /// traffic, say): its model and state, and the seat its player has in it (the driver's).
    /// `reference` is the game's own number for it, which the answer (order `proposal`) names.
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
    /// within it). The server answers with the order `seat`.
    #[serde(rename = "vehicle.seat")]
    Seat { entity: u32, seat: i8 },
    /// The game's player left shared entity `entity`.
    #[serde(rename = "vehicle.leave")]
    Leave { entity: u32 },
    /// The game's player drives shared vehicle `entity` and tuned its radio to `station`
    /// ([`crate::radio`]: a station's hash, or `OFF`). The server keeps it for the vehicle, and
    /// the other games near tune their copies.
    #[serde(rename = "vehicle.radio")]
    Radio { entity: u32, station: u32 },
    /// Shared vehicle `entity`, which this game simulates, has dirt `dirt` (0.0 clean to
    /// [`MAX_DIRT`], `GET_VEHICLE_DIRT_LEVEL`): sent when it moved on by a step (protocol 29).
    /// The server keeps it in the vehicle's detail, and the other games put it on their copies.
    #[serde(rename = "vehicle.dirt")]
    Dirt { entity: u32, dirt: f32 },
    /// Shared vehicle `entity`, which this game simulates and whose plate the server does not
    /// know, shows plate `plate` in this game (`crate::plate`, protocol 29). The server keeps the
    /// first it is told, and every game puts it on its copy.
    #[serde(rename = "vehicle.plate")]
    Plate { entity: u32, plate: String },
    /// Everything fitted on a shared vehicle this game simulates, to a server that announced it
    /// ([`crate::vehicle_parts`]): once it is settled, and when it changed in this game.
    #[serde(rename = "vehicle.parts")]
    Fitted(crate::vehicle_parts::FittedReading),
    /// This game can read and fit everything on a vehicle, to a server that announced it
    /// ([`crate::vehicle_parts::PARTS_ANNOUNCED`]): sent once a session.
    #[serde(rename = "vehicle.parts.support")]
    FittedSupport,
    /// Shared vehicle `entity`, which this game simulates, has these parts broken in this game
    /// (`crate::condition`'s bits, protocol 34), read while the views said it was repaired
    /// `repairs` times: sent when a part broke that the views do not have. The server adds them
    /// to the vehicle's detail; a reading from before its last repair is let go.
    #[serde(rename = "vehicle.condition")]
    Condition {
        entity: u32,
        doors: u32,
        tyres: u8,
        windows: u16,
        repairs: u8,
    },
    /// Shared vehicle `entity`'s alarm began to sound in this game (`on`), or, in the game that
    /// simulates it, stopped (protocol 42). An alarm that goes off is taken from the game that
    /// simulates the vehicle, whose player sits in it or stands near it; one that stopped only
    /// from the game that simulates it. The server keeps it in the vehicle's detail
    /// ([`crate::entity::VehicleDetail::alarm`]), every game sounds its copy, and the server ends
    /// it at the latest after a while of its own.
    #[serde(rename = "vehicle.alarm")]
    Alarm { entity: u32, on: bool },
    /// The tank of shared vehicle `entity`, which this game simulates, holds `level` of its room
    /// (0.0 empty to 1.0 full) and takes `litres` when it is empty (protocol 42). The server takes
    /// a lower level than its own, never a higher one: that is answered with the order `tank`.
    #[serde(rename = "vehicle.fuel")]
    Fuel {
        entity: u32,
        level: f32,
        litres: u16,
    },
    /// The player filled up shared vehicle `entity`, which this game simulates, to `level`
    /// (protocol 42). Whether that counts, and what it costs, is the server's to say: the views
    /// carry the new level, or the order `tank` puts the old one back.
    #[serde(rename = "vehicle.filled")]
    FilledUp { entity: u32, level: f32 },
    /// The game's own Repair at a gas station mended shared vehicle `entity` in this game: its
    /// player bought it there. Only to a server that names
    /// `vehicle_repair_service` in its features. This game need not simulate the vehicle. Whether it
    /// counts is the server's to say: it mends the vehicle for every game (the views' repair
    /// count), or says nothing and this game breaks its copy again.
    #[serde(rename = "vehicle.repaired")]
    Repaired { entity: u32 },
    /// The task numbered `number` of shared ped `entity`, which this game simulates, ended
    /// (reached its point, finished its animation, lost its target).
    #[serde(rename = "ped.task")]
    TaskEnded { entity: u32, number: u16 },
    /// Shared ped `entity`, which this game simulates and which rides with a player
    /// ([`crate::entity::Task::Ride`]), would take free seat `seat` (0 and up) of shared vehicle
    /// `vehicle`, the one that player is in: the server seats it or not.
    #[serde(rename = "ped.ride")]
    RideSeat { entity: u32, vehicle: u32, seat: i8 },
    /// What this game can do with shared peds, to a server that announced it
    /// ([`crate::entity::FIGHTS_ANNOUNCED`]): sent once a session.
    #[serde(rename = "ped.support")]
    PedSupport(crate::entity::PedSupport),
    /// The game's player takes shared pickup `entity`: the server answers with the order
    /// `pickup`.
    #[serde(rename = "pickup.take")]
    Take { entity: u32 },
    /// Pedestrians and traffic this game's own population made in the cells the server gave it
    /// to populate (phase 5, the order `streets`), proposed for the shared streets: at most
    /// [`MAX_STREET_PROPOSALS`]. The server answers with the order `streetAnswer`; until then,
    /// and when refused, they are this game's alone.
    #[serde(rename = "street.propose")]
    Street { entities: Vec<Ambient> },
    /// How shared street entities look, for the copies this game makes of them: at most
    /// [`MAX_APPEARANCES`] ids. The server answers with what it has,
    /// in the order `appearances`.
    #[serde(rename = "street.appearance")]
    Appearance { entities: Vec<u32> },
    /// Shared entity `entity`, which this game simulates, is gone from this game: the game
    /// removed its copy, or could not make it. The server hands it to another game that shows
    /// it, and not back to this one for a while; one of the streets' own that no other game can
    /// take leaves the world.
    #[serde(rename = "entity.lost")]
    Lost { entity: u32 },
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
    /// Which other game runtime this game runs in, when ROME VI is loaded into one as a mod: its
    /// name with its version, its build, and what else it found loaded into the game. Sent once
    /// after a join; ROME VI's own game client sends none. The player's word: the server writes it
    /// in its log and relies on nothing in it.
    #[serde(rename = "game.check")]
    Check {
        runtime: String,
        build: String,
        #[serde(default)]
        findings: Vec<String>,
    },
    /// The game is ending itself, and why: its memory for natives ran out, or a native faulted
    /// (it may hold the game's native lock, and the game would freeze), while `resource` ran
    /// `native` (both when known), or the framework's frame kept failing. Sent once, if the connection allows, before the game leaves
    /// the server and closes.
    #[serde(rename = "game.ended")]
    Ended {
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resource: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        native: Option<String>,
    },
    /// The player used interaction `id` (pressed it, or held it its time). The server decides
    /// whether that counts ([`crate::gameui`]). `at`: which object it was, by where its prompt
    /// was, for an interaction on a model.
    #[serde(rename = "ui.used")]
    UiUsed {
        id: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<[f32; 3]>,
        /// Which of its options ([`crate::gameui::Offer::key`]), when the server sent them. A
        /// server that never does ignores it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        option: Option<u32>,
    },
    /// The player chose row `row` (from 0, of the rows sent) of the menu of opening `serial`.
    #[serde(rename = "ui.menu.selected")]
    UiMenuSelected { serial: u32, row: u32 },
    /// The player moved the highlight to row `row` of the menu of opening `serial`.
    #[serde(rename = "ui.menu.highlighted")]
    UiMenuHighlighted { serial: u32, row: u32 },
    /// The game closed the menu of opening `serial` by itself, and why.
    #[serde(rename = "ui.menu.closed")]
    UiMenuClosed {
        serial: u32,
        reason: crate::gameui::Closed,
    },
    /// The player answered dialog `id`: the choice (1 the first), or none when they dismissed
    /// it.
    #[serde(rename = "ui.dialog.answer")]
    UiDialogAnswer {
        id: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        choice: Option<u32>,
    },
    /// What this game can show of the game's own UI ([`crate::gameui::Support`]): sent once a
    /// session.
    #[serde(rename = "ui.support")]
    UiSupport(crate::gameui::Support),
    /// The player pressed row `row` (from 0, of the rows sent, every section's in one count) of
    /// this version of a page of the pause menu.
    #[serde(rename = "ui.pause.selected")]
    UiPauseSelected { page: u32, serial: u32, row: u32 },
    /// The player set a toggle (0 or 1) or a slider (0 to [`crate::gameui::pause::MAX_SLIDER`]).
    #[serde(rename = "ui.pause.changed")]
    UiPauseChanged {
        page: u32,
        serial: u32,
        row: u32,
        value: u8,
    },
    /// This page of the pause menu is on screen.
    #[serde(rename = "ui.pause.opened")]
    UiPauseOpened { page: u32, serial: u32 },
    /// It no longer is, and why.
    #[serde(rename = "ui.pause.closed")]
    UiPauseClosed {
        page: u32,
        reason: crate::gameui::Closed,
    },
    /// This game has the character switcher the server announced
    /// ([`crate::gameui::switcher::ANNOUNCED`]): sent once a session, `shows` when it can show it.
    #[serde(rename = "ui.switcher.support")]
    UiSwitcherSupport { shows: bool },
    /// The character switcher is on the player's screen.
    #[serde(rename = "ui.switcher.opened")]
    UiSwitcherOpened,
    /// It no longer is, why, and the entry the player chose, when they did.
    #[serde(rename = "ui.switcher.closed")]
    UiSwitcherClosed {
        reason: crate::gameui::switcher::Left,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<u32>,
    },
    /// This game knows the loading screen and the camera over the sky as the server announced them
    /// ([`crate::sky::ANNOUNCED`]): sent once a session, `camera` when it can hold a camera of its own.
    #[serde(rename = "sky.support")]
    SkySupport { camera: bool },
    /// Where both are now: sent when it changes.
    #[serde(rename = "sky.told")]
    SkyTold(crate::sky::Told),
    /// The game put the player where the spawn of this token said ([`crate::order::Spawn`]).
    #[serde(rename = "spawned")]
    Spawned(crate::order::Spawned),
    /// What this game's phone can do ([`crate::phone::Support`]): sent once a session.
    #[serde(rename = "phone.support")]
    PhoneSupport(crate::phone::Support),
    /// How the player holds their phone now, by the game's own state number
    /// ([`crate::phone::state_word`]): sent when it changes.
    #[serde(rename = "phone.state")]
    PhoneState { state: i32 },
    /// What the player did in their phone ([`crate::phone::Event`]).
    #[serde(rename = "phone.event")]
    PhoneEvent(crate::phone::Event),
    /// This game knows the apps the server announced ([`crate::phone::apps::ANNOUNCED`]): sent
    /// once a session, `shows` when it can show them.
    #[serde(rename = "phone.apps.support")]
    PhoneAppsSupport { shows: bool },
    /// What the player did in a list app ([`crate::phone::apps::Done`]).
    #[serde(rename = "phone.act")]
    PhoneAct(crate::phone::apps::Done),
    /// The game made the look of this token (the orders `look` and `lookPreview`): `made` when
    /// the person stands drawn, with the pieces the game refused (`missing`, at most
    /// [`crate::MAX_LOOK_PIECES`]); not made when it could not make the person at all.
    /// `heightless`: the look had a height this game cannot give (made without it).
    #[serde(rename = "look.made")]
    LookMade {
        token: u32,
        made: bool,
        #[serde(default)]
        missing: Vec<u32>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        heightless: bool,
    },
    /// Where the game is with the running resources' assets ([`crate::assets::state`]): sent
    /// when it changes, at most once a second while downloading.
    #[serde(rename = "assets.state")]
    AssetsState(crate::assets::state::Report),
    /// The player settled on a seat or another of the game's scenario points (`sit`), or left
    /// it (none): sent when it changes ([`crate::sit`]). The server checks it against the
    /// player's state and tells every game (the order `sits`).
    #[serde(rename = "player.sit")]
    Sit {
        #[serde(default)]
        sit: Option<crate::sit::Sit>,
    },
    /// The game's own money changed by itself (protocol 27): by how many dollars its cash and its
    /// bank went up (positive) or down (negative), both in one report when they moved together
    /// (an ATM). Only once the server told the game its balances (the order `money`), and never
    /// for what the game wrote of those. The server judges it (`Player.OnMoneyChanging`,
    /// `money_from_game`) and answers with the order `money`, made or refused.
    #[serde(rename = "money.moved")]
    MoneyMoved { cash: i64, bank: i64 },
    /// A part of a photo the server asked for (`photo`, [`crate::photo`]), in order.
    #[serde(rename = "photo.part")]
    PhotoPart(crate::photo::Part),
    /// The game could not take a photo the server asked for.
    #[serde(rename = "photo.failed")]
    PhotoFailed(crate::photo::Failed),
    /// A recording the server ordered (`record`, [`crate::record`]) started: its parts follow on
    /// the capture stream.
    #[serde(rename = "record.started")]
    RecordStarted {
        id: u64,
        /// Why a recording of the game that was to have sound has none (this game cannot record it):
        /// at most [`crate::record::MAX_WHY`] characters. None when the recording is as it was asked for.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        silent: Option<String>,
    },
    /// The game would not start a recording the server ordered, and why (the player did not
    /// allow it, in [`crate::permission::Refusal`]'s words; their voice is off; ...).
    #[serde(rename = "record.refused")]
    RecordRefused { id: u64, why: String },
    /// A recording ended in the game, and why; its last part was sent before this.
    #[serde(rename = "record.ended")]
    RecordEnded { id: u64, end: crate::record::End },
    /// Whether the player lets this server record their voice (their answer about their microphone):
    /// off until said, and said again on every connection. The server marks the frames of their speech
    /// it hands on ([`crate::datagram::voice`]).
    #[serde(rename = "voice.recordable")]
    VoiceRecordable { on: bool },
    /// What a model the server asked for is ([`crate::model`]).
    #[serde(rename = "model.facts")]
    Model(crate::model::Facts),
    /// An object of the map near this game's player turned broken or looted
    /// ([`crate::map_object`]): its model, the place it was first seen at, and the state it has
    /// now (never 0). The server keeps it and tells the games near it.
    #[serde(rename = "map.object")]
    MapObject(crate::map_object::MapObject),
    /// The anti-cheat's words from the player's PC, which the framework and the server pass on
    /// unread ([`crate::guard`], protocol 39).
    #[serde(rename = "guard.note")]
    GuardNote { data: String },
    /// An in-game function of `resource` ran natives with these effects in this game (the bits of
    /// `romevi_natives::effects::Effects`, protocol 39): sent when one starts, and again every
    /// [`crate::guard::EFFECT_AGAIN`] while it goes on. The server takes it only while a run of
    /// that resource goes on there.
    #[serde(rename = "script.effect")]
    ScriptEffect { resource: String, effects: u16 },
    /// The player uses (`on`: as they start, then every five seconds) or stopped using a game
    /// model's screen that shows `resource`'s page (`dui:SetOnModelScreen` with `use`, protocol
    /// 42): the prop's 64-bit model key and where it stands. A claim: the server checks it, ends
    /// what it hears nothing more of, tells the resources
    /// (`Player.OnModelScreenOpened`, `Player.OnModelScreenClosed`), and while it is open
    /// refuses the transfers the game makes by itself.
    #[serde(rename = "screen.used")]
    ScreenUsed {
        resource: String,
        model: u64,
        position: [f32; 3],
        on: bool,
    },
    /// What this game says of the game's own street events (protocol 42).
    #[serde(rename = "event.report")]
    EventReport(EventReport),
    /// This game knows the sign-in to the console the server announced
    /// ([`crate::console::ANNOUNCED`]): sent once a session, `shows` when it can open the field.
    #[serde(rename = "console.support")]
    ConsoleSupport { shows: bool },
    /// What the player typed into the field of opening `ask` ([`crate::console`]). For the server's
    /// own code alone: never handed to a resource, the anti-cheat or the log.
    #[serde(rename = "console.signIn")]
    ConsoleSignIn {
        ask: String,
        password: crate::console::Typed,
    },
}

/// What a game says of the game's own street events: whether it can host them, and the one it
/// hosts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "camelCase")]
pub enum EventReport {
    /// Whether this game can run them at all: sent once a session. Not on a build the framework
    /// does not know.
    Support { supported: bool },
    /// This game started event `program` at its place `entry`, as the order `worldEvents` let
    /// it. `reference` is the game's own number for it, which the answer (order `eventAnswer`)
    /// names.
    Started {
        reference: u32,
        program: u32,
        entry: u32,
    },
    /// The script of the event numbered `reference` came to its end in this game.
    Ended { reference: u32 },
    /// What the script of event `event` (the server's id) made in this game since the last one:
    /// at most [`MAX_EVENT_PROPOSALS`] people, vehicles and things, as the streets' proposals
    /// are. `claims` are shared entities of the streets the script took over. The server
    /// answers with the order `eventEntities`.
    Share {
        event: u32,
        entities: Vec<Ambient>,
        #[serde(default)]
        claims: Vec<u32>,
    },
    /// Which of the event's people got into or out of a vehicle: `(ped, vehicle, seat)`, the
    /// vehicle 0 for one on foot now.
    Seats {
        event: u32,
        seats: Vec<(u32, u32, i8)>,
    },
}

/// The most entities, claims or seats one report of an event carries.
pub const MAX_EVENT_PROPOSALS: usize = 16;
/// The most ambient entities one `street.propose` carries.
pub const MAX_STREET_PROPOSALS: usize = 32;

/// The most findings one `game.check` carries, and the most characters of each of its texts.
pub const MAX_CHECK_FINDINGS: usize = 64;
pub const MAX_CHECK_TEXT: usize = 128;
/// The most entities one `street.appearance` asks about.
pub const MAX_APPEARANCES: usize = 64;

/// How one of the streets' own looks, as the game that proposed it read it, so that the other
/// games' copies look the same. Each part is optional: what the game could not read is left to
/// the copy's game.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Appearance {
    /// A pedestrian's outfit (`_GET_EQUIPPED_OUTFIT_FOR_PED`, put on with
    /// `_SET_PRESET_OUTFIT_FOR_PED`); 0 unknown.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub outfit: u32,
    /// A car's dirt, 0 (clean) to [`MAX_DIRT`] (`GET_VEHICLE_DIRT_LEVEL`,
    /// `SET_VEHICLE_DIRT_LEVEL`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dirt: Option<f32>,
    /// A car's plate text, as the game shows it (`crate::plate`, protocol 29).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plate: Option<String>,
}

fn is_no_pull(pull: &u8) -> bool {
    *pull == 0
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

/// The most dirt a car has: `SET_VEHICLE_DIRT_LEVEL` ignores a level above 1.0 (its worker,
/// `+0x5E8B700`, compares with the constant `1.0` at `+0x5FC6ED8`, at `+0x5E8B733`; game build
/// 1.0.2.1, `docs/design/NATIVES-TRACED.md`, "Dirt").
pub const MAX_DIRT: f32 = 1.0;

impl Appearance {
    /// Nothing known.
    pub fn is_empty(&self) -> bool {
        self.outfit == 0 && self.dirt.is_none() && self.plate.is_none()
    }

    /// The appearance with what is not one dropped (dirt that is not a number from 0 to
    /// [`MAX_DIRT`], a plate [`crate::plate::Plate::new`] refuses).
    pub fn checked(self) -> Self {
        Self {
            dirt: self
                .dirt
                .filter(|dirt| dirt.is_finite() && (0.0..=MAX_DIRT).contains(dirt)),
            plate: self
                .plate
                .filter(|plate| crate::plate::Plate::new(plate).is_ok()),
            ..self
        }
    }
}

/// A pedestrian or a vehicle of the game's own population, as it proposes it for the shared
/// streets: the game's number for it (`reference`, which the answer names), what it is
/// ([`crate::entity::Kind`]'s code: 1 a vehicle, 2 a ped), its model and state. A ped's `engine`
/// is its health and `body` its armour. A ped in a vehicle of the same proposal names it by its
/// reference, with its seat.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
    crate::entity::FULL_HEALTH
}

impl ToServer {
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        encode(self)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        decode(bytes)
    }
}
