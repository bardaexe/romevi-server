// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The online features, run once per frame inside the framework's script scope.

use std::time::Instant;

use crate::game::Game;
use romevi_game::image::Image;
use romevi_game::natives::Verified;

use crate::platform::session::{self, Session};
use crate::platform::settings;

use super::free_roam::free_roam;

/// Run every feature's per-frame step. `owner` is the framework's script thread, whose scope this
/// runs in.
pub fn tick(image: &Image, verified: Verified, owner: u32) {
    // SAFETY: called from `Owner::tick`, inside the owner's scope on the game's main thread;
    // `game` is dropped before this returns.
    let game = unsafe { Game::new(image) };
    // A switch to another server first: while it leaves the old one, nothing else runs.
    if !super::switch::tick(&game, owner) {
        return;
    }
    // None only while a switch is between two sessions.
    let Some(current) = session::current_or_start(Session::start) else {
        return;
    };
    let session = &current;
    // What this frame reads of the session, under one lock: every step sees the same session.
    let view = session.frame_view();
    close_when_lost(&game, session, &view);
    before_the_features(image, &view);
    let reading = crate::game::local::read(&game).map(held_aim);
    let ride = reading.as_ref().and_then(|reading| reading.ride.as_ref());
    crate::prompts::ride(&game, ride);
    let place = reading.as_ref().map(|reading| reading.position);
    // Where they stood before they came to this server is not said.
    let parked = crate::world::spawn::parked::hides(&game, place);
    let pose = reading.as_ref().and_then(crate::game::local::transform);
    session.publish(pose.filter(|_| !parked));
    let isolated = free_roam(&game, verified, owner, session);
    // SAFETY: as above.
    unsafe { crate::world::tick(image, &view, reading.as_ref()) };
    // A photo from a place: its camera, after the spectator's.
    super::photo_camera::tick(&game, view.in_world);
    crate::world::sky::may_be_held(isolated && view.me.is_some());
    super::join_hold::tick(&game, isolated, view.me.is_some());
    crate::world::environment(&game);
    crate::world::places::tick(&game, view.in_world);
    crate::world::systems::tick(&game, view.in_world);
    // SAFETY: as above.
    unsafe { crate::natives::tick(image) };
    // SAFETY: as above. The server's streamed assets that arrived go to the game.
    unsafe { crate::assets::tick(image) };
    // SAFETY: as above.
    unsafe { crate::ingame::scripts::tick(image, view.shared_clock) };
    let me = view.me;
    // The shared entities near this player: vehicles (copies, what this game simulates,
    // seats), then peds (which sit in the vehicles' copies) and objects.
    // The game's own population, read from its pools.
    let population = crate::game::census::tick(&game, view.in_world, reading.as_ref());
    shared_entities(&game, &view, reading.as_ref(), population.as_ref());
    other_players(&game, session, &view, reading.as_ref(), population.as_ref());
    voice(&game, &view, reading.as_ref());
    crate::world::body_poses::tick(&game, session, &view, reading.as_ref());
    crate::world::indoors::tick(&game, view.in_world, reading.as_ref());
    // Resources' interactions, menus and notices, then their apps in the game's own phone.
    resources_ui(&game, me.is_some(), view.in_world, reading.as_ref());
    // The camera the pages in the world are drawn from, then the game's movies.
    drawn_over(&game, view.in_world);
    // The local player's aim, shots and hits, and the server's fight orders: health, deaths.
    // SAFETY: as above.
    unsafe { crate::combat::hits::tick(image, reading.as_ref(), me) };
    // The orders' damage, explosions and fires go through the game hooks' policy.
    romevi_game::hooks::ordered(|| {
        crate::combat::fight::tick(&game, me);
        crate::combat::blasts::tick(&game, me);
    });
    after_the_features(&game, session, reading.as_ref());
}

/// The frame's telemetry, then, last, the models nobody holds any more after this frame's
/// makings are let go.
fn after_the_features(
    game: &Game,
    session: &Session,
    reading: Option<&crate::game::local::Reading>,
) {
    crate::frame::telemetry::frame(session, reading);
    crate::game::model_hold::let_go(game);
}

/// The notice of a lost connection kept, whatever the session thread does. Not on the server for
/// good (the join failed, the server removed the player, the launcher was lost, or the time to get
/// back is over): the game leaves it rather than going on alone, and the player reads why. A
/// switch under way says it itself.
fn close_when_lost(game: &Game, session: &Session, view: &crate::platform::session::FrameView) {
    if super::switch::under_way() {
        return;
    }
    let time_over = crate::net::reconnect::follow(&session.watch, Instant::now());
    let reason = match &view.status {
        crate::platform::session::Status::Offline(reason) => Some(reason.as_str()),
        _ => time_over,
    };
    if let Some(reason) = reason {
        super::switch::drop_from_server(game, session, reason);
    }
}

