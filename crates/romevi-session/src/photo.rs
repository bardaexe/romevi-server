// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Photos of a player's game (protocol 27): a resource asks for one (`player:TakePhoto`) and
//! gets the game's frame as a PNG, if the player allows the server screenshots ([`crate::permission`]).
//!
//! The server orders it ([`Ask`], the order `photo`); the game takes the frame as the game drew
//! it, before any page of the server's or the framework's is drawn on it, scaled down to at most
//! the width asked for, and sends the PNG back in parts ([`Part`], `photo.part`, at most
//! [`PART`] bytes each and [`MAX_PHOTO`] in all), or says why it could not ([`Failed`],
//! `photo.failed`). The server puts the parts together ([`Assembly`]), checking each as it comes.
//!
//! A photo may be taken from a place ([`Camera`]): the game shows a script
//! camera there for a few frames, takes the photo, and goes back to the player's own view, which
//! the player keeps seeing all along.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};

/// The narrowest and the widest photo, in pixels.
pub const MIN_WIDTH: u32 = 64;
pub const MAX_WIDTH: u32 = 1280;
/// The width of a photo when the script names none.
pub const DEFAULT_WIDTH: u32 = 640;
/// The most PNG bytes one part carries (as base64, a third more: within a packet).
pub const PART: usize = 128 * 1024;
/// The largest photo, as PNG bytes.
pub const MAX_PHOTO: usize = 4 * 1024 * 1024;
/// The most parts of one photo.
pub const MAX_PARTS: u32 = MAX_PHOTO.div_ceil(PART) as u32;
/// The longest reason a game gives for a photo it could not take, in characters.
pub const MAX_WHY: usize = 200;
/// The farthest a photo's camera may be from the player, in metres: the game has the world
/// loaded only around them.
pub const MAX_CAMERA_DISTANCE: f32 = 200.0;
/// The narrowest and the widest field of view of a photo's camera, in degrees.
pub const MIN_FIELD_OF_VIEW: f32 = 5.0;
pub const MAX_FIELD_OF_VIEW: f32 = 120.0;
/// The field of view of a photo's camera when the script names none, in degrees.
pub const DEFAULT_FIELD_OF_VIEW: f32 = 50.0;
/// Why a photo from the player's own view is not taken for one from a [`Camera`].
pub const NOT_PLACED: &str = "this version of the game cannot take a photo from a place";
/// What every PNG file starts with.
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];

/// The order `photo`: take photo `id`, at most `width` pixels wide, of the player's own view or,
/// with a `camera`, from that place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ask {
    pub id: u64,
    pub width: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<Camera>,
}

/// Where a photo is taken from: a camera at `from`, looking at `look_at`, with a field of view
/// of `field_of_view` degrees.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Camera {
    pub from: [f32; 3],
    pub look_at: [f32; 3],
    pub field_of_view: f32,
}

impl Camera {
    /// Whether a game can show it: every number finite, the field of view within
    /// [`MIN_FIELD_OF_VIEW`] and [`MAX_FIELD_OF_VIEW`], and a place to look at that is not its own.
    pub fn is_sound(&self) -> bool {
        let finite = self.from.iter().chain(&self.look_at).all(|n| n.is_finite());
        finite
            && (MIN_FIELD_OF_VIEW..=MAX_FIELD_OF_VIEW).contains(&self.field_of_view)
            && self.from != self.look_at
    }

    /// Whether it is within [`MAX_CAMERA_DISTANCE`] of `player`.
    pub fn near(&self, player: [f32; 3]) -> bool {
        let squared: f32 = self
            .from
            .iter()
            .zip(player)
            .map(|(camera, player)| (camera - player).powi(2))
            .sum();
        squared <= MAX_CAMERA_DISTANCE.powi(2)
    }
}

/// A script's field of view, kept within [`MIN_FIELD_OF_VIEW`] and [`MAX_FIELD_OF_VIEW`];
/// [`DEFAULT_FIELD_OF_VIEW`] for none.
pub fn field_of_view_of(asked: Option<f32>) -> f32 {
    asked
        .filter(|degrees| degrees.is_finite())
        .unwrap_or(DEFAULT_FIELD_OF_VIEW)
        .clamp(MIN_FIELD_OF_VIEW, MAX_FIELD_OF_VIEW)
}

/// One part of photo `id`: number `index` of `count`, the photo's size, its PNG bytes as base64,
/// and whether it was taken from the asked [`Camera`] (an older game leaves this out: it knows no
/// camera and sends the player's own view).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub id: u64,
    pub index: u32,
    pub count: u32,
    pub width: u32,
    pub height: u32,
    pub png: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub placed: bool,
}

