// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server wants of its players, as their launchers read it before a join
//! (`romevi_session::permission`): the running resources' manifests and the owner's radio station,
//! gathered into one list with a mark that changes when the list does. The server hears no answer
//! and keeps nothing per player: the game refuses what its player did not allow.

use romevi_session::permission::{self, Asks, SITES, Wish};
use romevi_session::radio::Station;
use sha2::{Digest, Sha256};

/// Who wants the radio station's site: no resource can be called this.
const RADIO: &str = "server radio";
/// The letters of the hash that are the list's mark.
const MARK: usize = 16;

/// The list as it is told.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Told {
    pub wishes: Vec<Wish>,
    pub mark: String,
    /// The wishes past the bound, never told and so never allowed.
    pub left_out: usize,
    /// What a game already running in single player cannot take in ([`needs_start`]).
    pub needs_start: Vec<&'static str>,
}

/// The most archetype files (`.ztyp`) a game that runs in single player takes in: it has 7,500 places for
/// them, sized as it starts, and its own files and the player's story leave about 1,200.
const MOST_TYPE_FILES: usize = 1_000;
/// More archetype files than that.
const TYPE_FILES: &str = "type-files";
/// Text in the game's own fonts, which are read as the game starts.
const SCREEN_TEXT: &str = "screen-text";

/// Why a game has to be started for this server and cannot join it as it runs in single player.
pub(crate) fn needs_start(type_files: usize, screen_text: bool) -> Vec<&'static str> {
    let whys = [
        (type_files > MOST_TYPE_FILES, TYPE_FILES),
        (screen_text, SCREEN_TEXT),
    ];
    let holds = |(holds, why): (bool, _)| holds.then_some(why);
    whys.into_iter().filter_map(holds).collect()
}

/// One running resource's manifest: its name, `permissions` and `ui_sites`.
pub(crate) type Manifest<'a> = (&'a str, &'a [(String, String)], &'a [String]);

/// What `resources` and the `station` want together.
pub(crate) fn told(resources: &[Manifest<'_>], station: &Station) -> Told {
    let radio_site: Vec<String> = station.site().into_iter().collect();
    let name = permission::checked_reason(&station.name).unwrap_or("The server's radio");
    let radio_reason = [(SITES.to_owned(), name.to_owned())];
    let mut asks: Vec<Asks<'_>> = resources
        .iter()
        .map(|(resource, named, sites)| Asks {
            resource,
            named,
            sites,
        })
        .collect();
    asks.push(Asks {
        resource: RADIO,
        named: &radio_reason,
        sites: &radio_site,
    });
    let (wishes, left_out) = permission::gathered(&asks);
    let json = serde_json::to_vec(&wishes).unwrap_or_default();
    let hash = Sha256::digest(json);
    let mark = hash[..MARK / 2]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Told {
        wishes,
        mark,
        left_out,
        needs_start: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_game_cannot_take_in_many_type_files_or_the_games_fonts() {
        assert!(needs_start(MOST_TYPE_FILES, false).is_empty());
        assert_eq!(needs_start(MOST_TYPE_FILES + 1, false), [TYPE_FILES]);
        assert_eq!(needs_start(0, true), [SCREEN_TEXT]);
    }

    #[test]
    fn the_radios_site_is_asked_about_with_the_resources_and_the_mark_follows_the_list() {
        let named = [("email".to_owned(), "Your receipts".to_owned())];
        let shop: Manifest<'_> = ("shop", &named, &[]);
        let silent = told(&[shop], &Station::default());
        assert_eq!(silent.wishes.len(), 1);
        assert_eq!(silent.mark.len(), MARK);
        assert_eq!(silent, told(&[shop], &Station::default()));
        let station = Station {
            name: "Night Drive".into(),
            url: "https://radio.example.com/live".into(),
        };
        let playing = told(&[shop], &station);
        assert_ne!(playing.mark, silent.mark);
        let site = &playing.wishes[1];
        assert_eq!(site.what.as_deref(), Some("https://radio.example.com"));
        assert_eq!(site.reasons[0].resource, RADIO);
        assert_eq!(site.reasons[0].reason, "Night Drive");
        assert_eq!(told(&[], &Station::default()).wishes, []);
    }
}
