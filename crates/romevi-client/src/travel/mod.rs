//! Fast travel in buildings, on every server, with nothing to turn on.
//!
//! A table of places is built in ([`places`]). Standing on one of their spots, facing in, puts up
//! a prompt on a page of the framework's own ([`page`]); the game's interact button, held, travels
//! to the choice shown, and tapped shows the next ([`offer`], [`input`]). A trip ([`trip`]) fades
//! the screen to black, moves the local player with the game's natives, holds them while the
//! floor loads and fades back.
//!
//! The server is not involved: the jump is the player's own position, which the server's motion
//! check accepts once enough time has passed (every trip in the table is far under its limit),
//! and other players' games put the stand-in at the new place.

mod input;
mod offer;
mod page;
mod places;
mod trip;

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_session::action;
use serde_json::{Value, json};

use crate::local::Reading;
use crate::natives::Game;

/// The page's name, as a resource's would be: one no resource takes.
pub(crate) const RESOURCE: &str = "__romevi-travel";

/// How near a spot the diagnostic log starts noting it.
const NEAR: f32 = 15.0;
/// How often the diagnostic log notes the nearest spot.
const NOTE_EVERY: Duration = Duration::from_secs(1);

/// A trip under way.
struct Running {
    trip: trip::Trip,
    started: Instant,
}

