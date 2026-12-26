// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The shared world in this game: the server's orders for the local player and its world
//! settings ([`spawn`]), and the shared entities' copies by feature.
//!
//! The session thread calls the world through the functions here alone ([`orders`],
//! [`requests`], [`reports`], [`clear`], [`moved`], [`features`], [`answers`]): each lists the
//! features it reaches, in the order they always ran.

use romevi_session::{Order, order::Spawned};

pub(crate) mod animations;
pub(crate) mod attachments;
pub(crate) mod attributes;
pub(crate) mod body_poses;
pub(crate) mod condition;
pub(crate) mod indoors;
pub(crate) mod interiors;
pub(crate) mod look;
pub(crate) mod map_bounds;
pub(crate) mod map_objects;
pub(crate) mod map_parts;
pub(crate) mod map_props;
pub(crate) mod marks;
pub(crate) mod models;
pub(crate) mod money;
pub(crate) mod objects;
pub(crate) mod occlusion_bake;
pub(crate) mod others;
pub(crate) mod particles;
pub(crate) mod peds;
pub(crate) mod phone;
pub(crate) mod places;
pub(crate) mod registry;
mod requests;
pub(crate) mod roll;
pub(crate) mod scenery;
pub(crate) mod sitting;
pub(crate) mod spawn;
pub(crate) mod spectate;
pub(crate) mod streets;
pub(crate) mod systems;
pub(crate) mod talking;
pub(crate) mod vehicles;

pub(crate) use requests::{reports, requests};
// The frame's steps keep their names (`frame/schedule.rs`, pinned).
pub(crate) use spawn::environment;

/// Once a frame, each feature's step in the order below: the server's orders for the local player
/// first, then what resources gave the players and the shared world, the money, the ammunition
/// (`crate::combat::ammo::tick`) and the phone model while the player is landed and alive, the
/// game's own map, and at last who is fastened to what (`others::fastened::tick`). A bake
/// ([`occlusion_bake::tick`]) is a developer's.
///
/// # Safety
/// As [`spawn::tick`]: inside the framework's script scope, on the game's main thread.
pub(crate) unsafe fn tick(
    image: &romevi_game::image::Image,
    view: &crate::platform::session::FrameView,
    reading: Option<&crate::game::local::Reading>,
) {
    let in_world = view.in_world;
    // SAFETY: the caller's promise, passed on.
    unsafe { spawn::tick(image, in_world) };
    // SAFETY: as above; `game` is dropped before this returns.
    let game = unsafe { crate::game::Game::new(image) };
    look::tick(&game, in_world);
    marks::tick(&game, view.me, in_world, reading.map(|r| r.position));
    particles::tick(&game, in_world);
    others::pass_through::tick(&game, in_world, reading.map(|r| r.position));
    others::carry::tick(&game, in_world, view.me);
    vehicles::look::tick(&game, in_world);
    attachments::tick(&game, view.me, in_world);
    attributes::tick(&game);
    spectate::tick(&game, in_world);
    sitting::tick(&game, in_world, reading);
    let alive = reading.is_some_and(|r| r.flags & romevi_session::action::DEAD == 0);
    let watching = in_world && spawn::landed() && alive;
    money::tick(&game, watching, look::body_changes());
    crate::combat::ammo::tick(&game, watching);
    phone::model::tick(&game, view.me, in_world);
    map_parts::tick(&game);
    scenery::tick(&game, reading.map(|r| r.position));
    condition::tick(&game, reading, in_world);
    models::tick(&game);
    occlusion_bake::tick(&game);
    others::fastened::tick(&game, view.me, reading, in_world);
}

/// The server's orders in `events`, read by each feature that takes some, in this order (the
/// fight's and the blasts' among them: `crate::combat`).
pub(crate) fn orders(received: &[Order]) {
    spawn::orders(received);
    look::orders(received);
    others::orders(received);
    crate::combat::fight::orders(received);
    vehicles::orders(received);
    vehicles::look::orders(received);
    marks::orders(received);
    particles::orders(received);
    peds::orders(received);
    objects::orders(received);
    streets::orders(received);
    crate::combat::blasts::orders(received);
    phone::orders(received);
    phone::model::orders(received);
    animations::orders(received);
    interiors::orders(received);
    attachments::orders(received);
    attributes::orders(received);
    spectate::orders(received);
    others::sit::orders(received);
    money::orders(received);
    map_parts::orders(received);
    map_bounds::orders(received);
    scenery::orders(received);
    condition::orders(received);
    models::orders(received);
    systems::orders(received);
}

/// A seat taken back starts outside the world again: everything the server ordered before is
/// forgotten, the fight's, the game's UI's and the blasts' among it, in this order.
pub(crate) fn clear() {
    spawn::clear();
    look::clear();
    others::clear();
    crate::game::every_style::clear();
    crate::combat::fight::clear();
    crate::combat::aim::clear();
    vehicles::clear();
    vehicles::look::clear();
    marks::clear();
    particles::clear();
    peds::clear();
    objects::clear();
    streets::clear();
    crate::gameui::clear();
    crate::combat::blasts::clear();
    crate::platform::shared_world::clear();
    crate::platform::features::clear();
    places::clear();
    systems::clear();
    talking::clear();
    phone::clear();
    phone::model::clear();
    animations::clear();
    interiors::clear();
    roll::clear();
    body_poses::clear();
    attachments::clear();
    attributes::clear();
    spectate::clear();
    others::sit::clear();
    sitting::clear();
    money::clear();
    map_parts::clear();
    map_bounds::clear();
    scenery::clear();
    condition::clear();
    models::clear();
}

/// The player is in another routing bucket: what the game brought into the old one stays there.
pub(crate) fn moved() {
    vehicles::moved();
    streets::moved();
    map_objects::moved();
}

/// What exists in this game (the map, the places), from `events`: kept for the main thread
/// ([`places`]).
pub(crate) fn features(received: &[Order]) {
    let before = crate::platform::features::current();
    if let Err(error) = crate::platform::features::receive(received) {
        tracing::warn!("the server's features were not understood: {error}");
    }
    let after = crate::platform::features::current();
    places::received(before.as_ref(), after.as_ref());
}

/// The answers to the server's spawn orders this game carried out.
pub(crate) fn answers() -> Vec<Spawned> {
    spawn::answers()
}

/// For tests: the order named `name` with `fields`, read as the session thread reads the
/// server's packet; none when it is no order.
#[cfg(test)]
pub(crate) fn order_from(name: &str, fields: serde_json::Value) -> Option<Order> {
    let serde_json::Value::Object(mut fields) = fields else {
        return None;
    };
    fields.insert("t".into(), "order".into());
    fields.insert("order".into(), name.into());
    let bytes = serde_json::to_vec(&fields).ok()?;
    match romevi_session::packet::ToClient::decode(&bytes).ok()? {
        romevi_session::packet::ToClient::Order(order) => Some(order),
        _ => None,
    }
}
