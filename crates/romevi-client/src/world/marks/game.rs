// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's natives behind [`Map`] (blips) and [`Draw`] (markers).
//!
//! A marker is made with `_CREATE_MARKER`, which takes one object the caller fills, laid out as
//! the research into the game's marker natives found it: its first word points at a small table
//! whose third word is the object's type id; kind 0, the plain marker, is the only kind made
//! here. The scale is taken as the width across and the height, and the alpha as 0 to 1: both
//! are still to be seen in the game.

use romevi_session::order::marks::{self, Marker};
use romevi_session::{PlayerId, entity::EntityId};
use serde_json::json;

use super::blips::{Map, PLAIN};
use super::markers::Draw;
use crate::game::{Game, native};
use crate::world::registry;

/// `BLIP_MODIFIER_FLASH_FOREVER`'s hash: the blip goes off and on until the modifier is taken
/// off. Probe-proven.
const FLASH_FOREVER: u32 = 0xC1DB_F36F;

/// The style a blip seen at every zoom is made with: the hash of `blip_style_mission`. The map's
/// styles for places say what the big map makes of their icon zoomed out (a plain square, then
/// nothing); a mission's says neither, so its icon stays at every zoom. Still to be seen in the
/// game on this build.
const EVERY_ZOOM: u32 = 0x63B8_3205;
/// The modifier that goes with [`EVERY_ZOOM`]: a style of one part, on the minimap only while
/// the blip is inside it, so the radar does not hold every such blip at its edge as it holds the
/// way to a mission. Its name is not known yet, only its hash; still to be seen in the game.
const INSIDE_THE_RADAR_ONLY: u32 = 0xF629_9840;

/// The type id of the plain marker (kind 0), the third word of the object's type table.
const MARKER_TYPE: u64 = 0x5BEA_AD65_474B_79D6;
/// The marker models the game draws: its cylinder, its chevron and its objective pink cylinder.
const CYLINDER_MODEL: u32 = 0x94FD_AE17;
const CHEVRON_MODEL: u32 = 0x0C5B_4035;
const PINK_CYLINDER_MODEL: u32 = 0xEC03_2ADD;
/// The object's size, and where its fields are in it.
const OBJECT_SIZE: usize = 0x70;
const MODEL_AT: usize = 0x08;
const POSITION_AT: usize = 0x18;
const COLOUR_AT: usize = 0x28;
const ROTATION_AT: usize = 0x38;
const SCALE_AT: usize = 0x48;
const ALPHA_AT: usize = 0x58;
/// The object starts this far past a sixteen-byte boundary (its vectors are then aligned).
const OBJECT_OFFSET: usize = 8;

/// The object's type table: its third word is the type id.
#[repr(C, align(16))]
struct TypeTable([u64; 3]);

static TYPE_TABLE: TypeTable = TypeTable([0, 0, MARKER_TYPE]);

/// The buffer the object is laid out in.
#[repr(C, align(16))]
struct ObjectBuffer([u8; OBJECT_OFFSET + OBJECT_SIZE]);

fn model(shape: u8) -> Option<u32> {
    match shape {
        marks::CYLINDER => Some(CYLINDER_MODEL),
        marks::CHEVRON => Some(CHEVRON_MODEL),
        marks::PINK_CYLINDER => Some(PINK_CYLINDER_MODEL),
        _ => None,
    }
}

/// The object `_CREATE_MARKER` takes for `marker`, at [`OBJECT_OFFSET`] in its buffer.
fn object(marker: &Marker) -> Option<ObjectBuffer> {
    let mut buffer = ObjectBuffer([0; OBJECT_OFFSET + OBJECT_SIZE]);
    let mut put = |at: usize, bytes: &[u8]| {
        let start = OBJECT_OFFSET + at;
        buffer.0[start..start + bytes.len()].copy_from_slice(bytes);
    };
    let table = std::ptr::from_ref(&TYPE_TABLE) as u64;
    put(0, &table.to_le_bytes());
    put(MODEL_AT, &model(marker.shape)?.to_le_bytes());
    let vector = |v: [f32; 3]| -> Vec<u8> {
        [v[0], v[1], v[2], 0.0]
            .iter()
            .flat_map(|f| f.to_le_bytes())
            .collect()
    };
    put(POSITION_AT, &vector(marker.position));
    put(COLOUR_AT, &marker.colour.to_le_bytes());
    put(
        ROTATION_AT,
        &vector(crate::game::angles::to_game(marker.rotation)),
    );
    let width = marker.radius * 2.0;
    put(SCALE_AT, &vector([width, width, marker.height]));
    put(ALPHA_AT, &marker.alpha.to_le_bytes());
    Some(buffer)
}

