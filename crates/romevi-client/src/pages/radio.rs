// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's own radio station in this game (protocol 20, `romevi_session::radio`). The
//! server names a stream on the web (the order `station`); a car tuned to it has the game's
//! radio off (`crate::world::vehicles`), and the stream plays on a page of the framework's own
//! ([`PAGE`], an HTML `<audio>` drawn by the pages' host, which reaches the stream's site and
//! nothing else). It plays at full loudness in the car, a little softer just outside it, fading
//! to nothing [`HEARD_WITHIN`] away; with no such car near, it is stopped.
//!
//! The stream's site is a site on the web like those a server's pages list: it is reached only
//! once the player allowed it for this server (`crate::pages::site_consent`, the same prompt and
//! the same answers the launcher keeps). Until then, and after a no, the station is silent, as
//! one that does not answer; a station on a site not asked about yet is asked about.
//!
//! The player may turn it off (`ROMEVI_SERVER_RADIO=0`): the game's radio of such cars stays off
//! and nothing is fetched.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use romevi_session::Order;
use romevi_session::packet::ToClient;
use romevi_session::radio::Station;
use serde_json::json;

use crate::pages::host::{Builtin, remove_builtin, reshow_builtin};

/// The page's name, as a resource's would be: one no resource takes.
pub(crate) const RESOURCE: &str = "__romevi-radio";

/// How loud the station is just outside the car playing it, against 1 in it.
pub(crate) const OUTSIDE: f32 = 0.8;
/// How far from the car the station is heard at all, in metres: it fades to nothing there.
pub(crate) const HEARD_WITHIN: f32 = 25.0;
/// A change of loudness smaller than this is not sent to the page.
const LOUDNESS_STEP: f32 = 0.05;
/// What the page plays is sent again this often, so a page the host showed late plays too.
const SAY_AGAIN: Duration = Duration::from_secs(2);

static PAGE: Builtin = Builtin {
    resource: RESOURCE,
    files: &[(
        "index.html",
        include_bytes!("../../assets/server-radio.html"),
    )],
    sites,
};

