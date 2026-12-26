// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Game movies: the resources' `gfx_movies` drawn over the game by the game's own Scaleform
//! player, as the in-game `Gfx` asks (`romevi_session::gfx::calls`, through the Lua runtime's
//! bridge), and the development probe (`probe`).
//!
//! The files come with a resource's page files ([`arrived`]); each is checked again here before
//! the game's loader sees it. The in-game functions' calls ([`local`]) and the frame step
//! ([`tick`]) run on the frame's thread, one at a time, so the movies are only ever touched there.

mod apply;
mod calls;
mod movies;
pub(crate) mod probe;

pub(crate) use calls::local;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use romevi_game::image::Image;

use apply::GamePlayer;
use movies::Movies;

/// The movies, once the game's player was found; the files that came before it.
#[derive(Default)]
struct State {
    movies: Option<Movies<GamePlayer>>,
    /// Whether the player was looked for and is missing (said once).
    missing: bool,
    waiting: BTreeMap<String, BTreeMap<String, Arc<[u8]>>>,
    last: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State {
    movies: None,
    missing: false,
    waiting: BTreeMap::new(),
    last: None,
});

impl State {
    /// The movies, the game's player found the first time.
    fn movies(&mut self) -> Result<&mut Movies<GamePlayer>, String> {
        if self.movies.is_none() && !self.missing {
            let image = Image::get().ok_or("the game is not attached")?;
            match romevi_game::gfx::find(image) {
                Ok(engine) => {
                    let mut movies = Movies::new(GamePlayer::new(engine));
                    for (resource, files) in std::mem::take(&mut self.waiting) {
                        movies.files(&resource, files);
                    }
                    self.movies = Some(movies);
                }
                Err(missing) => {
                    tracing::error!("game movies: not shown in this game: {missing}");
                    self.missing = true;
                }
            }
        }
        self.movies
            .as_mut()
            .ok_or_else(|| "this game build cannot show game movies".to_owned())
    }
}

/// A resource's page files came, or it has none: its game movies among them, each checked. From
/// then on a movie it does not have is a mistake of the script's, not one still on its way.
pub(crate) fn arrived(resource: &str, movies: Vec<(String, Vec<u8>)>) {
    let mut files = BTreeMap::new();
    for (file, bytes) in movies {
        match romevi_session::gfx::check(&bytes) {
            Ok(_) => {
                files.insert(file, Arc::from(bytes));
            }
            Err(refusal) => tracing::warn!("game movie {file} of {resource} refused: {refusal}"),
        }
    }
    let Ok(mut state) = STATE.lock() else {
        return;
    };
    match state.movies.as_mut() {
        Some(movies) => movies.files(resource, files),
        None => {
            state.waiting.insert(resource.to_owned(), files);
        }
    }
}

/// A resource stopped: its movies go.
pub(crate) fn gone(resource: &str) {
    let Ok(mut state) = STATE.lock() else {
        return;
    };
    state.waiting.remove(resource);
    if let Some(movies) = state.movies.as_mut() {
        movies.forget(resource);
    }
}

/// The game left: no movie stays.
pub(crate) fn clear() {
    let Ok(mut state) = STATE.lock() else {
        return;
    };
    state.waiting.clear();
    if let Some(movies) = state.movies.as_mut() {
        for resource in movies.resources() {
            movies.forget(&resource);
        }
    }
}

/// Whether a server's movies or their files are held.
pub(crate) fn holds() -> bool {
    STATE.lock().is_ok_and(|state| {
        let shown = |movies: &Movies<GamePlayer>| !movies.resources().is_empty();
        !state.waiting.is_empty() || state.movies.as_ref().is_some_and(shown)
    })
}

/// The frame step: the movies advanced, the deleted ones released in their time, then the
/// probe's step when it is on.
///
/// # Safety
/// On the game's main thread, inside the framework's script scope (the frame's tick), after this
/// frame's in-game functions ran.
pub(crate) unsafe fn tick(in_world: bool) {
    advance();
    // SAFETY: the caller's promise.
    unsafe { probe::tick(in_world) };
}

/// Every movie one frame on.
fn advance() {
    let Ok(mut state) = STATE.lock() else {
        return;
    };
    let now = Instant::now();
    let seconds = state.last.map_or(0.0, |last| (now - last).as_secs_f32());
    state.last = Some(now);
    if let Some(movies) = state.movies.as_mut() {
        for problem in movies.tick(seconds) {
            tracing::warn!("{problem}");
        }
    }
}
