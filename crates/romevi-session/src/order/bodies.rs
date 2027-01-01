// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What each order carries. A player or an entity the wire may leave out is its id, 0 for none;
//! the game checks every value before it acts on it.

use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

/// A map keyed by hashes, read from JSON's text keys: a packet is read through serde's buffer
/// (its tag comes first), which leaves a key text, so each is read as a number here.
fn hash_keys<'de, D: Deserializer<'de>>(reader: D) -> Result<BTreeMap<u32, String>, D::Error> {
    BTreeMap::<String, String>::deserialize(reader)?
        .into_iter()
        .map(|(key, name)| {
            key.parse()
                .map(|hash| (hash, name))
                .map_err(serde::de::Error::custom)
        })
        .collect()
}

/// Put the player at `x`, `y`, `z` facing `heading` (radians), then answer with `token`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spawn {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub heading: f64,
    /// The spawn's one-time token: the answer ([`Spawned`]) names it.
    pub token: String,
}

/// The server took the spawn of this token.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpawnTaken {
    pub token: String,
}

/// The game's answer: it put the player where the spawn of this token said.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spawned {
    pub token: String,
}

/// Whether a resource holds this player's spawn (protocol 24): sent when it changes. While held,
/// the game takes its loading screen down without waiting for the spawn, so the resource's screen
/// is seen; the spawn that follows arrives under a fade.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpawnHeld {
    pub held: bool,
}

/// A resource made this game's player a spectator, moved their feed, or let them go (protocol
/// 26). While `on`, the game parks its player's body where it is (hidden, frozen, out of harm)
/// and shows the world from a camera of its own: from `at` looking at `look` (level and north
/// without one), or following `player` or the shared `entity` (0: none) once its copy is in the
/// game, from `at` until then. Each order is the whole answer: it replaces the one before. Off,
/// the camera and the body are the player's again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Spectate {
    pub on: bool,
    #[serde(default)]
    pub at: [f32; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<[f32; 3]>,
    #[serde(default)]
    pub player: u64,
    #[serde(default)]
    pub entity: u32,
}

/// The server's balances for the player, in whole dollars (0 to 2,147,483,647 each): the game
/// puts them in its own money, the wallet's cash and the bank, so its HUD, its ATMs and its shops
/// read what the server keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Money {
    pub cash: i64,
    pub bank: i64,
}

/// A resource moved the player to `position`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Teleport {
    pub position: [f32; 3],
}

/// Give the player this weapon (a `WEAPONSPEC_` key) and put it in hand.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GiveWeapon {
    pub weapon: u32,
}

/// Take this weapon (a `WEAPONSPEC_` key) out of the player's inventory (protocol 39).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakeWeapon {
    pub weapon: u32,
}

/// Set the player's armour to `amount`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Armour {
    pub amount: i64,
}

/// The player's ammunition, which the server holds (protocol 39): rounds by ammunition type, the
/// clip and the reserve together. The game changes its own by what the order says, never to a
/// total: shots still on their way to the server are in its count and not in the server's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ammo {
    /// The game's own ammunition goes first, all of it: when the session starts, so nothing
    /// comes along from elsewhere. What follows is then all there is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fresh: bool,
    /// Rounds more, or fewer when negative, of the ammunition each of these weapons takes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub weapons: Vec<(u32, i32)>,
    /// The same, by ammunition type.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<(u32, i32)>,
}

/// How many character attributes the game has, numbered from 0 (protocol 27). Seen in the game's
/// character attribute data, not yet checked in the game.
pub const ATTRIBUTES: u8 = 41;
/// The highest rank of a character attribute; the lowest is 0. As the game's attribute data has
/// it, not yet checked in the game.
pub const MAX_ATTRIBUTE_RANK: u8 = 100;

/// Every attribute rank the server keeps for the player on this server (protocol 27): an
/// attribute's number ([`ATTRIBUTES`]) and its rank (0 to [`MAX_ATTRIBUTE_RANK`]), by attribute.
/// The game puts them on the player's character and back to its default each attribute it set
/// that the list no longer has. Sent when a resource changes one, at a join, after each spawn and
/// after a skin is made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttributeRanks {
    pub ranks: Vec<(u8, u8)>,
}

impl AttributeRanks {
    /// The ranks with every pair out of range left out.
    pub fn checked(&self) -> Vec<(u8, u8)> {
        self.ranks
            .iter()
            .copied()
            .filter(|(attribute, rank)| *attribute < ATTRIBUTES && *rank <= MAX_ATTRIBUTE_RANK)
            .collect()
    }
}

