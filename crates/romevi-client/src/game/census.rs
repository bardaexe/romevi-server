// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own population, read from its pools (`romevi_game::pools`): every live vehicle and
//! ped, with no native called and no game lock taken. The shared streets find their population
//! here (`crate::world::streets`).
//!
//! A census that does not add up (the pool's count against the slots marked in use, the kind
//! and handle each entity holds) is not trusted: nothing is done with it, and the log says why,
//! once each time the reason changes.
//!
//! A census is taken every [`LOOK_EVERY`] while the player is in the world.
//!
//! **The diagnostic.** Every [`DIAGNOSE_EVERY`] in the world (the first soon after the player
//! arrives), `framework.log` gets what proves or refutes the readings in this game: each pool's
//! capacity, count, entities kept and slots skipped, the population types seen, how many
//! vehicles have a seat component, whether the ped pool the seats name is the pool table's, and
//! for the player's own ped and vehicle the position read from memory against
//! `GET_ENTITY_COORDS`, and the driver's seat read from memory against `GET_PED_IN_VEHICLE_SEAT`.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::image::Image;
use romevi_game::pools::{self, Census, PED, Untrusted, VEHICLE};
use serde_json::json;

use crate::game::local::Reading;
use crate::game::{Game, native};

/// How often the pools are read.
pub(crate) const LOOK_EVERY: Duration = Duration::from_millis(250);
/// How often the diagnostic is written, and how soon after the player is in the world.
pub(crate) const DIAGNOSE_EVERY: Duration = Duration::from_secs(60);
const DIAGNOSE_FIRST: Duration = Duration::from_secs(5);
/// Positions read from memory and by the native this far apart disagree.
const AGREE: f32 = 0.1;

/// One reading of both pools.
pub(crate) struct Population {
    pub vehicles: Result<Census, Untrusted>,
    pub peds: Result<Census, Untrusted>,
}

struct Log {
    /// When the pools were last read.
    looked: Option<Instant>,
    /// The last reason each kind's census was not trusted (none: trusted).
    refused: BTreeMap<u8, Option<Untrusted>>,
    /// When the player came into the world, and when the diagnostic was last written.
    since: Option<Instant>,
    written: Option<Instant>,
}

static LOG: Mutex<Log> = Mutex::new(Log {
    looked: None,
    refused: BTreeMap::new(),
    since: None,
    written: None,
});

/// Once a frame: a fresh census when one is due (the player in the world, [`LOOK_EVERY`] since
/// the last), and the diagnostic when it is due.
pub(crate) fn tick(game: &Game, in_world: bool, reading: Option<&Reading>) -> Option<Population> {
    let now = Instant::now();
    {
        let mut log = LOG.lock().ok()?;
        if !in_world || reading.is_none() {
            log.since = None;
            log.looked = None;
            return None;
        }
        if log
            .looked
            .is_some_and(|at| now.saturating_duration_since(at) < LOOK_EVERY)
        {
            return None;
        }
        log.looked = Some(now);
    }
    let population = take(game.image());
    if due(now) {
        diagnose(game, &population, reading);
    }
    Some(population)
}

/// Read both pools.
pub(crate) fn take(image: &Image) -> Population {
    let (table, _, _) = pools::places(image.base);
    let population = Population {
        vehicles: pools::census(image, pools::slot_of(table, VEHICLE), VEHICLE),
        peds: pools::census(image, pools::slot_of(table, PED), PED),
    };
    if let Ok(mut log) = LOG.lock() {
        for (kind, result) in [(VEHICLE, &population.vehicles), (PED, &population.peds)] {
            let now = result.as_ref().err().copied();
            let before = log.refused.insert(kind, now).flatten();
            match (before, now) {
                // `Changed` is a pool read while the game changed it: read again next time.
                (_, Some(Untrusted::Changed)) => {}
                (before, Some(why)) if before != Some(why) => {
                    tracing::warn!(
                        "the {} census is not trusted, so the streets do nothing with it: {why}",
                        name(kind)
                    );
                }
                (Some(_), None) => tracing::info!("the {} census is trusted again", name(kind)),
                _ => {}
            }
        }
    }
    population
}

fn name(kind: u8) -> &'static str {
    match kind {
        VEHICLE => "vehicle",
        PED => "ped",
        _ => "entity",
    }
}

