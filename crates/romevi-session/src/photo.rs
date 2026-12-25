// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Photos of a player's game (protocol 27): a resource asks for one (`player:TakePhoto`) and
//! gets the game's frame as a PNG, once the player allowed screenshots on their own PC
//! (protocol 42, [`crate::capture`]).
//!
//! The server orders it ([`Ask`], the order `photo`, naming the resource and its reason); the
//! game asks the player when it must, then takes the frame as the game drew
//! it, before any page of the server's or the framework's is drawn on it, scaled down to at most
//! the width asked for, and sends the PNG back in parts ([`Part`], `photo.part`, at most
//! [`PART`] bytes each and [`MAX_PHOTO`] in all), or says why it could not ([`Failed`],
//! `photo.failed`). The server puts the parts together ([`Assembly`]), checking each as it comes.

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
/// What every PNG file starts with.
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];

/// The order `photo`: take photo `id`, at most `width` pixels wide, for `resource`, which gives
/// `reason` (shown to the player when they are asked; may be empty). Since protocol 42 the
/// resource and the reason are within [`crate::capture::fits`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub id: u64,
    pub width: u32,
    pub resource: String,
    pub reason: String,
}

impl Ask {
    /// Whether the order's words are within the limits; the game refuses one that is not.
    pub fn fits(&self) -> bool {
        crate::capture::fits(&self.resource, &self.reason)
    }

    /// The order the tests take as their sample.
    #[cfg(test)]
    pub(crate) fn sample() -> Self {
        Self {
            id: 7,
            width: 640,
            resource: "gallery".into(),
            reason: "for the gallery".into(),
        }
    }
}

/// One part of photo `id`: number `index` of `count`, the photo's size, and its PNG bytes as
/// base64.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub id: u64,
    pub index: u32,
    pub count: u32,
    pub width: u32,
    pub height: u32,
    pub png: String,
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

/// The parts that carry `png`, a photo of `width` by `height`; none when it is larger than
/// [`MAX_PHOTO`].
pub fn parts(id: u64, width: u32, height: u32, png: &[u8]) -> Option<Vec<Part>> {
    if png.is_empty() || png.len() > MAX_PHOTO {
        return None;
    }
    let count = u32::try_from(png.len().div_ceil(PART)).ok()?;
    let parts = png
        .chunks(PART)
        .enumerate()
        .map(|(index, chunk)| Part {
            id,
            index: index as u32,
            count,
            width,
            height,
            png: STANDARD.encode(chunk),
        })
        .collect();
    Some(parts)
}

/// A photo's parts as they come, in order.
#[derive(Debug, Default)]
pub struct Assembly {
    id: u64,
    count: u32,
    size: (u32, u32),
    png: Vec<u8>,
}

impl Assembly {
    /// For photo `id`, which the server asked for.
    pub fn new(id: u64) -> Self {
        Self {
            id,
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

    fn png(length: usize) -> Vec<u8> {
        let mut bytes = PNG_SIGNATURE.to_vec();
        bytes.resize(length, 7);
        bytes
    }

    #[test]
    fn a_photo_goes_in_parts_and_comes_back_whole() {
        let photo = png(PART * 2 + 10);
        let parts = parts(9, 640, 360, &photo).unwrap();
        assert_eq!(parts.len(), 3);
        let mut assembly = Assembly::new(9);
        assert_eq!(assembly.add(&parts[0]), Ok(None));
        assert_eq!(assembly.add(&parts[1]), Ok(None));
        let whole = assembly.add(&parts[2]).unwrap().unwrap();
        assert_eq!((whole.id, whole.width, whole.height), (9, 640, 360));
        assert_eq!(whole.png, photo);
        // Too large to send at all.
        assert!(super::parts(1, 640, 360, &png(MAX_PHOTO + 1)).is_none());
    }

    #[test]
    fn parts_out_of_turn_of_another_photo_or_not_a_png_are_refused() {
        let photo = png(PART + 1);
        let parts = parts(4, 640, 360, &photo).unwrap();
        assert!(Assembly::new(5).add(&parts[0]).is_err(), "another photo");
        assert!(Assembly::new(4).add(&parts[1]).is_err(), "the second first");
        let mut assembly = Assembly::new(4);
        assembly.add(&parts[0]).unwrap();
        let mut resized = parts[1].clone();
        resized.height = 100;
        assert!(assembly.add(&resized).is_err(), "another size");
        let text = super::parts(4, 640, 360, b"not a png").unwrap();
        assert!(Assembly::new(4).add(&text[0]).unwrap_err().contains("PNG"));
        let mut many = parts[0].clone();
        many.count = MAX_PARTS + 1;
        assert!(Assembly::new(4).add(&many).is_err());
    }

    #[test]
    fn an_order_names_its_resource_and_reason_and_comes_back_whole() {
        let ask = Ask {
            id: 3,
            width: 640,
            resource: "gallery".into(),
            reason: "for the gallery".into(),
        };
        let wire = serde_json::to_value(&ask).unwrap();
        assert_eq!(serde_json::from_value::<Ask>(wire).unwrap(), ask);
        assert!(ask.fits());
        let long = Ask {
            reason: "a".repeat(crate::capture::MAX_REASON + 1),
            ..ask
        };
        assert!(!long.fits());
    }

    #[test]
    fn a_scripts_width_stays_within_the_limits() {
        assert_eq!(width_of(None), DEFAULT_WIDTH);
        assert_eq!(width_of(Some(1)), MIN_WIDTH);
        assert_eq!(width_of(Some(10_000)), MAX_WIDTH);
        assert_eq!(width_of(Some(320)), 320);
    }
}
