// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The local player as the game simulates it, read once a frame with the game's natives: where
//! they are and how they move, their character's model, the vehicle and seat they are in, the
//! weapon in hand, health and where they aim. This is what the session sends the server
//! ([`romevi_session::Transform`]) and what telemetry records.

use romevi_session::{Action, Combat, DRIVER, Gait, MAX_SEAT, Ride, Transform, action};
use serde_json::{Value, json};

use crate::game::{Game, NamedNative, angles, native};

/// The rotation order the framework reads and sets rotations in (`GET_ENTITY_ROTATION`).
pub(crate) const ROTATION_ORDER: i64 = 2;
/// How far ahead of the camera an aim point is put.
const AIM_DISTANCE: f32 = 50.0;

/// One frame's reading of the local player.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Reading {
    pub ped: Value,
    pub position: [f32; 3],
    /// The game's heading, in degrees.
    pub heading: f32,
    pub model: u64,
    pub velocity: [f32; 3],
    pub gait: Gait,
    pub flags: u16,
    pub ride: Option<Ride>,
    /// The vehicle the player is in, as natives take it.
    pub vehicle: Option<Value>,
    pub weapon: u32,
    pub health: i64,
    pub max_health: i64,
    /// The gameplay camera: where it is and the unit vector it looks along.
    pub camera: Option<([f32; 3], [f32; 3])>,
    /// The phone in the player's hand, by the game's own state number
    /// ([`romevi_session::phone::AWAY`] when none).
    pub phone: i32,
}

/// The unit vector a rotation (degrees: pitch about x, heading about z) looks along.
pub(crate) fn direction(rotation: [f32; 3]) -> [f32; 3] {
    let (pitch, yaw) = (rotation[0].to_radians(), rotation[2].to_radians());
    [
        -yaw.sin() * pitch.cos(),
        yaw.cos() * pitch.cos(),
        pitch.sin(),
    ]
}

/// The gait from what the game says of the ped, fastest first.
pub(crate) fn gait(sprinting: bool, running: bool, walking: bool) -> Gait {
    match (sprinting, running, walking) {
        (true, _, _) => Gait::Sprint,
        (_, true, _) => Gait::Run,
        (_, _, true) => Gait::Walk,
        _ => Gait::Still,
    }
}

/// Read the local player; none while there is no ped.
pub(crate) fn read(game: &Game) -> Option<Reading> {
    let ped = game.ped()?;
    let one = [ped.clone()];
    let position = game.vector(native!("GET_ENTITY_COORDS"), &[ped.clone(), json!(true)])?;
    // The game gives radians.
    let heading = game
        .float(native!("GET_ENTITY_HEADING"), &one)
        .unwrap_or(0.0)
        .to_degrees();
    let model = game.int(native!("GET_ENTITY_MODEL"), &one).unwrap_or(0) as u64;
    let velocity = game
        .vector(
            native!("GET_ENTITY_SPEED_VECTOR"),
            &[ped.clone(), json!(false)],
        )
        .unwrap_or_default();
    let is = |name: &'static NamedNative| game.bool(name, &one);
    let gait = gait(
        is(native!("IS_PED_SPRINTING")),
        is(native!("IS_PED_RUNNING")),
        is(native!("IS_PED_WALKING")),
    );
    let player = game.int(native!("PLAYER_ID"), &[]).unwrap_or(0);
    let phone = game
        .int(native!("_GET_MOBILE_PHONE_STATE_FOR_PED"), &one)
        .map_or(romevi_session::phone::AWAY, |state| state as i32);
    let flags = super::boarding::with_boarding(game, &ped, action_flags(game, &ped, player));
    let flags = with_phone(flags, phone);
    let (ride, vehicle) = if flags & action::IN_VEHICLE != 0 {
        ride(game, &ped).map_or((None, None), |(ride, vehicle)| (Some(ride), Some(vehicle)))
    } else {
        (None, None)
    };
    let weapon = weapon_of(game, &ped);
    let health = game.int(native!("GET_ENTITY_HEALTH"), &one).unwrap_or(0);
    let max_health = game
        .int(
            native!("GET_ENTITY_MAX_HEALTH"),
            &[ped.clone(), json!(false)],
        )
        .unwrap_or(0);
    let camera = game
        .vector(native!("GET_GAMEPLAY_CAM_COORD"), &[])
        .zip(angles::camera(game, native!("GET_GAMEPLAY_CAM_ROT")))
        .map(|(at, rotation)| (at, direction(rotation)));
    Some(Reading {
        ped,
        position,
        heading,
        model,
        velocity,
        gait,
        flags,
        ride,
        vehicle,
        weapon,
        health,
        max_health,
        camera,
        phone,
    })
}

