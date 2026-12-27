// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The probe's steps, one frame at a time.

use std::time::{Duration, Instant};

use romevi_game::gfx::draw::Drawable;
use romevi_game::gfx::movie::{self, Definition, Failure, Movie, Viewport};
use romevi_game::gfx::value::Plain;
use romevi_game::gfx::{self, Engine};
use romevi_game::image::Image;

use super::setting::{CYCLE_SECONDS, Probe, Source};

/// How long the world is in before the probe starts.
const WARM_UP: Duration = Duration::from_secs(3);
/// How often the text is counted up, and how often the report is written.
const COUNT_EVERY: Duration = Duration::from_secs(1);
const REPORT_EVERY: Duration = Duration::from_secs(30);
/// Frames after its removal from the draw list before a movie is released (the game's three
/// command buffers, and one more).
const RELEASE_AFTER: u32 = 4;
/// The first counts logged one by one; after them every [`LOG_COUNT_EVERY`]th.
const LOGGED_FIRST: u32 = 5;
const LOG_COUNT_EVERY: u32 = 10;
/// The bar's frames in the probe's `anim.gfx`.
const BAR_FRAMES: u32 = 60;
/// The largest movie file the probe reads.
const LARGEST_FILE: u64 = 16 << 20;

/// A movie on the screen: the instance and its drawable.
struct Shown {
    movie: Movie,
    drawable: Drawable,
    made: Instant,
}

/// A movie shut down, waiting for its release.
struct Leaving {
    shown: Shown,
    /// Frames since it left the draw list; none while the render thread still has it.
    unlisted: Option<u32>,
}

enum State {
    Waiting(Option<Instant>),
    Running,
    Stopped,
}

pub(super) struct Run {
    probe: Probe,
    state: State,
    engine: Option<Engine>,
    bytes: Option<Box<[u8]>>,
    definition: Option<Definition>,
    shown: Option<Shown>,
    leaving: Vec<Leaving>,
    last: Option<Instant>,
    next_count: Option<Instant>,
    next_report: Option<Instant>,
    count: u32,
    frames: u64,
    made: u64,
    released: u64,
}

impl Run {
    pub(super) fn new(probe: Probe) -> Self {
        Self {
            probe,
            state: State::Waiting(None),
            engine: None,
            bytes: None,
            definition: None,
            shown: None,
            leaving: Vec::new(),
            last: None,
            next_count: None,
            next_report: None,
            count: 0,
            frames: 0,
            made: 0,
            released: 0,
        }
    }

    /// One frame.
    ///
    /// # Safety
    /// As [`super::tick`].
    pub(super) unsafe fn tick(&mut self, image: Option<&'static Image>, in_world: bool) {
        let now = Instant::now();
        let seconds = self.last.map_or(0.0, |last| (now - last).as_secs_f32());
        self.last = Some(now);
        match self.state {
            State::Stopped => return,
            State::Waiting(since) => {
                let since = if in_world { since.or(Some(now)) } else { None };
                self.state = State::Waiting(since);
                if let Some(image) =
                    image.filter(|_| since.is_some_and(|since| now - since >= WARM_UP))
                {
                    // SAFETY: the caller's promise.
                    unsafe { self.start(image, now) };
                }
                return;
            }
            State::Running => {}
        }
        // SAFETY: as above.
        let stepped = unsafe { self.step(now, seconds) };
        if let Err(failure) = stepped {
            self.stop(&failure);
        }
    }

    fn stop(&mut self, failure: &Failure) {
        tracing::error!("gfx probe: stopped: {failure}");
        self.state = State::Stopped;
        // Nothing more is called: after a fault the player's state is unknown. A drawable still
        // in the list is left there with its movie (dropping it would take it out).
        if let Some(shown) = self.shown.take() {
            std::mem::forget(shown);
        }
    }

    /// Find the engine, load the movie, show the first instance.
    unsafe fn start(&mut self, image: &'static Image, now: Instant) {
        let engine = match gfx::find(image) {
            Ok(engine) => engine,
            Err(missing) => {
                tracing::error!("gfx probe: not started: {missing}");
                self.state = State::Stopped;
                return;
            }
        };
        tracing::info!("gfx probe: every function and class slot holds");
        self.engine = Some(engine);
        log_list(&engine, "before");
        // SAFETY: the caller's promise.
        let loaded = unsafe { self.load(&engine) };
        // SAFETY: as above.
        let shown = loaded.and_then(|()| unsafe { self.make(&engine, now) });
        match shown {
            Ok(()) => {
                self.state = State::Running;
                self.next_count = Some(now + COUNT_EVERY);
                self.next_report = Some(now + REPORT_EVERY);
                log_list(&engine, "after");
            }
            Err(failure) => self.stop(&failure),
        }
    }

