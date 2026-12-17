// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Car radios (protocol 20): the station each shared vehicle's radio plays, and the server's own
//! station.
//!
//! A vehicle's radio is one number ([`crate::entity::VehicleDetail::radio`]), what the server
//! decided of it and the views carry to every game near: [`UNKNOWN`] (nothing to follow: each
//! game leaves the car's radio as its game has it), the hash of one of the game's stations (of its
//! name, as the game reads it), [`OFF`], or [`SERVER`]. The driver's game says what its player
//! tuned (`ToServer::Radio`); a resource may tune a car too. Every other game tunes its copy, so
//! the passengers and the players around hear what the driver hears.
//!
//! The server's own station ([`Station`], the order `station`) is a stream on the web the owner
//! names. A car tuned to [`SERVER`] plays it instead of the game's radio: the games of the players
//! in it and around it play the stream themselves, louder the nearer they are.

use serde::{Deserialize, Serialize};

use crate::Error;

/// Nothing known of the radio: games leave the car's radio as their game has it.
pub const UNKNOWN: u32 = 0;
/// The radio is off: the hash of the game's own station name for "no station" (`OFF`).
pub const OFF: u32 = 0x077E_9145;
/// The server's own station ([`Station`]), never a hash the game gives a station of its own.
pub const SERVER: u32 = u32::MAX;

/// The longest name of the server's station, in bytes.
pub const MAX_NAME: usize = 64;
/// The longest address of the server's station, in bytes.
pub const MAX_URL: usize = 512;

/// The server's own station as the order `station` carries it: its name and the address of its
/// stream, or none on the air (both empty). Sent when the push stream opens and when the owner
/// changes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Station {
    /// What players are shown it is called: printable, at most [`MAX_NAME`] bytes.
    pub name: String,
    /// Its stream: `https://` and a host name, with a path; at most [`MAX_URL`] bytes. Empty:
    /// none on the air.
    pub url: String,
}

impl Station {
    /// Whether a station is on the air.
    pub fn on_air(&self) -> bool {
        !self.url.is_empty()
    }

    /// The site the stream is on (`https://host` or `https://host:port`), as a page lists the
    /// sites it reaches; none when the address is not a stream on the web a game may reach.
    pub fn site(&self) -> Option<String> {
        let rest = self.url.strip_prefix("https://")?;
        let host = rest.split(['/', '?', '#']).next()?;
        crate::nui::check_site(&format!("https://{host}")).ok()
    }

    /// The station, when it is one a game takes: a name of printable characters within
    /// [`MAX_NAME`], and none on the air or an `https://` stream on a host name within
    /// [`MAX_URL`].
    pub fn checked(self) -> Result<Self, Error> {
        let name_ok = self.name.len() <= MAX_NAME && !self.name.chars().any(char::is_control);
        let url_ok = self.url.is_empty()
            || (self.url.len() <= MAX_URL
                && self.url.bytes().all(|byte| byte.is_ascii_graphic())
                && self.site().is_some());
        if name_ok && url_ok {
            Ok(self)
        } else {
            Err(Error::BadFrame)
        }
    }
}

/// Whether a game may say its driver tuned `station`: a station of the game's, or off. Neither
/// "nothing known" nor the server's station is the game's to say.
pub fn reportable(station: u32) -> bool {
    station != UNKNOWN && station != SERVER
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The game's hash of a name, written out here so the test needs no other crate.
    fn hash(name: &str) -> u32 {
        let mut hash: u32 = 0;
        for byte in name.to_ascii_lowercase().bytes() {
            hash = hash.wrapping_add(u32::from(byte));
            hash = hash.wrapping_add(hash << 10);
            hash ^= hash >> 6;
        }
        hash = hash.wrapping_add(hash << 3);
        hash ^= hash >> 11;
        hash.wrapping_add(hash << 15)
    }

    #[test]
    fn off_is_the_hash_of_the_game_s_name_for_no_station() {
        assert_eq!(OFF, hash("OFF"));
        assert_eq!(OFF, hash("off"));
        assert!(reportable(OFF) && reportable(hash("SOME_STATION")));
        assert!(!reportable(UNKNOWN) && !reportable(SERVER));
    }

    #[test]
    fn a_station_is_an_https_stream_with_a_short_name() {
        let station = |name: &str, url: &str| {
            Station {
                name: name.into(),
                url: url.into(),
            }
            .checked()
        };
        let live = station("Night Drive", "https://radio.example.com/live.ogg").unwrap();
        assert!(live.on_air());
        assert_eq!(live.site().as_deref(), Some("https://radio.example.com"));
        let port = station("", "https://radio.example.com:8443/stream?x=1").unwrap();
        assert_eq!(
            port.site().as_deref(),
            Some("https://radio.example.com:8443")
        );
        let none = station("", "").unwrap();
        assert!(!none.on_air());
        for (name, url) in [
            ("Plain", "http://radio.example.com/live"),
            ("Numbers", "https://127.0.0.1/live"),
            ("Local", "https://localhost/live"),
            ("Space", "https://radio.example.com/a b"),
            ("Bell\u{7}", "https://radio.example.com/live"),
            (&"x".repeat(MAX_NAME + 1), "https://radio.example.com/live"),
        ] {
            assert!(station(name, url).is_err(), "{name} {url}");
        }
        let long = format!("https://radio.example.com/{}", "a".repeat(MAX_URL));
        assert!(station("Long", &long).is_err());
    }
}
