// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Recordings of a player (protocols 43 and 44): a resource records the player's microphone
//! (`player:RecordVoice`) or their screen (`player:RecordScreen`), once the player allowed it on
//! their PC ([`crate::capture`]).
//!
//! The server orders a recording ([`Ask`], the order `record`) and its end ([`Stop`],
//! `recordStop`). The game answers on the control stream: it started ([`ToServer::RecordStarted`]),
//! it would not ([`ToServer::RecordRefused`], in the capture's fixed words) or it ended
//! ([`ToServer::RecordEnded`], with an [`End`]). The recording's bytes travel on a stream of their
//! own ([`Capture`], `CAPTURE <version>`), sent after every other stream of the connection: the
//! game writes `PART <id> <length>` and that many bytes, at most [`PART_MAX`] a part. A voice
//! recording is an Ogg Opus file, and each part is whole Ogg pages ([`ogg_pages`]); a screen
//! recording is a fragmented MP4 file (H.264, or Motion JPEG without an H.264 encoder,
//! [`crate::mp4::Codec`]), and each part is whole boxes ([`crate::mp4::part_facts`]): what the
//! server has written is a valid file at every part.
//!
//! [`ToServer::RecordStarted`]: crate::packet::ToServer::RecordStarted
//! [`ToServer::RecordRefused`]: crate::packet::ToServer::RecordRefused
//! [`ToServer::RecordEnded`]: crate::packet::ToServer::RecordEnded

use serde::{Deserialize, Serialize};

use crate::{Duplex, Error, VERSION, Wire, capture::Kind, parse_field, screen::Video};

/// The send priority of a capture stream, on both ends: below the files stream's, so pages,
/// requests and the players' state always go first.
pub const PRIORITY: i32 = crate::files::PRIORITY - 1;
/// The most bytes one part carries: as much as a frame may be followed by, so that a fragment of
/// a screen recording with a key frame in it fits one part.
pub const PART_MAX: usize = crate::MAX_DATA;
/// The most bytes a second of a voice recording takes, with room: Opus at 32 kbit/s is 4 KiB a
/// second, and Ogg's pages add a little.
pub const VOICE_BYTES_PER_SECOND: u64 = 8 * 1024;
/// The most recordings of one player under way at once: one of each kind.
pub const MOST_AT_ONCE_PER_PLAYER: usize = 2;
/// The longest reason a game gives for a recording it refused, in characters.
pub const MAX_WHY: usize = 200;
/// The stream's word, in the hello and its answer.
const WORD: &str = "CAPTURE";
/// The head of a part.
const PART: &str = "PART";

/// The order `record`: record `kind` of the player as recording `id`, for `resource`, which
/// gives `reason` (shown on the prompt if the player is asked; may be empty). A recording of the
/// screen says what its picture is (`video`); one of the microphone has none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub id: u64,
    pub kind: Kind,
    pub resource: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<Video>,
}

impl Ask {
    /// Whether the order's words are within the limits, and a screen recording's picture is
    /// (and only a screen recording has one); the game refuses one that is not.
    pub fn fits(&self) -> bool {
        let video = match (self.kind, self.video) {
            (Kind::Screen, Some(video)) => video.fits(),
            (Kind::Screen, None) => false,
            (_, video) => video.is_none(),
        };
        video && crate::capture::fits(&self.resource, &self.reason)
    }

    /// The order the tests take as their sample.
    #[cfg(test)]
    pub(crate) fn sample() -> Self {
        Self {
            id: 4,
            kind: Kind::Microphone,
            resource: "voicemail".into(),
            reason: "a message for your friend".into(),
            video: None,
        }
    }
}

/// The order `recordStop`: end recording `id`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stop {
    pub id: u64,
}

/// Why a recording ended in the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum End {
    /// The server stopped it.
    Stopped,
    /// The player held the stop key.
    Player,
    /// The player took their agreement back in the launcher.
    Revoked,
    /// The recording's sign could not be shown for a while (the game minimised, a loading
    /// screen): nothing is recorded that the player cannot see being recorded.
    Hidden,
    /// The game could not send it as fast as it recorded.
    Slow,
    /// Something else went wrong (the microphone stopped, the voice was turned off).
    Failed,
}

impl End {
    /// The word the script API gives for it.
    pub fn word(self) -> &'static str {
        match self {
            End::Stopped => "stopped",
            End::Player => "player",
            End::Revoked => "revoked",
            End::Hidden => "hidden",
            End::Slow => "slow",
            End::Failed => "failed",
        }
    }
}

/// The game's side of a capture stream: the parts of its recordings, one after another.
pub struct Capture<S> {
    wire: Wire<S>,
}

