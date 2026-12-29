// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The frame driver's tick: starts the framework's script thread, then runs the frame inside it.

use std::sync::{Mutex, PoisonError};

use romevi_game::image::Image;
use romevi_game::natives::Verified;
use romevi_game::player;
use romevi_game::script::tick_failures::{FAILURE_LIMIT, FAILURE_WINDOW, TickFailures};
use romevi_game::script::{self, Owner};

pub(super) struct Tick {
    verified: Verified,
    owner: Option<Owner>,
    /// The owner could not be started for a reason that will not change this session, or
    /// ROME VI's part of the game ended.
    failed: bool,
    /// When the game ended the framework's script thread lately ([`super::lost`]).
    lost: TickFailures,
    /// The game ended the last thread, and no fresh one has started yet.
    restarting: bool,
    /// When the wait for the owner was last logged, and how many frames it has lasted.
    waited: Option<std::time::Instant>,
    frames: u64,
    /// The game began in single player: nothing runs but while it joins a server and once it is on one.
    from_single_player: bool,
}

/// How often a wait for the framework's script thread is logged.
const WAITING_EVERY: std::time::Duration = std::time::Duration::from_secs(15);

impl Tick {
    pub(super) fn new(verified: Verified, from_single_player: bool) -> Self {
        Self {
            verified,
            owner: None,
            failed: false,
            lost: TickFailures::new(),
            restarting: false,
            waited: None,
            frames: 0,
            from_single_player,
        }
    }

    /// Whether the player's own story runs and no join is under way.
    fn rests(&self) -> bool {
        self.from_single_player
            && !crate::platform::host::joined_here()
            && !crate::frame::switch::under_way()
    }

    /// The framework's script thread cannot start yet: say what it waits for, now and then,
    /// with the game scripts that are running, so a wait that never ends shows in the log.
    fn waiting(&mut self, image: &Image, what: &str) {
        self.frames += 1;
        let now = std::time::Instant::now();
        if self.waited.is_some_and(|at| now - at < WAITING_EVERY) {
            return;
        }
        self.waited = Some(now);
        let running: Vec<String> = script::threads(image)
            .iter()
            .map(|t| format!("{:#010x}/{}", t.hash, t.state))
            .collect();
        tracing::info!(
            "framework script thread: waiting for {what} ({} frames so far); game scripts \
             running (hash/state), {}: {}; looking for {:#010x} in state 2",
            self.frames,
            running.len(),
            running.join(" "),
            script::HOST_SCRIPT_HASH,
        );
        if running.is_empty() {
            tracing::info!(
                "framework script thread: the game's thread list as read: {}",
                script::list_report(image)
            );
        }
    }
}

pub(super) static TICK: Mutex<Option<Tick>> = Mutex::new(None);

/// Once per frame, after the game's script scheduler: on whichever of the game's worker threads
/// ran it this frame. `TICK`'s lock keeps two ticks from ever overlapping.
pub(super) fn tick() {
    let Some(image) = Image::get() else { return };
    // A tick that panicked holding the lock left it poisoned: the state is still the frame's,
    // and the next tick goes on with it (the frame driver ends the session if ticks keep
    // failing).
    let mut guard = TICK.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(state) = guard.as_mut() else { return };
    if state.rests() {
        // SAFETY: from the frame driver, after the game's script scheduler.
        return unsafe { end_owner(image, state, "the story goes on") };
    }
    // The key prompts' situation: the game's menus and map.
    crate::prompts::ui(image.native_ui());
    if state.failed {
        return;
    }
    // SAFETY: the frame driver runs after the game's script scheduler, where the game's own
    // scripts run.
    let ending = match unsafe { start(image, state) } {
        // SAFETY: as above.
        Started::Owner(owner) => unsafe { run(image, state, owner) },
        Started::Waiting => None,
        Started::Refused(why) => Some(why),
    };
    if let Some(why) = ending {
        state.failed = true;
        drop(guard);
        give_up(&why);
    }
}

/// What [`start`] found of the framework's script thread.
enum Started {
    Owner(Owner),
    /// Not yet: tried again next frame.
    Waiting,
    /// The game would not start it again after it lost one: why, to end with.
    Refused(String),
}

/// The framework's script thread: the running one, or one started now.
///
/// # Safety
/// From the frame driver, after the game's script scheduler.
unsafe fn start(image: &Image, state: &mut Tick) -> Started {
    if let Some(owner) = state.owner {
        return Started::Owner(owner);
    }
    // The game script the owner copies runs once the player is in the world.
    if player::local(image).is_none() {
        state.waiting(image, "the local player");
        return Started::Waiting;
    }
    // SAFETY: the caller's promise; the game's own scripts run here.
    match unsafe { Owner::start(image, state.verified) } {
        Ok(owner) => {
            if crate::platform::recycle::owner_seen(owner.id) {
                tracing::info!(
                    "framework script thread {} started in place of the one the game ended; \
                     the copies are made its own again",
                    owner.id
                );
            } else {
                tracing::info!("framework script thread {} started", owner.id);
            }
            state.owner = Some(owner);
            state.restarting = false;
            Started::Owner(owner)
        }
        Err(script::Error::NotReady) => {
            state.waiting(image, "the game to report it is ready");
            Started::Waiting
        }
        Err(script::Error::NoHost) => {
            state.waiting(image, "the game script the framework copies");
            Started::Waiting
        }
        Err(error) if state.restarting => Started::Refused(format!(
            "the game ended the framework's script thread and refused a fresh one: {error}"
        )),
        Err(error) => {
            tracing::error!("framework script thread refused: {error}; online features stay off");
            state.failed = true;
            Started::Waiting
        }
    }
}