/// Whether the diagnostic is due now; marks it written.
fn due(now: Instant) -> bool {
    let Ok(mut log) = LOG.lock() else {
        return false;
    };
    let since = *log.since.get_or_insert(now);
    let due = match log.written {
        None => now.saturating_duration_since(since) >= DIAGNOSE_FIRST,
        Some(at) => now.saturating_duration_since(at) >= DIAGNOSE_EVERY,
    };
    if due {
        log.written = Some(now);
    }
    due
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

/// One kind's census, for the log.
fn summary(result: &Result<Census, Untrusted>) -> String {
    match result {
        Ok(census) => {
            let mut types: BTreeMap<u8, u32> = BTreeMap::new();
            for found in &census.found {
                *types.entry(found.population).or_default() += 1;
            }
            let types: Vec<String> = types
                .iter()
                .map(|(kind, count)| format!("{kind}x{count}"))
                .collect();
            format!(
                "capacity {}, in use {}, kept {}, skipped {}, slot {:#x} bytes, population types [{}]",
                census.pool.capacity,
                census.pool.used,
                census.found.len(),
                census.skipped,
                census.pool.stride,
                types.join(" ")
            )
        }
        Err(why) => format!("not trusted: {why}"),
    }
}

/// Write the diagnostic.
fn diagnose(game: &Game, population: &Population, reading: Option<&Reading>) {
    let image = game.image();
    let (table, ped_slot, components) = pools::places(image.base);
    // The seats' ped pool and the pool table's.
    let ped_pool = image.read_u64(ped_slot);
    let table_peds = image.read_u64(pools::slot_of(table, PED));
    let mut components_found = (0, 0);
    if let Ok(vehicles) = &population.vehicles {
        for vehicle in &vehicles.found {
            match pools::seats(image, components, vehicle) {
                Some(_) => components_found.0 += 1,
                None => components_found.1 += 1,
            }
        }
    }
    tracing::info!(
        "census: vehicles {}; peds {}; vehicles with a seat component {}, without {}; the seats' ped pool {} the pool table's ({:x?} / {:x?})",
        summary(&population.vehicles),
        summary(&population.peds),
        components_found.0,
        components_found.1,
        if ped_pool == table_peds {
            "is"
        } else {
            "is NOT"
        },
        ped_pool,
        table_peds,
    );
    let mut checks: Vec<(serde_json::Value, &'static str)> = Vec::new();
    if let Some(reading) = reading {
        checks.push((reading.ped.clone(), "the player's ped"));
        if let Some(vehicle) = &reading.vehicle {
            checks.push((vehicle.clone(), "the player's vehicle"));
        }
    }
    for (value, what) in checks {
        check(game, population, &value, what);
    }
    // The driver's seat from memory against the native, for the player's vehicle.
    if let Some(reading) = reading
        && let Some(vehicle) = &reading.vehicle
    {
        seat_check(game, population, vehicle);
    }
}

/// The census's reading of one entity against the natives': its population type when a
/// census has it. Also the stand-ins' check (`crate::world::others`).
pub(crate) fn check(
    game: &Game,
    population: &Population,
    value: &serde_json::Value,
    what: &str,
) -> Option<u8> {
    let image = game.image();
    let handle = guid(value)?;
    // SAFETY: the diagnostic runs from the features' tick, inside the framework's script scope
    // on the game's main thread.
    let Some(address) = (unsafe { romevi_game::hooks::entity_address(image, handle) }) else {
        tracing::info!("census check: {what} has no address from its script value");
        return None;
    };
    let found = [&population.vehicles, &population.peds]
        .into_iter()
        .filter_map(|census| census.as_ref().ok())
        .find_map(|census| census.at(address).map(|found| (census.kind, *found)));
    let native = game.vector(native!("GET_ENTITY_COORDS"), &[value.clone(), json!(false)]);
    match (found, native) {
        (Some((kind, found)), Some(native)) => {
            let apart = distance(found.position, native);
            tracing::info!(
                "census check: {what} ({}, handle {:#x}, population type {}): memory {:?}, GET_ENTITY_COORDS {:?}, {apart:.3} m apart{}",
                name(kind),
                found.handle,
                found.population,
                found.position,
                native,
                if apart <= AGREE {
                    ""
                } else {
                    ": they DISAGREE"
                }
            );
        }
        (None, _) => tracing::info!(
            "census check: {what} (at {address:#x}) is in neither census: the census MISSES it"
        ),
        (Some(_), None) => tracing::info!("census check: {what}: GET_ENTITY_COORDS gave nothing"),
    }
    found.map(|(_, found)| found.population)
}

/// The driver's seat of `vehicle` read from memory against `GET_PED_IN_VEHICLE_SEAT`.
fn seat_check(game: &Game, population: &Population, vehicle: &serde_json::Value) {
    let image = game.image();
    let (Ok(vehicles), Some(value)) = (&population.vehicles, guid(vehicle)) else {
        return;
    };
    // SAFETY: as in `check`.
    let Some(address) = (unsafe { romevi_game::hooks::entity_address(image, value) }) else {
        return;
    };
    let Some(found) = vehicles.at(address) else {
        return;
    };
    let (_, ped_slot, components) = pools::places(image.base);
    let from_memory = pools::pool(image, ped_slot).ok().and_then(|peds| {
        pools::seats(image, components, found).map(|seats| pools::seated(image, &peds, seats[0]))
    });
    let from_native = game
        .entity(
            native!("GET_PED_IN_VEHICLE_SEAT"),
            &[vehicle.clone(), json!(romevi_session::DRIVER)],
        )
        .and_then(|ped| guid(&ped))
        // SAFETY: as in `check`.
        .and_then(|ped| unsafe { romevi_game::hooks::entity_address(image, ped) });
    let agree = match from_memory {
        Some(memory) => memory == from_native,
        None => false,
    };
    tracing::info!(
        "census check: the player's vehicle's driver: memory {:x?} (no seat component: {}), GET_PED_IN_VEHICLE_SEAT {:x?}{}",
        from_memory.flatten(),
        from_memory.is_none(),
        from_native,
        if agree { "" } else { ": they DISAGREE" }
    );
}

fn guid(value: &serde_json::Value) -> Option<u128> {
    u128::from_str_radix(value.as_str()?, 16)
        .ok()
        .filter(|guid| *guid != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_diagnostic_comes_soon_after_arriving_then_once_a_minute() {
        if let Ok(mut log) = LOG.lock() {
            log.since = None;
            log.written = None;
        }
        let start = Instant::now();
        assert!(!due(start));
        assert!(!due(start + Duration::from_secs(1)));
        assert!(due(start + DIAGNOSE_FIRST));
        assert!(!due(start + DIAGNOSE_FIRST + Duration::from_secs(1)));
        assert!(due(start + DIAGNOSE_FIRST + DIAGNOSE_EVERY));
    }
}
