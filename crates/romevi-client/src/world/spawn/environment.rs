// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's world settings carried out every frame: its clock and weather, how full the
//! streets are, the police (none unless the server's `police` switch is on), and an arrest let go.

use std::sync::Mutex;

use serde_json::json;

use romevi_session::shared_world::Blend;

use crate::game::native;

/// The world settings in force (the server's world, the reading, its clock, its routing bucket
/// and its weather) and when they arrived, for the clock between two of them.
pub(super) static RECEIVED: Mutex<Option<(Reading, std::time::Instant)>> = Mutex::new(None);

/// What tells one order `world` apart from the one before: within a second, a routing bucket
/// may change, or its time, its clock's speed or its weather, or a change of weather may begin.
pub(super) type Reading = (String, u64, u32, u32, u32, bool, Option<Blend>, f32);

pub(super) fn reading(world: &romevi_session::shared_world::Environment) -> Reading {
    (
        world.id.clone(),
        world.revision,
        world.seconds,
        world.bucket,
        world.weather,
        world.frozen,
        world.blend,
        world.speed,
    )
}

/// The time of day a reading of the world shows `elapsed` after it arrived, at its clock's
/// speed: it stands still when the bucket's clock is frozen.
pub(crate) fn time_of_day(
    world: &romevi_session::shared_world::Environment,
    elapsed: std::time::Duration,
) -> u32 {
    if world.frozen {
        world.seconds
    } else {
        clock(world.seconds, elapsed, world.speed)
    }
}

/// When the weather and the police were last set.
pub(super) static SET_AT: Mutex<Option<std::time::Instant>> = Mutex::new(None);

/// How often the weather and the police are set again.
pub(super) const SET_EVERY: std::time::Duration = std::time::Duration::from_secs(1);
/// How often the weather is set while it changes from one to another: often enough that the
/// mix moves smoothly.
const BLEND_EVERY: std::time::Duration = std::time::Duration::from_millis(100);
/// The share of the new weather when the weather holds: none, it is the only one.
pub(super) const HOLDING: f32 = 0.0;

/// Seconds in a day, an hour and a minute.
const SECONDS_PER_DAY: f64 = 86_400.0;
const SECONDS_PER_HOUR: u32 = 3600;
const SECONDS_PER_MINUTE: u32 = 60;
/// Milliseconds in a second.
const MILLIS_PER_SECOND: f64 = 1000.0;

/// The time of day (seconds after midnight) `elapsed` after a reading of `seconds`, on a clock
/// that runs `speed` times faster than real time. Whole milliseconds, so a whole speed counts
/// exactly.
pub(crate) fn clock(seconds: u32, elapsed: std::time::Duration, speed: f32) -> u32 {
    let advanced = elapsed.as_millis() as f64 * f64::from(speed) / MILLIS_PER_SECOND;
    ((f64::from(seconds) + advanced) % SECONDS_PER_DAY) as u32
}

/// How many times the game's own amount of fuel vehicles use: the server's word, and off a
/// server the game's own again.
pub(super) fn fuel_use(world: Option<&romevi_session::shared_world::Environment>) -> f32 {
    world.map_or(romevi_game::fuel::GAME_USE, |world| world.fuel_use)
}

/// The server's world as it is now, its fuel use carried out first: that step also has to run
/// when there is no server any more.
fn world_and_fuel() -> Option<romevi_session::shared_world::Environment> {
    let world = crate::platform::shared_world::current();
    romevi_game::fuel::set_use(fuel_use(world.as_ref()));
    world
}