/// What hurt a player when no hit did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cause {
    Explosion,
    Fire,
}

impl Cause {
    /// The word the wire and the resources use.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Explosion => "explosion",
            Self::Fire => "fire",
        }
    }
}

/// `target`'s health is now `health` (the game's units); `dead` when it died. `target` is a
/// player's id or a shared ped's entity id. Its armour is the server's too: `armour` is what it
/// is now (protocol 27).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Damage {
    pub target: u64,
    /// The player (or ped) blamed; 0 for none.
    pub attacker: u64,
    pub weapon: u32,
    /// What was taken, from the armour and the health together; 0 when a resource set the
    /// health.
    pub damage: f32,
    pub health: f32,
    pub dead: bool,
    /// The game's tag of the bone hit; 0 for none or unknown.
    pub bone: u32,
    /// An explosion's or a fire's damage; none for a hit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<Cause>,
    /// The target's armour now (a player's or a shared ped's), the game's units; none from a
    /// server that sends none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub armour: Option<f32>,
}

/// Player `player`'s ped plays `clip` (none: the script's animation stops), as a resource asked:
/// sent to their own game and to every other.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Animation {
    pub player: u64,
    pub clip: Option<crate::clip::Clip>,
    /// The game's animation task flags (`eTaskAnimationAiFlags`), as they were given.
    pub ai_flags: u32,
    /// The game's IK flags for the clip (`eIkControlFlags`), as they were given; 0 none.
    #[serde(default)]
    pub ik_flags: u32,
    /// How long the clip takes to blend in and out, in milliseconds.
    #[serde(default = "crate::clip::default_blend_ms")]
    pub blend_in_ms: u16,
    #[serde(default = "crate::clip::default_blend_ms")]
    pub blend_out_ms: u16,
    /// The 32-bit hash of a bone filter's name that keeps the clip to some of the body's bones;
    /// 0 (the default) for none, which leaves the game's block as it was (protocol 43; an
    /// unverified reading of the block, not yet seen in the game).
    #[serde(default)]
    pub filter: u32,
    /// How long it plays, in milliseconds; -1 for the clip's own length (or until stopped, when
    /// it loops).
    pub duration: i32,
    /// How long it had played when this was sent, in milliseconds.
    pub elapsed: u32,
}

/// The entity set `set` (its 32-bit hash) of the game's interior at `at` is on or off, as a
/// resource asked: sent to every game in the world.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InteriorSet {
    pub at: [f32; 3],
    pub set: u32,
    pub on: bool,
}

/// A map part of the game's own world (its 64-bit key) is shown or hidden as a resource asked;
/// `shown` none: no running resource holds it any more, and each game gives it back to what it
/// was before the server first changed it. Sent to every game in the world (protocol 27).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapPart {
    pub part: u64,
    pub shown: Option<bool>,
}

/// One of the game's own scenery objects, named by its model's 64-bit key and its place (whole
/// centimetres, in metres), is hidden as a resource asked, or given back (`hidden` false): sent
/// to every game in the world (protocol 27).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SceneryHide {
    pub model: u64,
    pub at: [f32; 3],
    pub hidden: bool,
}

/// A hit on `target` the server did not take, and why (the referee's refusal code).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refused {
    pub target: u64,
    pub code: u32,
}

/// Of the players and shared peds this game is shown, the ones its player cannot hurt whatever the
/// shot is like: teammates while friendly fire is off, and whoever is invincible. All of them: it
/// replaces what was told before. For the game's hit marker alone; the server decides each hit.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spared {
    /// Players' ids and shared peds' entity ids, as [`Damage::target`].
    pub targets: Vec<u64>,
}

/// Show this explosion: `kind` the explosion type, at `at`, of `scale`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Explosion {
    pub kind: u32,
    pub at: [f32; 3],
    pub scale: f32,
    /// The player blamed; 0 for nobody.
    pub owner: u64,
    pub weapon: u32,
    /// The server's id of the launch it ends, whose copy goes; 0 for none.
    pub projectile: u64,
    /// The shared vehicle that exploded; 0 for none.
    pub vehicle: u64,
}

/// Fly a copy of launch `id`, thrown by player `owner`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Projectile {
    pub id: u64,
    pub owner: u64,
    pub weapon: u32,
    pub at: [f32; 3],
    pub velocity: [f32; 3],
}

/// Start this fire: on player `player`, on shared vehicle `vehicle`, or else on the ground at
/// `at` (each 0 for none).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fire {
    pub at: [f32; 3],
    /// The player blamed; 0 for nobody.
    pub owner: u64,
    pub player: u64,
    pub vehicle: u64,
    pub weapon: u32,
}