/// The frame inside the framework's script thread `owner`. Why ROME VI's part of the game ends,
/// when it does.
///
/// # Safety
/// As [`start`].
unsafe fn run(image: &Image, state: &mut Tick, owner: Owner) -> Option<String> {
    // The story's holds on place categories, released in their holders' own scopes: entered
    // from here, outside the framework's. Not while the player's own story still runs.
    if !romevi_game::story::left_alone() {
        // SAFETY: as above; the owner has started.
        unsafe { crate::world::places::holds(image, owner.id) };
    }
    // SAFETY: as above.
    let verified = state.verified;
    if let Err(error) = unsafe {
        owner.tick(image, || {
            // Before the first native: whether the lock reads true on this build.
            crate::game::natives::check_lock(image);
            crate::frame::tick(image, verified, owner.id)
        })
    } {
        return failed(state, owner, &error);
    }
    // SAFETY: as above, outside the owner's scope.
    unsafe { recycle(image, state) };
    None
}

/// The frame could not run in `owner`: a thread the game ended is started afresh next frame,
/// unless that keeps happening ([`super::lost`]). Why ROME VI's part of the game ends, when it
/// does.
fn failed(state: &mut Tick, owner: Owner, error: &script::Error) -> Option<String> {
    match super::lost::after(error, &mut state.lost, std::time::Instant::now()) {
        super::lost::Next::StartAgain { recent } => {
            tracing::warn!(
                "framework script thread {} is gone ({recent} of {FAILURE_LIMIT} allowed within \
                 {FAILURE_WINDOW:?}); a fresh one starts next frame",
                owner.id
            );
            state.owner = None;
            state.restarting = true;
            None
        }
        super::lost::Next::End if *error == script::Error::Lost => Some(format!(
            "the game ended the framework's script thread {FAILURE_LIMIT} times within \
             {FAILURE_WINDOW:?}"
        )),
        super::lost::Next::End => Some(format!("the framework's frame could not run: {error}")),
    }
}

/// A switch to another server asked for a fresh script thread: this one ends now, and the next
/// frame starts another.
///
/// # Safety
/// From the frame driver, after the game's script scheduler, outside the owner's scope.
unsafe fn recycle(image: &Image, state: &mut Tick) {
    if crate::platform::recycle::take() {
        // SAFETY: the caller's promise.
        unsafe { end_owner(image, state, "a switch") };
    }
}

/// End the framework's script thread, if it has one, for `why`.
///
/// # Safety
/// As [`recycle`].
unsafe fn end_owner(image: &Image, state: &mut Tick, why: &str) {
    let Some(owner) = state.owner.take() else {
        return;
    };
    crate::platform::recycle::owner_ended();
    // SAFETY: the caller's promise.
    match unsafe { owner.end(image) } {
        Ok(()) => tracing::info!("framework script thread {} ended: {why}", owner.id),
        Err(error) => tracing::warn!(
            "framework script thread {} could not be ended ({why}): {error}",
            owner.id
        ),
    }
}

/// The frame driver gave up on the tick: it panicked too often in a short while
/// (`romevi_game::script::tick_failures`).
pub(super) fn stopped() {
    give_up(&format!(
        "the framework's frame failed {FAILURE_LIMIT} times within {FAILURE_WINDOW:?}"
    ));
}

/// ROME VI's part of the game cannot run its frame, for `why`. The player would stand in a world
/// that no longer moves while the server still counts them in, so the session ends: the server is
/// told why, the launcher shows the player, and the game closes. While the player's own story
/// still runs it is left alone.
fn give_up(why: &str) {
    if crate::platform::host::current() != crate::platform::host::Role::Online {
        tracing::error!("{why}; the game goes on without ROME VI");
        return crate::frame::switch::frames_ended();
    }
    crate::platform::fatal::end(crate::platform::fatal::Ending {
        reason: format!(
            "{why}; without it the game no longer takes part in the server's world, so the game \
             ends instead"
        ),
        shown: "The game closed: ROME VI's part of the game kept failing, so you could no \
                longer play on the server. Please send a problem report; framework.log has the \
                details."
            .to_owned(),
        resource: crate::game::natives::FRAMEWORK.to_owned(),
        native: String::new(),
    })
}