/// The flags with the phone in hand among them: not in a vehicle or dead, where the others'
/// copies cannot hold one.
pub(crate) fn with_phone(flags: u16, phone: i32) -> u16 {
    if flags & (action::IN_VEHICLE | action::DEAD) != 0 {
        return flags;
    }
    flags | action::phone_bits(phone)
}

/// The local player's actions as [`action`] flags; `player` is their player id.
fn action_flags(game: &Game, ped: &Value, player: i64) -> u16 {
    let one = [ped.clone()];
    let is = |name: &'static NamedNative| game.bool(name, &one);
    let mut flags = 0;
    for (flag, on) in [
        (action::JUMPING, is(native!("IS_PED_JUMPING"))),
        (action::IN_AIR, is(native!("IS_PED_FALLING"))),
        (action::SWIMMING, is(native!("IS_PED_SWIMMING"))),
        (action::RAGDOLL, is(native!("IS_PED_RAGDOLL"))),
        (
            action::DEAD,
            game.bool(native!("IS_PED_DEAD_OR_DYING"), &[ped.clone(), json!(true)]),
        ),
        (
            action::AIMING,
            game.bool(native!("IS_PLAYER_FREE_AIMING"), &[json!(player)]),
        ),
        (action::SHOOTING, is(native!("IS_PED_SHOOTING"))),
        (
            action::IN_VEHICLE,
            game.bool(
                native!("IS_PED_IN_ANY_VEHICLE"),
                &[ped.clone(), json!(false), json!(false), json!(false)],
            ),
        ),
        (action::MELEE, is(native!("IS_PED_IN_MELEE_COMBAT"))),
        (action::RELOADING, is(native!("IS_PED_RELOADING"))),
        (action::CLIMBING, is(native!("IS_PED_CLIMBING"))),
        (action::CROUCHING, is(native!("IS_PED_DUCKING"))),
    ] {
        if on {
            flags |= flag;
        }
    }
    flags
}

/// The weapon in the ped's hand (0: none).
fn weapon_of(game: &Game, ped: &Value) -> u32 {
    game.call(
        native!("GET_CURRENT_PED_WEAPON"),
        &[ped.clone(), json!({"out": "int"}), json!(0), json!(false)],
    )
    .and_then(|results| results.get(1)?.as_i64())
    .map_or(0, |weapon| weapon as u32)
}

/// The vehicle the ped is in, as natives take it, and its seat there.
pub(crate) fn seat(game: &Game, ped: &Value) -> Option<(Value, i8)> {
    let vehicle = game.entity(
        native!("GET_VEHICLE_PED_IS_USING"),
        &[ped.clone(), json!(false)],
    )?;
    let passengers = game
        .int(
            native!("GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS"),
            std::slice::from_ref(&vehicle),
        )
        .unwrap_or(0)
        .clamp(0, i64::from(MAX_SEAT));
    let seat = (i64::from(DRIVER)..passengers).find(|&seat| {
        game.entity(
            native!("GET_PED_IN_VEHICLE_SEAT"),
            &[vehicle.clone(), json!(seat)],
        )
        .as_ref()
            == Some(ped)
    })? as i8;
    Some((vehicle, seat))
}

/// The vehicle the ped is in and its seat.
fn ride(game: &Game, ped: &Value) -> Option<(Ride, Value)> {
    let (vehicle, seat) = seat(game, ped)?;
    let ride = Ride {
        model: game.int(native!("GET_ENTITY_MODEL"), std::slice::from_ref(&vehicle))? as u64,
        seat,
        position: game.vector(
            native!("GET_ENTITY_COORDS"),
            &[vehicle.clone(), json!(true)],
        )?,
        rotation: angles::rotation(game, &vehicle).unwrap_or_default(),
        velocity: game
            .vector(
                native!("GET_ENTITY_SPEED_VECTOR"),
                &[vehicle.clone(), json!(false)],
            )
            .unwrap_or_default(),
    };
    Some((ride, vehicle))
}

