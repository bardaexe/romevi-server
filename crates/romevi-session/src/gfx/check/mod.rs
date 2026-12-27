// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The check every game movie passes, on the server when its resource starts and again in the
//! game before it loads: an uncompressed movie (`GFX` or `FWS`) for ActionScript 3 that holds no
//! script and no way to reach files.
//!
//! It walks the tags (sprites' too) and refuses, naming the tag and where it is:
//!
//! - script: `DoAction` (12), `DoInitAction` (59), `DoABC` (72 and 82), buttons with actions
//!   (`DefineButton` with an action list, `DefineButton2` with conditions), and clip actions in a
//!   placement (`PlaceObject2` and `PlaceObject3`);
//! - data the player may run or open: `DefineBinaryData` (87), and the images, gradients and
//!   sounds a movie names as outside files (the player's own tags 1001, 1003, 1006, 1007, 1009);
//! - imports from any name but the game's font library and icon movie ([`limits::IMPORTS`]);
//! - a movie whose first tag (after an exporter's own, `ExporterInfo`) does not declare ActionScript 3 (the game's player has no
//!   ActionScript 2), compressed movies, and broken lengths.

use super::limits;

/// The tag codes the check reads.
mod tag {
    pub const END: u16 = 0;
    pub const DEFINE_BUTTON: u16 = 7;
    pub const DO_ACTION: u16 = 12;
    pub const PLACE_OBJECT_2: u16 = 26;
    pub const DEFINE_BUTTON_2: u16 = 34;
    pub const DEFINE_SPRITE: u16 = 39;
    pub const IMPORT_ASSETS: u16 = 57;
    pub const DO_INIT_ACTION: u16 = 59;
    pub const FILE_ATTRIBUTES: u16 = 69;
    pub const PLACE_OBJECT_3: u16 = 70;
    pub const IMPORT_ASSETS_2: u16 = 71;
    pub const DO_ABC_OLD: u16 = 72;
    pub const DO_ABC: u16 = 82;
    pub const DEFINE_BINARY_DATA: u16 = 87;
    /// The player's own tag that says which tool wrote the movie: a `GFX` file starts with it.
    pub const EXPORTER_INFO: u16 = 1000;
    /// The player's own tags that name an outside file.
    pub const EXTERNAL_IMAGE: u16 = 1001;
    pub const EXTERNAL_GRADIENT: u16 = 1003;
    pub const EXTERNAL_SOUND: u16 = 1006;
    pub const EXTERNAL_STREAM_SOUND: u16 = 1007;
    pub const EXTERNAL_IMAGE_2: u16 = 1009;
}

/// `FileAttributes`' bit for ActionScript 3.
const ACTION_SCRIPT_3: u8 = 0x08;
/// A placement's flag for clip actions (the first flags byte of `PlaceObject2` and `PlaceObject3`).
const HAS_CLIP_ACTIONS: u8 = 0x80;
/// The header: the signature, the version and the file's length, before the stage's rectangle.
const HEADER: usize = 8;
/// A tag's short length that says a 32-bit length follows.
const LONG_LENGTH: u16 = 0x3F;
/// The bits of a tag's code and length word that hold the length.
const LENGTH_BITS: u32 = 6;
/// Twips in a pixel.
const TWIPS: i32 = 20;

/// What a movie that passed says of itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub version: u8,
    /// The stage's size in pixels.
    pub width: i32,
    pub height: i32,
    /// Frames a second, 8.8 fixed point as stored.
    pub frame_rate: u16,
    pub frames: u16,
    /// The names it imports from, each once.
    pub imports: Vec<String>,
}

/// Why a movie is refused, in words for the resource's author.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error(
        "it is {size} bytes; a game movie is at most {} bytes",
        limits::MAX_FILE
    )]
    TooBig { size: usize },
    #[error("it is compressed (`{0}`); save it uncompressed (a `GFX` or `FWS` file)")]
    Compressed(String),
    #[error("it is not a movie: it starts neither `GFX` nor `FWS`")]
    NotAMovie,
    #[error("its header says {said} bytes but the file has {has}")]
    Length { said: usize, has: usize },
    #[error("it ends inside {what} at byte {at}")]
    Truncated { what: &'static str, at: usize },
    #[error(
        "its first tag does not declare ActionScript 3 (`FileAttributes` with the ActionScript 3 \
         flag); the game plays only ActionScript 3 movies"
    )]
    NotActionScript3,
    #[error(
        "it holds {name} (tag {code}) at byte {at}: a game movie can hold no script; drive it \
         from an in-game function instead"
    )]
    Script {
        name: &'static str,
        code: u16,
        at: usize,
    },
    #[error(
        "it holds {name} (tag {code}) at byte {at}: a game movie can hold no data the player \
         runs or files it opens; put the image or sound inside the movie"
    )]
    Outside {
        name: &'static str,
        code: u16,
        at: usize,
    },
    #[error(
        "it imports from `{name}` at byte {at}; a game movie imports only from {}",
        limits::IMPORTS.join(" and ")
    )]
    Import { name: String, at: usize },
    #[error("its sprites hold sprites more than {} deep", limits::MAX_DEPTH)]
    TooDeep,
}

/// Check `bytes`, a whole movie file.
pub fn check(bytes: &[u8]) -> Result<Facts, Refusal> {
    if bytes.len() > limits::MAX_FILE {
        return Err(Refusal::TooBig { size: bytes.len() });
    }
    let signature = bytes.get(..3).ok_or(Refusal::NotAMovie)?;
    match signature {
        b"GFX" | b"FWS" => {}
        // The same two headers, compressed.
        [b'C', b'F', b'X'] | b"CWS" | b"ZWS" => {
            return Err(Refusal::Compressed(
                String::from_utf8_lossy(signature).into_owned(),
            ));
        }
        _ => return Err(Refusal::NotAMovie),
    }
    let header = bytes.get(..HEADER).ok_or(Refusal::Truncated {
        what: "the header",
        at: bytes.len(),
    })?;
    let said = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if said != bytes.len() {
        return Err(Refusal::Length {
            said,
            has: bytes.len(),
        });
    }
    let mut reader = Reader { bytes, at: HEADER };
    let (width, height) = reader.stage()?;
    let frame_rate = reader.u16("the header")?;
    let frames = reader.u16("the header")?;
    let mut walk = Walk::default();
    walk.tags(&mut reader, bytes.len(), 0)?;
    if !walk.action_script_3 {
        return Err(Refusal::NotActionScript3);
    }
    Ok(Facts {
        version: header[3],
        width,
        height,
        frame_rate,
        frames,
        imports: walk.imports,
    })
}

/// What the walk has seen so far.
#[derive(Default)]
struct Walk {
    action_script_3: bool,
    /// Whether the movie's first tag, after an `ExporterInfo`, was read.
    began: bool,
    imports: Vec<String>,
}

mod read;
mod walk;

use read::Reader;
