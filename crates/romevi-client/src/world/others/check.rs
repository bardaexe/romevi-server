// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A stand-in's check line in `framework.log`: what the game says of it, 10 s after it is made
//! and then once a minute.

use std::time::{Duration, Instant};

use romevi_session::{PlayerId, Transform};
use serde_json::json;

use super::stand_in::StandIn;
use super::tick::Seen;
use crate::game::motion::distance;
use crate::game::native;
use crate::game::{Game, entity};

/// The first check line of a stand-in comes this long after it is made, then every
/// [`CHECK_EVERY`].
pub(super) const CHECK_FIRST: Duration = Duration::from_secs(10);

pub(super) const CHECK_EVERY: Duration = Duration::from_secs(60);

/// Whether a stand-in made at `live_since` gets its check line now (`checked`: when it last
/// had one): [`CHECK_FIRST`] after it is made, then every [`CHECK_EVERY`].
pub(crate) fn check_due(live_since: Instant, checked: Option<Instant>, now: Instant) -> bool {
    match checked {
        None => now.saturating_duration_since(live_since) >= CHECK_FIRST,
        Some(at) => now.saturating_duration_since(at) >= CHECK_EVERY,
    }
}

/// What the check line of a stand-in reads.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Readings {
    /// Where its player is drawn, and where the game has its ped.
    pub wanted: [f32; 3],
    pub at: Option<[f32; 3]>,
    /// Where this player is.
    pub me: Option<[f32; 3]>,
    /// Its value names a live entity ([`Game::valid`]).
    pub valid: bool,
    /// The ped census's population type for it; none when the census does not have it.
    pub census: Option<u8>,
    pub mission: bool,
    pub visible: bool,
    pub on_screen: bool,
    pub alpha: Option<i64>,
    pub health: Option<i64>,
    pub outfit: Option<u32>,
    /// What it was last told.
    pub told: &'static str,
    /// How old its player's newest sample is, in milliseconds.
    pub age: Option<f64>,
}

/// The check line of `player`'s stand-in (its `making`th).
pub(crate) fn check_line(player: PlayerId, making: u32, readings: &Readings) -> String {
    let yes = |value: bool| if value { "yes" } else { "no" };
    let place = |at: [f32; 3]| format!("[{:.1}, {:.1}, {:.1}]", at[0], at[1], at[2]);
    let at = match readings.at {
        Some(at) => format!(
            "is at {} ({:.1} m)",
            place(at),
            distance(at, readings.wanted)
        ),
        None => "is at no place the game gives".to_owned(),
    };
    let me = match readings.me {
        Some(me) => format!("{:.1} m from this player", distance(readings.wanted, me)),
        None => "this player's place unknown".to_owned(),
    };
    let census = match readings.census {
        Some(population) => format!("in the ped census yes, population type {population}"),
        None => "in the ped census no".to_owned(),
    };
    let number = |value: Option<i64>| value.map_or_else(|| "unknown".to_owned(), |v| v.to_string());
    let outfit = readings
        .outfit
        .map_or_else(|| "unknown".to_owned(), |outfit| format!("{outfit:08X}"));
    let age = readings
        .age
        .map_or_else(|| "unknown".to_owned(), |age| format!("{age:.0} ms old"));
    format!(
        "stand-in of player {} check: wanted {}, {at}, {me}; valid {}; {census}; mission entity {}; \
         visible {}; on screen {}; alpha {}; health {}; outfit {outfit}; last told: {}; newest \
         sample of its player {age}; making {making}",
        player.get(),
        place(readings.wanted),
        yes(readings.valid),
        yes(readings.mission),
        yes(readings.visible),
        yes(readings.on_screen),
        number(readings.alpha),
        number(readings.health),
        readings.told,
    )
}

/// Read what the check line of a live stand-in says, and write it.
pub(super) fn check(
    game: &Game,
    player: PlayerId,
    stand_in: &StandIn,
    guid: u128,
    pose: &Transform,
    seen: &Seen,
) {
    let ped = entity(guid);
    let one = std::slice::from_ref(&ped);
    let taken;
    let population = match seen.population {
        Some(population) => population,
        None => {
            taken = crate::game::census::take(game.image());
            &taken
        }
    };
    let census = crate::game::census::check(game, population, &ped, &stand_in.name(player));
    let readings = Readings {
        wanted: pose.position(),
        at: game.vector(native!("GET_ENTITY_COORDS"), &[ped.clone(), json!(true)]),
        me: seen.me,
        valid: game.valid(guid),
        census,
        mission: game.bool(native!("IS_ENTITY_A_MISSION_ENTITY"), one),
        visible: game.bool(native!("IS_ENTITY_VISIBLE"), one),
        on_screen: game.bool(native!("IS_ENTITY_ON_SCREEN"), one),
        alpha: game.int(native!("GET_ENTITY_ALPHA"), one),
        health: game.int(native!("GET_ENTITY_HEALTH"), one),
        // A hash: its 32 bits, however the native's int came back.
        outfit: game
            .int(native!("_GET_EQUIPPED_OUTFIT_FOR_PED"), one)
            .map(|outfit| outfit as u32),
        told: stand_in.told,
        age: (seen.age)(player),
    };
    tracing::info!("{}", check_line(player, stand_in.making, &readings));
}