#[derive(Default)]
struct State {
    offer: offer::Offer,
    trip: Option<Running>,
    page: page::Page,
    /// The ped held still by the trip, to let go even when the trip ends early.
    frozen: Option<u128>,
    black: bool,
    watch: input::Watch,
    noted: Option<Instant>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn point(at: [f32; 3]) -> Value {
    json!({ "x": at[0], "y": at[1], "z": at[2] })
}

fn guid(ped: &Value) -> Option<u128> {
    u128::from_str_radix(ped.as_str()?, 16)
        .ok()
        .filter(|guid| *guid != 0)
}

/// Carry out what a trip asks for.
fn carry(game: &Game, state: &mut State, ped: Option<&Value>, step: trip::Do) {
    match step {
        trip::Do::Black(on) => state.black = on,
        trip::Do::Move { to, heading } => {
            let Some(ped) = ped else { return };
            game.run("REQUEST_COLLISION_AT_COORD", &[point(to)]);
            game.run(
                "SET_ENTITY_COORDS",
                &[
                    ped.clone(),
                    point(to),
                    json!(false),
                    json!(false),
                    json!(false),
                    json!(false),
                    json!(-1.0),
                ],
            );
            // Radians, as the game's headings are.
            game.run("SET_ENTITY_HEADING", &[ped.clone(), json!(heading)]);
        }
        trip::Do::Freeze(true) => {
            let Some(ped) = ped else { return };
            if game.run("FREEZE_ENTITY_POSITION", &[ped.clone(), json!(true)]) {
                state.frozen = guid(ped);
            }
        }
        trip::Do::Freeze(false) => {
            if let Some(frozen) = state.frozen.take()
                && game.valid(frozen)
            {
                game.run(
                    "FREEZE_ENTITY_POSITION",
                    &[crate::natives::entity(frozen), json!(false)],
                );
            }
        }
        trip::Do::CameraBehind => {
            game.run(
                "_CUT_GAMEPLAY_CAM_TO_RELATIVE_HEADING_AND_PITCH",
                &[json!(0.0), json!(0.0)],
            );
        }
    }
}

/// Once a frame: the prompt, the button and any trip under way.
pub(crate) fn tick(game: &Game, in_world: bool, reading: Option<&Reading>) {
    let Ok(mut state) = STATE.lock() else { return };
    let state = state.get_or_insert_with(State::default);
    if state.page.off() {
        return;
    }
    let now = Instant::now();
    let log = input::logging();
    let here = reading.filter(|_| in_world);
    let ped = here.map(|reading| &reading.ped);
    let flags = reading.map_or(0, |reading| reading.flags);

    // A trip under way: its next step, or its end when the player or the world is gone.
    if let Some(running) = state.trip.as_mut() {
        let before = running.trip.phase();
        let steps = match here {
            Some(reading) => {
                running
                    .trip
                    .step(now, Some(reading.position), flags & action::DEAD == 0)
            }
            None => running.trip.end(),
        };
        let after = running.trip.phase();
        if log && after != before {
            tracing::info!(
                "travel: trip {after:?} at {} ms",
                now.saturating_duration_since(running.started).as_millis()
            );
        }
        let over = running.trip.over();
        for step in steps {
            carry(game, state, ped, step);
        }
        if over {
            state.trip = None;
            state.offer.arrived();
        }
    }
    if state.trip.is_none() {
        // The screen is never left black.
        state.black = false;
    }

    let standing = here.and_then(|reading| places::standing(reading.position, reading.heading));
    let near = standing.is_some() || state.offer.showing();
    let conditions = offer::Conditions {
        in_world,
        ped: reading.is_some(),
        in_vehicle: flags & action::IN_VEHICLE != 0,
        dead: flags & action::DEAD != 0,
        loading: near && game.bool("GET_IS_LOADING_SCREEN_ACTIVE", &[]),
        menu: game.image().native_ui() != 0,
        page: crate::nui::focused(),
        trip: state.trip.is_some(),
    };
    let refused = conditions.refused();
    let held = near && refused.is_none() && input::held(game);
    let go = state.offer.step(&offer::Sense {
        now,
        in_world,
        standing,
        refused,
        health: reading.map(|reading| reading.health),
        fighting: flags & (action::SHOOTING | action::MELEE) != 0,
        held,
    });
    if let Some(go) = go
        && let Some(reading) = here
    {
        if let Some((place, spot)) = places::spot_of(go.from) {
            tracing::info!(
                "travel: {}: {} to {}",
                place.name,
                spot.name,
                go.choice.label
            );
        }
        let (trip, first) =
            trip::Trip::start(now, reading.position, go.choice.to, go.choice.heading);
        state.trip = Some(Running { trip, started: now });
        carry(game, state, ped, first);
    }

    if log {
        if state.offer.showing() {
            state.watch.watch(game);
        } else {
            state.watch.reset();
        }
        if let Some(reading) = here
            && state
                .noted
                .is_none_or(|noted| now.saturating_duration_since(noted) >= NOTE_EVERY)
        {
            note(reading, refused, state.offer.showing());
            state.noted = Some(now);
        }
    }

    let view = state.offer.view(now);
    let black = state.black;
    state.page.draw(now, view.as_ref(), black);
}

/// The diagnostic log's note: the nearest spot, and why no prompt is up if none is.
fn note(reading: &Reading, refused: Option<&str>, showing: bool) {
    let Some((at, spot, distance)) = places::nearest(reading.position, NEAR) else {
        return;
    };
    let Some(place) = places::PLACES.get(at.place) else {
        return;
    };
    let way = match at.side {
        places::Side::Entrance => "way in",
        places::Side::Exit => "way out",
    };
    let why = if showing {
        "the prompt is up".to_owned()
    } else if let Some(refused) = refused {
        format!("no prompt: {refused}")
    } else if !places::at_spot(reading.position, spot) {
        "no prompt: not on the spot".to_owned()
    } else if !places::facing(reading.heading, spot) {
        "no prompt: not facing its way".to_owned()
    } else {
        "no prompt: on it since before, or a stair door asked lately".to_owned()
    };
    tracing::info!(
        "travel: nearest spot {}, {way} {} \"{}\": {distance:.1} m, facing {:.2} rad off; {why}",
        place.name,
        at.index,
        spot.name,
        places::off(reading.heading, spot),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::natives::{self, Kind};

    #[test]
    fn the_page_s_name_is_not_one_a_resource_takes() {
        // As the profile prompt's: the pages' routing refuses it from a server.
        assert!(RESOURCE.starts_with("__"));
        assert!(crate::profile_prompt::RESOURCE.starts_with("__"));
        assert_ne!(RESOURCE, crate::profile_prompt::RESOURCE);
    }

    #[test]
    fn every_native_of_a_trip_is_in_the_table_as_it_is_called() {
        let table = natives::table();
        for (name, kinds) in [
            (
                "SET_ENTITY_COORDS",
                vec![
                    Kind::Guid,
                    Kind::Vector,
                    Kind::Bool,
                    Kind::Bool,
                    Kind::Bool,
                    Kind::Bool,
                    Kind::Float,
                ],
            ),
            ("SET_ENTITY_HEADING", vec![Kind::Guid, Kind::Float]),
            ("REQUEST_COLLISION_AT_COORD", vec![Kind::Vector]),
            ("FREEZE_ENTITY_POSITION", vec![Kind::Guid, Kind::Bool]),
            (
                "_CUT_GAMEPLAY_CAM_TO_RELATIVE_HEADING_AND_PITCH",
                vec![Kind::Float, Kind::Float],
            ),
            ("GET_IS_LOADING_SCREEN_ACTIVE", vec![]),
        ] {
            let native = table
                .find(name)
                .unwrap_or_else(|| panic!("{name} is not in the table"));
            let found: Vec<_> = native.parameters.iter().map(|p| p.kind).collect();
            assert_eq!(found, kinds, "{name}");
            assert!(!native.denied, "{name}");
        }
        assert_eq!(
            guid(&json!("000000000000000A000000000000000B")),
            Some(0xA_0000_0000_0000_000B)
        );
        assert_eq!(guid(&json!(null)), None);
    }
}
