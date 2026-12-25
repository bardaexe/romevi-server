// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the blip and marker orders carry (protocol 20; a blip's label and colour 21; a blip seen at every zoom 41): the blips
//! and markers resources made that a game's player sees. A `put` makes or replaces; the game
//! changes only what differs. Nothing about them travels from a game to the server.

use serde::{Deserialize, Serialize};

/// The most blips or markers one `put` carries.
pub const MAX_MARKS: usize = 64;
/// The most blips one `blipMove` carries.
pub const MAX_MOVES: usize = 128;
/// The most ids one `drop` carries.
pub const MAX_IDS: usize = 256;
/// The most bytes of a blip's label.
pub const MAX_LABEL: usize = 64;

/// A marker's shape on the wire: the game's tall cylinder.
pub const CYLINDER: u8 = 1;
/// ... the game's chevron (an arrow).
pub const CHEVRON: u8 = 2;
/// ... the game's cylinder in its objective pink.
pub const PINK_CYLINDER: u8 = 3;

/// A blip as a game is given it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Blip {
    /// The server's id, unique while it lives.
    pub id: u32,
    /// Where it is; for one that follows, where its target was when this was sent.
    pub position: [f32; 3],
    /// The icon drawn instead of the plain blip's: the hash of one of the game's `blip_*`
    /// textures. None: the plain blip.
    #[serde(default)]
    pub sprite: Option<u32>,
    pub scale: f32,
    /// A circle of this many metres: a blip over an area.
    #[serde(default)]
    pub radius: Option<f32>,
    /// The player it follows.
    #[serde(default)]
    pub player: Option<u64>,
    /// The shared entity it follows.
    #[serde(default)]
    pub entity: Option<u32>,
    /// It goes off and on.
    #[serde(default)]
    pub flashing: bool,
    /// Its name on the map, at most [`MAX_LABEL`] bytes; none: the name the game gives it.
    #[serde(default)]
    pub label: Option<String>,
    /// One of the game's named colours (the hash of its `color_*` name); none: its own.
    #[serde(default)]
    pub colour: Option<u32>,
    /// Its icon stays on the big map at every zoom, all the way out (protocol 41); false: the
    /// game's plain objective style, which the map may hide zoomed out. Left out when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub every_zoom: bool,
}

/// Make or replace these blips of `resource`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlipPut {
    pub resource: String,
    pub blips: Vec<Blip>,
}

/// Where these following blips' targets are: for a game whose copy of the target is too far
/// to have one. `(id, position)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlipMove {
    pub blips: Vec<(u32, [f32; 3])>,
}

/// Remove these blips.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlipDrop {
    pub ids: Vec<u32>,
}

/// A marker as a game is given it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub id: u32,
    /// [`CYLINDER`], [`CHEVRON`] or [`PINK_CYLINDER`].
    pub shape: u8,
    /// Its base.
    pub position: [f32; 3],
    /// Turned about x, y and z, in degrees.
    pub rotation: [f32; 3],
    /// How wide (its radius) and how tall it is drawn, in metres.
    pub radius: f32,
    pub height: f32,
    /// One of the game's named colours: the hash of its `color_*` name.
    pub colour: u32,
    /// How opaque, 0 to 1.
    pub alpha: f32,
}

/// Make or replace these markers of `resource`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MarkerPut {
    pub resource: String,
    pub markers: Vec<Marker>,
}

/// Remove these markers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkerDrop {
    pub ids: Vec<u32>,
}

/// Remove every blip and marker of `resource` (it stopped), or of every resource (none: the
/// server starts this game over).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarksClear {
    #[serde(default)]
    pub resource: Option<String>,
}