/// Put out every fire within `radius` metres of `at`: a fire the server kept
/// ended, or a resource put out what burns there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FireOut {
    pub at: [f32; 3],
    pub radius: f32,
}

/// What kind of claim a game made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Claim {
    Explosion,
    Projectile,
    /// A fire, a burn the game reported included.
    Fire,
}

/// A claim the server did not take: `code` is a [`crate::blast::Refusal`]; `id` the launch's
/// number for a projectile, else 0.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlastRefused {
    pub claim: Claim,
    pub code: u32,
    pub id: u64,
}

/// The answer to the car the game proposed as `reference`: the shared entity it is now, or 0
/// with the refusal's `code`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    pub reference: u32,
    pub entity: u32,
    pub code: u32,
}

/// The answer to the seat the player asked for: granted, or refused with `code`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seat {
    pub entity: u32,
    pub seat: i8,
    pub granted: bool,
    pub code: u32,
}

/// A resource put the player in `seat` of `entity`; none: out of it. Out with `jump`
/// (protocol 36), they jump out at once, the vehicle moving or not, instead of the vehicle
/// stopping first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatOrder {
    pub entity: u32,
    pub seat: Option<i8>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub jump: bool,
}

/// The relationship groups by hash, with the name the game adds each by, and each
/// `(relation, group, other)`: 0 companion to 5 hate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relationships {
    #[serde(deserialize_with = "hash_keys")]
    pub groups: BTreeMap<u32, String>,
    pub relations: Vec<(u8, u32, u32)>,
}

/// The answer to a pickup the player claimed: granted, or refused with `code`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pickup {
    pub entity: u32,
    pub granted: bool,
    pub code: u32,
}

/// The cells (each `size` metres square) of the shared streets the game's population fills,
/// with the most pedestrians and vehicles a cell holds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Streets {
    /// Whether the shared streets are on.
    pub on: bool,
    /// The player's routing bucket has no population.
    pub empty: bool,
    pub size: f32,
    pub cells: Vec<(i32, i32)>,
    pub peds: u16,
    pub vehicles: u16,
}

/// Which proposals were taken, `(reference, entity)`, and which refused, `(reference, code)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreetAnswer {
    pub accepted: Vec<(u32, u32)>,
    pub refused: Vec<(u32, u32)>,
}

/// Write the flight recorder now: the last 90 seconds of where this game put the copies of
/// other players and of vehicles against where they should be, as a file in the framework's
/// log folder. Asked from the server's console (`flightrecord`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlightRecord {}

/// How the streets' own asked about look: `(entity, outfit, dirt)`, 0 an outfit not known and
/// none a dirt not known.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Appearances {
    pub looks: Vec<(u32, u32, Option<f32>)>,
}

/// Become this person: the player's ped made of `model` and drawn in `pieces`, the pieces of
/// `variants` in those colour keys, `height` centimetres tall when not 0 (a [`crate::Look`]), then
/// answer with `token`
/// ([`crate::packet::ToServer::LookMade`]). `model` 0: back to the game's own character.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Become {
    pub model: u64,
    pub pieces: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<(u32, u32)>,
    #[serde(default, skip_serializing_if = "crate::look::is_own_height")]
    pub height: u16,
    pub token: u32,
}

/// A person only this player sees, made of `model` and drawn in `pieces` (the pieces of
/// `variants` in those colour keys, `height` centimetres tall when not 0), standing at
/// `position` facing `heading` (radians); it replaces the one before. Answered with `token`
/// like [`Become`]. `model` 0: remove it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LookPreview {
    pub model: u64,
    pub pieces: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<(u32, u32)>,
    #[serde(default, skip_serializing_if = "crate::look::is_own_height")]
    pub height: u16,
    pub position: [f32; 3],
    pub heading: f32,
    pub token: u32,
}

