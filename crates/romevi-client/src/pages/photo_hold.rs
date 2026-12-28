// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A photo from a place (`romevi_session::photo::Camera`) while the player keeps their view: the
//! order of what happens, as plain state, with the time passed in. No graphics and no game here:
//! the pages' drawing does what [`Hold::at_present`] says at each present
//! (`crate::pages::compose`), the world shows the camera [`Hold::camera`] asks for and says what it
//! found ([`Hold::camera_said`]).
//!
//! The usual order:
//! 1. **Keep**: the player's own view, the frame the game just drew, is kept.
//! 2. **Camera**: every frame from now on is covered with the kept one, before any page is drawn,
//!    so the pages and the overlay stay live above it; the world shows the camera.
//! 3. **Settling**: the camera shows; [`SETTLE_PRESENTS`] frames go by for the game to draw from it.
//! 4. **Take**: the next frame, as the game drew it, is the photo; then it is covered too.
//! 5. **Back**: the camera goes; the frames stay covered until the world says it went.
//! 6. **Returning**: [`SETTLE_PRESENTS`] more frames for the player's own view to come back, then
//!    the screen is uncovered.
//!
//! Two deadlines, from the start: after [`PHOTO_WITHIN`] there is no photo, only the way back;
//! after [`SCREEN_WITHIN`] the screen is let go whatever shows. One photo at a time: none begins
//! while one runs or a camera still shows.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use romevi_session::photo::{Ask, Camera};

/// The frames the game is given to draw from a camera just shown, and to draw the player's own
/// view again once it went, before a frame is taken as either.
///
/// Needs an in-game check: how many frames the game takes to draw from a new camera.
pub(crate) const SETTLE_PRESENTS: u32 = 3;
/// How long a photo may take from its start; after it there is none, only the way back.
pub(crate) const PHOTO_WITHIN: Duration = Duration::from_secs(2);
/// How long the screen may be covered; after it, it is let go whatever shows.
pub(crate) const SCREEN_WITHIN: Duration = Duration::from_secs(4);

/// What a photo that took too long fails with.
pub(crate) const TOO_SLOW: &str = "the photo from the camera took too long";

/// Where the camera goes: its place, the place it looks at, and its field of view in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub from: [f32; 3],
    pub look_at: [f32; 3],
    pub field_of_view: f32,
}

/// A photo from a place: the server's id, the widest it may be, and where it is taken from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Photo {
    pub id: u64,
    pub width: u32,
    pub place: Place,
}

impl Photo {
    /// What the server asked for, its camera with it: the photo's parts say by that camera that they are
    /// from the place, and the server takes no other photo for one.
    pub(crate) fn ask(&self) -> Ask {
        Ask {
            id: self.id,
            width: self.width,
            camera: Some(Camera {
                from: self.place.from,
                look_at: self.place.look_at,
                field_of_view: self.place.field_of_view,
            }),
        }
    }
}

/// What the pages' drawing does at a present, before anything is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Step {
    /// Nothing of a photo's.
    Nothing,
    /// Keep the frame as it is: the player's own view.
    Keep,
    /// Cover the frame with the one kept.
    Cover,
    /// Take the frame as the photo, then cover it.
    Take(Photo),
    /// Uncover: the kept frame is let go.
    LetGo,
}

/// What the world says of the camera, once a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Said {
    /// The camera asked for shows.
    Shown,
    /// It could not be shown, and why.
    Missing(&'static str),
    /// No camera of a photo's shows.
    Gone,
}

/// A photo that failed: its id and why.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Failure {
    pub id: u64,
    pub why: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Keep,
    Camera,
    Settling(u32),
    Back,
    Returning(u32),
}

#[derive(Clone, Debug)]
struct Run {
    photo: Photo,
    began: Instant,
    stage: Stage,
    /// The frames are covered with the kept one.
    covered: bool,
    /// The photo was taken (or given up): only the way back is left.
    done: bool,
}

/// The photo from a place under way, if one is.
#[derive(Debug, Default)]
pub(crate) struct Hold {
    run: Option<Run>,
    /// A camera of a photo's shows, as the world said last.
    showing: bool,
}

impl Hold {
    pub(crate) const fn new() -> Self {
        Self {
            run: None,
            showing: false,
        }
    }

    /// Whether a photo runs, or its camera still shows: no other photo is taken meanwhile.
    pub(crate) fn busy(&self) -> bool {
        self.run.is_some() || self.showing
    }

    /// Begin `photo` at `now`; false (and nothing changes) while [`Hold::busy`].
    pub(crate) fn begin(&mut self, photo: Photo, now: Instant) -> bool {
        if self.busy() {
            return false;
        }
        self.run = Some(Run {
            photo,
            began: now,
            stage: Stage::Keep,
            covered: false,
            done: false,
        });
        true
    }

