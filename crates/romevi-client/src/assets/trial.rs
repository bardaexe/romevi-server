// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A development trial of the way back (never on for players: `ROMEVI_WORLD_PROBE=assets`). Each
//! file listed in `replace` goes through the whole round once, and the log says when: the game
//! loads its own, lets it go, takes the server's file, loads that, lets it go, takes its own back
//! and loads that.

use super::place::Placed;
use romevi_game::image::Image;
use romevi_game::stream::{Back, Offer, Outcome, Routes};
use std::time::{Duration, Instant};

/// How often the files are looked at.
const LOOK_EVERY: Duration = Duration::from_millis(50);

/// What a file waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// The game loads its own.
    Own,
    /// The game lets its own go; the server's file is given then.
    OwnLetGo,
    /// The game loads the server's file.
    Given,
    /// The game lets the server's file go; its own is put back then.
    GivenLetGo,
    /// The game loads its own again.
    Back,
    /// The round is over, or stopped.
    Over,
}

/// What a stage asks for when it is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Wait,
    Give,
    TakeBack,
    Next,
}

impl Stage {
    /// What to do, now that the asset is loaded or not.
    fn act(self, loaded: bool) -> Act {
        match (self, loaded) {
            (Stage::OwnLetGo, false) => Act::Give,
            (Stage::GivenLetGo, false) => Act::TakeBack,
            (Stage::Own | Stage::Given | Stage::Back, true) => Act::Next,
            _ => Act::Wait,
        }
    }

    fn next(self) -> Self {
        match self {
            Stage::Own => Stage::OwnLetGo,
            Stage::OwnLetGo => Stage::Given,
            Stage::Given => Stage::GivenLetGo,
            Stage::GivenLetGo => Stage::Back,
            Stage::Back | Stage::Over => Stage::Over,
        }
    }

    /// What was reached when the stage ended, for the log.
    fn reached(self) -> &'static str {
        match self {
            Stage::Own => "the game loaded its own",
            Stage::OwnLetGo => "the game let its own go and has the server's file",
            Stage::Given => "the game loaded the server's file",
            Stage::GivenLetGo => "the game let the server's file go and has its own back",
            Stage::Back => "the game loaded its own again: the round is complete",
            Stage::Over => "over",
        }
    }
}

/// The files on their round.
#[derive(Debug, Default)]
pub struct Trial {
    files: Vec<(Placed, Stage, Instant)>,
    looked: Option<Instant>,
}

impl Trial {
    /// A file starts its round, unless it is on it.
    pub fn start(&mut self, placed: Placed, now: Instant) {
        if self.files.iter().any(|(one, ..)| one.key == placed.key) {
            return;
        }
        tracing::info!("assets trial: {}: waiting for the game's own", placed.key);
        self.files.push((placed, Stage::Own, now));
    }

    /// One look at every file: what happened since is logged and answered.
    ///
    /// # Safety
    /// On the framework's script thread, inside its scope (the features' tick).
    pub unsafe fn tick(&mut self, image: &Image, routes: &mut Routes, now: Instant) {
        let on_the_way = self.files.iter().any(|(_, stage, _)| *stage != Stage::Over);
        if !on_the_way || self.looked.is_some_and(|at| now - at < LOOK_EVERY) {
            return;
        }
        self.looked = Some(now);
        for (placed, stage, since) in &mut self.files {
            if *stage == Stage::Over {
                continue;
            }
            // SAFETY: the caller's promise.
            let done = unsafe { step(image, routes, placed, *stage) };
            let waited = (now - *since).as_millis();
            match done {
                Ok(false) => {}
                Ok(true) => {
                    tracing::info!(
                        "assets trial: {}: {} after {waited} ms",
                        placed.key,
                        stage.reached()
                    );
                    (*stage, *since) = (stage.next(), now);
                }
                Err(why) => {
                    tracing::warn!("assets trial: {}: stopped: {why}", placed.key);
                    *stage = Stage::Over;
                }
            }
        }
    }
}

/// One stage of one file: whether it ended.
///
/// # Safety
/// As [`Trial::tick`].
unsafe fn step(
    image: &Image,
    routes: &mut Routes,
    placed: &Placed,
    stage: Stage,
) -> Result<bool, &'static str> {
    // SAFETY: the caller's promise.
    let loaded =
        unsafe { romevi_game::stream::on_game(image, |game| routes.loaded(game, &placed.path))? }
            .ok_or("the game has no asset of that name")?;
    match stage.act(loaded) {
        Act::Wait => Ok(false),
        Act::Next => Ok(true),
        Act::Give => {
            let offer = Offer {
                key: &placed.key,
                hash: &placed.hash,
                path: &placed.path,
                replace: placed.replace,
                archetypes: false,
            };
            // SAFETY: the caller's promise.
            let outcomes = unsafe { romevi_game::stream::give(image, routes, &[offer]) };
            match outcomes.first() {
                Some(Outcome::Replaced) => Ok(true),
                // Loaded again meanwhile.
                Some(Outcome::Restart) | None => Ok(false),
                Some(other) => Err(other.words()),
            }
        }
        Act::TakeBack => {
            // SAFETY: the caller's promise.
            match unsafe {
                romevi_game::stream::on_game(image, |game| routes.take_back(game, &placed.key))?
            } {
                Back::Own => Ok(true),
                Back::Loaded => Ok(false),
                Back::Nothing => Err("nothing of the game's own was kept"),
                Back::Refused(why) => Err(why),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_round_goes_there_and_back_and_never_touches_a_loaded_asset() {
        let mut stage = Stage::Own;
        let mut acts = Vec::new();
        // Loaded, let go, loaded, let go, loaded.
        for loaded in [true, false, true, false, true] {
            assert_eq!(stage.act(!loaded), Act::Wait, "{stage:?}");
            let act = stage.act(loaded);
            assert!(!loaded || act == Act::Next, "{stage:?}");
            acts.push(act);
            stage = stage.next();
        }
        assert_eq!(
            acts,
            [Act::Next, Act::Give, Act::Next, Act::TakeBack, Act::Next]
        );
        assert_eq!(stage, Stage::Over);
        assert_eq!(stage.act(true), Act::Wait);
    }
}
