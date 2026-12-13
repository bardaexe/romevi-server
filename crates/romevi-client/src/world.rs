//! What the server orders this game to do with its own player: put them at their spawn
//! (`romevi:spawn`, answered with the spawn's token once done) and move them
//! (`romevi:teleport`). The session thread reads the orders from the server's events; the
//! game's main thread carries them out with the game's natives; the session thread sends
//! the answers. No resource script is involved on this side.
//!
//! The server's world settings (`romevi:world`, [`romevi_session::shared_world`]) are carried
//! out here too, every frame: its clock and weather, how full the streets are (the owner's
//! `population_crowd` and `population_traffic`, which replace the player's own density setting
//! on a server), and no police (the server keeps no wanted level).

use std::collections::VecDeque;
use std::sync::Mutex;

use romevi_game::image::Image;
use romevi_session::resource::Event;
use serde_json::{Value, json};

const SPAWN: &str = "romevi:spawn";
const SPAWNED: &str = "romevi:spawned";
const TELEPORT: &str = "romevi:teleport";
/// Orders kept for the next frame; the server sends one at a time.
const KEPT: usize = 16;

#[derive(Clone, Debug, PartialEq)]
enum Order {
    Spawn {
        position: [f64; 3],
        /// Radians, as the server keeps headings.
        heading: f64,
        token: String,
    },
    Teleport {
        position: [f64; 3],
    },
}

static ORDERS: Mutex<VecDeque<Order>> = Mutex::new(VecDeque::new());
static DONE: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// When an order that waits was last logged, so a wait shows in the log every few seconds,
/// not every frame.
static WAIT_LOGGED: Mutex<Option<std::time::Instant>> = Mutex::new(None);
const WAIT_LOG_EVERY: std::time::Duration = std::time::Duration::from_secs(5);

fn read(event: &Event) -> Option<Order> {
    let number = |value: &Value| value.as_f64().filter(|n| n.is_finite());
    match (event.name.as_str(), event.args.as_slice()) {
        (SPAWN, [place, Value::String(token)]) => Some(Order::Spawn {
            position: [
                number(place.get("x")?)?,
                number(place.get("y")?)?,
                number(place.get("z")?)?,
            ],
            heading: number(place.get("heading")?)?,
            token: token.clone(),
        }),
        (TELEPORT, [Value::Array(coords)]) if coords.len() == 3 => Some(Order::Teleport {
            position: [
                number(&coords[0])?,
                number(&coords[1])?,
                number(&coords[2])?,
            ],
        }),
        _ => None,
    }
}

/// From the session thread: the events of one synchronisation.
pub fn orders(events: &[Event]) {
    let Ok(mut orders) = ORDERS.lock() else {
        return;
    };
    for order in events.iter().filter_map(read) {
        match &order {
            Order::Spawn { .. } => tracing::info!("the server orders a spawn"),
            Order::Teleport { .. } => tracing::info!("the server orders a teleport"),
        }
        if orders.len() == KEPT {
            orders.pop_front();
        }
        orders.push_back(order);
    }
}

/// For the session thread: the events that tell the server its spawns were carried out.
pub fn answers() -> Vec<Event> {
    DONE.lock()
        .map(|mut done| std::mem::take(&mut *done))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|token| Event::new(SPAWNED, vec![json!(token)]).ok())
        .collect()
}

/// The session ended: orders of that server are void.
pub fn clear() {
    if let Ok(mut orders) = ORDERS.lock() {
        orders.clear();
    }
    if let Ok(mut done) = DONE.lock() {
        done.clear();
    }
}

/// The natives that carry an order out, in order, given the player's ped.
fn steps(order: &Order, ped: &Value) -> Vec<(&'static str, Vec<Value>)> {
    let place = |position: &[f64; 3]| {
        (
            "SET_ENTITY_COORDS",
            vec![
                ped.clone(),
                json!({"x": position[0], "y": position[1], "z": position[2]}),
                json!(false),
                json!(false),
                json!(false),
                json!(false),
            ],
        )
    };
    match order {
        Order::Spawn {
            position, heading, ..
        } => vec![
            // Back to life first, if dead (a respawn); it does nothing to the living.
            ("RESURRECT_PED", vec![ped.clone()]),
            place(position),
            // The game's headings are degrees.
            (
                "SET_ENTITY_HEADING",
                vec![ped.clone(), json!(heading.to_degrees())],
            ),
        ],
        Order::Teleport { position } => vec![place(position)],
    }
}

