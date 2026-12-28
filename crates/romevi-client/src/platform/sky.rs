// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server wishes of the loading screen and of the camera over the sky for its resources
//! ([`romevi_session::sky`]), between the session thread, which receives and tells, and the game's frame,
//! which carries it out (`crate::world::sky`).
//!
//! Only a server that names [`ANNOUNCED`] among the features' systems is told that this game knows it, and
//! only then where both are.

use std::sync::{Mutex, MutexGuard, PoisonError};

use romevi_session::packet::ToServer;
use romevi_session::sky::{ANNOUNCED, Told, Wish};

struct Mail {
    /// The last wish, and whether the frame has not taken it yet.
    wish: Option<Wish>,
    fresh: bool,
    /// The session ended since the frame last asked.
    ended: bool,
    /// Whether this game can hold a camera, once it is known.
    camera: Option<bool>,
    /// The server was told that this game knows this.
    answered: bool,
    /// Where both are, and what of it the server was told.
    now: Option<Told>,
    said: Option<Told>,
}

static MAIL: Mutex<Mail> = Mutex::new(Mail {
    wish: None,
    fresh: false,
    ended: false,
    camera: None,
    answered: false,
    now: None,
    said: None,
});

fn mail() -> MutexGuard<'static, Mail> {
    MAIL.lock().unwrap_or_else(PoisonError::into_inner)
}

/// From the session thread: the server's wish, whole.
pub(crate) fn wished(wish: Wish) {
    let mut mail = mail();
    (mail.wish, mail.fresh) = (Some(wish.bounded()), true);
}

/// The session ended: its wish is void, and the next server hears all of it again.
pub(crate) fn clear() {
    let mut mail = mail();
    let camera = mail.camera;
    *mail = Mail {
        wish: None,
        fresh: false,
        ended: true,
        camera,
        answered: false,
        now: None,
        said: None,
    };
}

/// Whether anything of a session is still here: its wish, or that it was told of this game.
pub(crate) fn holds() -> bool {
    let mail = mail();
    mail.wish.is_some() || mail.answered || mail.said.is_some()
}

/// What came since the last frame.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Taken {
    /// The session of what was wished before is over.
    pub(crate) ended: bool,
    pub(crate) wish: Option<Wish>,
}

pub(crate) fn take() -> Taken {
    let mut mail = mail();
    let ended = std::mem::take(&mut mail.ended);
    let fresh = std::mem::take(&mut mail.fresh);
    Taken {
        ended,
        wish: mail.wish.clone().filter(|_| fresh),
    }
}

/// Whether this game can hold a camera of its own (`known` once a frame).
pub(crate) fn camera_known(known: bool) {
    mail().camera = Some(known);
}

/// Where the loading screen and the camera are now.
pub(crate) fn is_now(told: Told) {
    mail().now = Some(told);
}

/// A resource ended the loading screen: it does not wait for the player's spawn.
pub(crate) fn ends_the_screen() -> bool {
    let mail = mail();
    mail.wish.as_ref().and_then(|wish| wish.screen) == Some(false)
}

/// A resource's line over the loading screen, while that hides the framework's UI.
pub(crate) fn line() -> Option<String> {
    if !super::join::hides_ui() {
        return None;
    }
    mail().wish.as_ref()?.text.clone()
}

/// What the server is told, from the session thread.
pub(crate) fn requests() -> Vec<ToServer> {
    let announced = super::features::current().is_some_and(|features| features.system(ANNOUNCED));
    told(&mut mail(), announced)
}

fn told(mail: &mut Mail, announced: bool) -> Vec<ToServer> {
    let mut out = Vec::new();
    let (true, Some(camera)) = (announced, mail.camera) else {
        return out;
    };
    if !mail.answered {
        mail.answered = true;
        out.push(ToServer::SkySupport { camera });
    }
    if let Some(now) = mail.now.filter(|now| mail.said != Some(*now)) {
        mail.said = Some(now);
        out.push(ToServer::SkyTold(now));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::sky::Stage;

    fn empty() -> Mail {
        Mail {
            wish: None,
            fresh: false,
            ended: false,
            camera: Some(true),
            answered: false,
            now: None,
            said: None,
        }
    }

    #[test]
    fn only_a_server_that_names_it_is_told_and_each_thing_once() {
        let mut mail = empty();
        let now = Told {
            serial: 1,
            screen: true,
            camera: Stage::Up,
        };
        mail.now = Some(now);
        assert_eq!(told(&mut mail, false), []);
        assert_eq!(
            told(&mut mail, true),
            [
                ToServer::SkySupport { camera: true },
                ToServer::SkyTold(now)
            ]
        );
        assert_eq!(told(&mut mail, true), []);
        let later = Told {
            screen: false,
            ..now
        };
        mail.now = Some(later);
        assert_eq!(told(&mut mail, true), [ToServer::SkyTold(later)]);
    }
}