/// The game could not take photo `id`, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failed {
    pub id: u64,
    pub why: String,
}

/// A photo put together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Photo {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
}

/// A script's width, kept within [`MIN_WIDTH`] and [`MAX_WIDTH`]; [`DEFAULT_WIDTH`] for none.
pub fn width_of(asked: Option<u32>) -> u32 {
    asked.unwrap_or(DEFAULT_WIDTH).clamp(MIN_WIDTH, MAX_WIDTH)
}

/// The parts that carry `png`, the photo `ask` asked for, `width` by `height`; none when it is
/// larger than [`MAX_PHOTO`].
pub fn parts(ask: &Ask, width: u32, height: u32, png: &[u8]) -> Option<Vec<Part>> {
    if png.is_empty() || png.len() > MAX_PHOTO {
        return None;
    }
    let count = u32::try_from(png.len().div_ceil(PART)).ok()?;
    let parts = png
        .chunks(PART)
        .enumerate()
        .map(|(index, chunk)| Part {
            id: ask.id,
            index: index as u32,
            count,
            width,
            height,
            png: STANDARD.encode(chunk),
            placed: ask.camera.is_some(),
        })
        .collect();
    Some(parts)
}

/// A photo's parts as they come, in order.
#[derive(Debug, Default)]
pub struct Assembly {
    id: u64,
    /// The photo was asked for from a [`Camera`].
    placed: bool,
    count: u32,
    size: (u32, u32),
    png: Vec<u8>,
}

impl Assembly {
    /// For the photo `ask` the server asked for.
    pub fn new(ask: &Ask) -> Self {
        Self {
            id: ask.id,
            placed: ask.camera.is_some(),
            ..Self::default()
        }
    }