/// Carry the server's world settings out; once a frame. Nothing before the server sent them.
/// `kept_cuffed`: resources keep the player cuffed, and an arrest's release leaves the cuffs on.
pub(crate) fn environment(game: &crate::game::Game, kept_cuffed: bool) {
    let Some(world) = world_and_fuel() else {
        if let Ok(mut received) = RECEIVED.lock() {
            *received = None;
        }
        return;
    };
    let now = reading(&world);
    let Some((elapsed, changed)) = received(&now) else {
        return;
    };
    if changed && let Ok(mut at) = SET_AT.lock() {
        *at = None;
    }
    // The streets, every frame: these natives last one frame. A routing bucket the server says
    // has no population spawns none, whatever the settings say.
    let (crowd, traffic) = if crate::world::registry::streets_empty() {
        (0.0, 0.0)
    } else {
        world.population()
    };
    for (native, value) in [
        (native!("SET_PED_DENSITY_MULTIPLIER_THIS_FRAME"), crowd),
        (
            native!("SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME"),
            crowd,
        ),
        (
            native!("SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME"),
            traffic,
        ),
        (
            native!("SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME"),
            traffic,
        ),
        (
            native!("SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME"),
            traffic,
        ),
    ] {
        game.run(native, &[json!(value)]);
    }
    // The clock: the game's own is held, and set to the server's.
    let seconds = time_of_day(&world, elapsed);
    game.run(native!("PAUSE_CLOCK"), &[json!(true), json!(false)]);
    game.run(
        native!("SET_CLOCK_TIME"),
        &[
            json!(seconds / SECONDS_PER_HOUR),
            json!(seconds / SECONDS_PER_MINUTE % SECONDS_PER_MINUTE),
            json!(seconds % SECONDS_PER_MINUTE),
            json!(false),
        ],
    );
    let weather = weather_state(&world, elapsed);
    let every = match weather {
        Some((from, to, _)) if from != to => BLEND_EVERY,
        _ => SET_EVERY,
    };
    let due = SET_AT.lock().is_ok_and(|mut at| {
        let due = at.is_none_or(|at| at.elapsed() >= every);
        if due {
            *at = Some(std::time::Instant::now());
        }
        due
    });
    if due {
        weather_and_wanted(game, weather, kept_cuffed);
    }
}

/// The weather to show `elapsed` after the order `world` arrived: the weather it changes from,
/// the one it changes to and the new one's share (0 to 1), or the one weather and 0 when it
/// holds. `None` for the game's own weather.
pub(crate) fn weather_state(
    world: &romevi_session::shared_world::Environment,
    elapsed: std::time::Duration,
) -> Option<(u32, u32, f32)> {
    if world.weather == 0 {
        return None;
    }
    let since_sent = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
    match world.blend {
        Some(blend) if blend.fraction(since_sent) < 1.0 => {
            Some((blend.from, world.weather, blend.fraction(since_sent)))
        }
        _ => Some((world.weather, world.weather, HOLDING)),
    }
}

/// `now`, the server's latest settings, noted: how long ago they came, and whether the routing
/// bucket or the weather changed with them. `None` when the note cannot be read.
fn received(now: &Reading) -> Option<(std::time::Duration, bool)> {
    match RECEIVED.lock() {
        Ok(mut received) => {
            let before = received.as_ref().map(|(seen, _)| seen.clone());
            let fresh = before.as_ref() != Some(now);
            if fresh {
                *received = Some((now.clone(), std::time::Instant::now()));
            }
            // Another routing bucket, weather or change of weather: set at once, not at the next
            // second.
            let changed = before.is_some_and(|(_, _, _, bucket, weather, _, blend, _)| {
                (bucket, weather, blend) != (now.3, now.4, now.6)
            });
            Some((
                received
                    .as_ref()
                    .map_or(std::time::Duration::ZERO, |(_, at)| at.elapsed()),
                changed,
            ))
        }
        Err(_) => None,
    }
}

/// The server's weather ([`weather_state`]: none for the game's own) and the wanted level as the
/// `police` switch says ([`super::police`]), with an arrest let go ([`super::arrest`]), set again
/// every [`SET_EVERY`], or every [`BLEND_EVERY`] while the weather changes; the cuffs resources
/// keep (`kept_cuffed`) stay on.
fn weather_and_wanted(
    game: &crate::game::Game,
    weather: Option<(u32, u32, f32)>,
    kept_cuffed: bool,
) {
    super::weather::show(game, weather);
    // The server's `police` switch: off (also before the features arrive) holds the wanted
    // level at 0.
    let features = crate::platform::features::current();
    let on = |system| features.as_ref().is_some_and(|f| f.system(system));
    super::police::wanted(game, on("police"));
    let release = on(super::arrest::SYSTEM);
    super::arrest::tick(game, release, kept_cuffed, std::time::Instant::now());
}