/// Carry out what the server ordered. Once per frame, from the features' tick.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), on the game's main thread.
pub unsafe fn tick(image: &Image) {
    let batch: Vec<Order> = match ORDERS.lock() {
        Ok(mut orders) => orders.drain(..).collect(),
        Err(_) => return,
    };
    for order in batch {
        // SAFETY: the caller's promise, passed on.
        let done = unsafe { crate::natives::run(image, "PLAYER_PED_ID", &[]) }
            .and_then(|results| {
                results
                    .into_iter()
                    .next()
                    .filter(|ped| !ped.is_null())
                    .ok_or_else(|| "the player has no ped yet".to_owned())
            })
            .and_then(|ped| {
                for (native, args) in steps(&order, &ped) {
                    // SAFETY: as above.
                    unsafe { crate::natives::run(image, native, &args) }?;
                }
                Ok(())
            });
        match (done, order) {
            (Ok(()), Order::Spawn { token, .. }) => {
                tracing::info!("placed at the spawn the server chose");
                decided(crate::telemetry::decision::RESPAWN);
                if let Ok(mut done) = DONE.lock() {
                    done.push(token);
                }
            }
            (Ok(()), Order::Teleport { .. }) => decided(crate::telemetry::decision::POSITION_SET),
            // Not in the world yet: the same order is tried again next frame.
            (Err(error), order) => {
                if let Ok(mut logged) = WAIT_LOGGED.lock()
                    && logged.is_none_or(|at| at.elapsed() >= WAIT_LOG_EVERY)
                {
                    *logged = Some(std::time::Instant::now());
                    tracing::info!("an order of the server waits: {error}");
                }
                if let Ok(mut orders) = ORDERS.lock()
                    && orders.len() < KEPT
                {
                    orders.push_back(order);
                }
                return;
            }
        }
    }
}

/// Telemetry: the server decided `decision` about this player.
fn decided(decision: u16) {
    use crate::telemetry::{Entity, Record};
    let player = crate::features::session().and_then(|session| match session.status() {
        crate::session::Status::Online { player } => Some(romevi_session::PlayerId::new(player)),
        _ => None,
    });
    crate::telemetry::record(Record::Decision {
        decision,
        entity: player.map_or(Entity::None, Entity::Player),
        weapon: 0,
        value: 0.0,
        code: 0,
    });
}

/// The world settings in force (the server's world, the reading, its clock, its routing bucket
/// and its weather) and when they arrived, for the clock between two of them.
static RECEIVED: Mutex<Option<(Reading, std::time::Instant)>> = Mutex::new(None);

/// What tells one `romevi:world` apart from the one before: within a second, a routing bucket
/// may change, or its time or weather.
type Reading = (String, u64, u32, u32, u32, bool);

fn reading(world: &romevi_session::shared_world::Environment) -> Reading {
    (
        world.id.clone(),
        world.revision,
        world.seconds,
        world.bucket,
        world.weather,
        world.frozen,
    )
}

/// The time of day a reading of the world shows `elapsed` after it arrived: it stands still
/// when the bucket's clock is frozen.
pub(crate) fn time_of_day(
    world: &romevi_session::shared_world::Environment,
    elapsed: std::time::Duration,
) -> u32 {
    if world.frozen {
        world.seconds
    } else {
        clock(world.seconds, elapsed)
    }
}
/// When the weather and the police were last set.
static SET_AT: Mutex<Option<std::time::Instant>> = Mutex::new(None);
/// How often the weather and the police are set again.
const SET_EVERY: std::time::Duration = std::time::Duration::from_secs(1);
/// The server's clock runs this many times faster than real time.
const CLOCK_RATE: u64 = 30;

/// The time of day (seconds after midnight) `elapsed` after a reading of `seconds`.
pub(crate) fn clock(seconds: u32, elapsed: std::time::Duration) -> u32 {
    let advanced = u64::from(seconds)
        + elapsed.as_secs() * CLOCK_RATE
        + u64::from(elapsed.subsec_millis()) * CLOCK_RATE / 1000;
    (advanced % 86_400) as u32
}

