// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How the holds go on and end: the game's words, a spawn, a resource that stopped, and time.

use std::time::Instant;

use romevi_session::sky::{Camera, Stage, Told};

use super::{
    ANSWER_WITHIN, Awaits, Body, DOWN_MS, DOWN_WITHIN, Heard, Hold, Refused, Skies, Support,
};

impl Skies {
    /// Player `id`'s game knows this; `camera`: it can hold a camera too. Once a session.
    pub(crate) fn supported(&mut self, id: u64, camera: bool) {
        let Some(sky) = self.players.get_mut(&id) else {
            return;
        };
        if sky.support != Support::Asked {
            return;
        }
        sky.support = Support::Known { camera };
        if !camera && sky.camera.is_some() {
            self.drop_camera(id, Refused::Unsupported);
        }
    }

    /// Player `id`'s game said where both are.
    pub(crate) fn heard(&mut self, id: u64, told: Told) {
        let Some(sky) = self.players.get_mut(&id) else {
            return;
        };
        if !matches!(sky.support, Support::Known { .. }) {
            return;
        }
        let before = sky.told.replace(told);
        // Of the wish it holds now: an older word says nothing of it.
        let current = told.serial == sky.serial;
        let screen_over = current && !told.screen && sky.screen.as_ref().is_some_and(|h| !h.wish);
        if screen_over {
            sky.screen = None;
        }
        let hidden = !told.screen && before.is_some_and(|before| before.screen);
        if hidden && !sky.screen.as_ref().is_some_and(|hold| hold.wish) {
            sky.text = None;
        }
        let down = told.camera == Stage::Down;
        let landed = current && down;
        if landed && sky.above {
            sky.above = false;
            self.out.bodies.push((id, Body::Back));
        }
        // A game that takes a wish up says so at once: down again is that it gave the camera up.
        let camera_over = landed && sky.camera.take().is_some();
        self.answered(id, told);
        if camera_over {
            self.end_waits(id, false, Refused::Timeout);
        }
        self.tell(id, before, told);
        if (screen_over || camera_over)
            && let Some(sky) = self.players.get_mut(&id)
        {
            sky.changed();
        }
    }

    /// The promises of player `id` that `told` answers.
    fn answered(&mut self, id: u64, told: Told) {
        let Some(sky) = self.players.get_mut(&id) else {
            return;
        };
        let settled = &mut self.out.settled;
        sky.waits.retain(|wait| {
            let there = match wait.awaits {
                Awaits::Screen(shows) => told.screen == shows,
                Awaits::CameraUp => told.camera == Stage::Up,
                Awaits::CameraDown => told.camera == Stage::Down,
            };
            let done = there && told.serial >= wait.serial;
            if done {
                settled.push((wait.token, None));
            }
            !done
        });
    }

    /// What the hooks hear of the change from `before` to `told`.
    fn tell(&mut self, id: u64, before: Option<Told>, told: Told) {
        let heard = &mut self.out.heard;
        let shown = before.is_some_and(|before| before.screen);
        match (shown, told.screen) {
            (false, true) => heard.push((id, Heard::Shown)),
            (true, false) => heard.push((id, Heard::Hidden)),
            _ => {}
        }
        let stage = before.unwrap_or_default().camera;
        match told.camera {
            Stage::Up if stage != Stage::Up => heard.push((id, Heard::Up)),
            Stage::Down if stage != Stage::Down => heard.push((id, Heard::Landed)),
            _ => {}
        }
    }

    /// Player `id`'s game confirmed a spawn: a camera a resource holds over them comes down there.
    pub(crate) fn spawned(&mut self, id: u64, now: Instant) {
        let up = |hold: &Hold<Camera>| matches!(hold.wish, Camera::Up(_));
        let Some(sky) = self.players.get_mut(&id) else {
            return;
        };
        if sky.camera.as_ref().is_some_and(up) {
            self.lower(id, (None, DOWN_MS), now);
            self.end_waits(id, false, Refused::Replaced);
        }
    }

    /// Resource `owner` stopped: what it held goes the games' own course.
    pub(crate) fn stopped(&mut self, owner: &str, spawned: impl Fn(u64) -> bool, now: Instant) {
        let ids: Vec<u64> = self.players.keys().copied().collect();
        for id in ids {
            let Some(sky) = self.players.get_mut(&id) else {
                continue;
            };
            let screen = sky.screen.as_ref().is_some_and(|hold| hold.owner == owner);
            let text = sky.text.as_ref().is_some_and(|(whose, _)| whose == owner);
            let camera = sky.camera.as_ref().is_some_and(|hold| hold.owner == owner);
            if screen {
                self.let_screen_go(id, Refused::Gone);
            } else if text {
                sky.text = None;
                sky.changed();
            }
            if camera {
                self.let_camera_go(id, Refused::Gone, (spawned(id), now));
            }
            if screen || camera {
                self.say(
                    id,
                    format!("{owner} stopped while it held {}", parts(screen, camera)),
                );
            }
        }
    }