impl<S: Duplex> Capture<S> {
    /// Ask for the capture stream on `wire` (`CAPTURE <version>`: the seat is the one its
    /// connection holds), answered `CAPTURE`, or the `ERROR` that refuses it.
    pub fn over(mut wire: Wire<S>) -> Result<Self, Error> {
        wire.write(&format!("{WORD} {VERSION}"))?;
        match wire.read()?.as_str() {
            WORD => Ok(Self { wire }),
            reply => Err(reply
                .strip_prefix("ERROR ")
                .map_or(Error::BadFrame, Error::from_code)),
        }
    }

    /// Send `bytes` as the next part of recording `id`: at most [`PART_MAX`], never none.
    pub fn part(&mut self, id: u64, bytes: &[u8]) -> Result<(), Error> {
        if bytes.is_empty() || bytes.len() > PART_MAX {
            return Err(Error::BadFrame);
        }
        self.wire
            .write_with_bytes(&format!("{PART} {id} {}", bytes.len()), bytes)
    }
}

/// The server's side: whether `hello` asks for a capture stream of this protocol.
pub fn is_hello(hello: &str) -> Result<bool, Error> {
    let mut fields = hello.split_whitespace();
    if fields.next() != Some(WORD) {
        return Ok(false);
    }
    match (fields.next(), fields.next()) {
        (Some(VERSION), None) => Ok(true),
        (Some(_), None) => Err(Error::Version),
        _ => Err(Error::BadFrame),
    }
}

/// The answer that opens a capture stream.
pub const OPENED: &str = WORD;

/// The server's side: the next part's head, `PART <id> <length>`.
pub fn parse_part(frame: &str) -> Result<(u64, usize), Error> {
    let mut fields = frame.split_whitespace();
    if fields.next() != Some(PART) {
        return Err(Error::BadFrame);
    }
    let id: u64 = parse_field(fields.next())?;
    let length: usize = parse_field(fields.next())?;
    if fields.next().is_some() || length == 0 || length > PART_MAX {
        return Err(Error::BadFrame);
    }
    Ok((id, length))
}

/// What an Ogg page starts with, its "capture pattern" (RFC 3533, section 6).
const OGG_CAPTURE_PATTERN: &[u8; 4] = b"OggS";
/// The length of an Ogg page's head before its segment table (RFC 3533, section 6).
const OGG_HEAD: usize = 27;
/// Where in the head the count of segments is.
const OGG_SEGMENTS_AT: usize = 26;
/// The stream structure version every Ogg page has.
const OGG_VERSION: u8 = 0;
/// Where in the head the version is.
const OGG_VERSION_AT: usize = 4;

/// Whether `bytes` are whole Ogg pages, one after another, and at least one: what each part of
/// a voice recording must be. The pages' checksums are not checked here.
pub fn ogg_pages(bytes: &[u8]) -> bool {
    let mut rest = bytes;
    if rest.is_empty() {
        return false;
    }
    while !rest.is_empty() {
        let Some(length) = ogg_page_length(rest) else {
            return false;
        };
        rest = &rest[length..];
    }
    true
}

/// Where in an Ogg page's head its granule position is (8 bytes, little-endian): for Opus, the
/// samples at 48 kHz decoded up to the page's end (RFC 7845, section 4).
const OGG_GRANULE_AT: std::ops::Range<usize> = 6..14;

/// The granule position of the last whole Ogg page in `bytes` (the end of a voice recording, or
/// a part of it): how many 48 kHz samples were recorded up to there. None without a page that
/// tells it.
pub fn ogg_last_granule(bytes: &[u8]) -> Option<u64> {
    let mut last = None;
    let mut at = 0;
    while let Some(found) = find(&bytes[at..], OGG_CAPTURE_PATTERN) {
        let start = at + found;
        match ogg_page_length(&bytes[start..]) {
            Some(length) => {
                let granule = bytes[start + OGG_GRANULE_AT.start..start + OGG_GRANULE_AT.end]
                    .try_into()
                    .map(u64::from_le_bytes)
                    .ok();
                // A page on which no packet ends says all ones: it tells nothing.
                last = granule.filter(|granule| *granule != u64::MAX).or(last);
                at = start + length;
            }
            None => at = start + 1,
        }
    }
    last
}

/// Where `needle` first is in `haystack`.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// The length of the Ogg page `bytes` start with, if a whole one is there.
fn ogg_page_length(bytes: &[u8]) -> Option<usize> {
    let head = bytes.get(..OGG_HEAD)?;
    if !head.starts_with(OGG_CAPTURE_PATTERN) || head[OGG_VERSION_AT] != OGG_VERSION {
        return None;
    }
    let segments = usize::from(head[OGG_SEGMENTS_AT]);
    let table = bytes.get(OGG_HEAD..OGG_HEAD + segments)?;
    let body: usize = table.iter().map(|&lace| usize::from(lace)).sum();
    let length = OGG_HEAD + segments + body;
    (bytes.len() >= length).then_some(length)
}

#[cfg(test)]
#[path = "record_tests.rs"]
mod tests;
