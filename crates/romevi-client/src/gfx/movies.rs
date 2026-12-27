// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game movies of this game: the files the resources sent, the movies made from them, what
//! was last asked of each (so a movie made again after the game rebuilt its UI looks the same),
//! and the late release of the ones deleted. The game's player is behind [`Player`], so all of it
//! runs without the game.

use std::collections::BTreeMap;
use std::sync::Arc;

use romevi_session::gfx::{calls, limits};
use serde_json::Value;

/// Frames after a movie left the draw list before it is released (the game's three command buffers,
/// and one more).
pub(super) const RELEASE_AFTER: u32 = 4;

/// The game's player, as the movies use it.
pub(crate) trait Player {
    type Movie;
    /// A movie made from `bytes` at `place`, shown.
    fn make(
        &mut self,
        file: &str,
        bytes: &Arc<[u8]>,
        place: &calls::Place,
    ) -> Result<Self::Movie, String>;
    fn place(&mut self, movie: &mut Self::Movie, place: &calls::Place) -> Result<(), String>;
    fn show(&mut self, movie: &mut Self::Movie, shown: bool) -> Result<(), String>;
    fn set(&mut self, movie: &mut Self::Movie, path: &str, value: &Value) -> Result<(), String>;
    fn get(&mut self, movie: &mut Self::Movie, path: &str) -> Result<Value, String>;
    fn call(
        &mut self,
        movie: &mut Self::Movie,
        path: &str,
        args: &[Value],
    ) -> Result<Value, String>;
    /// One frame of `seconds`.
    fn advance(&mut self, movie: &mut Self::Movie, seconds: f32) -> Result<(), String>;
    /// Off the screen for good: the render thread is asked to let go of it. It hears that when it
    /// next comes to draw the movie, so the movie stays in the draw list until then.
    fn shut_down(&mut self, movie: &mut Self::Movie);
    /// Whether the render thread has let go of a movie shut down.
    fn is_shut_down(&mut self, movie: &mut Self::Movie) -> bool;
    /// Out of the draw list (its last draws may still be under way).
    fn unlist(&mut self, movie: &mut Self::Movie);
    fn release(&mut self, movie: Self::Movie);
    /// Once a frame, after every movie advanced.
    fn frame(&mut self) {}
    /// The game's UI size: a new one means the game rebuilt its UI.
    fn screen(&self) -> [u32; 2];
}

/// One movie of a resource, and what was last asked of it.
struct Live<M> {
    resource: String,
    file: String,
    movie: M,
    place: calls::Place,
    shown: bool,
    /// Every path set, with its last value, in the order first set.
    sets: Vec<(String, Value)>,
    /// Calls this frame.
    calls: usize,
}

/// A movie shut down, waiting for its release.
struct Leaving<M> {
    movie: M,
    /// Frames since it left the draw list; none while the render thread still has it.
    unlisted: Option<u32>,
}

pub(crate) struct Movies<P: Player> {
    pub(super) player: P,
    /// The movie files each resource sent, checked.
    files: BTreeMap<String, BTreeMap<String, Arc<[u8]>>>,
    live: BTreeMap<u32, Live<P::Movie>>,
    leaving: Vec<Leaving<P::Movie>>,
    screen: [u32; 2],
}

impl<P: Player> Movies<P> {
    pub(crate) fn new(player: P) -> Self {
        let screen = player.screen();
        Self {
            player,
            files: BTreeMap::new(),
            live: BTreeMap::new(),
            leaving: Vec::new(),
            screen,
        }
    }

    /// `resource`'s movie files now, none when it has none (a new version of its files replaces the last).
    pub(crate) fn files(&mut self, resource: &str, files: BTreeMap<String, Arc<[u8]>>) {
        self.files.insert(resource.to_owned(), files);
    }

    /// Make movie `id` of `resource` from its `file`; false, with nothing made, while the
    /// resource's files have not come: a function run for everyone starts at the join, before them.
    pub(crate) fn create(
        &mut self,
        resource: &str,
        id: u32,
        file: &str,
        place: calls::Place,
    ) -> Result<bool, String> {
        if self.live.contains_key(&id) {
            return Err("that movie number is taken".into());
        }
        if self.live.len() >= limits::PER_GAME {
            return Err(format!(
                "a game shows at most {} game movies",
                limits::PER_GAME
            ));
        }
        let Some(files) = self.files.get(resource) else {
            return Ok(false);
        };
        let bytes = files
            .get(file)
            .ok_or_else(|| format!("the resource has no game movie {file} (in `gfx_movies`)"))?
            .clone();
        let movie = self.player.make(file, &bytes, &place)?;
        self.live.insert(
            id,
            Live {
                resource: resource.to_owned(),
                file: file.to_owned(),
                movie,
                place,
                shown: true,
                sets: Vec::new(),
                calls: 0,
            },
        );
        Ok(true)
    }

    pub(crate) fn place(
        &mut self,
        resource: &str,
        id: u32,
        place: calls::Place,
    ) -> Result<(), String> {
        let live = owned(&mut self.live, resource, id)?;
        live.place = place;
        self.player.place(&mut live.movie, &place)
    }

    pub(crate) fn show(&mut self, resource: &str, id: u32, shown: bool) -> Result<(), String> {
        let live = owned(&mut self.live, resource, id)?;
        live.shown = shown;
        self.player.show(&mut live.movie, shown)
    }

    pub(crate) fn set(
        &mut self,
        resource: &str,
        id: u32,
        path: &str,
        value: Value,
    ) -> Result<(), String> {
        let live = owned(&mut self.live, resource, id)?;
        self.player.set(&mut live.movie, path, &value)?;
        match live.sets.iter_mut().find(|(set, _)| set == path) {
            Some((_, last)) => *last = value,
            None => live.sets.push((path.to_owned(), value)),
        }
        Ok(())
    }