    /// What to do at the present at `now`, and a photo that failed meanwhile.
    pub(crate) fn at_present(&mut self, now: Instant) -> (Step, Option<Failure>) {
        let Some(run) = self.run.as_mut() else {
            return (Step::Nothing, None);
        };
        if now.saturating_duration_since(run.began) >= SCREEN_WITHIN {
            let failure = give_up(run, TOO_SLOW);
            self.run = None;
            return (Step::LetGo, failure);
        }
        let failure = overdue(run, now);
        let step = match run.stage {
            Stage::Keep => {
                run.stage = Stage::Camera;
                run.covered = true;
                return (Step::Keep, failure);
            }
            Stage::Camera | Stage::Back => Step::Cover,
            Stage::Settling(seen) if seen + 1 >= SETTLE_PRESENTS => {
                run.stage = Stage::Back;
                run.done = true;
                Step::Take(run.photo)
            }
            Stage::Settling(seen) => {
                run.stage = Stage::Settling(seen + 1);
                Step::Cover
            }
            Stage::Returning(seen) if seen + 1 >= SETTLE_PRESENTS => {
                self.run = None;
                return (Step::LetGo, failure);
            }
            Stage::Returning(seen) => {
                run.stage = Stage::Returning(seen + 1);
                Step::Cover
            }
        };
        let covered = run.covered;
        (if covered { step } else { Step::Nothing }, failure)
    }

    /// The camera the world is to show at `now`, if any; `unusable` is why none may be shown now
    /// (the player is out of the world or a spectator), which ends the photo.
    pub(crate) fn camera(
        &mut self,
        unusable: Option<&'static str>,
        now: Instant,
    ) -> (Option<Place>, Option<Failure>) {
        let Some(run) = self.run.as_mut() else {
            return (None, None);
        };
        let failure = match unusable {
            Some(why) => give_up(run, why),
            None => overdue(run, now),
        };
        let shown = matches!(run.stage, Stage::Camera | Stage::Settling(_));
        (shown.then_some(run.photo.place), failure)
    }

    /// What the world found of the camera this frame.
    pub(crate) fn camera_said(&mut self, said: Said) -> Option<Failure> {
        self.showing = said == Said::Shown;
        let run = self.run.as_mut()?;
        match (run.stage, said) {
            (Stage::Camera, Said::Shown) => run.stage = Stage::Settling(0),
            (Stage::Camera | Stage::Settling(_), Said::Missing(why)) => return give_up(run, why),
            (Stage::Back, Said::Gone) => run.stage = Stage::Returning(0),
            _ => {}
        }
        None
    }

    /// The frames can no longer be covered (the kept one could not be made or does not fit the
    /// frame), for `why`: no photo, the camera goes, and the player sees what the game draws.
    pub(crate) fn lost(&mut self, why: &str) -> Option<Failure> {
        let run = self.run.as_mut()?;
        run.covered = false;
        give_up(run, why)
    }
}

/// The photo given up for `why`, unless it was taken already: only the way back is left.
fn give_up(run: &mut Run, why: &str) -> Option<Failure> {
    if matches!(run.stage, Stage::Keep) {
        run.covered = false;
    }
    if !matches!(run.stage, Stage::Returning(_)) {
        run.stage = Stage::Back;
    }
    if run.done {
        return None;
    }
    run.done = true;
    Some(Failure {
        id: run.photo.id,
        why: why.to_owned(),
    })
}

/// The photo given up when [`PHOTO_WITHIN`] went by before it was taken.
fn overdue(run: &mut Run, now: Instant) -> Option<Failure> {
    let late = now.saturating_duration_since(run.began) >= PHOTO_WITHIN;
    (late && !run.done)
        .then(|| give_up(run, TOO_SLOW))
        .flatten()
}

/// The photo from a place under way, shared by the pages' drawing and the frame.
static HOLD: Mutex<Hold> = Mutex::new(Hold::new());

/// `work` with the hold under its lock; a photo it fails is told to `crate::pages::photo` once
/// the lock is let go.
pub(crate) fn with<T>(work: impl FnOnce(&mut Hold) -> (T, Option<Failure>)) -> T {
    let (out, failure) = work(&mut HOLD.lock().unwrap_or_else(PoisonError::into_inner));
    if let Some(failure) = failure {
        crate::pages::photo::failed(failure.id, &failure.why);
    }
    out
}

/// Whether a photo from a place runs, or its camera still shows.
pub(crate) fn busy() -> bool {
    HOLD.lock().unwrap_or_else(PoisonError::into_inner).busy()
}

#[cfg(test)]
#[path = "photo_hold_tests.rs"]
mod tests;
