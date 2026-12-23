// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's own radio station: a stream on the web the owner names in server.toml or on the
//! console (`radio_station_url`, `radio_station_name`). Every game hears of it in the order
//! `station` (`romevi_session::radio::Station`) when its push stream opens and when the owner
//! changes it; a car tuned to it (`romevi_session::radio::SERVER`) plays the stream in the
//! games of the players in it and around it. Vehicles' radios are `world::rules::vehicles`.

use crate::config::{Setting, Takes, Value, place};
use romevi_session::radio::Station;
use std::collections::BTreeMap;

/// The setting naming the station's stream: an `https://` address, unset for none.
pub(crate) const URL: &str = "radio_station_url";
/// The setting naming the station as players are shown it.
pub(crate) const NAME: &str = "radio_station_name";

/// The station's two settings, live: a change goes to every game at once.
pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        URL,
        place("radio", "station_url"),
        Takes::Text,
        Value::Unset,
        module_path!(),
    ),
    Setting::live(
        NAME,
        place("radio", "station_name"),
        Takes::Text,
        Value::Unset,
        module_path!(),
    ),
];

/// The station the settings name: none on the air when the address is unset or is not one a
/// game takes (`Station::checked`: an `https://` stream on a host name), or the name is not.
pub(crate) fn station(convars: &BTreeMap<String, String>) -> Station {
    let read = |name: &str| {
        convars
            .get(name)
            .map(|value| value.trim().to_owned())
            .unwrap_or_default()
    };
    Station {
        name: read(NAME),
        url: read(URL),
    }
    .checked()
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn convars(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_station_is_on_the_air_only_with_a_stream_a_game_takes() {
        let none = station(&convars(&[]));
        assert!(!none.on_air());
        let live = station(&convars(&[
            (URL, " https://radio.example.com/live.ogg "),
            (NAME, "Night Drive"),
        ]));
        assert_eq!(live.url, "https://radio.example.com/live.ogg");
        assert_eq!(live.name, "Night Drive");
        let plain = station(&convars(&[(URL, "http://radio.example.com/live")]));
        assert_eq!(plain, Station::default());
    }
}