    /// The definition, from the file or the store.
    unsafe fn load(&mut self, engine: &Engine) -> Result<(), Failure> {
        let definition = match &self.probe.source {
            Source::File(path) => {
                let bytes = read_movie(path)
                    .and_then(|bytes| romevi_session::gfx::as_loaded(&bytes))
                    .map(Vec::into_boxed_slice)
                    .ok_or(Failure::NotLoaded)?;
                let tag = path
                    .file_stem()
                    .map_or("probe".into(), |stem| stem.to_string_lossy().into_owned());
                // SAFETY: the caller's promise; the bytes are kept as long as the run.
                let definition = unsafe { movie::load(engine, &bytes, &tag)? };
                self.bytes = Some(bytes);
                definition
            }
            // SAFETY: as above.
            Source::Builtin(name) => unsafe { gfx::builtin::definition(engine, name)? },
        };
        tracing::info!(
            "gfx probe: definition at {:#X} ({:?})",
            definition.0,
            self.probe.source
        );
        self.definition = Some(definition);
        Ok(())
    }

    /// A new instance, shown.
    unsafe fn make(&mut self, engine: &Engine, now: Instant) -> Result<(), Failure> {
        let definition = self.definition.as_ref().ok_or(Failure::NotLoaded)?;
        let viewport = viewport(engine, self.probe.rect);
        // SAFETY: the caller's promise.
        let movie = unsafe { movie::instance(engine, definition, &viewport)? };
        self.made += 1;
        tracing::info!(
            "gfx probe: instance {} at {:#X} (root {:#X}), viewport {viewport:?}",
            self.made,
            movie.address,
            movie.root
        );
        // SAFETY: as above.
        unsafe { log_facts(engine, &movie) };
        let mut drawable = Drawable::new(engine, movie.address, self.probe.order);
        // SAFETY: as above.
        unsafe {
            movie.hold(engine)?;
            let captured = movie.advance(engine, 0.0);
            movie.let_go(engine)?;
            drawable.show(captured?);
            drawable.register(engine)?;
        }
        tracing::info!(
            "gfx probe: in the draw list at order {} (drawable {:#X})",
            self.probe.order,
            drawable.address()
        );
        self.shown = Some(Shown {
            movie,
            drawable,
            made: now,
        });
        Ok(())
    }

    /// The frame: advance and capture, count, report, cycle, release what left.
    unsafe fn step(&mut self, now: Instant, seconds: f32) -> Result<(), Failure> {
        let engine = self.engine.ok_or(Failure::NoManager)?;
        let mut counted = false;
        if let Some(shown) = &self.shown {
            // SAFETY: the caller's promise; the movie is ours and live.
            unsafe {
                shown.movie.hold(&engine)?;
                let captured = shown.movie.advance(&engine, seconds);
                let stepped = captured.and_then(|capture| {
                    shown.drawable.show(capture);
                    self.count_up(&engine, &shown.movie, now)
                });
                shown.movie.let_go(&engine)?;
                counted = stepped?;
            }
            self.frames += 1;
        }
        if counted {
            self.count += 1;
            self.next_count = Some(now + COUNT_EVERY);
        }
        if self.next_report.is_some_and(|at| now >= at) {
            self.next_report = Some(now + REPORT_EVERY);
            self.report(&engine);
        }
        // SAFETY: as above.
        unsafe {
            self.cycle(&engine, now)?;
            self.release_leaving(&engine);
        }
        Ok(())
    }

    /// Every second: the text set to the count, the bar sent to a frame and read back; whether
    /// it was time (the caller counts up).
    unsafe fn count_up(
        &self,
        engine: &Engine,
        movie: &Movie,
        now: Instant,
    ) -> Result<bool, Failure> {
        if !self.next_count.is_some_and(|at| now >= at) {
            return Ok(false);
        }
        let count = self.count + 1;
        // SAFETY: the caller's promise: the movie is held by this thread.
        let (taken, frame) = unsafe {
            let taken = movie.set(engine, "title.text", &Plain::Text(count.to_string()))?;
            let target = count % BAR_FRAMES + 1;
            let sent = movie.invoke(engine, "bar.gotoAndStop", &[Plain::Number(target.into())])?;
            let read = movie.get(engine, "bar.currentFrame")?;
            (taken, (target, sent, read))
        };
        if count <= LOGGED_FIRST || count.is_multiple_of(LOG_COUNT_EVERY) {
            tracing::info!(
                "gfx probe: count {count}: title.text set {taken}; bar.gotoAndStop({}) answered {:?}; bar.currentFrame reads {:?}",
                frame.0,
                frame.1,
                frame.2
            );
        }
        Ok(true)
    }