    /// What is over at `now`: games that never answered, holds and ways down that took too long.
    pub(crate) fn maintain(&mut self, spawned: impl Fn(u64) -> bool, now: Instant) {
        let ids: Vec<u64> = self.players.keys().copied().collect();
        for id in ids {
            let Some(sky) = self.players.get_mut(&id) else {
                continue;
            };
            if sky.support == Support::Asked && now.duration_since(sky.since) >= ANSWER_WITHIN {
                sky.support = Support::None;
                let asked = sky.screen.is_some() || sky.camera.is_some() || sky.text.is_some();
                self.let_screen_go(id, Refused::Unsupported);
                self.drop_camera(id, Refused::Unsupported);
                if asked {
                    self.say(
                        id,
                        "not supported by this game; their join goes on".to_owned(),
                    );
                }
                continue;
            }
            let over = |until: Instant| now >= until;
            let screen = sky.screen.as_ref().filter(|hold| over(hold.until));
            if let Some(owner) = screen.map(|hold| hold.owner.clone()) {
                self.let_screen_go(id, Refused::Limit);
                self.say(id, format!("{owner} held {} too long", parts(true, false)));
            }
            self.camera_over(id, spawned(id), now);
        }
    }

    /// Player `id`'s camera when its time is over at `now`.
    fn camera_over(&mut self, id: u64, spawned: bool, now: Instant) {
        let Some(hold) = self.players.get(&id).and_then(|sky| sky.camera.as_ref()) else {
            return;
        };
        if now < hold.until {
            return;
        }
        let owner = hold.owner.clone();
        if matches!(hold.wish, Camera::Down { .. }) {
            self.drop_camera(id, Refused::Timeout);
            self.say(id, "their camera did not come down in time".to_owned());
        } else {
            self.let_camera_go(id, Refused::Limit, (spawned, now));
            self.say(id, format!("{owner} held {} too long", parts(false, true)));
        }
    }

    /// Nobody holds player `id`'s loading screen or its line any more; its promises end with `why`.
    pub(super) fn let_screen_go(&mut self, id: u64, why: Refused) {
        self.end_waits(id, true, why);
        if let Some(sky) = self.players.get_mut(&id) {
            let held = sky.screen.take().is_some();
            if sky.text.take().is_some() || held {
                sky.changed();
            }
        }
    }

    /// Nobody holds player `id`'s camera any more: down onto a player in the world, else it waits above for
    /// their spawn.
    pub(super) fn let_camera_go(&mut self, id: u64, why: Refused, (spawned, now): (bool, Instant)) {
        let Some(hold) = self.players.get(&id).and_then(|sky| sky.camera.as_ref()) else {
            return;
        };
        if matches!(hold.wish, Camera::Down { .. }) {
            // On its way already: the game ends it.
            return;
        }
        if spawned {
            self.end_waits(id, false, why);
            self.lower(id, (None, DOWN_MS), now);
        } else {
            self.drop_camera(id, why);
        }
    }

    /// Player `id`'s camera is sent down to `at` in `ms`; its hold lasts until the game says it is there.
    pub(super) fn lower(&mut self, id: u64, (at, ms): (Option<[f32; 3]>, u32), now: Instant) {
        let Some(sky) = self.players.get_mut(&id) else {
            return;
        };
        if let Some(hold) = sky.camera.as_mut() {
            hold.wish = Camera::Down { at, ms };
            hold.until = now + DOWN_WITHIN;
            sky.changed();
            self.out.bodies.push((id, Body::Above(None)));
        }
    }

    /// The camera is the game's own again at once, and the body back in the world.
    fn drop_camera(&mut self, id: u64, why: Refused) {
        self.end_waits(id, false, why);
        let Some(sky) = self.players.get_mut(&id) else {
            return;
        };
        if sky.camera.take().is_some() {
            sky.changed();
        }
        if std::mem::take(&mut sky.above) {
            self.out.bodies.push((id, Body::Back));
        }
    }

    /// Player `id`'s promises of the loading screen (`screen`) or of the camera end with `why`.
    pub(super) fn end_waits(&mut self, id: u64, screen: bool, why: Refused) {
        let Some(sky) = self.players.get_mut(&id) else {
            return;
        };
        let settled = &mut self.out.settled;
        sky.waits.retain(|wait| {
            let ends = wait.awaits.is_screen() == screen;
            if ends {
                settled.push((wait.token, Some(why)));
            }
            !ends
        });
    }

    fn say(&mut self, id: u64, line: String) {
        self.out.lines.push((id, line));
    }
}

/// The held parts, for the console.
fn parts(screen: bool, camera: bool) -> &'static str {
    match (screen, camera) {
        (true, true) => "the loading screen and the camera over the sky",
        (true, false) => "the loading screen",
        _ => "the camera over the sky",
    }
}
