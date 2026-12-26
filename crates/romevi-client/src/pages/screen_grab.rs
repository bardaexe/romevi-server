// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Frames of the game's picture for a screen recording (`crate::capture`): the recording says
//! how often it wants one ([`want`]); at a present, the pages' drawing copies the frame as the
//! game drew it, before anything of ours is drawn, into one of a few read-back buffers
//! (`crate::pages::compose`, at most [`GRAB_BUFFERS`] at a time), and hands each over once the
//! runtime let go of it ([`copied`]). The recording's own thread takes them ([`take`]), reads
//! them ([`Grabbed::read`]) and gives the buffers back ([`give_back`]). Nothing waits: a frame
//! with no free buffer is not taken, nor one while the player is away from the game
//! (`crate::pages::capture::sight`).

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{D3D12_RANGE, ID3D12Resource};

use crate::pages::photo::Layout;

/// The most frames copied or waiting to be read at once.
pub(crate) const GRAB_BUFFERS: usize = 3;

/// A frame copied and let go of by the runtime: its buffer, and how to read it.
pub(crate) struct Grabbed {
    pub buffer: ID3D12Resource,
    pub width: u32,
    pub height: u32,
    pub pitch: u32,
    pub layout: Layout,
    /// When it was taken.
    pub at: Instant,
}

// SAFETY: D3D12 resources are free-threaded; a grabbed frame is used by one thread at a time.
unsafe impl Send for Grabbed {}

/// A frame's pixels as the buffer holds them, borrowed.
pub(crate) struct View<'a> {
    pub width: u32,
    pub height: u32,
    pub pitch: usize,
    pub layout: Layout,
    pub rows: &'a [u8],
}

impl Grabbed {
    /// `work` on the frame's pixels, mapped for the call.
    pub(crate) fn read<T>(&self, work: impl FnOnce(&View<'_>) -> T) -> Result<T, String> {
        let length = self.pitch as usize * self.height as usize;
        let mut data = std::ptr::null_mut();
        // SAFETY: a read-back buffer of at least `length` bytes the graphics card is done with,
        // mapped for the length of the work and unmapped with nothing written.
        unsafe {
            self.buffer
                .Map(0, None, Some(&mut data))
                .map_err(|error| error.to_string())?;
            let rows = std::slice::from_raw_parts(data.cast::<u8>(), length);
            let view = View {
                width: self.width,
                height: self.height,
                pitch: self.pitch as usize,
                layout: self.layout,
                rows,
            };
            let done = work(&view);
            self.buffer
                .Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
            Ok(done)
        }
    }
}

#[derive(Default)]
struct State {
    /// How often a frame is wanted; none while no screen recording runs.
    every: Option<Duration>,
    /// When the last frame was taken.
    last: Option<Instant>,
    /// Frames copied whose list has not run yet, counted by the drawing.
    in_flight: usize,
    ready: VecDeque<Grabbed>,
    /// Buffers read and given back, for the next copies.
    free: Vec<(ID3D12Resource, u64)>,
    /// Why the frames cannot be taken (HDR, a format that cannot be read).
    refused: Option<String>,
    /// The back buffer at the last present the drawing was in, and when that was.
    shown: Option<(Shown, Instant)>,
    /// A recording that is to start waits for the next present, to know the back buffer.
    asked: bool,
}

/// The back buffer, as the last present showed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    pub width: u32,
    pub height: u32,
    /// Drawn in HDR, which is not recorded.
    pub hdr: bool,
}

// SAFETY: as `Grabbed`: the buffers are free-threaded and only touched under the lock.
unsafe impl Send for State {}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static READY: Condvar = Condvar::new();

fn with<T>(work: impl FnOnce(&mut State) -> T) -> T {
    let mut state = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    work(state.get_or_insert_with(State::default))
}

/// Whether a frame is due at `now`, when the last was taken at `last` and one is wanted
/// `every` so often.
pub(crate) fn due(last: Option<Instant>, every: Duration, now: Instant) -> bool {
    last.is_none_or(|last| now.saturating_duration_since(last) >= every)
}

/// A screen recording wants a frame `every` so often; none stops the copies and lets go of
/// every buffer.
pub(crate) fn want(every: Option<Duration>) {
    with(|state| {
        state.every = every;
        if every.is_none() {
            *state = State {
                shown: state.shown,
                asked: state.asked,
                ..State::default()
            };
        }
    });
}

/// Whether the present at `now` has work for a recording: one that is to start asks for the back buffer, a
/// frame is due, or a copy made before waits to be handed over.
pub(crate) fn needs_a_present(now: Instant) -> bool {
    with(|state| {
        if state.asked {
            return true;
        }
        let Some(every) = state.every else {
            return false;
        };
        let room = state.in_flight + state.ready.len() < GRAB_BUFFERS;
        let a_frame =
            room && due(state.last, every, now) && crate::pages::capture::sight::at_the_game(now);
        a_frame || state.in_flight > 0
    })
}