/// The game's blips and markers, for one frame.
pub(super) struct GameMarks<'g, 'a> {
    pub game: &'g Game<'a>,
    pub me: Option<PlayerId>,
}

impl Map for GameMarks<'_, '_> {
    fn add(&mut self, position: [f32; 3], radius: Option<f32>, every_zoom: bool) -> Option<i64> {
        let at = json!({"x": position[0], "y": position[1], "z": position[2]});
        let style = if every_zoom { EVERY_ZOOM } else { PLAIN };
        let handle = match radius {
            Some(radius) => self.game.int(
                native!("BLIP_ADD_FOR_RADIUS"),
                &[json!(style), at, json!(radius), json!(false)],
            ),
            None => self
                .game
                .int(native!("BLIP_ADD_FOR_COORDS"), &[json!(style), at]),
        }?;
        if handle == 0 {
            static TOLD: std::sync::Once = std::sync::Once::new();
            TOLD.call_once(|| tracing::warn!("marks: the game made no blip for the server's"));
            return None;
        }
        if every_zoom {
            self.game.run(
                native!("BLIP_ADD_MODIFIER"),
                &[json!(handle), json!(INSIDE_THE_RADAR_ONLY)],
            );
        }
        Some(handle)
    }

    fn sprite(&mut self, blip: i64, sprite: u32) {
        // The last argument would also name the blip from a text label of the same hash, which
        // an icon's name need not be: the icon only.
        self.game.run(
            native!("SET_BLIP_SPRITE"),
            &[json!(blip), json!(sprite), json!(false)],
        );
    }

    fn scale(&mut self, blip: i64, scale: f32) {
        self.game
            .run(native!("SET_BLIP_SCALE"), &[json!(blip), json!(scale)]);
    }

    fn flashing(&mut self, blip: i64, flashing: bool) {
        let native = if flashing {
            native!("BLIP_ADD_MODIFIER")
        } else {
            native!("BLIP_REMOVE_MODIFIER")
        };
        self.game.run(native, &[json!(blip), json!(FLASH_FOREVER)]);
    }

    fn colour(&mut self, blip: i64, colour: Option<u32>) {
        // The override takes the hash of one of the game's `color_*` names, as the style rows it
        // overrides hold them; switched off, the blip's own colour is back. Still to be seen in
        // the game: if it takes no such hash, a colour-only modifier per colour stands in here.
        let (on, hash) = match colour {
            Some(hash) => (true, hash),
            None => (false, 0),
        };
        self.game.run(
            native!("_BLIP_OVERRIDE_COLOUR"),
            &[json!(blip), json!(on), json!(hash)],
        );
    }

    fn label(&mut self, blip: i64, words: &str) {
        // A blip's handle is one 32-bit cell, as the natives give and take it.
        let handle = blip as i32;
        // SAFETY: the frame runs on the framework's script thread, inside its scope.
        let named = unsafe { romevi_game::blip::set_words(self.game.image(), handle, words) };
        if !named {
            static TOLD: std::sync::Once = std::sync::Once::new();
            TOLD.call_once(|| tracing::warn!("marks: a blip's label could not be given"));
        }
    }

    fn place(&mut self, blip: i64, position: [f32; 3]) {
        let at = json!({"x": position[0], "y": position[1], "z": position[2]});
        self.game
            .run(native!("SET_BLIP_COORDS"), &[json!(blip), at]);
    }

