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

/// Set the player's armour to `amount`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Armour {
    pub amount: i64,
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
/// player's id or a shared ped's entity id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Damage {
    pub target: u64,
    /// The player (or ped) blamed; 0 for none.
    pub attacker: u64,
    pub weapon: u32,
    /// What was taken; 0 when a resource set the health.
    pub damage: f32,
    pub health: f32,
    pub dead: bool,
    /// The game's tag of the bone hit; 0 for none or unknown.
    pub bone: u32,
    /// An explosion's or a fire's damage; none for a hit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<Cause>,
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

/// A hit on `target` the server did not take, and why (the referee's refusal code).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refused {
    pub target: u64,
    pub code: u32,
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

/// A resource put the player in `seat` of `entity`; none: out of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatOrder {
    pub entity: u32,
    pub seat: Option<i8>,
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
/// `variants` in those colour keys (a [`crate::Look`]), then answer with `token`
/// ([`crate::packet::ToServer::LookMade`]). `model` 0: back to the game's own character.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Become {
    pub model: u64,
    pub pieces: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<(u32, u32)>,
    pub token: u32,
}

/// A person only this player sees, made of `model` and drawn in `pieces` (the pieces of
/// `variants` in those colour keys), standing at
/// `position` facing `heading` (radians); it replaces the one before. Answered with `token`
/// like [`Become`]. `model` 0: remove it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LookPreview {
    pub model: u64,
    pub pieces: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<(u32, u32)>,
    pub position: [f32; 3],
    pub heading: f32,
    pub token: u32,
}

/// What these players are drawn as: `(player, model, pieces)`. An entry with model 0 or no
/// pieces: the model's own look (a player who went back to the game's own character).
/// `variants`: `(player, colours)` for the players of `looks` with pieces in another colour
/// than their normal one (a [`crate::Look`]'s `variants`); a player not in it has none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Looks {
    pub looks: Vec<(u64, u64, Vec<u32>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<(u64, Vec<(u32, u32)>)>,
}

/// What these shared vehicles look like: `(entity, preset, parts)` (a
/// [`crate::VehicleLook`]'s fields). An entry with preset 0 and no parts: the vehicle has no
/// look of a resource's any more (it went, or its look was cleared).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VehicleLooks {
    pub looks: Vec<(u32, u32, Vec<u32>)>,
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

/// The attachments on these players' weapons: `(player, weapon, attachments)`, each list checked
/// by [`crate::weapon_attachments::check`]. An empty list: that player's weapon has none of a
/// resource's any more (they were taken off, the weapon was taken, or the player left).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponAttachments {
    pub players: Vec<(u64, u32, Vec<u32>)>,
}

/// The most replacements of the game's textures a server keeps.
pub const MAX_TEXTURE_REPLACEMENTS: usize = 4096;
/// The longest name of a streamed texture (the stem of its `.dds` file, at most the asset name's
/// 80 bytes less the extension).
pub const MAX_TEXTURE_NAME: usize = 76;

/// Which of the game's textures show a streamed one instead (protocol 41): always the whole map,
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