/// Carry the server's world settings out; once a frame. Nothing before the server sent them.
pub(crate) fn environment(game: &crate::natives::Game) {
    let Some(world) = romevi_session::shared_world::current() else {
        if let Ok(mut received) = RECEIVED.lock() {
            *received = None;
        }
        return;
    };
    let now = reading(&world);
    let (elapsed, changed) = match RECEIVED.lock() {
        Ok(mut received) => {
            let before = received.as_ref().map(|(seen, _)| seen.clone());
            let fresh = before.as_ref() != Some(&now);
            if fresh {
                *received = Some((now.clone(), std::time::Instant::now()));
            }
            // Another routing bucket or weather: set at once, not at the next second.
            let changed = before
                .is_some_and(|(_, _, _, bucket, weather, _)| (bucket, weather) != (now.3, now.4));
            (
                received
                    .as_ref()
                    .map_or(std::time::Duration::ZERO, |(_, at)| at.elapsed()),
                changed,
            )
        }
        Err(_) => return,
    };
    if changed && let Ok(mut at) = SET_AT.lock() {
        *at = None;
    }
    // The streets, every frame: these natives last one frame.
    let (crowd, traffic) = world.population();
    for (native, value) in [
        ("SET_PED_DENSITY_MULTIPLIER_THIS_FRAME", crowd),
        ("SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME", crowd),
        ("SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", traffic),
        ("SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", traffic),
        ("SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", traffic),
    ] {
        game.run(native, &[json!(value)]);
    }
    // The clock: the game's own is held, and set to the server's.
    let seconds = time_of_day(&world, elapsed);
    game.run("PAUSE_CLOCK", &[json!(true), json!(false)]);
    game.run(
        "SET_CLOCK_TIME",
        &[
            json!(seconds / 3600),
            json!(seconds / 60 % 60),
            json!(seconds % 60),
            json!(false),
        ],
    );
    let due = SET_AT.lock().is_ok_and(|mut at| {
        let due = at.is_none_or(|at| at.elapsed() >= SET_EVERY);
        if due {
            *at = Some(std::time::Instant::now());
        }
        due
    });
    if due {
        if world.weather != 0 {
            game.run(
                "SET_CURR_WEATHER_STATE",
                &[
                    json!(world.weather),
                    json!(world.weather),
                    json!(0.0),
                    json!(true),
                ],
            );
        }
        game.run("SET_MAX_WANTED_LEVEL", &[json!(0)]);
        if let Some(player) = game.int("PLAYER_ID", &[]) {
            game.run(
                "CLEAR_PLAYER_WANTED_LEVEL",
                &[json!(format!("{:032X}", player as u32))],
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frozen_bucket_s_clock_stands_still() {
        use std::time::Duration;
        let mut world: romevi_session::shared_world::Environment = serde_json::from_value(json!({
            "schema": 2, "id": "a".repeat(32), "seconds": 3600, "weather": 0,
            "revision": 1, "crowd": 1.0, "traffic": 1.0, "telemetry": true,
            "bucket": 4, "frozen": true
        }))
        .unwrap();
        assert_eq!(time_of_day(&world, Duration::from_secs(10)), 3600);
        world.frozen = false;
        assert_eq!(time_of_day(&world, Duration::from_secs(10)), 3900);
        // Another bucket's reading in the same second is told apart.
        let other = romevi_session::shared_world::Environment {
            bucket: 5,
            ..world.clone()
        };
        assert_ne!(reading(&world), reading(&other));
    }

    #[test]
    fn the_server_s_clock_runs_on_between_its_readings() {
        use std::time::Duration;
        assert_eq!(clock(0, Duration::ZERO), 0);
        assert_eq!(clock(0, Duration::from_secs(2)), 60);
        assert_eq!(clock(86_380, Duration::from_millis(500)), 86_380 + 15);
        assert_eq!(clock(86_399, Duration::from_secs(1)), 29);
    }

    #[test]
    fn the_server_s_events_become_orders_and_anything_else_is_ignored() {
        let spawn = Event::new(
            SPAWN,
            vec![
                json!({"x": 1.0, "y": 2.0, "z": 3.0, "heading": std::f64::consts::PI}),
                json!("aabb"),
            ],
        )
        .unwrap();
        let order = read(&spawn).unwrap();
        assert_eq!(
            order,
            Order::Spawn {
                position: [1.0, 2.0, 3.0],
                heading: std::f64::consts::PI,
                token: "aabb".into()
            }
        );
        let ped = json!("000000000000000000000000000000A1");
        let steps = steps(&order, &ped);
        assert_eq!(steps[0].0, "RESURRECT_PED");
        assert_eq!(steps[1].0, "SET_ENTITY_COORDS");
        assert_eq!(
            steps[2],
            ("SET_ENTITY_HEADING", vec![ped.clone(), json!(180.0)])
        );
        // Every step is a call the game's own check accepts.
        for (name, args) in &steps {
            let native = romevi_session::natives::table().find(name).unwrap();
            let wire = romevi_session::natives::prepare(native, args).unwrap();
            let mut scratch = romevi_session::natives::Scratch::heap(1 << 16);
            romevi_session::natives::marshal(native, &wire, &mut scratch).unwrap();
        }
        let teleport = Event::new(TELEPORT, vec![json!([4.0, 5.0, 6.0])]).unwrap();
        assert_eq!(
            read(&teleport),
            Some(Order::Teleport {
                position: [4.0, 5.0, 6.0]
            })
        );
        for bad in [
            Event::new(SPAWN, vec![json!({"x": 1.0}), json!("t")]).unwrap(),
            Event::new(TELEPORT, vec![json!([1.0, 2.0])]).unwrap(),
            Event::new("chat:message", vec![json!("hi")]).unwrap(),
        ] {
            assert_eq!(read(&bad), None);
        }
    }
}
