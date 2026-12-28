// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources ask of a player's loading screen and camera, and what the host takes of it.

use std::time::Instant;

use romevi_session::sky::{Camera, Over, Told, Wish};

use super::{Awaits, Body, Hold, Out, Refused, Skies, Sky, Support, Wait};

/// Whether another than `owner` holds `hold`.
fn held_by_other<T>(hold: Option<&Hold<T>>, owner: &str) -> bool {
    hold.is_some_and(|hold| hold.owner != owner)
}

impl Skies {
    /// Player `id` joined, or their game connected anew: nothing is held of them, and their game has not
    /// said yet what it knows.
    pub(crate) fn joined(&mut self, id: u64, now: Instant) {
        self.left(id);
        let sky = Sky {
            since: now,
            support: Support::Asked,
            serial: 0,
            changed: false,
            screen: None,
            text: None,
            camera: None,
            told: None,
            waits: Vec::new(),
            above: false,
        };
        self.players.insert(id, sky);
    }

    /// Player `id` left: what waited for their game ends as gone.
    pub(crate) fn left(&mut self, id: u64) {
        let Some(sky) = self.players.remove(&id) else {
            return;
        };
        for wait in sky.waits {
            self.out.settled.push((wait.token, Some(Refused::Gone)));
        }
        self.out.wishes.retain(|(player, _)| *player != id);
        if sky.above {
            self.out.bodies.push((id, Body::Back));
        }
    }

    /// `player.LoadingScreen:Show`: up and kept up for `owner` until `until`, with `text` when it gives one.
    pub(crate) fn show(
        &mut self,
        (id, owner): (u64, &str),
        text: Option<String>,
        until: Instant,
    ) -> Result<u32, Refused> {
        if let Some(text) = text {
            self.free_text(id, owner)?.text = Some((owner.to_owned(), text));
        }
        self.screen((id, owner), true, until)
    }

    /// `player.LoadingScreen:Hide`: gone for `owner`, whatever the game's own course says.
    pub(crate) fn hide(&mut self, id: u64, owner: &str, until: Instant) -> Result<u32, Refused> {
        self.screen((id, owner), false, until)
    }

    fn screen(
        &mut self,
        (id, owner): (u64, &str),
        shows: bool,
        until: Instant,
    ) -> Result<u32, Refused> {
        let sky = self.known(id)?;
        if held_by_other(sky.screen.as_ref(), owner) {
            return Err(Refused::NotYours);
        }
        sky.screen = Some(Hold {
            owner: owner.to_owned(),
            until,
            wish: shows,
        });
        Ok(self.awaited(id, Awaits::Screen(shows)))
    }

    /// `player.LoadingScreen:SetText`: the line over it, or the framework's own again.
    pub(crate) fn set_text(
        &mut self,
        id: u64,
        owner: &str,
        text: Option<String>,
    ) -> Result<(), Refused> {
        let sky = self.free_text(id, owner)?;
        let gone = sky.told.is_some_and(|told| !told.screen);
        if gone && !sky.screen.as_ref().is_some_and(|hold| hold.wish) {
            return Err(Refused::NotShown);
        }
        sky.text = text.map(|text| (owner.to_owned(), text));
        sky.changed();
        Ok(())
    }

    /// Player `id`'s, when neither their loading screen nor its line is another resource's.
    fn free_text(&mut self, id: u64, owner: &str) -> Result<&mut Sky, Refused> {
        let sky = self.known(id)?;
        let others = sky.text.as_ref().is_some_and(|(whose, _)| whose != owner);
        if others || held_by_other(sky.screen.as_ref(), owner) {
            return Err(Refused::NotYours);
        }
        Ok(sky)
    }

    /// `player.LoadingScreen:Release`: the screen and its line go the game's own course again.
    pub(crate) fn release_screen(&mut self, id: u64, owner: &str) -> Result<(), Refused> {
        self.free_text(id, owner)?;
        self.let_screen_go(id, Refused::Replaced);
        Ok(())
    }

    /// `player.SkyCamera:Rise`: up, from where the player sees now, to stand as `over` says.
    pub(crate) fn rise(
        &mut self,
        (id, owner): (u64, &str),
        over: Over,
        until: Instant,
    ) -> Result<u32, Refused> {
        let sky = self.with_camera(id, owner)?;
        let hold = Hold {
            owner: owner.to_owned(),
            until,
            wish: Camera::Up(over.bounded()),
        };
        sky.camera = Some(hold);
        sky.above = true;
        self.out.bodies.push((id, Body::Above(over.at)));
        Ok(self.awaited(id, Awaits::CameraUp))
    }