    pub(crate) fn get(&mut self, resource: &str, id: u32, path: &str) -> Result<Value, String> {
        let live = owned(&mut self.live, resource, id)?;
        self.player.get(&mut live.movie, path)
    }

    pub(crate) fn call(
        &mut self,
        resource: &str,
        id: u32,
        path: &str,
        args: &[Value],
    ) -> Result<Value, String> {
        let live = owned(&mut self.live, resource, id)?;
        self.player.call(&mut live.movie, path, args)
    }

    /// Delete movie `id` of `resource`: off the screen now, released frames later.
    pub(crate) fn delete(&mut self, resource: &str, id: u32) -> bool {
        if !self
            .live
            .get(&id)
            .is_some_and(|live| live.resource == resource)
        {
            return false;
        }
        if let Some(mut live) = self.live.remove(&id) {
            self.player.shut_down(&mut live.movie);
            self.leaving.push(Leaving {
                movie: live.movie,
                unlisted: None,
            });
        }
        true
    }

    /// Every movie of `resource` goes (it stopped).
    pub(crate) fn forget(&mut self, resource: &str) {
        let ids: Vec<u32> = self
            .live
            .iter()
            .filter(|(_, live)| live.resource == resource)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.delete(resource, id);
        }
        self.files.remove(resource);
    }

    /// The resources with movie files or movies here.
    pub(crate) fn resources(&self) -> Vec<String> {
        let mut resources: Vec<String> = self.files.keys().cloned().collect();
        resources.extend(self.live.values().map(|live| live.resource.clone()));
        resources.sort();
        resources.dedup();
        resources
    }

    /// One frame: the movies made again if the game rebuilt its UI, every movie advanced, the
    /// deleted ones released once the render thread let go of them. What went wrong, for the log.
    pub(crate) fn tick(&mut self, seconds: f32) -> Vec<String> {
        let mut problems = Vec::new();
        let screen = self.player.screen();
        if screen != self.screen {
            self.screen = screen;
            problems.extend(self.rebuild());
        }
        for (id, live) in &mut self.live {
            live.calls = 0;
            if let Err(why) = self.player.advance(&mut live.movie, seconds) {
                problems.push(format!("game movie {id} ({}): {why}", live.file));
            }
        }
        self.player.frame();
        self.release_leaving();
        problems
    }

    /// Every movie made again from its file, and what was last asked of it asked again.
    fn rebuild(&mut self) -> Vec<String> {
        let mut problems = Vec::new();
        let ids: Vec<u32> = self.live.keys().copied().collect();
        for id in ids {
            let Some(mut live) = self.live.remove(&id) else {
                continue;
            };
            self.player.shut_down(&mut live.movie);
            let old = std::mem::take(&mut live.sets);
            let bytes = self
                .files
                .get(&live.resource)
                .and_then(|files| files.get(&live.file))
                .cloned();
            let made = bytes
                .ok_or_else(|| "its file is gone".to_owned())
                .and_then(|bytes| self.player.make(&live.file, &bytes, &live.place));
            let Ok(movie) = made.map_err(|why| problems.push(format!("game movie {id}: {why}")))
            else {
                self.leaving.push(Leaving {
                    movie: live.movie,
                    unlisted: None,
                });
                continue;
            };
            let before = std::mem::replace(&mut live.movie, movie);
            self.leaving.push(Leaving {
                movie: before,
                unlisted: None,
            });
            let replayed = self.player.show(&mut live.movie, live.shown);
            let replayed = old.iter().fold(replayed, |done, (path, value)| {
                done.and_then(|()| self.player.set(&mut live.movie, path, value))
            });
            if let Err(why) = replayed {
                problems.push(format!("game movie {id}: {why}"));
            }
            live.sets = old;
            self.live.insert(id, live);
        }
        problems
    }

    fn release_leaving(&mut self) {
        for leaving in &mut self.leaving {
            match &mut leaving.unlisted {
                Some(frames) => *frames += 1,
                None if self.player.is_shut_down(&mut leaving.movie) => {
                    self.player.unlist(&mut leaving.movie);
                    leaving.unlisted = Some(0);
                }
                None => {}
            }
        }
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.leaving)
            .into_iter()
            .partition(|leaving| {
                leaving
                    .unlisted
                    .is_some_and(|frames| frames >= RELEASE_AFTER)
            });
        self.leaving = kept;
        for leaving in gone {
            self.player.release(leaving.movie);
        }
    }

    /// How many movies are shown, and how many wait for their release.
    #[cfg(test)]
    pub(crate) fn counts(&self) -> (usize, usize) {
        (self.live.len(), self.leaving.len())
    }
}

/// Movie `id` of `live` when it is `resource`'s, counting one call of this frame.
fn owned<'a, M>(
    live: &'a mut BTreeMap<u32, Live<M>>,
    resource: &str,
    id: u32,
) -> Result<&'a mut Live<M>, String> {
    let live = live
        .get_mut(&id)
        .filter(|live| live.resource == resource)
        .ok_or("this movie was deleted")?;
    if live.calls >= limits::CALLS_PER_FRAME {
        return Err(format!(
            "a movie takes at most {} calls a frame: spread them over Thread.Wait(0)",
            limits::CALLS_PER_FRAME
        ));
    }
    live.calls += 1;
    Ok(live)
}

#[cfg(test)]
#[path = "movies_tests.rs"]
mod tests;