    /// The photo this puts together.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The next part: the photo when it was the last, or why the parts are wrong (the photo is
    /// then dropped).
    pub fn add(&mut self, part: &Part) -> Result<Option<Photo>, String> {
        let first = self.count == 0;
        let expected = u32::try_from(self.png.len().div_ceil(PART)).unwrap_or(u32::MAX);
        if part.id != self.id
            || part.count == 0
            || part.count > MAX_PARTS
            || (!first && (part.count, (part.width, part.height)) != (self.count, self.size))
            || part.index != expected
            || !(1..=MAX_WIDTH).contains(&part.width)
            || part.height == 0
        {
            return Err("the photo's parts do not follow each other".to_owned());
        }
        if self.placed && !part.placed {
            return Err(NOT_PLACED.to_owned());
        }
        let bytes = STANDARD
            .decode(&part.png)
            .map_err(|_| "a part of the photo is not base64".to_owned())?;
        let last = part.index + 1 == part.count;
        if bytes.is_empty() || bytes.len() > PART || (!last && bytes.len() != PART) {
            return Err("a part of the photo has the wrong size".to_owned());
        }
        if first && !bytes.starts_with(&PNG_SIGNATURE) {
            return Err("the photo is not a PNG".to_owned());
        }
        self.count = part.count;
        self.size = (part.width, part.height);
        self.png.extend_from_slice(&bytes);
        Ok(last.then(|| Photo {
            id: self.id,
            width: part.width,
            height: part.height,
            png: std::mem::take(&mut self.png),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own_view(id: u64) -> Ask {
        Ask {
            id,
            width: 640,
            camera: None,
        }
    }

    fn png(length: usize) -> Vec<u8> {
        let mut bytes = PNG_SIGNATURE.to_vec();
        bytes.resize(length, 7);
        bytes
    }

    #[test]
    fn a_photo_goes_in_parts_and_comes_back_whole() {
        let photo = png(PART * 2 + 10);
        let parts = parts(&own_view(9), 640, 360, &photo).unwrap();
        assert_eq!(parts.len(), 3);
        let mut assembly = Assembly::new(&own_view(9));
        assert_eq!(assembly.add(&parts[0]), Ok(None));
        assert_eq!(assembly.add(&parts[1]), Ok(None));
        let whole = assembly.add(&parts[2]).unwrap().unwrap();
        assert_eq!((whole.id, whole.width, whole.height), (9, 640, 360));
        assert_eq!(whole.png, photo);
        // Too large to send at all.
        assert!(super::parts(&own_view(1), 640, 360, &png(MAX_PHOTO + 1)).is_none());
    }

    #[test]
    fn parts_out_of_turn_of_another_photo_or_not_a_png_are_refused() {
        let photo = png(PART + 1);
        let parts = parts(&own_view(4), 640, 360, &photo).unwrap();
        assert!(
            Assembly::new(&own_view(5)).add(&parts[0]).is_err(),
            "another photo"
        );
        assert!(
            Assembly::new(&own_view(4)).add(&parts[1]).is_err(),
            "the second first"
        );
        let mut assembly = Assembly::new(&own_view(4));
        assembly.add(&parts[0]).unwrap();
        let mut resized = parts[1].clone();
        resized.height = 100;
        assert!(assembly.add(&resized).is_err(), "another size");
        let text = super::parts(&own_view(4), 640, 360, b"not a png").unwrap();
        assert!(
            Assembly::new(&own_view(4))
                .add(&text[0])
                .unwrap_err()
                .contains("PNG")
        );
        let mut many = parts[0].clone();
        many.count = MAX_PARTS + 1;
        assert!(Assembly::new(&own_view(4)).add(&many).is_err());
    }

    #[test]
    fn a_photo_of_the_players_view_is_not_taken_for_one_from_a_place() {
        let from_a_place = Ask {
            camera: Some(Camera {
                from: [1.0, 2.0, 40.0],
                look_at: [1.0, 2.0, 0.0],
                field_of_view: 60.0,
            }),
            ..own_view(6)
        };
        let placed = parts(&from_a_place, 640, 360, &png(10)).unwrap();
        assert!(Assembly::new(&from_a_place).add(&placed[0]).is_ok());
        // What an older game sends: it knows no camera.
        let old = serde_json::to_string(&parts(&own_view(6), 640, 360, &png(10)).unwrap()[0]);
        let old: Part = serde_json::from_str(&old.unwrap()).unwrap();
        assert!(!old.placed);
        assert_eq!(
            Assembly::new(&from_a_place).add(&old),
            Err(NOT_PLACED.to_owned())
        );
    }

    #[test]
    fn an_ask_goes_with_and_without_a_camera_and_comes_back_the_same() {
        let plain = Ask {
            id: 3,
            width: 320,
            camera: None,
        };
        let text = serde_json::to_string(&plain).unwrap();
        assert_eq!(text, r#"{"id":3,"width":320}"#, "an older ask's bytes");
        assert_eq!(serde_json::from_str::<Ask>(&text).unwrap(), plain);
        let placed = Ask {
            camera: Some(Camera {
                from: [1.0, 2.0, 30.5],
                look_at: [10.0, 2.0, 30.0],
                field_of_view: 40.0,
            }),
            ..plain
        };
        let text = serde_json::to_string(&placed).unwrap();
        assert!(text.contains(r#""lookAt":[10.0,2.0,30.0]"#), "{text}");
        assert!(text.contains(r#""fieldOfView":40.0"#), "{text}");
        assert_eq!(serde_json::from_str::<Ask>(&text).unwrap(), placed);
    }

    #[test]
    fn a_camera_is_sound_only_with_finite_numbers_and_near_only_within_reach() {
        let camera = Camera {
            from: [0.0, 0.0, 10.0],
            look_at: [5.0, 0.0, 10.0],
            field_of_view: DEFAULT_FIELD_OF_VIEW,
        };
        assert!(camera.is_sound());
        assert!(
            !Camera {
                from: [f32::NAN, 0.0, 0.0],
                ..camera
            }
            .is_sound()
        );
        assert!(
            !Camera {
                field_of_view: 1.0,
                ..camera
            }
            .is_sound()
        );
        assert!(
            !Camera {
                look_at: camera.from,
                ..camera
            }
            .is_sound(),
            "nowhere to look"
        );
        assert!(camera.near([0.0, MAX_CAMERA_DISTANCE, 10.0]));
        assert!(!camera.near([0.0, MAX_CAMERA_DISTANCE + 1.0, 10.0]));
        assert_eq!(field_of_view_of(None), DEFAULT_FIELD_OF_VIEW);
        assert_eq!(field_of_view_of(Some(1.0)), MIN_FIELD_OF_VIEW);
        assert_eq!(field_of_view_of(Some(f32::INFINITY)), DEFAULT_FIELD_OF_VIEW);
        assert_eq!(field_of_view_of(Some(70.0)), 70.0);
    }

    #[test]
    fn a_scripts_width_stays_within_the_limits() {
        assert_eq!(width_of(None), DEFAULT_WIDTH);
        assert_eq!(width_of(Some(1)), MIN_WIDTH);
        assert_eq!(width_of(Some(10_000)), MAX_WIDTH);
        assert_eq!(width_of(Some(320)), 320);
    }
}
