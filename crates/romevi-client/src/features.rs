//! The online features, run once per frame inside the framework's script scope.

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use romevi_game::image::Image;
use romevi_game::natives::Verified;
use romevi_game::player;
use romevi_game::story::{self, Isolation};

use crate::session::Session;

/// The session starts with the first tick: the player is in the world by then.
static SESSION: OnceLock<Session> = OnceLock::new();

/// Free roam: where ending the game's story is, and whether it can no longer be done.
struct FreeRoam {
    isolation: Isolation,
    isolated: bool,
    failed: bool,
}

static FREE_ROAM: Mutex<FreeRoam> = Mutex::new(FreeRoam {
    isolation: Isolation::new(),
    isolated: false,
    failed: false,
});

/// Run every feature's per-frame step. `owner` is the framework's script thread, whose scope this
/// runs in.
pub fn tick(image: &Image, verified: Verified, owner: u32) {
    let session = SESSION.get_or_init(Session::start);
    session.publish(player::local(image));
    free_roam(image, verified, owner, session);
    // SAFETY: called from `Owner::tick`, inside the owner's scope on the game's main thread.
    unsafe { crate::world::tick(image) };
    // SAFETY: as above.
    unsafe { crate::natives::tick(image) };
    // SAFETY: as above.
    unsafe { crate::scripts::tick(image) };
    // Other players are drawn from `session.take_snapshot()` once guests are in.
}

/// End the game's story and keep it ended; tell the session when it is.
fn free_roam(image: &Image, verified: Verified, owner: u32, session: &Session) {
    let Ok(mut state) = FREE_ROAM.lock() else {
        return;
    };
    if state.failed {
        return;
    }
    // SAFETY: called from `Owner::tick`, inside the owner's scope on the game's main thread.
    match unsafe { story::tick(image, verified, owner, &mut state.isolation, Instant::now()) } {
        Ok(pass) => {
            if pass.ended > 0 {
                tracing::debug!("free roam: ended {} game script threads", pass.ended);
            }
            if pass.isolated != state.isolated {
                state.isolated = pass.isolated;
                if pass.isolated {
                    tracing::info!("free roam: the game's story is ended");
                } else {
                    tracing::info!("free roam: a game script came back; ending it");
                }
                session.free_roam(pass.isolated);
            }
        }
        Err(error) => {
            tracing::error!("free roam is not possible: {error}");
            state.failed = true;
            session.free_roam_failed(
                "This game build cannot leave the story for free roam, so it cannot play online."
                    .into(),
            );
        }
    }
}

/// The running session, if the game got far enough to start one.
pub fn session() -> Option<&'static Session> {
    SESSION.get()
}