/// The camera the pages in the world are drawn from, resources' texts on the screen, then the
/// game's movies (Scaleform), whose draws the game's update gathers after the scripts.
fn drawn_over(game: &Game, in_world: bool) {
    crate::pages::dui::tick(game);
    // Resources' texts on the screen, over the world and under the game's movies. Not over the
    // game's own menus (its map, a shop's menu), which a text would lie across.
    let menu = || romevi_game::ui::open_screens::now(game.image()).menu;
    let texts_shown = in_world && !crate::platform::join::hides_ui() && !menu();
    crate::ingame::screen_text::tick(game, texts_shown);
    // SAFETY: called from `tick`, inside the owner's scope on the game's main thread, after the
    // in-game functions ran.
    unsafe { crate::gfx::tick(in_world) };
}

/// What the game does not decide alone in a server's world (its clock, what the player's own
/// game settings would, the pause menu's Game entry, and its rules at the edge of its world for a
/// far map), and what its engine has queued: its creation sets, its crash guards' drops.
fn before_the_features(image: &Image, view: &crate::platform::session::FrameView) {
    crate::frame::clock::tick(image, view);
    crate::frame::game_settings::tick(view);
    crate::frame::game_entry::tick(view);
    crate::world::map_bounds::tick(image);
    super::engine_watch::tick(image);
}

/// The local player's reading with their aim held up while an aimed combat roll holds it: the
/// others' copies of them keep their weapon raised through it.
fn held_aim(mut reading: crate::game::local::Reading) -> crate::game::local::Reading {
    if crate::world::roll::holds_aim() {
        reading.flags |= romevi_session::action::AIMING;
    }
    reading
}

/// Resources' interactions, menus and notices, then their apps in the game's own phone. `online`:
/// the player has a seat; none of it opens under the join's loading screen.
fn resources_ui(
    game: &Game,
    online: bool,
    in_world: bool,
    reading: Option<&crate::game::local::Reading>,
) {
    let online = online && !crate::platform::join::hides_ui();
    crate::gameui::tick(game, online, in_world, reading);
    crate::gameui::pause::probe::tick(game, in_world);
    crate::world::phone::tick(game, online, reading);
    crate::pages::phone_apps::tick(game, online);
}

/// Voice: where the listener and the other players are, for its mix, and its sign over the
/// picture, which the open microphone needs to have been drawn lately; then the faces of who
/// talks, on the stand-ins just published and on the player's own ped.
fn voice(
    game: &Game,
    view: &crate::platform::session::FrameView,
    reading: Option<&crate::game::local::Reading>,
) {
    let listener = reading.map(|reading| crate::voice::Listener {
        position: reading.position,
        heading: reading.heading,
        camera: reading.camera.map(|(_, towards)| towards),
    });
    let sign = crate::voice::frame(view.in_world, listener.as_ref(), &view.others);
    crate::pages::voice_badge::set(sign.map(|sign| match sign {
        romevi_voice::state::Sign::Talking => crate::pages::voice_badge::Badge::Talking,
        romevi_voice::state::Sign::Listening => crate::pages::voice_badge::Badge::Listening,
    }));
    let now = Instant::now();
    crate::voice::badge_shown(crate::pages::voice_badge::seen(now));
    let talkers = crate::world::talking::talkers(
        crate::voice::speaking_self(now),
        &crate::voice::speaking(now),
        crate::capture::films(),
    );
    let still = crate::world::talking::tick(game, view.in_world, &talkers, now);
    crate::capture::faces_are(still);
    // The recordings the server asked for: the player's answers, and what must end.
    crate::pages::permissions::look(Instant::now());
    crate::capture::frame(Instant::now());
}

/// The other players near this one as stand-ins, their bodies as their games drew them.
fn other_players(
    game: &Game,
    session: &Session,
    view: &crate::platform::session::FrameView,
    reading: Option<&crate::game::local::Reading>,
    population: Option<&crate::game::census::Population>,
) {
    let seen = crate::world::others::Seen {
        population,
        me: reading.map(|reading| reading.position),
        age: &|player| session.sample_age(player),
        clock: view.server_clock,
        sampled: &|player| session.sampled_at(player),
        now: Instant::now(),
    };
    let shown = settings::guests() && view.in_world;
    crate::world::others::tick(game, shown, &view.others, &seen);
}

/// The shared entities near this player, in their order, after the census's game systems: the
/// streets first (what this game's population gave is adopted before copies are made), then
/// vehicles, peds and objects, and the screens on the game's models.
fn shared_entities(
    game: &Game,
    view: &crate::platform::session::FrameView,
    reading: Option<&crate::game::local::Reading>,
    population: Option<&crate::game::census::Population>,
) {
    let me = view.me;
    // The game systems that go by the census (the cars' trunks), before the streets take theirs.
    crate::world::systems::census(game, view.in_world, population);
    // What this game's street event made is marked as its script's before copies are made.
    crate::world::events::share(game, me, &view.entities, reading, population);
    crate::world::streets::tick(game, me, view.in_world, &view.entities, reading, population);
    crate::world::vehicles::tick(
        game,
        me,
        view.in_world,
        &view.entities,
        &view.others,
        reading,
    );
    crate::world::peds::tick(game, me, view.in_world, &view.entities);
    crate::world::objects::tick(game, me, view.in_world, &view.entities, reading);
    // The game's script render targets: which of its models' screens show a resource's page.
    let player = reading.map(|reading| reading.position);
    crate::world::model_screens::tick(game, player);
}