    fn report(&self, engine: &Engine) {
        tracing::info!(
            "gfx probe: report: {} frames advanced, {} instances made, {} released, {} waiting; process memory in use {}; unexpected calls to the drawable {}",
            self.frames,
            self.made,
            self.released,
            self.leaving.len(),
            super::memory::in_use()
                .map_or("unknown".into(), |bytes| format!("{} KiB", bytes >> 10)),
            gfx::draw::unexpected_calls()
        );
        log_list(engine, "now");
    }

    /// With `cycle`: the instance out and a new one in, every few seconds.
    unsafe fn cycle(&mut self, engine: &Engine, now: Instant) -> Result<(), Failure> {
        let due = self.probe.cycle
            && self
                .shown
                .as_ref()
                .is_some_and(|shown| now - shown.made >= Duration::from_secs(CYCLE_SECONDS));
        if !due {
            return Ok(());
        }
        if let Some(shown) = self.shown.take() {
            // SAFETY: ours and live; nothing advances it from here on.
            if let Err(failure) = unsafe { shown.movie.shut_down(engine) } {
                tracing::warn!(
                    "gfx probe: shut down of {:#X}: {failure}",
                    shown.movie.address
                );
            }
            self.leaving.push(Leaving {
                shown,
                unlisted: None,
            });
        }
        // SAFETY: the caller's promise.
        unsafe { self.make(engine, now) }
    }

    /// Take the movies that left out of the list once the render thread let go of them, and release
    /// them frames later.
    unsafe fn release_leaving(&mut self, engine: &Engine) {
        for leaving in &mut self.leaving {
            if let Some(frames) = &mut leaving.unlisted {
                *frames += 1;
                continue;
            }
            // SAFETY: ours and live.
            if unsafe { leaving.shown.movie.is_shut_down(engine) }.unwrap_or(false) {
                leaving.shown.drawable.unregister();
                leaving.unlisted = Some(0);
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
            // SAFETY: shut down, and out of the list frames ago.
            unsafe { leaving.shown.movie.release(engine) };
            self.released += 1;
            if self.released <= u64::from(LOGGED_FIRST) {
                tracing::info!("gfx probe: released {:#X}", leaving.shown.movie.address);
            }
        }
    }
}

/// The viewport of the probe's rectangle in the UI's size (3840 x 2160 in the dump).
fn viewport(engine: &Engine, rect: [f32; 4]) -> Viewport {
    let size = engine
        .image()
        .read::<8>(engine.at(gfx::UI_SIZE))
        .map(|bytes| {
            let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().expect("4"));
            [word(0), word(4)]
        })
        .unwrap_or_default();
    Viewport::of(size, rect)
}

/// The movie file, when it is one this probe reads.
fn read_movie(path: &std::path::Path) -> Option<Box<[u8]>> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > LARGEST_FILE {
        tracing::error!(
            "gfx probe: {} is {size} bytes, more than the probe reads",
            path.display()
        );
        return None;
    }
    match std::fs::read(path) {
        Ok(bytes) => {
            tracing::info!(
                "gfx probe: read {} ({} bytes, starts {:?})",
                path.display(),
                bytes.len(),
                String::from_utf8_lossy(&bytes[..bytes.len().min(3)])
            );
            Some(bytes.into_boxed_slice())
        }
        Err(error) => {
            tracing::error!("gfx probe: cannot read {}: {error}", path.display());
            None
        }
    }
}

/// What the new instance says of itself: the stage's size as the movie reads it.
unsafe fn log_facts(engine: &Engine, movie: &Movie) {
    // SAFETY: the caller's promise: the movie is new, ours, and on this thread.
    let facts = unsafe {
        movie.hold(engine).and_then(|()| {
            let width = movie.get(engine, "stage.stageWidth");
            let height = movie.get(engine, "stage.stageHeight");
            let rate = movie.get(engine, "stage.frameRate");
            movie.let_go(engine)?;
            Ok((width, height, rate))
        })
    };
    match facts {
        Ok((width, height, rate)) => tracing::info!(
            "gfx probe: the movie reads stage.stageWidth {width:?}, stage.stageHeight {height:?}, stage.frameRate {rate:?}"
        ),
        Err(failure) => tracing::warn!("gfx probe: the stage could not be read: {failure}"),
    }
}

fn log_list(engine: &Engine, when: &str) {
    let list = gfx::draw::list(engine);
    let shown: Vec<String> = list
        .iter()
        .map(|listed| {
            format!(
                "{}{}{}{}",
                listed.order,
                if listed.screen { "" } else { " world" },
                if listed.second { " second" } else { "" },
                if listed.games { "" } else { " ours" }
            )
        })
        .collect();
    tracing::info!("gfx probe: the draw list {when}: [{}]", shown.join(", "));
}
