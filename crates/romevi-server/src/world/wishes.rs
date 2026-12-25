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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