/// Whether a recording waits for frames at `now`, from a player who is at the game.
pub(crate) fn frames_must_come(now: Instant) -> bool {
    with(|state| state.every.is_some()) && crate::pages::capture::sight::at_the_game(now)
}

/// For the drawing, at a present of `shown` at `now`: whether to copy a frame, and the buffer of
/// at least `bytes` to copy it into, if one is free.
pub(crate) fn wanted(shown: Shown, bytes: u64, now: Instant) -> Option<Option<ID3D12Resource>> {
    with(|state| {
        state.shown = Some((shown, now));
        state.asked = false;
        let every = state.every?;
        // Nothing is copied while the player is away from the game.
        if !crate::pages::capture::sight::at_the_game(now) {
            return None;
        }
        if !due(state.last, every, now) || state.in_flight + state.ready.len() >= GRAB_BUFFERS {
            return None;
        }
        // Kept on its beat (so presents that miss it by a little do not lower the rate), unless
        // it fell a whole frame behind.
        state.last = Some(match state.last {
            Some(last) if now.saturating_duration_since(last) < every * 2 => last + every,
            _ => now,
        });
        state.in_flight += 1;
        let free = state.free.iter().position(|(_, size)| *size >= bytes);
        Some(free.map(|at| state.free.swap_remove(at).0))
    })
}

/// A frame was copied and the runtime let go of its buffer (or the copy failed, and why: the
/// recording ends).
pub(crate) fn copied(frame: Result<Grabbed, String>) {
    with(|state| {
        state.in_flight = state.in_flight.saturating_sub(1);
        match frame {
            Ok(frame) if state.every.is_some() => state.ready.push_back(frame),
            Ok(_) => {}
            Err(why) => state.refused = Some(why),
        }
    });
    READY.notify_all();
}

/// A frame copied was never let go of by the runtime: it is given up.
pub(crate) fn lost() {
    with(|state| state.in_flight = state.in_flight.saturating_sub(1));
}

/// The back buffer at a present since `since`. None while there was none: the next present is asked for, as a
/// mod is in one only for a reason, and what it saw long ago may have changed since.
pub(crate) fn shown_since(since: Instant) -> Option<Shown> {
    with(|state| {
        let shown = state.shown.filter(|(_, at)| *at >= since);
        state.asked = shown.is_none();
        shown.map(|(shown, _)| shown)
    })
}

/// Why frames cannot be taken, if they cannot.
pub(crate) fn refused() -> Option<String> {
    with(|state| state.refused.clone())
}

/// The next frame to read, waiting at most `patience` for one.
pub(crate) fn take(patience: Duration) -> Option<Grabbed> {
    let mut state = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    if state.as_ref().is_none_or(|state| state.ready.is_empty()) {
        state = READY
            .wait_timeout(state, patience)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
    state.as_mut()?.ready.pop_front()
}

/// A frame read: its buffer goes back for the next copies (while a recording runs).
pub(crate) fn give_back(frame: Grabbed) {
    let bytes = u64::from(frame.pitch) * u64::from(frame.height);
    with(|state| {
        if state.every.is_some() && state.free.len() < GRAB_BUFFERS {
            state.free.push((frame.buffer, bytes));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As a mod the framework is in a present only when something says so.
    #[test]
    fn a_recording_asks_for_the_present_when_a_frame_is_due_or_on_its_way() {
        use crate::pages::capture::sight;
        // A test there turns the drawing off for a while.
        let _drawing = crate::pages::compose::FRAME_COUNT
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let _alone = crate::pages::permissions::tests::ALONE
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let start = Instant::now();
        let every = Duration::from_millis(66);
        want(None);
        sight::polled(true, start);
        assert!(
            !needs_a_present(start) && !frames_must_come(start),
            "nobody records"
        );
        want(Some(every));
        assert!(needs_a_present(start) && frames_must_come(start));
        assert!(
            crate::pages::compose::wanted(1280, 720),
            "the drawing asks for the present"
        );
        let shown = Shown {
            width: 1280,
            height: 720,
            hdr: false,
        };
        assert!(wanted(shown, 1, start).is_some(), "the copy begins");
        // The next frame is not due yet, but the copy has to be handed over.
        assert!(needs_a_present(start + every / 2));
        copied(Err("no".to_owned()));
        assert!(!needs_a_present(start + every / 2));
        sight::polled(false, start);
        assert!(!needs_a_present(start + every * 2) && !frames_must_come(start));
        want(None);
    }

    #[test]
    fn a_frame_is_due_once_its_interval_has_passed() {
        let start = Instant::now();
        let every = Duration::from_millis(66);
        assert!(due(None, every, start), "the first at once");
        assert!(!due(Some(start), every, start + every / 2));
        assert!(due(Some(start), every, start + every));
        assert!(
            !due(Some(start + every), every, start),
            "a clock that went back"
        );
    }
}