/// What this game knows of the server's station and what its page plays.
#[derive(Default)]
struct State {
    /// The station the server last named; none on the air before it said.
    station: Station,
    /// The page is shown, for the stream's site it was shown with.
    shown: Option<String>,
    /// What the page was last told: the stream and the loudness, and when.
    told: Option<(String, f32, Instant)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn held() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The sites the page reaches: the stream's, when one is on the air and the player allowed it.
fn sites() -> Vec<String> {
    let site = held().as_ref().and_then(|state| state.station.site());
    permitted(site).into_iter().collect()
}

/// The stream's `site`, if the player allowed it for this server; it is listed for the player
/// to be asked about, and with none on the air nothing is.
fn permitted(site: Option<String>) -> Option<String> {
    let Some(site) = site else {
        crate::pages::site_consent::forget(RESOURCE);
        return None;
    };
    crate::pages::site_consent::allowed(RESOURCE, std::slice::from_ref(&site))
        .into_iter()
        .find(|allowed| *allowed == site)
}

/// The server's station orders of one synchronisation (the session thread): the last one is
/// the station now. One a game would not take is none on the air.
pub(crate) fn receive(orders: &[Order]) {
    let Some(station) = orders.iter().rev().find_map(|order| match order {
        Order::Station(station) => Some(station.clone()),
        _ => None,
    }) else {
        return;
    };
    let station = station.checked().unwrap_or_default();
    let mut held = held();
    let state = held.get_or_insert_with(State::default);
    if state.station != station {
        if station.on_air() {
            tracing::info!(
                "server radio: the server's station is {:?} ({})",
                station.name,
                station.url
            );
        } else {
            tracing::info!("server radio: the server has no station on the air");
        }
        state.station = station;
    }
}

/// The session ended: the station stops, and the next server says again.
pub(crate) fn clear() {
    let shown = held().take().and_then(|state| state.shown);
    crate::pages::site_consent::forget(RESOURCE);
    if shown.is_some() {
        remove_builtin(RESOURCE);
    }
}

/// How loud the station plays for a player `distance` metres from the nearest car playing it,
/// or in it (`sitting`): 1 in it, [`OUTSIDE`] just outside, nothing from [`HEARD_WITHIN`] on.
pub(crate) fn loudness(distance: f32, sitting: bool) -> f32 {
    if sitting {
        return 1.0;
    }
    if !distance.is_finite() {
        return 0.0;
    }
    OUTSIDE * (1.0 - distance / HEARD_WITHIN).clamp(0.0, 1.0)
}

/// What the page is to be told, if anything: the stream and the loudness `want` (none: stop),
/// against what it was `told`, at `now`.
fn word(
    want: Option<(&str, f32)>,
    told: Option<&(String, f32, Instant)>,
    now: Instant,
) -> Option<Option<(String, f32)>> {
    match (want, told) {
        (None, None) => None,
        (None, Some(_)) => Some(None),
        (Some((url, loudness)), Some((was_url, was, at)))
            if url == was_url
                && (loudness - was).abs() < LOUDNESS_STEP
                && (loudness == 0.0) == (*was == 0.0)
                && now.saturating_duration_since(*at) < SAY_AGAIN =>
        {
            None
        }
        (Some((url, loudness)), _) => Some(Some((url.to_owned(), loudness))),
    }
}

/// Every synchronisation (the session thread): the page plays the stream as loud as the nearest
/// car playing the server's station is near (`crate::platform::radio`), or is stopped.
pub(crate) fn tick() {
    let nearest = crate::platform::radio::nearest();
    let allowed = crate::platform::settings::server_radio();
    let now = Instant::now();
    let Some(on_air) = held().as_ref().map(|state| state.station.site()) else {
        return;
    };
    // Asked before the lock is taken: the consent has a lock of its own.
    let site = permitted(on_air.filter(|_| allowed));
    // Decided under the lock, carried out after it: the host reads `sites` under its own.
    let (show, said, remove) = {
        let mut held = held();
        let Some(state) = held.as_mut() else { return };
        let want = nearest
            .filter(|_| allowed && site.is_some() && state.station.site() == site)
            .map(|(distance, sitting)| (state.station.url.as_str(), loudness(distance, sitting)));
        let show = want.is_some() && state.shown != site;
        if show {
            state.shown.clone_from(&site);
        }
        let said = word(want, state.told.as_ref(), now);
        if let Some(said) = &said {
            state.told = said
                .as_ref()
                .map(|(url, loudness)| (url.clone(), *loudness, now));
        }
        let remove = site.is_none() && state.shown.take().is_some();
        (show, said, remove)
    };
    if show {
        tracing::info!("server radio: a car near plays the server's station; its page is shown");
        if !reshow_builtin(&PAGE) {
            tracing::info!("server radio: pages cannot be shown here; the station is not heard");
        }
    }
    if let Some(said) = said {
        let (url, loudness) = said.unwrap_or_default();
        if url.is_empty() {
            tracing::info!("server radio: no car near plays the server's station; stopped");
        }
        crate::pages::host::deliver(ToClient::NuiMessage {
            resource: RESOURCE.into(),
            data: json!({ "type": "state", "url": url, "volume": loudness }),
        });
    }
    if remove {
        remove_builtin(RESOURCE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_station_is_loudest_in_the_car_and_fades_away_from_it() {
        assert_eq!(loudness(0.0, true), 1.0);
        assert_eq!(loudness(f32::MAX, true), 1.0);
        assert_eq!(loudness(0.0, false), OUTSIDE);
        assert!((loudness(HEARD_WITHIN / 2.0, false) - OUTSIDE / 2.0).abs() < 1e-6);
        assert_eq!(loudness(HEARD_WITHIN, false), 0.0);
        assert_eq!(loudness(HEARD_WITHIN * 4.0, false), 0.0);
        assert_eq!(loudness(f32::NAN, false), 0.0);
    }

    #[test]
    fn the_page_is_told_a_change_and_reminded_but_not_every_look() {
        let now = Instant::now();
        let url = "https://radio.example.com/live.ogg";
        assert_eq!(word(None, None, now), None);
        assert_eq!(
            word(Some((url, 0.5)), None, now),
            Some(Some((url.to_owned(), 0.5)))
        );
        let told = (url.to_owned(), 0.5, now);
        // A small change soon after: nothing; a larger one, or after a while: said.
        assert_eq!(word(Some((url, 0.52)), Some(&told), now), None);
        assert!(word(Some((url, 0.6)), Some(&told), now).is_some());
        assert!(word(Some((url, 0.5)), Some(&told), now + SAY_AGAIN).is_some());
        // Silent is said even when the change is small; another stream at once.
        let quiet = (url.to_owned(), 0.01, now);
        assert!(word(Some((url, 0.0)), Some(&quiet), now).is_some());
        assert!(word(Some(("https://other.example.com/a", 0.5)), Some(&told), now).is_some());
        // No car near any more: stopped.
        assert_eq!(word(None, Some(&told), now), Some(None));
    }

    #[test]
    fn the_last_station_said_is_the_station_and_one_not_taken_is_none() {
        let order = |url: &str| {
            Order::Station(Station {
                name: "Night Drive".into(),
                url: url.into(),
            })
        };
        let _alone = crate::pages::site_consent::tests::ALONE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let on_air = || held().as_ref().and_then(|state| state.station.site());
        receive(&[
            order("https://a.example.com/x"),
            order("https://b.example.com/y"),
        ]);
        assert_eq!(on_air().as_deref(), Some("https://b.example.com"));
        // Not allowed by the player (no launcher answers here): the page reaches nothing.
        assert!(sites().is_empty());
        receive(&[order("http://plain.example.com/x")]);
        assert_eq!(on_air(), None);
        assert!(sites().is_empty());
        *held() = None;
    }
}