    fn exists(&mut self, blip: i64) -> bool {
        self.game.bool(native!("DOES_BLIP_EXIST"), &[json!(blip)])
    }

    fn remove(&mut self, blip: i64) {
        // REMOVE_BLIP takes the handle by address.
        #[repr(C, align(16))]
        struct Cell(i64, i64);
        let mut cell = Cell(blip, 0);
        // SAFETY: the one pointer is to `cell`, sixteen aligned bytes of the framework's own
        // that live through the call; the native reads the handle there and may clear it.
        unsafe {
            self.game
                .raw(native!("REMOVE_BLIP"), &[(&raw mut cell) as u64])
        };
    }

    fn target(&mut self, player: Option<u64>, entity: Option<u32>) -> Option<[f32; 3]> {
        let ped = match (player, entity) {
            (Some(player), _) if Some(PlayerId::new(player)) == self.me => self.game.ped()?,
            (Some(player), _) => {
                let guid = registry::stand_in(PlayerId::new(player))?;
                self.game.valid(guid).then(|| crate::game::entity(guid))?
            }
            (None, Some(entity)) => {
                let guid = registry::shared_local(EntityId::new(u64::from(entity))?)?;
                self.game.valid(guid).then(|| crate::game::entity(guid))?
            }
            (None, None) => return None,
        };
        self.game
            .vector(native!("GET_ENTITY_COORDS"), &[ped, json!(false)])
    }
}

impl Draw for GameMarks<'_, '_> {
    fn make(&mut self, marker: &Marker) -> Option<i32> {
        let mut buffer = object(marker)?;
        let at = buffer.0.as_mut_ptr() as u64 + OBJECT_OFFSET as u64;
        // SAFETY: the one pointer is into `buffer`, the framework's own bytes laid out as the
        // native reads them (the whole object, sixteen-aligned vectors), which live through the
        // call; the type table it points at is a static.
        let cells = unsafe { self.game.raw(native!("_CREATE_MARKER"), &[at]) }?;
        let handle = cells[0] as i32;
        if handle == 0 {
            static TOLD: std::sync::Once = std::sync::Once::new();
            TOLD.call_once(|| tracing::warn!("marks: the game made no marker for the server's"));
            return None;
        }
        tracing::debug!("marks: marker {} drawn as {handle}", marker.id);
        Some(handle)
    }

    fn remove(&mut self, handle: i32) {
        self.game.run(native!("_REMOVE_MARKER"), &[json!(handle)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marker_s_object_has_its_fields_where_the_game_reads_them() {
        let marker = Marker {
            id: 1,
            shape: marks::CHEVRON,
            position: [1.0, 2.0, 3.0],
            rotation: [0.0, 0.0, 90.0],
            radius: 1.5,
            height: 2.0,
            colour: 0x333F_C632,
            alpha: 0.5,
        };
        let buffer = object(&marker).unwrap();
        let object = &buffer.0[OBJECT_OFFSET..];
        let word = |at: usize| u32::from_le_bytes(object[at..at + 4].try_into().unwrap());
        let float = |at: usize| f32::from_le_bytes(object[at..at + 4].try_into().unwrap());
        assert_eq!(
            u64::from_le_bytes(object[..8].try_into().unwrap()),
            std::ptr::from_ref(&TYPE_TABLE) as u64
        );
        assert_eq!(word(MODEL_AT), CHEVRON_MODEL);
        assert_eq!(float(POSITION_AT + 8), 3.0);
        assert_eq!(word(COLOUR_AT), 0x333F_C632);
        // Its degrees as the radians the game draws it by.
        assert_eq!(float(ROTATION_AT + 8), std::f32::consts::FRAC_PI_2);
        assert_eq!([float(SCALE_AT), float(SCALE_AT + 8)], [3.0, 2.0]);
        assert_eq!(float(ALPHA_AT), 0.5);
        // The vectors sit on sixteen-byte boundaries.
        let base = buffer.0.as_ptr() as usize;
        assert_eq!((base + OBJECT_OFFSET + POSITION_AT) % 16, 0);
        assert!(super::object(&Marker { shape: 9, ..marker }).is_none());
    }
}