/// What these players are drawn as: `(player, model, pieces)`. An entry with model 0, or with no
/// pieces and no height: the model's own look (a player who went back to the game's own character).
/// `variants`: `(player, colours)` for the players of `looks` with pieces in another colour
/// than their normal one (a [`crate::Look`]'s `variants`); a player not in it has none.
/// `heights`: `(player, centimetres)` for the players of `looks` whose look has a height.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Looks {
    pub looks: Vec<(u64, u64, Vec<u32>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<(u64, Vec<(u32, u32)>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub heights: Vec<(u64, u16)>,
}

/// What these shared peds are drawn as (protocol 28): `(entity, model, pieces)`, a
/// [`crate::Look`] a resource gave the ped. An entry with model 0, or with no pieces and no height: the ped has no
/// look of a resource's any more (it went, or its look was cleared), and is drawn in its model's
/// own look. `variants`: `(entity, colours)` for the peds of `looks` with pieces in another colour
/// than their normal one; a ped not in it has none.
/// `heights`: `(entity, centimetres)` for the peds of `looks` whose look has a height.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PedLooks {
    pub looks: Vec<(u32, u64, Vec<u32>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<(u32, Vec<(u32, u32)>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub heights: Vec<(u32, u16)>,
}

/// What these shared vehicles look like: `(entity, preset, parts)` (a
/// [`crate::VehicleLook`]'s fields). An entry with preset 0 and no parts: the vehicle has no
/// look of a resource's any more (it went, or its look was cleared).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VehicleLooks {
    pub looks: Vec<(u32, u32, Vec<u32>)>,
}

/// What these shared vehicles have fitted ([`crate::vehicle_parts`]): each entry is all the server
/// has for that vehicle and replaces the one before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VehicleParts {
    pub vehicles: Vec<crate::vehicle_parts::VehicleFitting>,
}

/// Which other players this game's player passes through (protocol 21): the two do not collide,
/// nor do the cars they sit in. `everyone`: every other player, those who join later too;
/// otherwise the players listed. Each order is the whole answer: it replaces the one before.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassThrough {
    #[serde(default)]
    pub everyone: bool,
    #[serde(default)]
    pub players: Vec<u64>,
}

/// The phone these players take out (protocol 27): `(player, model)`, the model one of
/// [`crate::phone::MODELS`]; model 0: the game picks the phone again. A game gives its own
/// player the phone of its own entry, and the copies of the others theirs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneModels {
    pub players: Vec<(u64, u64)>,
}

impl PhoneModels {
    /// These entries into `table` (player to model): model 0, or a key that is not one of the
    /// game's phones, removes that player's.
    pub fn apply(&self, table: &mut std::collections::BTreeMap<u64, u64>) {
        for &(player, model) in &self.players {
            if crate::phone::is_model(model) {
                table.insert(player, model);
            } else {
                table.remove(&player);
            }
        }
    }
}

/// The attachments on these players' weapons: `(player, weapon, attachments)`, each list checked
/// by [`crate::weapon_attachments::check`]. An empty list: that player's weapon has none of a
/// resource's any more (they were taken off, the weapon was taken, or the player left).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponAttachments {
    pub players: Vec<(u64, u32, Vec<u32>)>,
}

/// Who carries whom (protocol 27): `(carrier, carried)`, player ids, for every carry the server
/// keeps. Each order is the whole list and replaces the one before; an empty list: nobody
/// carries anybody. A game shows each pair whose two players it has (its own player among
/// them) and lets go of a pair no longer listed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Carries {
    #[serde(default)]
    pub pairs: Vec<(u64, u64)>,
}

/// The most items one player has a rule for ([`Unlocks`], both lists together).
pub const MAX_ITEM_UNLOCKS: usize = 4096;

/// The single items resources opened or closed for this game's player (protocol 42), each the
/// 32-bit hash of an item's name: `on` reads unlocked whatever its kind's switch says
/// (`unlock_...` in [`crate::features::SYSTEMS`]), `off` has the game's own lock even when its
/// kind is on. Each order is the whole list and replaces the one before.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unlocks {
    #[serde(default)]
    pub on: Vec<u32>,
    #[serde(default)]
    pub off: Vec<u32>,
}

impl Unlocks {
    /// The rules by item, sorted, when they are ones a game takes: at most
    /// [`MAX_ITEM_UNLOCKS`]. An item in both lists is off.
    pub fn checked(&self) -> Option<Vec<(u32, bool)>> {
        if self.on.len() + self.off.len() > MAX_ITEM_UNLOCKS {
            return None;
        }
        let on = self.on.iter().map(|item| (*item, true));
        let off = self.off.iter().map(|item| (*item, false));
        let rules: BTreeMap<u32, bool> = on.chain(off).collect();
        Some(rules.into_iter().collect())
    }
}

/// Where these players sit (protocol 27): `(player, sit)`, each sit checked by
/// [`crate::sit::Sit::check`]. None: that player sits no longer (they stood up, went, or the
/// server let the sit go).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sits {
    pub players: Vec<(u64, Option<crate::sit::Sit>)>,
}

/// The most places [`WorldEvents`] names as taken, and so the most events of one routing bucket.
pub const MAX_HELD_EVENTS: usize = 64;