    /// `player.SkyCamera:MoveTo`: on to another place while it is up. How it stands stays as it was where
    /// `change` leaves it.
    pub(crate) fn move_to(
        &mut self,
        (id, owner): (u64, &str),
        change: impl FnOnce(Over) -> Over,
    ) -> Result<u32, Refused> {
        let sky = self.with_camera(id, owner)?;
        let Some(hold) = sky.camera.as_mut() else {
            return Err(Refused::NotUp);
        };
        let Camera::Up(over) = hold.wish else {
            return Err(Refused::NotUp);
        };
        let over = change(over).bounded();
        hold.wish = Camera::Up(over);
        self.out.bodies.push((id, Body::Above(over.at)));
        Ok(self.awaited(id, Awaits::CameraUp))
    }

    /// `player.SkyCamera:Land`: down onto the player, who is in the world (`spawned`), once they stand near `at`.
    pub(crate) fn land(
        &mut self,
        (id, owner): (u64, &str),
        (at, ms): (Option<[f32; 3]>, u32),
        (spawned, now): (bool, Instant),
    ) -> Result<u32, Refused> {
        let sky = self.with_camera(id, owner)?;
        if sky.camera.is_none() {
            return Err(Refused::NotUp);
        }
        if !spawned {
            return Err(Refused::NotSpawned);
        }
        self.lower(id, (at, ms), now);
        Ok(self.awaited(id, Awaits::CameraDown))
    }

    /// `player.SkyCamera:Release`: the camera goes the game's own course: down onto a player in the world, else
    /// it waits above for their spawn.
    pub(crate) fn release_camera(
        &mut self,
        id: u64,
        owner: &str,
        (spawned, now): (bool, Instant),
    ) -> Result<(), Refused> {
        let sky = self.known(id)?;
        if held_by_other(sky.camera.as_ref(), owner) {
            return Err(Refused::NotYours);
        }
        self.let_camera_go(id, Refused::Replaced, (spawned, now));
        Ok(())
    }

    /// Where player `id`'s game said both are; none before it did, and for an older game.
    pub(crate) fn told(&self, id: u64) -> Option<Told> {
        self.players.get(&id)?.told
    }

    /// Whether player `id`'s game knows this, and whether it can hold a camera; none before its answer.
    pub(crate) fn support(&self, id: u64) -> Option<(bool, bool)> {
        match self.players.get(&id)?.support {
            Support::Asked => None,
            Support::Known { camera } => Some((true, camera)),
            Support::None => Some((false, false)),
        }
    }

    /// What there is to carry out since the last call.
    pub(crate) fn take(&mut self) -> Out {
        for (id, sky) in &mut self.players {
            if sky.changed && matches!(sky.support, Support::Known { .. }) {
                sky.changed = false;
                self.out.wishes.push((*id, sky.wish()));
            }
        }
        std::mem::take(&mut self.out)
    }

    /// Player `id`'s, when their game may know this.
    fn known(&mut self, id: u64) -> Result<&mut Sky, Refused> {
        let sky = self.players.get_mut(&id).ok_or(Refused::Gone)?;
        match sky.support {
            Support::None => Err(Refused::Unsupported),
            Support::Asked | Support::Known { .. } => Ok(sky),
        }
    }

    /// Player `id`'s, when their game may hold a camera and no other resource has it.
    fn with_camera(&mut self, id: u64, owner: &str) -> Result<&mut Sky, Refused> {
        let sky = self.known(id)?;
        if sky.support == (Support::Known { camera: false }) {
            return Err(Refused::Unsupported);
        }
        if held_by_other(sky.camera.as_ref(), owner) {
            return Err(Refused::NotYours);
        }
        Ok(sky)
    }

    /// A new promise for player `id`'s changed wish, in place of the older ones of the same part.
    fn awaited(&mut self, id: u64, awaits: Awaits) -> u32 {
        self.end_waits(id, awaits.is_screen(), Refused::Replaced);
        self.last_token = self.last_token.wrapping_add(1);
        let token = self.last_token;
        if let Some(sky) = self.players.get_mut(&id) {
            sky.changed();
            let serial = sky.serial;
            sky.waits.push(Wait {
                token,
                awaits,
                serial,
            });
        }
        token
    }
}

impl Sky {
    /// The wish is another from now.
    pub(super) fn changed(&mut self) {
        self.serial = self.serial.wrapping_add(1);
        self.changed = true;
    }

    fn wish(&self) -> Wish {
        Wish {
            serial: self.serial,
            screen: self.screen.as_ref().map(|hold| hold.wish),
            text: self.text.as_ref().map(|(_, text)| text.clone()),
            camera: self.camera.as_ref().map_or(Camera::Auto, |hold| hold.wish),
        }
        .bounded()
    }
}
