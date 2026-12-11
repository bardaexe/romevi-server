//! The online features, run once per frame inside the framework's script scope.

use std::sync::OnceLock;

use romevi_game::image::Image;
use romevi_game::player;

use crate::session::Session;

/// The session starts with the first tick: the player is in the world by then.
static SESSION: OnceLock<Session> = OnceLock::new();

/// Run every feature's per-frame step.
pub fn tick(image: &Image) {
    let session = SESSION.get_or_init(Session::start);
    session.publish(player::local(image));
    // Other players are drawn from `session.take_snapshot()` once guests are in.
}

/// The running session, if the game got far enough to start one.
pub fn session() -> Option<&'static Session> {
    SESSION.get()
}
