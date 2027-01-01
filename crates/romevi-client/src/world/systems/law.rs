// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game systems the game is told about once a second: `police_incidents` (the game's own
//! incidents, investigations and police that appear on their own) and `stunt_jumps`. Off, the
//! game is told so on the change and again every [`LAW_EVERY`], since its own scripts may say
//! otherwise; turned on again, it is told the opposite once and then left alone. A switch never
//! turned off is never touched.
//!
//! `police_incidents` off also silences the game's police radio reports and far-off police
//! sirens; when it is turned off, the reports the game has already queued are cancelled once.
//!
//! `_SET_FORCE_SUPPRESS_INCIDENTS`, `_SET_INVESTIGATIONS_SUPPRESSED` and
//! `_SET_IS_POLICE_REPORTING_ENABLED` carry names proposed by others for what the game's scripts
//! use them for; what they, `DISTANT_COP_CAR_SIRENS` and `CANCEL_ALL_POLICE_REPORTS` do in free
//! roam needs checking in the game. The first use is logged with that note.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_session::features::Features;
use serde_json::{Value, json};

use crate::game::natives::NamedNative;
use crate::game::{Game, native};

/// How often a switch that is off is told to the game again: the pace the world's settings
/// keep (`crate::world::spawn`).
pub(super) const LAW_EVERY: Duration = Duration::from_secs(1);

/// The systems of this step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Law {
    PoliceIncidents,
    StuntJumps,
}

impl Law {
    pub(super) const ALL: [Law; 2] = [Law::PoliceIncidents, Law::StuntJumps];

    /// The setting's name.
    pub(super) fn name(self) -> &'static str {
        match self {
            Law::PoliceIncidents => "police_incidents",
            Law::StuntJumps => "stunt_jumps",
        }
    }

    fn index(self) -> usize {
        match self {
            Law::PoliceIncidents => 0,
            Law::StuntJumps => 1,
        }
    }
}

/// What this game last told for one system: on or off, and when.
pub(super) type Told = Option<(bool, Instant)>;

/// What this game last told, per [`Law`] in its order.
static TOLD: Mutex<[Told; Law::ALL.len()]> = Mutex::new([None; Law::ALL.len()]);

/// Whether `on` is due to be told now, after `told`: a change, or off again after
/// [`LAW_EVERY`]. Never told and on: the game's own, left alone.
pub(super) fn due(told: Told, on: bool, now: Instant) -> bool {
    match told {
        None => !on,
        Some((was, at)) => was != on || (!on && now.saturating_duration_since(at) >= LAW_EVERY),
    }
}

/// The natives that turn `law` on or off, with their arguments.
pub(super) fn calls(law: Law, on: bool) -> Vec<(&'static NamedNative, Vec<Value>)> {
    let off = !on;
    match law {
        Law::PoliceIncidents => vec![
            (native!("_SET_FORCE_SUPPRESS_INCIDENTS"), vec![json!(off)]),
            (native!("_SET_INVESTIGATIONS_SUPPRESSED"), vec![json!(off)]),
            (native!("SET_CREATE_RANDOM_COPS"), vec![json!(on)]),
            (native!("_SET_IS_POLICE_REPORTING_ENABLED"), vec![json!(on)]),
            (native!("DISTANT_COP_CAR_SIRENS"), vec![json!(on)]),
        ],
        Law::StuntJumps => vec![(native!("SET_STUNT_JUMPS_CAN_TRIGGER"), vec![json!(on)])],
    }
}

/// The natives run only when `law` is turned off after `told`, not when it is told off again:
/// the police reports the game has already queued are cancelled.
pub(super) fn once(law: Law, on: bool, told: Told) -> Vec<(&'static NamedNative, Vec<Value>)> {
    let turned_off = !on && !matches!(told, Some((false, _)));
    match law {
        Law::PoliceIncidents if turned_off => {
            vec![(native!("CANCEL_ALL_POLICE_REPORTS"), vec![])]
        }
        _ => Vec::new(),
    }
}

/// The log's line when `law` is told `on` after `told`; none when it is only told again.
pub(super) fn line(law: Law, on: bool, told: Told) -> Option<String> {
    if told.is_some_and(|(was, _)| was == on) {
        return None;
    }
    let state = if on { "on" } else { "off" };
    let note = match law {
        Law::PoliceIncidents if told.is_none() => {
            " (_SET_FORCE_SUPPRESS_INCIDENTS, _SET_INVESTIGATIONS_SUPPRESSED and \
             _SET_IS_POLICE_REPORTING_ENABLED carry proposed names: their effect, and that of \
             DISTANT_COP_CAR_SIRENS and CANCEL_ALL_POLICE_REPORTS, is unchecked in the game)"
        }
        _ => "",
    };
    Some(format!("systems: {} {state}{note}", law.name()))
}

/// Once a frame in free roam: tell the game each system that is due.
pub(super) fn tick(game: &Game, features: &Features, now: Instant) {
    let Ok(mut told) = TOLD.lock() else {
        return;
    };
    for law in Law::ALL {
        let on = features.system(law.name());
        let last = told[law.index()];
        if !due(last, on, now) {
            continue;
        }
        if let Some(line) = line(law, on, last) {
            tracing::info!("{line}");
        }
        for (native, args) in calls(law, on).into_iter().chain(once(law, on, last)) {
            game.run(native, &args);
        }
        told[law.index()] = Some((on, now));
    }
}

/// Leaving the server for another (a switch): each system this game told off is told on
/// again, as its "turned on again" path does, and nothing is told any more.
pub(super) fn leave(game: &Game) {
    let Ok(mut told) = TOLD.lock() else {
        return;
    };
    for law in Law::ALL {
        if matches!(told[law.index()], Some((false, _))) {
            for (native, args) in calls(law, true) {
                game.run(native, &args);
            }
        }
        told[law.index()] = None;
    }
}

/// Whether a system is told off for a server.
pub(super) fn holds() -> bool {
    TOLD.lock()
        .is_ok_and(|told| told.iter().any(|told| matches!(told, Some((false, _)))))
}
