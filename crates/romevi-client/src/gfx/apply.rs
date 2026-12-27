// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own player behind [`Player`]: each movie loaded from its bytes, made into an
//! instance, put in the game's list of movies to draw, and driven on the frame's thread
//! (`romevi_game::gfx`, `docs/design/GFX.md`). Each call holds the movie for the calling thread and
//! lets it go again: the frame may run on another thread each time.

use std::sync::Arc;

use romevi_game::gfx::draw::Drawable;
use romevi_game::gfx::movie::{self, Definition, Failure, Movie, Viewport};
use romevi_game::gfx::value::Plain;
use romevi_game::gfx::{Engine, UI_SIZE};
use romevi_session::gfx::{as_loaded, calls};
use serde_json::Value;

use super::movies::Player;

/// Where the resources' movies go among the game's own screen movies: just after the game's
/// lowest ones (orders 0 to 2 in the dump), a resource's order added. Probe G2 says whether that
/// is above the HUD.
const BASE_ORDER: i32 = 3;

/// One movie of the game's player: its bytes (the definition reads them while it lives), the
/// definition, the instance and its drawable.
pub(crate) struct Shown {
    _bytes: Arc<[u8]>,
    definition: Definition,
    movie: Movie,
    drawable: Drawable,
    /// The drawable's order among the game's movies.
    order: i32,
}

pub(crate) struct GamePlayer {
    pub(super) engine: Engine,
    /// Drawables a new order replaced, out of the list, kept until no draw of this frame or the
    /// next can still read them, with the frames they have waited.
    retired: Vec<(Drawable, u32)>,
}

impl GamePlayer {
    pub(super) fn new(engine: Engine) -> Self {
        Self {
            engine,
            retired: Vec::new(),
        }
    }
}

/// The drawable order of a resource's movie at `place`.
fn drawn_at(place: &calls::Place) -> i32 {
    BASE_ORDER.saturating_add(i32::try_from(place.order).unwrap_or(i32::MAX))
}

fn said(failure: Failure) -> String {
    failure.to_string()
}

fn plain(value: &Value) -> Plain {
    match value {
        Value::Bool(on) => Plain::Bool(*on),
        Value::Number(number) => Plain::Number(number.as_f64().unwrap_or_default()),
        Value::String(text) => Plain::Text(text.clone()),
        _ => Plain::Nil,
    }
}

fn json(plain: Option<Plain>) -> Value {
    match plain {
        Some(Plain::Bool(on)) => Value::Bool(on),
        Some(Plain::Number(number)) => {
            serde_json::Number::from_f64(number).map_or(Value::Null, Value::Number)
        }
        Some(Plain::Text(text)) => Value::String(text),
        Some(Plain::Nil) | None => Value::Null,
    }
}

impl GamePlayer {
    fn viewport(&self, place: &calls::Place) -> Viewport {
        let [width, height] = self.screen();
        let rect = place.rect.map(|part| part as f32);
        Viewport::of([width, height], rect)
    }

    /// `body` with the movie held by this thread.
    fn held<T>(
        &self,
        movie: &Movie,
        body: impl FnOnce(&Movie) -> Result<T, Failure>,
    ) -> Result<T, String> {
        // SAFETY: on the frame's thread (the in-game functions' tick or the frame step, which
        // never overlap); the movie is ours and live.
        unsafe { movie.hold(&self.engine).map_err(said)? };
        let done = body(movie);
        // SAFETY: as above, held by this thread.
        let let_go = unsafe { movie.let_go(&self.engine) };
        let done = done.map_err(said)?;
        let_go.map_err(said)?;
        Ok(done)
    }
}

impl Player for GamePlayer {
    type Movie = Shown;

    fn make(
        &mut self,
        file: &str,
        bytes: &Arc<[u8]>,
        place: &calls::Place,
    ) -> Result<Shown, String> {
        let viewport = self.viewport(place);
        let bytes: Arc<[u8]> = as_loaded(bytes)
            .ok_or_else(|| "the file ends inside its header".to_owned())?
            .into();
        // SAFETY: on the frame's thread with the world up; the bytes live in the movie made.
        let definition = unsafe { movie::load(&self.engine, &bytes, file).map_err(said)? };
        // SAFETY: as above; the definition is live.
        let made = unsafe { movie::instance(&self.engine, &definition, &viewport) };
        let instance = match made {
            Ok(instance) => instance,
            Err(failure) => {
                // SAFETY: no instance of it lives.
                unsafe { definition.release(&self.engine) };
                return Err(said(failure));
            }
        };
        let order = drawn_at(place);
        let mut shown = Shown {
            _bytes: bytes,
            definition,
            drawable: Drawable::new(&self.engine, instance.address, order),
            movie: instance,
            order,
        };
        let first = self
            .advance(&mut shown, 0.0)
            .and_then(|()| self.show(&mut shown, true));
        if let Err(why) = first {
            // Never drawn, so nothing of the game's holds it.
            shown.drawable.unregister();
            // SAFETY: as above.
            if unsafe { shown.movie.shut_down(&self.engine) }.is_ok()
                && self.is_shut_down(&mut shown)
            {
                self.release(shown);
            }
            return Err(why);
        }
        Ok(shown)
    }