/// What a game may do with the game's own street events now. The kinds that are on travel with
/// the features ([`crate::features`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldEvents {
    /// This game may start an event now.
    pub may_host: bool,
    /// The places taken in the player's routing bucket, `(program, entry)`: at most
    /// [`MAX_HELD_EVENTS`].
    pub held: Vec<(u32, u32)>,
    /// The most entities one event may share.
    pub entities: u16,
}

/// The answer to an event a game started: the server's id for it, or why it is refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventAnswer {
    /// The game's own number for it.
    pub reference: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<u32>,
    /// The reason's code when it is refused; 0 when it is taken.
    #[serde(default)]
    pub code: u32,
}

/// The server ends an event: its script is told to leave.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventEnd {
    pub event: u32,
    /// Why, in one word (`cancelled`, `host-left`, `zone`).
    pub reason: String,
}

/// Which of the entities a game proposed for its event were taken, `(reference, entity)`, and
/// which refused, `(reference, code)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventEntities {
    pub event: u32,
    pub accepted: Vec<(u32, u32)>,
    pub refused: Vec<(u32, u32)>,
}

/// What the server holds of this game's player's own body (protocol 28): the bits of
/// [`crate::entity::player_flag`]. Each order is the whole state: it replaces the one before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Condition {
    pub flags: u8,
}

/// How much shared vehicle `entity`'s tank holds from now on (protocol 42), 0.0 empty to 1.0
/// full: the server's word, whatever the game has in it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tank {
    pub entity: u32,
    pub level: f32,
}

/// The most replacements of the game's textures a server keeps.
pub const MAX_TEXTURE_REPLACEMENTS: usize = 4096;
/// The longest name of a streamed texture (the stem of its `.dds` file, at most the asset name's
/// 80 bytes less the extension).
pub const MAX_TEXTURE_NAME: usize = 76;

/// Which of the game's textures show a streamed one instead (protocol 29): always the whole map,
/// when the push stream opens and whenever it changes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextureReplacements {
    pub entries: Vec<TextureReplacement>,
}

/// One replacement: the texture of key `original` (the game's own or a streamed one's) shows the
/// streamed texture `texture`, the lowercase name of a `.dds` file a running resource streams.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextureReplacement {
    pub original: u64,
    pub texture: String,
}

impl TextureReplacements {
    /// Whether every value is in bounds: at most [`MAX_TEXTURE_REPLACEMENTS`] entries, each
    /// original once, and every name a lowercase streamed name.
    pub fn checked(&self) -> bool {
        let mut originals = std::collections::BTreeSet::new();
        self.entries.len() <= MAX_TEXTURE_REPLACEMENTS
            && self
                .entries
                .iter()
                .all(|entry| originals.insert(entry.original) && texture_name(&entry.texture))
    }
}

/// A streamed texture's name: lowercase ASCII letters, digits, `_` and `-`, not empty.
fn texture_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_TEXTURE_NAME
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-'))
}

/// Objects of the map and the state each must have (protocol 32): at most
/// [`crate::map_object::MAX_MAP_OBJECTS`]. State 0 puts the object back whole.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapObjects {
    pub objects: Vec<crate::map_object::MapObject>,
}

/// One player, object or vehicle fastened to a target (protocol 36; entities 40): `subject` (a
/// player's id, or a shared entity's above `ENTITY_BASE`) is attached to `target` (a player's id, or a shared entity's above
/// `ENTITY_BASE`) at `bone` (the game's bone tag or name hash; 0 for the target's origin),
/// `offset` metres and `rotation` degrees in that bone's space, colliding with nothing unless
/// `collision`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fastening {
    pub subject: u64,
    pub target: u64,
    #[serde(default)]
    pub bone: u32,
    #[serde(default)]
    pub offset: [f32; 3],
    #[serde(default)]
    pub rotation: [f32; 3],
    #[serde(default)]
    pub collision: bool,
}

/// Who is fastened to what (protocol 36): always the whole list of what the game is told of, the
/// subjects and targets it shows (its own player among them). A subject no longer listed is let
/// go.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fastened {
    #[serde(default)]
    pub all: Vec<Fastening>,
}

/// Shared peds in a fight, only for a game that said `ped.support`. `styles`: `(entity, hash)`, how
/// these peds fight hand to hand, 0 their own way again: every ped with a style when the game says its
/// word, then one when it changes. `falls`: `(entity, milliseconds)`, peds this game simulates that
/// fall now and get up by themselves; the other games see them lie by its reports.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PedFights {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub styles: Vec<(u32, u32)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub falls: Vec<(u32, u16)>,
}