/// What the session sends of a reading. Headings travel in radians, as
/// the server's spawn orders give them back.
pub(crate) fn transform(reading: &Reading) -> Option<Transform> {
    let aim = (reading.flags & action::AIMING != 0)
        .then_some(reading.camera)
        .flatten()
        .map(|(at, towards)| {
            [
                at[0] + towards[0] * AIM_DISTANCE,
                at[1] + towards[1] * AIM_DISTANCE,
                at[2] + towards[2] * AIM_DISTANCE,
            ]
        });
    let clamp = |value: i64| value.clamp(0, i64::from(u16::MAX)) as u16;
    Transform::new(reading.position, reading.heading.to_radians())
        .ok()?
        .with_model(reading.model)
        .with_action(Action {
            velocity: reading.velocity,
            gait: reading.gait,
            flags: reading.flags,
        })
        .ok()?
        .with_ride(reading.ride.filter(|ride| ride.model != 0))
        .ok()?
        .with_combat(Some(Combat {
            weapon: reading.weapon,
            health: clamp(reading.health),
            max_health: clamp(reading.max_health),
            aim,
        }))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading() -> Reading {
        Reading {
            ped: json!("000000000000000000000000000000A1"),
            position: [1.0, 2.0, 3.0],
            heading: 90.0,
            model: 0x6B13_B6B4_3F95_9856,
            velocity: [0.0, 4.0, 0.0],
            gait: Gait::Run,
            flags: action::AIMING,
            ride: None,
            vehicle: None,
            weapon: 0x6370_1876,
            health: 180,
            max_health: 200,
            camera: Some(([0.0, 0.0, 0.0], [0.0, 1.0, 0.0])),
            phone: romevi_session::phone::AWAY,
        }
    }

    #[test]
    fn a_reading_becomes_the_state_the_server_is_sent() {
        let pose = transform(&reading()).unwrap();
        assert_eq!(pose.position(), [1.0, 2.0, 3.0]);
        assert!((pose.heading() - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert_eq!(pose.model(), 0x6B13_B6B4_3F95_9856);
        assert_eq!(pose.action().gait, Gait::Run);
        let combat = pose.combat().unwrap();
        assert_eq!(
            (combat.weapon, combat.health, combat.max_health),
            (0x6370_1876, 180, 200)
        );
        assert_eq!(combat.aim, Some([0.0, AIM_DISTANCE, 0.0]));
        // Not aiming: no aim point.
        let calm = Reading {
            flags: 0,
            ..reading()
        };
        assert_eq!(transform(&calm).unwrap().combat().unwrap().aim, None);
    }

    #[test]
    fn the_phone_in_hand_travels_on_foot_only() {
        use romevi_session::phone::{AWAY, CAMERA, HOME};
        assert_eq!(action::phone_state(with_phone(0, HOME)), Some(HOME));
        assert_eq!(
            action::phone_state(with_phone(action::AIMING, CAMERA)),
            Some(CAMERA)
        );
        assert_eq!(with_phone(0, AWAY), 0);
        assert_eq!(with_phone(action::IN_VEHICLE, HOME), action::IN_VEHICLE);
        assert_eq!(with_phone(action::DEAD, HOME), action::DEAD);
    }

    #[test]
    fn camera_rotations_are_unit_directions_and_gaits_take_the_fastest() {
        let ahead = direction([0.0, 0.0, 0.0]);
        assert!((ahead[1] - 1.0).abs() < 1e-6);
        let west = direction([0.0, 0.0, 90.0]);
        assert!((west[0] + 1.0).abs() < 1e-6);
        // As the camera's native gives it: radians.
        let south = direction(angles::from_game([0.0, 0.0, std::f32::consts::PI]));
        assert!((south[1] + 1.0).abs() < 1e-6, "{south:?}");
        let up = direction([90.0, 0.0, 0.0]);
        assert!((up[2] - 1.0).abs() < 1e-6);
        assert_eq!(gait(true, true, true), Gait::Sprint);
        assert_eq!(gait(false, false, true), Gait::Walk);
        assert_eq!(gait(false, false, false), Gait::Still);
    }
}