    fn place(&mut self, shown: &mut Shown, place: &calls::Place) -> Result<(), String> {
        let viewport = self.viewport(place);
        let engine = self.engine;
        // SAFETY: held by this thread inside `held`.
        self.held(&shown.movie, |movie| unsafe {
            movie.place(&engine, &viewport)
        })?;
        let order = drawn_at(place);
        if order != shown.order {
            let registered = shown.drawable.registered();
            let new = Drawable::new(&self.engine, shown.movie.address, order);
            let mut old = std::mem::replace(&mut shown.drawable, new);
            old.unregister();
            self.retired.push((old, 0));
            shown.order = order;
            if registered {
                self.show(shown, true)?;
            }
        }
        Ok(())
    }

    fn show(&mut self, shown: &mut Shown, visible: bool) -> Result<(), String> {
        if visible {
            // SAFETY: on the frame's thread; the movie is live.
            unsafe { shown.drawable.register(&self.engine).map_err(said) }
        } else {
            shown.drawable.unregister();
            Ok(())
        }
    }

    fn set(&mut self, shown: &mut Shown, path: &str, value: &Value) -> Result<(), String> {
        let engine = self.engine;
        let value = plain(value);
        // SAFETY: held by this thread inside `held`.
        let taken = self.held(&shown.movie, |movie| unsafe {
            movie.set(&engine, path, &value)
        })?;
        if taken {
            Ok(())
        } else {
            Err(format!("the movie has nothing at `{path}` to set"))
        }
    }

    fn get(&mut self, shown: &mut Shown, path: &str) -> Result<Value, String> {
        let engine = self.engine;
        // SAFETY: held by this thread inside `held`.
        let found = self.held(&shown.movie, |movie| unsafe { movie.get(&engine, path) })?;
        Ok(json(found))
    }

    fn call(&mut self, shown: &mut Shown, path: &str, args: &[Value]) -> Result<Value, String> {
        let engine = self.engine;
        let arguments: Vec<Plain> = args.iter().map(plain).collect();
        // SAFETY: held by this thread inside `held`.
        let found = self.held(&shown.movie, |movie| unsafe {
            movie.invoke(&engine, path, &arguments)
        })?;
        Ok(json(found))
    }

    fn advance(&mut self, shown: &mut Shown, seconds: f32) -> Result<(), String> {
        let engine = self.engine;
        // SAFETY: held by this thread inside `held`.
        let capture = self.held(&shown.movie, |movie| unsafe {
            movie.advance(&engine, seconds)
        })?;
        shown.drawable.show(capture);
        Ok(())
    }

    fn unlist(&mut self, shown: &mut Shown) {
        shown.drawable.unregister();
    }

    fn shut_down(&mut self, shown: &mut Shown) {
        // SAFETY: ours and live; nothing advances it from here on.
        if let Err(failure) = unsafe { shown.movie.shut_down(&self.engine) } {
            tracing::warn!("game movie: shutting its rendering down: {failure}");
        }
        // A hidden one that was drawn before: only a draw tells the render thread, and it draws
        // nothing now.
        if !self.is_shut_down(shown)
            && let Err(why) = self.show(shown, true)
        {
            tracing::warn!("game movie: listing it for its last draw: {why}");
        }
    }

    fn is_shut_down(&mut self, shown: &mut Shown) -> bool {
        // SAFETY: ours and live.
        unsafe { shown.movie.is_shut_down(&self.engine) }.unwrap_or(false)
    }

    fn release(&mut self, shown: Shown) {
        // SAFETY: shut down, and out of the list frames ago; the definition after its instance.
        unsafe {
            shown.movie.release(&self.engine);
            shown.definition.release(&self.engine);
        }
    }

    fn frame(&mut self) {
        for (_, frames) in &mut self.retired {
            *frames += 1;
        }
        self.retired
            .retain(|(_, frames)| *frames < super::movies::RELEASE_AFTER);
    }

    fn screen(&self) -> [u32; 2] {
        let image = self.engine.image();
        let read = |offset: u64| {
            image
                .read_u32(self.engine.at(UI_SIZE + offset))
                .unwrap_or_default()
        };
        [read(0), read(std::mem::size_of::<u32>() as u64)]
    }
}
